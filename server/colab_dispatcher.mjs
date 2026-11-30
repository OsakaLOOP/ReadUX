import { exec } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";
import { gzipSync } from "node:zlib";
import { appendAuditLog } from "./db.mjs";

const execAsync = promisify(exec);

function readJsonOr(filePath, fallback) {
  if (!existsSync(filePath)) return fallback;
  try {
    return JSON.parse(readFileSync(filePath, "utf-8"));
  } catch {
    return fallback;
  }
}

function writeJsonPretty(filePath, obj) {
  mkdirSync(join(filePath, ".."), { recursive: true });
  writeFileSync(filePath, JSON.stringify(obj, null, 2), "utf-8");
}

function subkeysForSimhash(hex) {
  const padded = String(hex || "0").padStart(16, "0").slice(0, 16);
  return [padded.slice(0, 4), padded.slice(4, 8), padded.slice(8, 12), padded.slice(12, 16)];
}

/**
 * 检查队列阈值并在满足条件或显式强制触发时切分 Colab 批次：
 * - 输出兼容 `scripts/colab/run_ginza_bert_colab.py --input` 的 `.jsonl.gz` 单元包；
 * - 标记对应队列段落与工单为 `dispatched_to_colab`。
 */
export async function checkAndMaybeDispatchColab(db, config, reason = "auto") {
  const force = reason === "manual" || reason === "cron";
  const maxParagraphThreshold = Number(config.colabThresholdParas ?? process.env.COLAB_QUEUE_THRESHOLD_PARAS ?? 50);
  const maxTokenThreshold = Number(config.colabThresholdTokens ?? process.env.COLAB_QUEUE_THRESHOLD_TOKENS ?? 20000);
  const maxBatchSize = Number(config.colabMaxBatchUnits ?? process.env.COLAB_MAX_BATCH_UNITS ?? 500);
  const batchDir = config.colabBatchDir ?? process.env.COLAB_BATCH_DIR ?? "data/colab-batches";
  const dispatchWebhookUrl = config.colabDispatchWebhookUrl ?? process.env.COLAB_DISPATCH_WEBHOOK_URL ?? "";
  const colabExecCmd = config.colabExecCmd ?? process.env.COLAB_EXEC_CMD ?? "";

  const stats = db
    .prepare(
      `SELECT COUNT(*) AS cnt, COALESCE(SUM(token_estimate), 0) AS tokens FROM inference_queue WHERE status = 'queued'`,
    )
    .get();

  if (!stats.cnt) {
    return { dispatched: false, reason: "empty_queue", queuedParagraphs: 0, queuedTokens: 0 };
  }

  if (!force && stats.cnt < maxParagraphThreshold && stats.tokens < maxTokenThreshold) {
    return {
      dispatched: false,
      reason: "below_threshold",
      queuedParagraphs: stats.cnt,
      queuedTokens: stats.tokens,
    };
  }

  const rows = db
    .prepare(
      `SELECT q.para_sha256, q.para_simhash_hex, q.normalized_text, q.token_estimate, q.first_ticket_id, q.book_title_hint,
              CASE t.tier WHEN 'pro' THEN 0 WHEN 'plus' THEN 1 ELSE 2 END AS tier_rank
       FROM inference_queue q
       LEFT JOIN tickets t ON t.ticket_id = q.first_ticket_id
       WHERE q.status = 'queued' AND q.normalized_text IS NOT NULL
       ORDER BY tier_rank ASC, q.created_at ASC
       LIMIT ?`,
    )
    .all(maxBatchSize);

  if (rows.length === 0) {
    return { dispatched: false, reason: "no_payload_rows", queuedParagraphs: stats.cnt, queuedTokens: stats.tokens };
  }

  const batchId = `colab_${new Date().toISOString().replace(/[-:.TZ]/g, "").slice(0, 14)}_${randomUUID().slice(0, 6)}`;
  const now = new Date().toISOString();
  mkdirSync(batchDir, { recursive: true });
  const inputPath = join(batchDir, `${batchId}.units.jsonl.gz`);

  // 严格遵循 run_ginza_bert_colab.py 的 load_input_units 结构：
  // { kind: "unit", text, text_sha256 }
  const lines = rows.map((r) =>
    JSON.stringify({
      kind: "unit",
      text: r.normalized_text,
      text_sha256: r.para_sha256,
    }),
  );
  writeFileSync(inputPath, gzipSync(Buffer.from(`${lines.join("\n")}\n`, "utf-8")));

  const totalTokens = rows.reduce((acc, r) => acc + Number(r.token_estimate || 0), 0);
  const ticketIds = new Set();

  db.exec("BEGIN IMMEDIATE");
  try {
    db.prepare(
      `INSERT INTO colab_batches (batch_id, trigger_reason, unit_count, token_estimate, input_path, status, created_at)
       VALUES (?, ?, ?, ?, ?, 'dispatched', ?)`,
    ).run(batchId, reason, rows.length, totalTokens, inputPath, now);

    const updateQueue = db.prepare(
      `UPDATE inference_queue SET status = 'dispatched', batch_id = ?, updated_at = ? WHERE para_sha256 = ?`,
    );
    const findTicketStmt = db.prepare(`SELECT DISTINCT ticket_id FROM ticket_paragraphs WHERE para_sha256 = ?`);
    for (const r of rows) {
      updateQueue.run(batchId, now, r.para_sha256);
      for (const tr of findTicketStmt.all(r.para_sha256)) {
        ticketIds.add(tr.ticket_id);
      }
    }

    const updateTicket = db.prepare(
      `UPDATE tickets SET status = 'dispatched_to_colab', batch_id = COALESCE(batch_id, ?), updated_at = ?
       WHERE ticket_id = ? AND status = 'queued'`,
    );
    for (const tid of ticketIds) {
      updateTicket.run(batchId, now, tid);
    }
    db.exec("COMMIT");
  } catch (err) {
    db.exec("ROLLBACK");
    throw err;
  }

  if (dispatchWebhookUrl) {
    await fetch(dispatchWebhookUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ batchId, unitCount: rows.length, tokenEstimate: totalTokens, inputPath, reason }),
    });
  } else if (colabExecCmd) {
    await execAsync(`${colabExecCmd} --input "${inputPath}" --batch-id "${batchId}"`);
  }

  appendAuditLog(db, "colab_batch_dispatched", "system", {
    batchId,
    reason,
    unitCount: rows.length,
    tokenEstimate: totalTokens,
    inputPath,
    ticketIds: Array.from(ticketIds),
  });

  return {
    dispatched: true,
    batchId,
    unitCount: rows.length,
    tokenEstimate: totalTokens,
    inputPath,
    ticketIds: Array.from(ticketIds),
  };
}

/**
 * 接收 Colab 批次产物并入库：
 * 1. 生成/增量合并 `public/frozen-v1/` 下的静态 SHA256 分桶、Pack JSON 与 SimHash 索引；
 * 2. **物理销毁** `inference_queue` 中已入库段落的临时文本（置空 `normalized_text = NULL`）；
 * 3. 更新工单状态 -> 调用 EdgeOne 重建适配器 -> 调用外部邮件网关通知用户 -> 终态 `published_notified`。
 */
export async function ingestColabBatchResult(db, config, gateways, { batchId, outputPath = null, artifacts = [] }) {
  const staticFrozenDir = config.staticFrozenDir ?? "public/frozen-v1";
  const now = new Date().toISOString();
  const batch = db.prepare(`SELECT * FROM colab_batches WHERE batch_id = ?`).get(batchId);
  if (!batch) {
    throw new Error(`未找到 Colab 批次 ${batchId}`);
  }

  mkdirSync(join(staticFrozenDir, "sha256"), { recursive: true });
  mkdirSync(join(staticFrozenDir, "packs"), { recursive: true });
  mkdirSync(join(staticFrozenDir, "simhash"), { recursive: true });

  const packRelUrl = `frozen-v1/packs/${batchId}.json`;
  const packAbsPath = join(staticFrozenDir, "packs", `${batchId}.json`);
  const packData = {};
  const touchedBuckets = new Map();
  const affectedTicketIds = new Set();
  const ingestedHashes = [];

  const simIndexPath = join(staticFrozenDir, "simhash", "index.json");
  const simIndex = readJsonOr(simIndexPath, { books: {}, buckets: {} });
  const simhashQueueLookup = db.prepare(
    `SELECT para_simhash_hex, first_ticket_id, book_title_hint FROM inference_queue WHERE para_sha256 = ?`,
  );

  for (const item of artifacts) {
    const sha = String(item.paraSha256 || item.text_sha256 || "").trim().toLowerCase();
    if (!sha) continue;
    const prefix = sha.slice(0, 2);
    const qRow = simhashQueueLookup.get(sha);
    const simhashHex = String(item.paraSimhashHex || qRow?.para_simhash_hex || "0000000000000000").padStart(16, "0");
    const bookGroupId = String(item.bookGroupId || (qRow?.book_title_hint ? `grp_${createHash("sha1").update(qRow.book_title_hint).digest("hex").slice(0, 10)}` : `batch_${batchId}`));

    packData[sha] = {
      ...(item.unidic ? { unidic: item.unidic } : {}),
      ...(item.externalBase64 ? { externalBase64: item.externalBase64 } : {}),
    };

    if (!touchedBuckets.has(prefix)) {
      const bucketAbs = join(staticFrozenDir, "sha256", `${prefix}.idx.json`);
      touchedBuckets.set(prefix, { absPath: bucketAbs, data: readJsonOr(bucketAbs, {}) });
    }
    const bucket = touchedBuckets.get(prefix);
    bucket.data[sha] = {
      packUrl: packRelUrl,
      ...(item.unidic ? { unidicKey: sha } : {}),
      ...(item.externalBase64 ? { externalKey: sha } : {}),
    };

    if (!simIndex.books[bookGroupId]) {
      simIndex.books[bookGroupId] = {
        versionLabel: qRow?.book_title_hint || bookGroupId,
        sourceHint: item.sourceHint || "社区提交按需推理入库",
      };
    }
    for (const sk of subkeysForSimhash(simhashHex)) {
      if (!Array.isArray(simIndex.buckets[sk])) simIndex.buckets[sk] = [];
      if (!simIndex.buckets[sk].some((x) => x.bookGroupId === bookGroupId && x.simhashHex === simhashHex)) {
        simIndex.buckets[sk].push({ bookGroupId, simhashHex });
      }
    }

    ingestedHashes.push({ sha, simhashHex, prefix, bookGroupId });
  }

  writeFileSync(packAbsPath, JSON.stringify(packData), "utf-8");
  const shardPaths = [packRelUrl];
  for (const [prefix, bucket] of touchedBuckets.entries()) {
    writeFileSync(bucket.absPath, JSON.stringify(bucket.data), "utf-8");
    shardPaths.push(`frozen-v1/sha256/${prefix}.idx.json`);
  }
  writeJsonPretty(simIndexPath, simIndex);
  shardPaths.push("frozen-v1/simhash/index.json");

  const manifestPath = join(staticFrozenDir, "manifest.json");
  writeJsonPretty(manifestPath, {
    version: "frozen-v1",
    prefixLen: 2,
    sha256Base: "frozen-v1/sha256",
    simhashIndex: "frozen-v1/simhash/index.json",
    updatedAt: now,
  });
  shardPaths.push("frozen-v1/manifest.json");

  db.exec("BEGIN IMMEDIATE");
  try {
    // 合规隔离关键步骤：入库后物理销毁推理队列中保存的源文本段落，仅保留结构指纹与包映射
    const purgeStmt = db.prepare(
      `UPDATE inference_queue SET status = 'ingested', normalized_text = NULL, updated_at = ? WHERE para_sha256 = ?`,
    );
    const catalogStmt = db.prepare(
      `INSERT INTO frozen_catalog (para_sha256, para_simhash_hex, prefix, pack_url, book_group_id, ingested_at)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(para_sha256) DO UPDATE SET
         para_simhash_hex = excluded.para_simhash_hex,
         pack_url = excluded.pack_url,
         book_group_id = excluded.book_group_id,
         ingested_at = excluded.ingested_at`,
    );
    const findTicketStmt = db.prepare(`SELECT DISTINCT ticket_id FROM ticket_paragraphs WHERE para_sha256 = ?`);

    for (const h of ingestedHashes) {
      purgeStmt.run(now, h.sha);
      catalogStmt.run(h.sha, h.simhashHex, h.prefix, packRelUrl, h.bookGroupId, now);
      for (const tr of findTicketStmt.all(h.sha)) {
        affectedTicketIds.add(tr.ticket_id);
      }
    }

    db.prepare(
      `UPDATE colab_batches SET status = 'completed', output_path = ?, completed_at = ? WHERE batch_id = ?`,
    ).run(outputPath ?? packAbsPath, now, batchId);

    const markIngestedTicket = db.prepare(
      `UPDATE tickets SET status = 'rebuilding', updated_at = ? WHERE ticket_id = ?`,
    );
    for (const tid of affectedTicketIds) {
      markIngestedTicket.run(now, tid);
    }
    db.exec("COMMIT");
  } catch (err) {
    db.exec("ROLLBACK");
    throw err;
  }

  const ticketIdsArr = Array.from(affectedTicketIds);
  const rebuildRes = await gateways.edgeoneAdapter.triggerRebuild(db, {
    batchId,
    ticketIds: ticketIdsArr,
    shardPaths,
  });

  const mailResults = [];
  const notifyUpdateStmt = db.prepare(
    `UPDATE tickets SET status = 'published_notified', rebuild_commit_sha = ?, notified_at = ?, updated_at = ? WHERE ticket_id = ?`,
  );
  const getTicketInfo = db.prepare(
    `SELECT t.ticket_id, t.user_id, t.book_title_hint, t.notify_email, u.email
     FROM tickets t JOIN users u ON u.user_id = t.user_id
     WHERE t.ticket_id = ?`,
  );

  for (const tid of ticketIdsArr) {
    const info = getTicketInfo.get(tid);
    const toEmail = info?.notify_email || info?.email || "";
    let mailRes = { delivered: false, provider: "none" };
    if (toEmail) {
      mailRes = await gateways.mailGateway.dispatchNotification(db, {
        userId: info.user_id,
        toEmail,
        ticketId: tid,
        bookTitleHint: info.book_title_hint,
        status: "published_notified",
        rebuildCommitSha: rebuildRes.rebuildCommitSha,
      });
    }
    notifyUpdateStmt.run(rebuildRes.rebuildCommitSha, new Date().toISOString(), new Date().toISOString(), tid);
    mailResults.push({ ticketId: tid, ...mailRes });
  }

  appendAuditLog(db, "colab_batch_ingested", "system", {
    batchId,
    ingestedCount: ingestedHashes.length,
    ticketIds: ticketIdsArr,
    rebuildCommitSha: rebuildRes.rebuildCommitSha,
  });

  return {
    batchId,
    ingestedCount: ingestedHashes.length,
    ticketIds: ticketIdsArr,
    rebuildCommitSha: rebuildRes.rebuildCommitSha,
    mailResults,
  };
}
