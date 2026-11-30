import { DatabaseSync } from "node:sqlite";
import { mkdirSync } from "node:fs";
import { dirname } from "node:path";

/**
 * 打开并初始化控制面 SQLite 数据库。
 * 当 dbPath 为 ":memory:" 时用于自动化测试隔离实例。
 */
export function openControlDb(dbPath) {
  if (dbPath !== ":memory:") {
    mkdirSync(dirname(dbPath), { recursive: true });
  }
  const db = new DatabaseSync(dbPath);
  db.exec(`
    PRAGMA journal_mode = WAL;
    PRAGMA foreign_keys = ON;

    CREATE TABLE IF NOT EXISTS users (
      user_id TEXT PRIMARY KEY,
      external_uid TEXT NOT NULL UNIQUE,
      email TEXT NOT NULL,
      email_masked TEXT NOT NULL,
      tier TEXT NOT NULL DEFAULT 'free',
      buyout_snapshot TEXT,
      quota_tokens_remaining INTEGER NOT NULL DEFAULT 200000,
      storage_limit_bytes INTEGER NOT NULL DEFAULT 52428800,
      storage_used_bytes INTEGER NOT NULL DEFAULT 0,
      role TEXT NOT NULL DEFAULT 'user',
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS sessions (
      token_hash TEXT PRIMARY KEY,
      user_id TEXT NOT NULL,
      expires_at TEXT NOT NULL,
      created_at TEXT NOT NULL,
      FOREIGN KEY (user_id) REFERENCES users(user_id) ON DELETE CASCADE
    );

    CREATE TABLE IF NOT EXISTS user_sync_state (
      user_id TEXT PRIMARY KEY,
      revision INTEGER NOT NULL DEFAULT 0,
      vocab_json TEXT NOT NULL DEFAULT '{}',
      progress_json TEXT NOT NULL DEFAULT '{}',
      selections_json TEXT NOT NULL DEFAULT '[]',
      preferences_json TEXT NOT NULL DEFAULT '{}',
      updated_at TEXT NOT NULL,
      FOREIGN KEY (user_id) REFERENCES users(user_id) ON DELETE CASCADE
    );

    CREATE TABLE IF NOT EXISTS tickets (
      ticket_id TEXT PRIMARY KEY,
      user_id TEXT NOT NULL,
      book_title_hint TEXT NOT NULL,
      tier TEXT NOT NULL,
      status TEXT NOT NULL,
      notify_email TEXT,
      total_paragraphs INTEGER NOT NULL,
      deduped_new_paragraphs INTEGER NOT NULL,
      token_estimate INTEGER NOT NULL,
      batch_id TEXT,
      rebuild_commit_sha TEXT,
      notified_at TEXT,
      error_message TEXT,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      FOREIGN KEY (user_id) REFERENCES users(user_id) ON DELETE CASCADE
    );

    CREATE TABLE IF NOT EXISTS ticket_paragraphs (
      ticket_id TEXT NOT NULL,
      para_index INTEGER NOT NULL,
      para_sha256 TEXT NOT NULL,
      PRIMARY KEY (ticket_id, para_index),
      FOREIGN KEY (ticket_id) REFERENCES tickets(ticket_id) ON DELETE CASCADE
    );

    CREATE INDEX IF NOT EXISTS idx_ticket_paragraphs_sha ON ticket_paragraphs(para_sha256);

    CREATE TABLE IF NOT EXISTS inference_queue (
      para_sha256 TEXT PRIMARY KEY,
      para_simhash_hex TEXT NOT NULL,
      normalized_text TEXT,
      token_estimate INTEGER NOT NULL,
      status TEXT NOT NULL,
      batch_id TEXT,
      first_ticket_id TEXT NOT NULL,
      book_title_hint TEXT NOT NULL,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_inference_queue_status ON inference_queue(status, batch_id);

    CREATE TABLE IF NOT EXISTS frozen_catalog (
      para_sha256 TEXT PRIMARY KEY,
      para_simhash_hex TEXT NOT NULL,
      prefix TEXT NOT NULL,
      pack_url TEXT NOT NULL,
      book_group_id TEXT NOT NULL,
      ingested_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS colab_batches (
      batch_id TEXT PRIMARY KEY,
      trigger_reason TEXT NOT NULL,
      unit_count INTEGER NOT NULL,
      token_estimate INTEGER NOT NULL,
      input_path TEXT NOT NULL,
      output_path TEXT,
      status TEXT NOT NULL,
      created_at TEXT NOT NULL,
      completed_at TEXT
    );

    CREATE TABLE IF NOT EXISTS audit_logs (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      event_type TEXT NOT NULL,
      actor_id TEXT,
      detail_json TEXT NOT NULL,
      created_at TEXT NOT NULL
    );
  `);
  return db;
}

export function appendAuditLog(db, eventType, actorId, detail) {
  db.prepare(
    `INSERT INTO audit_logs (event_type, actor_id, detail_json, created_at) VALUES (?, ?, ?, ?)`,
  ).run(eventType, actorId ?? null, JSON.stringify(detail ?? {}), new Date().toISOString());
}

export function maskEmail(email) {
  const idx = email.indexOf("@");
  if (idx <= 1) return email;
  const local = email.slice(0, idx);
  const domain = email.slice(idx);
  return `${local[0]}***${local[local.length - 1]}${domain}`;
}

export function toUserSessionDto(row) {
  return {
    userId: row.user_id,
    externalUid: row.external_uid,
    emailMasked: row.email_masked,
    tier: row.tier,
    buyoutSnapshot: row.buyout_snapshot ?? null,
    quotaTokensRemaining: row.quota_tokens_remaining,
    storageLimitBytes: row.storage_limit_bytes,
    storageUsedBytes: row.storage_used_bytes,
    role: row.role,
  };
}

/**
 * 合并跨设备增量学习状态：
 * - 生词：按 updatedAt 最新胜出，exposuresDelta 累加；
 * - 进度：按 updatedAt 最新胜出，secondsDelta 累加；
 * - 选区：按 id 幂等合并；
 * - 偏好设置：按 updatedAt 最新覆盖。
 */
export function mergeSyncState(db, userId, incoming) {
  const now = new Date().toISOString();
  const row = db.prepare(`SELECT * FROM user_sync_state WHERE user_id = ?`).get(userId);
  const currentVocab = row ? JSON.parse(row.vocab_json) : {};
  const currentProgress = row ? JSON.parse(row.progress_json) : {};
  const currentSelections = row ? JSON.parse(row.selections_json) : [];
  const currentPrefs = row ? JSON.parse(row.preferences_json) : {};

  for (const [key, item] of Object.entries(incoming.vocab || {})) {
    if (!item || typeof item !== "object") continue;
    const prev = currentVocab[key];
    const exposures = (prev?.exposuresDelta || 0) + (Number(item.exposuresDelta) || 0);
    const takeIncoming = !prev || String(item.updatedAt || "") >= String(prev.updatedAt || "");
    currentVocab[key] = {
      known: takeIncoming ? Boolean(item.known) : Boolean(prev.known),
      exposuresDelta: exposures,
      updatedAt: takeIncoming ? String(item.updatedAt || now) : prev.updatedAt,
    };
  }

  for (const [bookId, item] of Object.entries(incoming.progress || {})) {
    if (!item || typeof item !== "object") continue;
    const prev = currentProgress[bookId];
    const seconds = (prev?.secondsDelta || 0) + (Number(item.secondsDelta) || 0);
    const takeIncoming = !prev || String(item.updatedAt || "") >= String(prev.updatedAt || "");
    currentProgress[bookId] = {
      offset: takeIncoming ? Number(item.offset) || 0 : prev.offset,
      percent: takeIncoming ? Number(item.percent) || 0 : prev.percent,
      chapter: takeIncoming ? (item.chapter ?? null) : prev.chapter,
      secondsDelta: seconds,
      updatedAt: takeIncoming ? String(item.updatedAt || now) : prev.updatedAt,
    };
  }

  const selectionMap = new Map(currentSelections.map((s) => [s.id, s]));
  for (const item of incoming.selections || []) {
    if (!item || !item.id) continue;
    const prev = selectionMap.get(item.id);
    if (!prev || String(item.updatedAt || "") >= String(prev.updatedAt || "")) {
      selectionMap.set(item.id, item);
    }
  }
  const mergedSelections = Array.from(selectionMap.values());

  let mergedPrefs = currentPrefs;
  if (incoming.preferences && (!currentPrefs.updatedAt || String(incoming.preferences.updatedAt || "") >= String(currentPrefs.updatedAt))) {
    mergedPrefs = { ...currentPrefs, ...incoming.preferences, updatedAt: incoming.preferences.updatedAt || now };
  }

  const nextRevision = (row?.revision || 0) + 1;
  const serializedLen =
    Buffer.byteLength(JSON.stringify(currentVocab)) +
    Buffer.byteLength(JSON.stringify(currentProgress)) +
    Buffer.byteLength(JSON.stringify(mergedSelections)) +
    Buffer.byteLength(JSON.stringify(mergedPrefs));

  db.prepare(`
    INSERT INTO user_sync_state (user_id, revision, vocab_json, progress_json, selections_json, preferences_json, updated_at)
    VALUES (?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(user_id) DO UPDATE SET
      revision = excluded.revision,
      vocab_json = excluded.vocab_json,
      progress_json = excluded.progress_json,
      selections_json = excluded.selections_json,
      preferences_json = excluded.preferences_json,
      updated_at = excluded.updated_at
  `).run(
    userId,
    nextRevision,
    JSON.stringify(currentVocab),
    JSON.stringify(currentProgress),
    JSON.stringify(mergedSelections),
    JSON.stringify(mergedPrefs),
    now,
  );

  db.prepare(`UPDATE users SET storage_used_bytes = ?, updated_at = ? WHERE user_id = ?`).run(
    serializedLen,
    now,
    userId,
  );

  return {
    cursor: String(nextRevision),
    vocab: currentVocab,
    progress: currentProgress,
    selections: mergedSelections,
    preferences: mergedPrefs,
  };
}
