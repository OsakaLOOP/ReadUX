import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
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

test("资产包预签名分发：按订阅档位与买断快照版本号鉴权签发下载 URL", async () => {
  const sampleFullBytes = Buffer.from("PK\x03\x04full-2026-10");
  const sampleNewerFullBytes = Buffer.from("PK\x03\x04full-2026-12");
  const sampleModelBytes = Buffer.from("PK\x03\x04model-2026-10");
  const byFile = new Map([
    ["full-2026.10.rkpack", sampleFullBytes],
    ["full-2026.12.rkpack", sampleNewerFullBytes],
    ["system1-2026.10.rmpack", sampleModelBytes],
    ["free.rkpack", Buffer.from("PK\x03\x04free")],
  ]);

  const { server, db } = createBackendApp({
    dbPath: ":memory:",
    packSigningSecret: "test-pack-secret-001",
    packCatalog: [
      { packId: "readux.core.free", kind: "knowledge", tier: "free", version: "0.2.0", snapshotVersion: "2026.12", fileName: "free.rkpack" },
      { packId: "readux.core.full", kind: "knowledge", tier: "full", version: "2026.10.0", snapshotVersion: "2026.10", fileName: "full-2026.10.rkpack" },
      { packId: "readux.core.full", kind: "knowledge", tier: "full", version: "2026.12.0", snapshotVersion: "2026.12", fileName: "full-2026.12.rkpack" },
      { packId: "readux.system1.r4", kind: "model", tier: "full", version: "4.0.0", snapshotVersion: "2026.10", fileName: "system1-2026.10.rmpack" },
    ],
    packBytesResolver: async (item) => byFile.get(item.fileName) ?? null,
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  const baseUrl = `http://127.0.0.1:${address.port}`;

  try {
    const freeLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:free@example.com:free:user" },
    });
    const freeToken = freeLogin.data.token;

    const buyoutLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:buyout@example.com:free:user" },
    });
    const buyoutToken = buyoutLogin.data.token;

    const adminLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "admin-demo" },
    });
    const adminToken = adminLogin.data.token;

    // 管理员为 buyout 用户授予 2026.10 买断快照
    const granted = await jsonRequest(baseUrl, `/v1/admin/users/${buyoutLogin.data.user.userId}/entitlement`, {
      method: "POST",
      token: adminToken,
      body: { tier: "free", buyoutSnapshot: "2026.10" },
    });
    assert.equal(granted.status, 200);
    assert.equal(granted.data.buyoutSnapshot, "2026.10");

    // 1. Free 用户可获取 free 包，禁止获取 full 与 model 包
    const freeAllowed = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: freeToken,
      body: { packId: "readux.core.free" },
    });
    assert.equal(freeAllowed.status, 200);

    const freeDenied = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: freeToken,
      body: { packId: "readux.core.full", snapshotVersion: "2026.10" },
    });
    assert.equal(freeDenied.status, 403);

    // 2. Buyout(2026.10) 用户可获取 2026.10 的 full 与 model 预签名 URL 并下载字节，但禁止获取 2026.12
    const buyoutCatalog = await jsonRequest(baseUrl, "/v1/packs/catalog", { token: buyoutToken });
    assert.equal(buyoutCatalog.status, 200);
    const snap10 = buyoutCatalog.data.packs.find((p) => p.packId === "readux.core.full" && p.snapshotVersion === "2026.10");
    const snap12 = buyoutCatalog.data.packs.find((p) => p.packId === "readux.core.full" && p.snapshotVersion === "2026.12");
    assert.equal(snap10.entitled, true);
    assert.equal(snap10.entitlementReason, "buyout_snapshot");
    assert.equal(snap12.entitled, false);

    const buyoutOk = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: buyoutToken,
      body: { packId: "readux.core.full", snapshotVersion: "2026.10" },
    });
    assert.equal(buyoutOk.status, 200);
    assert.match(buyoutOk.data.downloadUrl, /\/v1\/packs\/download\?token=/);
    const downloaded = await fetch(buyoutOk.data.downloadUrl);
    assert.equal(downloaded.status, 200);
    assert.deepEqual(Buffer.from(await downloaded.arrayBuffer()), sampleFullBytes);

    const buyoutNewerDenied = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: buyoutToken,
      body: { packId: "readux.core.full", snapshotVersion: "2026.12" },
    });
    assert.equal(buyoutNewerDenied.status, 403);

    // 3. 篡改预签名 token 被拒绝
    const tamperedRes = await fetch(`${baseUrl}/v1/packs/download?token=invalid.token`);
    assert.equal(tamperedRes.status, 403);

    // 4. Plus 订阅用户未指定版本时自动拿到最新 2026.12 full 包，且 Buyout 用户未指定版本自动匹配 2026.10
    const plusLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:plus@example.com:plus:user" },
    });
    const plusLatest = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: plusLogin.data.token,
      body: { packId: "readux.core.full" },
    });
    assert.equal(plusLatest.status, 200);
    assert.equal(plusLatest.data.pack.snapshotVersion, "2026.12");
    const dlNew = await fetch(plusLatest.data.downloadUrl);
    assert.equal(dlNew.status, 200);
    assert.deepEqual(Buffer.from(await dlNew.arrayBuffer()), sampleNewerFullBytes);

    const buyoutLatest = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: buyoutToken,
      body: { packId: "readux.core.full" },
    });
    assert.equal(buyoutLatest.status, 200);
    assert.equal(buyoutLatest.data.pack.snapshotVersion, "2026.10");

    // 5. 买断用户的 model 包（2026.10）也应按快照放行
    const buyoutModelOk = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: buyoutToken,
      body: { packId: "readux.system1.r4", kind: "model" },
    });
    assert.equal(buyoutModelOk.status, 200);
    const dlModel = await fetch(buyoutModelOk.data.downloadUrl);
    assert.equal(dlModel.status, 200);
    assert.deepEqual(Buffer.from(await dlModel.arrayBuffer()), sampleModelBytes);

    // 6. 非数字不可比买断标识不应误放行 2026.10 资产包
    const manualBuyoutLogin = await jsonRequest(baseUrl, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:manual@example.com:free:user" },
    });
    await jsonRequest(baseUrl, `/v1/admin/users/${manualBuyoutLogin.data.user.userId}/entitlement`, {
      method: "POST",
      token: adminToken,
      body: { tier: "free", buyoutSnapshot: "manual-grant-v1" },
    });
    const manualDenied = await jsonRequest(baseUrl, "/v1/packs/download-url", {
      method: "POST",
      token: manualBuyoutLogin.data.token,
      body: { packId: "readux.core.full", snapshotVersion: "2026.10" },
    });
    assert.equal(manualDenied.status, 403);

    // 7. 审计日志应记录预签名签发与越权拦截
    const auditEvents = db.prepare("SELECT event_type FROM audit_logs").all().map((r) => r.event_type);
    assert.ok(auditEvents.includes("pack_presigned_url_issued"));
    assert.ok(auditEvents.includes("pack_presigned_url_denied"));
  } finally {
    await new Promise((resolve) => server.close(resolve));
    db.close();
  }
});

test("资产包目录扫描、过期签名拦截与外部对象存储预签名钩子", async () => {
  const tempPackDir = mkdtempSync(join(tmpdir(), "readux-pack-dir-"));
  const repoFreePack = resolve(import.meta.dirname, "..", "packs", "free.rkpack");
  copyFileSync(repoFreePack, join(tempPackDir, "free.rkpack"));

  // 1. 本地目录扫描 .rkpack manifest.json 并签发过期链接验证 403
  const prevEnv = process.env.READUX_PACK_RELEASES_JSON;
  delete process.env.READUX_PACK_RELEASES_JSON;
  const expiredApp = createBackendApp({
    dbPath: ":memory:",
    packStorageDir: tempPackDir,
    packSigningSecret: "expired-secret-key",
    packPresignTtlSec: -5,
  });
  await new Promise((resolve) => expiredApp.server.listen(0, "127.0.0.1", resolve));
  const expiredBase = `http://127.0.0.1:${expiredApp.server.address().port}`;

  let hookedApp = null;
  try {
    const loginRes = await jsonRequest(expiredBase, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:scan@example.com:free:user" },
    });
    const catalog = await jsonRequest(expiredBase, "/v1/packs/catalog", {
      token: loginRes.data.token,
    });
    assert.equal(catalog.status, 200);
    assert.equal(catalog.data.packs.length, 1);
    assert.equal(catalog.data.packs[0].packId, "readux.core.free");
    assert.equal(catalog.data.packs[0].entitled, true);

    const expiredIssue = await jsonRequest(expiredBase, "/v1/packs/download-url", {
      method: "POST",
      token: loginRes.data.token,
      body: { packId: "readux.core.free" },
    });
    assert.equal(expiredIssue.status, 200);
    const expiredDownload = await fetch(expiredIssue.data.downloadUrl);
    assert.equal(expiredDownload.status, 403);

    // 2. 外部对象存储签发钩子与 READUX_PACK_RELEASES_JSON 文件路径支持
    const releasesPath = join(tempPackDir, "custom-releases.json");
    writeFileSync(
      releasesPath,
      JSON.stringify([
        {
          packId: "readux.guide.core",
          kind: "guide",
          tier: "full",
          version: "1.0.0",
          snapshotVersion: "2026.12",
          fileName: "guides.rgpack",
        },
      ]),
      "utf-8",
    );
    process.env.READUX_PACK_RELEASES_JSON = releasesPath;
    const presignedCalls = [];
    hookedApp = createBackendApp({
      dbPath: ":memory:",
      packPresigner: async ({ user, pack, expiresAt }) => {
        presignedCalls.push({ userId: user.user_id, packId: pack.packId, expiresAt });
        return {
          downloadUrl: `https://cdn.example.invalid/${pack.fileName}?sig=mock`,
          expiresAt,
        };
      },
    });
    await new Promise((resolve) => hookedApp.server.listen(0, "127.0.0.1", resolve));
    const hookedBase = `http://127.0.0.1:${hookedApp.server.address().port}`;

    const proLogin = await jsonRequest(hookedBase, "/v1/auth/oauth/exchange", {
      method: "POST",
      body: { gatewayToken: "dev:pro@example.com:pro:user" },
    });
    const hookedCatalog = await jsonRequest(hookedBase, "/v1/packs/catalog", {
      token: proLogin.data.token,
    });
    assert.equal(hookedCatalog.data.packs[0].packId, "readux.guide.core");
    assert.equal(hookedCatalog.data.packs[0].kind, "guide");
    assert.equal(hookedCatalog.data.packs[0].entitled, true);

    const hookedIssue = await jsonRequest(hookedBase, "/v1/packs/download-url", {
      method: "POST",
      token: proLogin.data.token,
      body: { packId: "readux.guide.core" },
    });
    assert.equal(hookedIssue.status, 200);
    assert.equal(hookedIssue.data.downloadUrl, "https://cdn.example.invalid/guides.rgpack?sig=mock");
    assert.equal(presignedCalls.length, 1);
  } finally {
    if (prevEnv === undefined) delete process.env.READUX_PACK_RELEASES_JSON;
    else process.env.READUX_PACK_RELEASES_JSON = prevEnv;
    await new Promise((resolve) => expiredApp.server.close(resolve));
    if (hookedApp) {
      await new Promise((resolve) => hookedApp.server.close(resolve));
      hookedApp.db.close();
    }
    expiredApp.db.close();
    rmSync(tempPackDir, { recursive: true, force: true });
  }
});
