import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { gunzipSync } from "node:zlib";
import { createBackendApp } from "./app.mjs";

async function jsonRequest(baseUrl, path, { method = "GET", token = null, body = null } = {}) {
  const headers = { "Content-Type": "application/json" };
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(`${baseUrl}${path}`, {
    method,
    headers,
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await res.json();
  return { status: res.status, data };
}

test("完整闭环：外部 OAuth 占位登录、跨端同步、SHA256 工单去重、满队列 Colab 触发、临时文本销毁、静态分片生成与邮件通知", async () => {
  const tempRoot = mkdtempSync(join(tmpdir(), "readux-backend-test-"));
  const rebuildCalls = [];
  const sentEmails = [];

  const { server, db } = createBackendApp({
    dbPath: ":memory:",
    colabBatchDir: join(tempRoot, "colab-batches"),
    staticFrozenDir: join(tempRoot, "frozen-v1"),
    colabThresholdParas: 2,
    colabThresholdTokens: 5000,
    rebuildTrigger: async (payload) => {
      rebuildCalls.push(payload);
      return { rebuildCommitSha: "commit-test-001", triggeredAt: new Date().toISOString() };
    },
    mailSender: async (payload) => {
      sentEmails.push(payload);
      return { ok: true };
    },
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  const baseUrl = `http://127.0.0.1:${address.port}`;

  try {
    // 1. 外部 OAuth 网关占位启动与登录交换
    const oauthStart = await jsonRequest(baseUrl, "/v1/auth/oauth/start", {
      method: "POST",
      body: { redirectUri: "https://readux.example.com/callback" },
    });
    assert.equal(oauthStart.status, 200);
    assert.match(oauthStart.data.authorizeUrl, /oauth-gateway-placeholder/);

    const userLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:alice@example.com:plus:user" },
    });
    assert.equal(userLogin.status, 200);
    assert.equal(userLogin.data.user.tier, "plus");
    const aliceToken = userLogin.data.token;

    const adminLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "admin-demo" },
    });
    assert.equal(adminLogin.status, 200);
    assert.equal(adminLogin.data.user.role, "admin");
    const adminToken = adminLogin.data.token;

    // 非管理员禁止访问管理概览
    const forbidden = await jsonRequest(baseUrl, "/v1/admin/overview", { token: aliceToken });
    assert.equal(forbidden.status, 403);

    // 2. 跨设备增量学习状态同步
    const sync1 = await jsonRequest(baseUrl, "/v1/sync/exchange", {
      method: "POST",
      token: aliceToken,
      body: {
        cursor: "0",
        vocab: { "私|わたし": { known: true, exposuresDelta: 2, updatedAt: "2026-11-27T10:00:00Z" } },
        progress: { book_1: { offset: 120, percent: 15, chapter: "第1章", secondsDelta: 90, updatedAt: "2026-11-27T10:00:00Z" } },
        selections: [{ id: "sel_1", book_id: "book_1", text_version: "v1", start: 0, end: 2, surface: "私", base_form: "私", reading: "わたし", note: "", updatedAt: "2026-11-27T10:00:00Z" }],
      },
    });
    assert.equal(sync1.status, 200);
    assert.equal(sync1.data.cursor, "1");

    const sync2 = await jsonRequest(baseUrl, "/v1/sync/exchange", {
      method: "POST",
      token: aliceToken,
      body: {
        cursor: "1",
        vocab: { "私|わたし": { known: true, exposuresDelta: 3, updatedAt: "2026-11-27T11:00:00Z" } },
        progress: { book_1: { offset: 240, percent: 30, chapter: "第2章", secondsDelta: 60, updatedAt: "2026-11-27T11:00:00Z" } },
        selections: [],
      },
    });
    assert.equal(sync2.status, 200);
    assert.equal(sync2.data.vocab["私|わたし"].exposuresDelta, 5);
    assert.equal(sync2.data.progress.book_1.offset, 240);
    assert.equal(sync2.data.progress.book_1.secondsDelta, 150);
    assert.equal(sync2.data.selections.length, 1);

    // 3. 提交首张工单（1 段，未满阈值 2，仅入队等待）
    const shaA = "a".repeat(64);
    const shaB = "b".repeat(64);
    const t1 = await jsonRequest(baseUrl, "/v1/tickets", {
      method: "POST",
      token: aliceToken,
      body: {
        bookTitleHint: "雪国·第一版",
        notifyEmail: "notify-alice@example.com",
        paragraphs: [
          { paraIndex: 0, paraSha256: shaA, paraSimhashHex: "1122334455667788", normalizedText: "国境の長いトンネルを抜けると雪国であった。", tokenEstimate: 22 },
        ],
      },
    });
    assert.equal(t1.status, 201);
    assert.equal(t1.data.status, "queued");
    assert.equal(t1.data.dedupedNewParagraphs, 1);

    // 4. 第二张工单包含重复段落 shaA 与新段落 shaB：shaA 应去重，新增 shaB 达到阈值 2 自动切分 Colab 批次
    const t2 = await jsonRequest(baseUrl, "/v1/tickets", {
      method: "POST",
      token: aliceToken,
      body: {
        bookTitleHint: "雪国·修订版",
        paragraphs: [
          { paraIndex: 0, paraSha256: shaA, paraSimhashHex: "1122334455667788", normalizedText: "国境の長いトンネルを抜けると雪国であった。", tokenEstimate: 22 },
          { paraIndex: 1, paraSha256: shaB, paraSimhashHex: "1122334455667789", normalizedText: "夜の底が白くなった。", tokenEstimate: 12 },
        ],
      },
    });
    assert.equal(t2.status, 201);
    assert.equal(t2.data.dedupedNewParagraphs, 1);
    assert.equal(t2.data.status, "dispatched_to_colab");

    const overview = await jsonRequest(baseUrl, "/v1/admin/overview", { token: adminToken });
    assert.equal(overview.status, 200);
    const batchId = overview.data.queueStats.activeBatchId;
    assert.ok(batchId, "满队列应自动生成 activeBatchId");

    // 校验输出的 Colab .jsonl.gz 单元包格式与 run_ginza_bert_colab.py 兼容
    const batchRow = db.prepare(`SELECT * FROM colab_batches WHERE batch_id = ?`).get(batchId);
    assert.ok(existsSync(batchRow.input_path));
    const lines = gunzipSync(readFileSync(batchRow.input_path)).toString("utf-8").trim().split("\n").map((l) => JSON.parse(l));
    assert.equal(lines.length, 2);
    assert.equal(lines[0].kind, "unit");

    // 5. 模拟 Colab 完成推理回传入库
    const ingestRes = await jsonRequest(baseUrl, "/v1/internal/colab/ingest", {
      method: "POST",
      body: {
        batchId,
        artifacts: [
          { paraSha256: shaA, unidic: { runs: [], tokens: [] } },
          { paraSha256: shaB, unidic: { runs: [], tokens: [] } },
        ],
      },
    });
    assert.equal(ingestRes.status, 200);
    assert.equal(ingestRes.data.ingestedCount, 2);
    assert.equal(ingestRes.data.rebuildCommitSha, "commit-test-001");

    // 验证合规约束：队列中的临时原文已物理置空销毁
    const queueRows = db.prepare(`SELECT para_sha256, status, normalized_text FROM inference_queue`).all();
    assert.equal(queueRows.length, 2);
    for (const r of queueRows) {
      assert.equal(r.status, "ingested");
      assert.equal(r.normalized_text, null);
    }

    // 验证静态冻结分片产物（与 webWasmDriver.ts 对齐）
    assert.ok(existsSync(join(tempRoot, "frozen-v1/manifest.json")));
    assert.ok(existsSync(join(tempRoot, `frozen-v1/packs/${batchId}.json`)));
    assert.ok(existsSync(join(tempRoot, "frozen-v1/sha256/aa.idx.json")));
    assert.ok(existsSync(join(tempRoot, "frozen-v1/sha256/bb.idx.json")));
    assert.ok(existsSync(join(tempRoot, "frozen-v1/simhash/index.json")));

    // 验证重建钩子与外部邮件网关各被通知
    assert.equal(rebuildCalls.length, 1);
    assert.equal(sentEmails.length, 2);
    assert.ok(sentEmails.some((e) => e.toEmail === "notify-alice@example.com"));

    // 6. 已入库的 shaA 再次提交应被直接命中去重而不新增入队
    const t3 = await jsonRequest(baseUrl, "/v1/tickets", {
      method: "POST",
      token: aliceToken,
      body: {
        bookTitleHint: "雪国·重复提交",
        paragraphs: [
          { paraIndex: 0, paraSha256: shaA, paraSimhashHex: "1122334455667788", normalizedText: "国境の長いトンネルを抜けると雪国であった。", tokenEstimate: 22 },
        ],
      },
    });
    assert.equal(t3.status, 201);
    assert.equal(t3.data.dedupedNewParagraphs, 0);
    assert.equal(t3.data.status, "published_notified");

    // 7. 管理员调整用户权益档位
    const updatedUser = await jsonRequest(baseUrl, `/v1/admin/users/${userLogin.data.user.userId}/entitlement`, {
      method: "POST",
      token: adminToken,
      body: { tier: "pro", buyoutSnapshot: "manual-grant-v1" },
    });
    assert.equal(updatedUser.status, 200);
    assert.equal(updatedUser.data.tier, "pro");
  } finally {
    await new Promise((resolve) => server.close(resolve));
    db.close();
    rmSync(tempRoot, { recursive: true, force: true });
  }
});
