//! 三层正交分层缓存库（`cache-v2.sqlite`）：
//! - Layer B（`linguistic_units`）：语言分析产物（脱离 `CARGO_PKG_VERSION` 与词典 mtime）；
//! - Layer C（`lookup_groups`）：词典目标产物（词典变更仅失效 Layer C，Layer B 100% 命中）；
//! - `resource_digests`：UniDic 等大体积只读资源的 `(size, mtime) -> sha256` 校验印记表，
//!   用于跳过重复的 757 MB 纯软件 SHA-256 计算，缓解冷/热启动差异。
//!
//! 读写分离：读路径使用只读/独立连接并在锁外执行 Zstd 解压与 MessagePack 反序列化；
//! 写路径经有界通道投递至独立低优先级后台线程合批事务提交（最多 16 条或 50 ms 一批），
//! 并在总占用超过可配置上限（默认 512 MiB）时按 LRU 淘汰最久未访问记录。

use crate::dictionary::targets::LookupTargetGroup;
use readux_nlp::model::UnifiedDocument;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEFAULT_MAX_CACHE_BYTES: i64 = 512 * 1024 * 1024;
const WRITE_BATCH_LIMIT: usize = 16;
const WRITE_BATCH_WAIT_MS: u64 = 40;
const ZSTD_LEVEL: i32 = 3;

pub(crate) const LAYER_B_SCHEMA_VERSION: &str = "readux.layer-b.v1";
pub(crate) const LAYER_C_SCHEMA_VERSION: &str = "readux.layer-c.v1";

enum WriteOp {
    PutPair {
        b_key: String,
        b_payload: Vec<u8>,
        c_key: String,
        c_payload: Vec<u8>,
    },
    PutLookup {
        c_key: String,
        c_payload: Vec<u8>,
    },
    Touch {
        b_key: Option<String>,
        c_key: Option<String>,
    },
    PutDigest {
        path: String,
        file_size: i64,
        mtime_nanos: i64,
        sha256: String,
    },
}

pub struct CacheV2Store {
    read_conn: Mutex<Option<Connection>>,
    writer_tx: Option<mpsc::SyncSender<WriteOp>>,
    writer_handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for CacheV2Store {
    fn drop(&mut self) {
        self.writer_tx.take();
        if let Some(handle) = self.writer_handle.take() {
            let _ = handle.join();
        }
    }
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn open_connection(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(Duration::from_millis(5000));
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    let _ = conn.pragma_update(None, "synchronous", "NORMAL");
    let _ = conn.pragma_update(None, "temp_store", "MEMORY");
    let _ = conn.pragma_update(None, "cache_size", -16000i64);
    let _ = conn.pragma_update(None, "mmap_size", 134217728i64);
    Ok(conn)
}

fn ensure_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS linguistic_units (
             key TEXT PRIMARY KEY,
             payload BLOB NOT NULL,
             byte_size INTEGER NOT NULL,
             last_accessed_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_linguistic_lru
             ON linguistic_units(last_accessed_at);

         CREATE TABLE IF NOT EXISTS lookup_groups (
             key TEXT PRIMARY KEY,
             payload BLOB NOT NULL,
             byte_size INTEGER NOT NULL,
             last_accessed_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_lookup_lru
             ON lookup_groups(last_accessed_at);

         CREATE TABLE IF NOT EXISTS resource_digests (
             path TEXT PRIMARY KEY,
             file_size INTEGER NOT NULL,
             mtime_nanos INTEGER NOT NULL,
             sha256 TEXT NOT NULL
         );",
    )
    .map_err(|e| e.to_string())
}

/// 写盘前精简 Layer B 文档：剥离可重建的 29 列中文 `fields`、未消费的 `structure_graph` /
/// `provider_token_alignments` / `structure` 冗余副本与 `external_sources` 全量节点（保留 `provider` 摘要）。
pub(crate) fn encode_layer_b(document: &UnifiedDocument) -> Result<Vec<u8>, String> {
    let mut slim = document.clone();
    for token in &mut slim.source.tokens {
        token.fields.clear();
    }
    slim.structure_graph.entities.clear();
    slim.structure_graph.relations.clear();
    slim.structure_graph.candidates.clear();
    slim.provider_token_alignments.clear();
    slim.structure.compounds.clear();
    slim.structure.bunsetsu.clear();
    slim.structure.sentences.clear();
    slim.structure.clauses.clear();
    for ext in &mut slim.external_sources {
        ext.normalized_text.clear();
        ext.normalization_map.clear();
        ext.deleted_ranges.clear();
        ext.nodes.clear();
        ext.relations.clear();
    }
    let raw = rmp_serde::to_vec_named(&slim).map_err(|e| e.to_string())?;
    zstd::stream::encode_all(raw.as_slice(), ZSTD_LEVEL).map_err(|e| e.to_string())
}

pub(crate) fn decode_layer_b(compressed: &[u8]) -> Option<UnifiedDocument> {
    let raw = zstd::stream::decode_all(compressed).ok()?;
    let mut doc: UnifiedDocument = rmp_serde::from_slice(&raw).ok()?;
    // 毫秒级切片解析无损恢复 29 列 fields，保持 UnifiedDocument 完整契约。
    for token in &mut doc.source.tokens {
        if token.fields.is_empty() && !token.raw_feature.is_empty() {
            let unknown = token.lexicon_type == "unknown";
            if let Ok(parsed) = readux_nlp::sources::parse_fields(&token.raw_feature, unknown) {
                token.fields = parsed;
            }
        }
    }
    Some(doc)
}

pub(crate) fn encode_layer_c(group: &LookupTargetGroup) -> Result<Vec<u8>, String> {
    let raw = rmp_serde::to_vec_named(group).map_err(|e| e.to_string())?;
    zstd::stream::encode_all(raw.as_slice(), ZSTD_LEVEL).map_err(|e| e.to_string())
}

pub(crate) fn decode_layer_c(compressed: &[u8]) -> Option<LookupTargetGroup> {
    let raw = zstd::stream::decode_all(compressed).ok()?;
    rmp_serde::from_slice(&raw).ok()
}

fn writer_loop(path: PathBuf, rx: mpsc::Receiver<WriteOp>, max_bytes: i64) {
    let Ok(mut conn) = open_connection(&path) else {
        return;
    };
    if ensure_schema(&conn).is_err() {
        return;
    }
    let mut batch: Vec<WriteOp> = Vec::with_capacity(WRITE_BATCH_LIMIT);
    let mut writes_since_evict: usize = 0;

    loop {
        let first = match rx.recv() {
            Ok(op) => op,
            Err(_) => break,
        };
        batch.push(first);
        let deadline = std::time::Instant::now() + Duration::from_millis(WRITE_BATCH_WAIT_MS);
        while batch.len() < WRITE_BATCH_LIMIT {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match rx.recv_timeout(remaining) {
                Ok(op) => batch.push(op),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let now = now_epoch_secs();
        let inserted = flush_write_batch(&mut conn, &batch, now);
        batch.clear();
        writes_since_evict += inserted;
        if writes_since_evict >= 32 {
            writes_since_evict = 0;
            evict_if_needed(&mut conn, max_bytes);
        }
    }
    if writes_since_evict > 0 {
        evict_if_needed(&mut conn, max_bytes);
    }
}

fn flush_write_batch(conn: &mut Connection, ops: &[WriteOp], now: i64) -> usize {
    let Ok(tx) = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate) else {
        return 0;
    };
    let mut inserted = 0usize;
    for op in ops {
        match op {
            WriteOp::PutPair {
                b_key,
                b_payload,
                c_key,
                c_payload,
            } => {
                if let Ok(mut s) = tx.prepare_cached(
                    "INSERT INTO linguistic_units(key, payload, byte_size, last_accessed_at) \
                     VALUES(?1, ?2, ?3, ?4) \
                     ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, \
                     byte_size = excluded.byte_size, last_accessed_at = excluded.last_accessed_at",
                ) {
                    let _ = s.execute(params![b_key, b_payload, b_payload.len() as i64, now]);
                }
                if let Ok(mut s) = tx.prepare_cached(
                    "INSERT INTO lookup_groups(key, payload, byte_size, last_accessed_at) \
                     VALUES(?1, ?2, ?3, ?4) \
                     ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, \
                     byte_size = excluded.byte_size, last_accessed_at = excluded.last_accessed_at",
                ) {
                    let _ = s.execute(params![c_key, c_payload, c_payload.len() as i64, now]);
                }
                inserted += 1;
            }
            WriteOp::PutLookup { c_key, c_payload } => {
                if let Ok(mut s) = tx.prepare_cached(
                    "INSERT INTO lookup_groups(key, payload, byte_size, last_accessed_at) \
                     VALUES(?1, ?2, ?3, ?4) \
                     ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, \
                     byte_size = excluded.byte_size, last_accessed_at = excluded.last_accessed_at",
                ) {
                    let _ = s.execute(params![c_key, c_payload, c_payload.len() as i64, now]);
                }
                inserted += 1;
            }
            WriteOp::Touch { b_key, c_key } => {
                if let Some(k) = b_key {
                    if let Ok(mut s) = tx.prepare_cached(
                        "UPDATE linguistic_units SET last_accessed_at = ?2 WHERE key = ?1",
                    ) {
                        let _ = s.execute(params![k, now]);
                    }
                }
                if let Some(k) = c_key {
                    if let Ok(mut s) = tx.prepare_cached(
                        "UPDATE lookup_groups SET last_accessed_at = ?2 WHERE key = ?1",
                    ) {
                        let _ = s.execute(params![k, now]);
                    }
                }
            }
            WriteOp::PutDigest {
                path,
                file_size,
                mtime_nanos,
                sha256,
            } => {
                if let Ok(mut s) = tx.prepare_cached(
                    "INSERT INTO resource_digests(path, file_size, mtime_nanos, sha256) \
                     VALUES(?1, ?2, ?3, ?4) \
                     ON CONFLICT(path) DO UPDATE SET file_size = excluded.file_size, \
                     mtime_nanos = excluded.mtime_nanos, sha256 = excluded.sha256",
                ) {
                    let _ = s.execute(params![path, file_size, mtime_nanos, sha256]);
                }
            }
        }
    }
    let _ = tx.commit();
    inserted
}

fn evict_if_needed(conn: &mut Connection, max_bytes: i64) {
    let total_b: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(byte_size), 0) FROM linguistic_units",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let total_c: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(byte_size), 0) FROM lookup_groups",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let total = total_b + total_c;
    if total <= max_bytes {
        return;
    }
    let target = (max_bytes * 8) / 10;
    let mut excess = total - target;
    let Ok(tx) = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate) else {
        return;
    };
    for table in ["lookup_groups", "linguistic_units"] {
        if excess <= 0 {
            break;
        }
        let sql = format!(
            "SELECT key, byte_size FROM {table} ORDER BY last_accessed_at ASC LIMIT 256"
        );
        let victims: Vec<(String, i64)> = tx
            .prepare(&sql)
            .ok()
            .and_then(|mut s| {
                s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                    .ok()
                    .map(|rows| rows.flatten().collect())
            })
            .unwrap_or_default();
        let del_sql = format!("DELETE FROM {table} WHERE key = ?1");
        if let Ok(mut del) = tx.prepare(&del_sql) {
            for (k, sz) in victims {
                if excess <= 0 {
                    break;
                }
                if del.execute([&k]).is_ok() {
                    excess -= sz;
                }
            }
        }
    }
    let _ = tx.commit();
}

fn open_and_init(path: &Path) -> Result<Connection, String> {
    let conn = open_connection(path)?;
    ensure_schema(&conn)?;
    Ok(conn)
}

fn remove_corrupt_sqlite_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", path.display(), suffix));
        let _ = std::fs::remove_file(sidecar);
    }
}

impl CacheV2Store {
    pub fn open(path: &Path) -> Self {
        let max_bytes = std::env::var("READUX_CACHE_MAX_MB")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&mb| mb >= 32)
            .map(|mb| mb * 1024 * 1024)
            .unwrap_or(DEFAULT_MAX_CACHE_BYTES);
        let conn = match open_and_init(path) {
            Ok(c) => Some(c),
            Err(err) => {
                log::warn!("cache-v2.sqlite 初始化失败，尝试清理重建（{}）：{err}", path.display());
                remove_corrupt_sqlite_files(path);
                match open_and_init(path) {
                    Ok(c) => Some(c),
                    Err(retry_err) => {
                        log::warn!("cache-v2.sqlite 重建失败（{}）：{retry_err}", path.display());
                        None
                    }
                }
            }
        };
        let (tx, handle) = if conn.is_some() {
            let (tx, rx) = mpsc::sync_channel::<WriteOp>(128);
            let writer_path = path.to_path_buf();
            let handle = std::thread::spawn(move || writer_loop(writer_path, rx, max_bytes));
            (Some(tx), Some(handle))
        } else {
            (None, None)
        };
        Self {
            read_conn: Mutex::new(conn),
            writer_tx: tx,
            writer_handle: handle,
        }
    }

    /// 查验大文件资源（如 UniDic）的历史已校验 SHA-256，命中时跳过 377 MB 重复哈希。
    pub fn lookup_verified_digest(
        &self,
        path: &Path,
        file_size: u64,
        mtime_nanos: u128,
    ) -> Option<String> {
        let key = path.to_string_lossy();
        let guard = self.read_conn.lock().ok()?;
        let conn = guard.as_ref()?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT sha256 FROM resource_digests \
                 WHERE path = ?1 AND file_size = ?2 AND mtime_nanos = ?3",
            )
            .ok()?;
        stmt.query_row(
            params![key.as_ref(), file_size as i64, mtime_nanos as i64],
            |row| row.get::<_, String>(0),
        )
        .ok()
    }

    pub fn remember_verified_digest(
        &self,
        path: &Path,
        file_size: u64,
        mtime_nanos: u128,
        sha256: &str,
    ) {
        if let Some(tx) = &self.writer_tx {
            let _ = tx.try_send(WriteOp::PutDigest {
                path: path.to_string_lossy().into_owned(),
                file_size: file_size as i64,
                mtime_nanos: mtime_nanos as i64,
                sha256: sha256.to_string(),
            });
        }
    }

    /// 读取 Layer B 语言产物（解压与反序列化完全在数据库锁外执行）。
    pub fn get_layer_b(&self, b_key: &str) -> Option<UnifiedDocument> {
        let compressed: Vec<u8> = {
            let guard = self.read_conn.lock().ok()?;
            let conn = guard.as_ref()?;
            let mut stmt = conn
                .prepare_cached("SELECT payload FROM linguistic_units WHERE key = ?1")
                .ok()?;
            stmt.query_row([b_key], |row| row.get::<_, Vec<u8>>(0)).ok()?
        };
        let doc = decode_layer_b(&compressed)?;
        if let Some(tx) = &self.writer_tx {
            let _ = tx.try_send(WriteOp::Touch {
                b_key: Some(b_key.to_string()),
                c_key: None,
            });
        }
        Some(doc)
    }

    /// 读取 Layer C 词典目标产物（解压与反序列化完全在数据库锁外执行）。
    pub fn get_layer_c(&self, c_key: &str) -> Option<LookupTargetGroup> {
        let compressed: Vec<u8> = {
            let guard = self.read_conn.lock().ok()?;
            let conn = guard.as_ref()?;
            let mut stmt = conn
                .prepare_cached("SELECT payload FROM lookup_groups WHERE key = ?1")
                .ok()?;
            stmt.query_row([c_key], |row| row.get::<_, Vec<u8>>(0)).ok()?
        };
        let group = decode_layer_c(&compressed)?;
        if let Some(tx) = &self.writer_tx {
            let _ = tx.try_send(WriteOp::Touch {
                b_key: None,
                c_key: Some(c_key.to_string()),
            });
        }
        Some(group)
    }

    /// 批量探测哪些 `(b_key, c_key)` 完整对已存在，供 `cached_units()` 毫秒级完成全书扫描。
    pub fn contains_complete_pairs(&self, pairs: &[(String, String)]) -> Vec<bool> {
        if pairs.is_empty() {
            return Vec::new();
        }
        let guard = match self.read_conn.lock() {
            Ok(g) => g,
            Err(_) => return vec![false; pairs.len()],
        };
        let Some(conn) = guard.as_ref() else {
            return vec![false; pairs.len()];
        };
        let b_keys: Vec<&str> = pairs.iter().map(|(b, _)| b.as_str()).collect();
        let c_keys: Vec<&str> = pairs.iter().map(|(_, c)| c.as_str()).collect();
        let mut present_b = HashSet::with_capacity(b_keys.len());
        let mut present_c = HashSet::with_capacity(c_keys.len());
        if let Ok(payload) = serde_json::to_string(&b_keys) {
            if let Ok(mut stmt) = conn.prepare_cached(
                "SELECT l.key FROM linguistic_units l JOIN json_each(?1) j ON l.key = j.value",
            ) {
                if let Ok(rows) = stmt.query_map([&payload], |r| r.get::<_, String>(0)) {
                    present_b.extend(rows.flatten());
                }
            }
        }
        if let Ok(payload) = serde_json::to_string(&c_keys) {
            if let Ok(mut stmt) = conn.prepare_cached(
                "SELECT g.key FROM lookup_groups g JOIN json_each(?1) j ON g.key = j.value",
            ) {
                if let Ok(rows) = stmt.query_map([&payload], |r| r.get::<_, String>(0)) {
                    present_c.extend(rows.flatten());
                }
            }
        }
        pairs
            .iter()
            .map(|(b, c)| present_b.contains(b) && present_c.contains(c))
            .collect()
    }

    /// 在调用线程并行完成 Zstd 压缩后异步投递写盘队列，消除单写线程压缩瓶颈与退出排空尾巴。
    pub fn put_complete_async(
        &self,
        b_key: String,
        document: &UnifiedDocument,
        c_key: String,
        group: &LookupTargetGroup,
    ) {
        let Some(tx) = &self.writer_tx else {
            return;
        };
        let Ok(b_payload) = encode_layer_b(document) else {
            return;
        };
        let Ok(c_payload) = encode_layer_c(group) else {
            return;
        };
        let _ = tx.send(WriteOp::PutPair {
            b_key,
            b_payload,
            c_key,
            c_payload,
        });
    }

    pub fn put_layer_c_async(&self, c_key: String, group: &LookupTargetGroup) {
        let Some(tx) = &self.writer_tx else {
            return;
        };
        let Ok(c_payload) = encode_layer_c(group) else {
            return;
        };
        let _ = tx.send(WriteOp::PutLookup { c_key, c_payload });
    }
}
