//! 按书和正文版本保存消歧样本。相邻分析窗口只收录各自正文范围内起始的目标。
use crate::{
    analysis::AnalysisService,
    document_plan::DocumentPlan,
    sqlite_pool::{configure_wal_connection, SqliteReadPool},
};
use readux_nlp::disambiguation::{DecisionPoint, DecisionTarget, SentenceInput};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

mod dataset;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// 返回当前活跃构式匹配目录的修订号。
pub fn catalog_revision() -> String {
    readux_nlp::construction::catalog_revision()
}

/// 热重载构式匹配目录（开发态免重启桌面端生效）。
pub fn reload_catalog_from_str(json_str: &str) -> std::result::Result<String, String> {
    readux_nlp::construction::reload_catalog_from_str(json_str)
}

/// 判断给定构式匹配目录文本是否与编译期内置版本完全一致。
pub fn is_bundled_catalog_source(json_str: &str) -> bool {
    json_str == readux_nlp::construction::CATALOG_SOURCE
}

const SCHEMA_VERSION: i64 = 5;
const DEFAULT_PAGE_SIZE: usize = 40;
const MAX_PAGE_SIZE: usize = 2000;
const RECENT_PLANS_LIMIT: usize = 6;

type FileStamp = (Option<u128>, u64);

struct CachedBookPlan {
    plan: Arc<DocumentPlan>,
    chapters: Option<Value>,
    stamp: Option<FileStamp>,
}

/// 服务端分页与筛选查询参数。
#[derive(Debug, Clone, Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub chapter_start: Option<usize>,
    #[serde(default)]
    pub chapter_end: Option<usize>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub matching_categories: Vec<String>,
    #[serde(default)]
    pub sort_mode: String,
    #[serde(default)]
    pub random_seed: u64,
    #[serde(default)]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default = "default_true")]
    pub include_details: bool,
    #[serde(default)]
    pub exclude_stale_2: bool,
}

impl Default for PageQuery {
    fn default() -> Self {
        Self {
            layer: String::new(),
            category: String::new(),
            status: String::new(),
            chapter_start: None,
            chapter_end: None,
            query: String::new(),
            matching_categories: Vec::new(),
            sort_mode: String::new(),
            random_seed: 0,
            page: 0,
            page_size: DEFAULT_PAGE_SIZE,
            include_details: true,
            exclude_stale_2: false,
        }
    }
}

fn default_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}

fn default_true() -> bool {
    true
}

pub struct Workspace {
    path: PathBuf,
    read_pool: SqliteReadPool,
    write_conn: Mutex<Option<Connection>>,
    plan: Mutex<Option<Arc<DocumentPlan>>>,
    recent_plans: Mutex<Vec<CachedBookPlan>>,
    display_versions: Mutex<HashMap<String, String>>,
    batch_cancel: Arc<AtomicBool>,
    schema_ready: Mutex<bool>,
}

fn version(plan: &DocumentPlan) -> String {
    plan.text_version.clone()
}

/// 与前端 `hashRowRank` 保持同分布的确定性行排序哈希，用于随机分页稳定性。
fn rand_rank(id: i64, seed: i64) -> i64 {
    let mut x = ((id as u32).wrapping_mul(0x9e37_79b1)) ^ (seed as u32);
    x = (x ^ (x >> 16)).wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2_ae35);
    (x ^ (x >> 16)) as i64
}

fn register_sqlite_functions(db: &Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    db.create_scalar_function(
        "rand_rank",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let id: i64 = ctx.get(0)?;
            let seed: i64 = ctx.get(1)?;
            Ok(rand_rank(id, seed))
        },
    )
}

fn create_fresh_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS units (
            book TEXT NOT NULL,
            version TEXT NOT NULL,
            unit INTEGER NOT NULL,
            PRIMARY KEY(book, version, unit)
        );
        CREATE TABLE IF NOT EXISTS contexts (
            book TEXT NOT NULL,
            version TEXT NOT NULL,
            unit INTEGER NOT NULL,
            sentence INTEGER NOT NULL,
            payload BLOB NOT NULL,
            origin INTEGER NOT NULL,
            sentence_hash INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(book, version, unit, sentence)
        );
        CREATE TABLE IF NOT EXISTS sample_payloads (
            sample_id INTEGER PRIMARY KEY,
            point BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS samples (
            id INTEGER PRIMARY KEY,
            book TEXT NOT NULL,
            version TEXT NOT NULL,
            unit INTEGER NOT NULL,
            sentence INTEGER NOT NULL,
            offset INTEGER NOT NULL,
            decision_id TEXT,
            layer TEXT NOT NULL,
            category TEXT NOT NULL,
            surface TEXT NOT NULL,
            excerpt TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            suggestion TEXT,
            reason TEXT,
            selected TEXT,
            scores TEXT,
            note TEXT NOT NULL DEFAULT '',
            context_version TEXT,
            origin TEXT,
            assisted INTEGER NOT NULL DEFAULT 0,
            provenance TEXT,
            model TEXT,
            confidence REAL,
            rubric_version INTEGER,
            stale INTEGER NOT NULL DEFAULT 0,
            rule_id TEXT,
            options TEXT,
            archived INTEGER NOT NULL DEFAULT 0,
            split TEXT,
            sentence_hash INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS corpus (
            book TEXT PRIMARY KEY,
            version TEXT NOT NULL,
            author TEXT,
            genre TEXT,
            split TEXT
        );
        CREATE TABLE IF NOT EXISTS quotas (
            category TEXT,
            genre TEXT,
            split TEXT,
            target INTEGER,
            PRIMARY KEY(category, genre, split)
        );
        ",
    )?;
    create_indexes_and_views(db)?;
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

fn create_indexes_and_views(db: &Connection) -> Result<()> {
    db.execute_batch(
        "
        CREATE UNIQUE INDEX IF NOT EXISTS sample_active_unique
            ON samples(book, version, offset, decision_id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_book_order
            ON samples(book, version, offset, id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_book_filter
            ON samples(book, version, layer, category, status, offset, id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_pool_agg
            ON samples(book, version, category, status, origin, provenance, split) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_sentence_hash
            ON samples(book, version, sentence_hash) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_unmatched
            ON samples(book, version, unit) WHERE archived=0 AND stale=2;
        CREATE INDEX IF NOT EXISTS idx_samples_book_unit
            ON samples(book, version, unit) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_match
            ON samples(book, version, offset, layer, category) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_ctx_ref
            ON samples(book, unit, sentence, coalesce(context_version, version));
        CREATE INDEX IF NOT EXISTS idx_contexts_book_hash
            ON contexts(book, sentence_hash);
        CREATE INDEX IF NOT EXISTS idx_contexts_book_unit
            ON contexts(book, unit);
        DROP TABLE IF EXISTS rule_cache;
        DROP TABLE IF EXISTS rule_shapes;
        DROP INDEX IF EXISTS idx_samples_unsynced;
        DROP INDEX IF EXISTS sample_rule;
        DROP VIEW IF EXISTS pool;
        CREATE VIEW pool AS
            SELECT s.id, s.book, s.version, s.unit, s.sentence, s.offset, s.decision_id,
                   s.layer, s.category, s.surface, s.excerpt, s.status,
                   s.suggestion, s.reason, s.selected, s.scores, s.note,
                   s.context_version, s.origin, s.assisted, s.provenance,
                   s.model, s.confidence, s.rubric_version, s.stale, s.rule_id,
                   s.options, s.archived, s.sentence_hash,
                   b.author, b.genre,
                   coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split,
                   b.split AS book_split
            FROM samples s
            JOIN corpus b USING(book, version)
            WHERE s.archived=0
              AND coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) IS NOT NULL;
        ",
    )?;
    Ok(())
}

fn backup_v1_database(db: &Connection, path: &std::path::Path) -> Result<()> {
    if path == std::path::Path::new(":memory:") {
        return Ok(());
    }
    let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
        return Ok(());
    };
    let backup_path = path.with_file_name(format!("{file_name}.v1.bak"));
    if backup_path.exists() {
        return Ok(());
    }
    let mut dst = Connection::open(&backup_path)?;
    let backup = rusqlite::backup::Backup::new(db, &mut dst)?;
    backup.run_to_completion(512, std::time::Duration::ZERO, None)?;
    Ok(())
}

fn ensure_schema(db: &mut Connection, path: &std::path::Path) -> Result<()> {
    let user_ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if user_ver == SCHEMA_VERSION {
        return Ok(());
    }

    let has_samples: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='samples')",
        [],
        |r| r.get(0),
    )?;
    if !has_samples {
        return create_fresh_schema(db);
    }

    // v3/v4 -> v5 轻量索引升级：补充单元级与上下文引用索引，消除单段刷新全书回表扫描。
    if user_ver == 3 || user_ver == 4 {
        let tx = db.transaction()?;
        create_indexes_and_views(&tx)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        return Ok(());
    }

    // v2 -> v4 轻量平滑升级：废除 stale=1/3、规则同步缓存表与冗余 policy 列，无需重建大表。
    if user_ver == 2 {
        let tx = db.transaction()?;
        tx.execute("UPDATE samples SET stale=0 WHERE stale IN (1, 3)", [])?;
        create_indexes_and_views(&tx)?;
        let has_policy: bool = tx
            .prepare("PRAGMA table_info(samples)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .any(|name| name.as_deref() == Ok("policy"));
        if has_policy {
            tx.execute("ALTER TABLE samples DROP COLUMN policy", [])?;
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        return Ok(());
    }

    let has_rows: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM samples)", [], |r| r.get(0))?;
    if has_rows {
        backup_v1_database(db, path)?;
    }

    let tx = db.transaction()?;
    tx.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS units (
            book TEXT NOT NULL, version TEXT NOT NULL, unit INTEGER NOT NULL,
            PRIMARY KEY(book, version, unit)
        );
        CREATE TABLE IF NOT EXISTS contexts (
            book TEXT NOT NULL, version TEXT NOT NULL, unit INTEGER NOT NULL,
            sentence INTEGER NOT NULL, payload BLOB NOT NULL, origin INTEGER NOT NULL,
            sentence_hash INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(book, version, unit, sentence)
        );
        CREATE TABLE IF NOT EXISTS corpus (
            book TEXT PRIMARY KEY, version TEXT NOT NULL, author TEXT, genre TEXT, split TEXT
        );
        CREATE TABLE IF NOT EXISTS quotas (
            category TEXT, genre TEXT, split TEXT, target INTEGER,
            PRIMARY KEY(category, genre, split)
        );
        CREATE TABLE IF NOT EXISTS sample_payloads (
            sample_id INTEGER PRIMARY KEY,
            point BLOB NOT NULL
        );
        ",
    )?;

    let sample_cols = tx
        .prepare("PRAGMA table_info(samples)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (name, decl) in [
        ("scores", "TEXT"),
        ("context_version", "TEXT"),
        ("origin", "TEXT"),
        ("assisted", "INTEGER DEFAULT 0"),
        ("provenance", "TEXT"),
        ("model", "TEXT"),
        ("confidence", "REAL"),
        ("rubric_version", "INTEGER"),
        ("stale", "INTEGER DEFAULT 0"),
        ("rule_id", "TEXT"),
        ("options", "TEXT"),
        ("archived", "INTEGER DEFAULT 0"),
        ("split", "TEXT"),
        ("sentence_hash", "INTEGER DEFAULT 0"),
    ] {
        if !sample_cols.iter().any(|c| c == name) {
            tx.execute(&format!("ALTER TABLE samples ADD COLUMN {name} {decl}"), [])?;
        }
    }

    let context_cols = tx
        .prepare("PRAGMA table_info(contexts)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !context_cols.iter().any(|c| c == "sentence_hash") {
        tx.execute(
            "ALTER TABLE contexts ADD COLUMN sentence_hash INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }

    // 一次性数据清洗：修正旧版本遗留字段并物理清理未触碰的死归档行（保留曾编辑归档行）。
    tx.execute(
        "UPDATE samples SET origin=NULL
         WHERE origin='synthesis' AND coalesce(status,'pending')='pending' AND coalesce(assisted,0)=0",
        [],
    )?;
    tx.execute(
        "UPDATE samples SET provenance='llm_assist'
         WHERE provenance='llm_synth' AND coalesce(origin,'')!='synthesis'",
        [],
    )?;
    tx.execute(
        "DELETE FROM samples
         WHERE coalesce(archived,0) = 1
           AND coalesce(status,'pending') = 'pending'
           AND selected IS NULL
           AND suggestion IS NULL
           AND scores IS NULL
           AND coalesce(note,'') = ''
           AND reason IS NULL",
        [],
    )?;
    tx.execute(
        "UPDATE samples
         SET decision_id = coalesce(decision_id, '') || '#archived:' || id
         WHERE coalesce(archived,0) = 1
           AND (decision_id IS NULL OR decision_id NOT LIKE '%#archived:' || id)",
        [],
    )?;

    let has_inline_point = sample_cols.iter().any(|c| c == "point");
    if has_inline_point {
        tx.execute(
            "INSERT OR IGNORE INTO sample_payloads(sample_id, point)
             SELECT id, point FROM samples WHERE point IS NOT NULL",
            [],
        )?;
    }

    // 先物化活跃与已编辑归档样本的上下文键并建唯一索引，避免相关子查询全表扫。
    tx.execute_batch(
        "
        CREATE TEMP TABLE _live_ctx AS
        SELECT DISTINCT book, coalesce(context_version, version) AS version, unit, sentence
        FROM samples;
        CREATE UNIQUE INDEX _live_ctx_pk ON _live_ctx(book, version, unit, sentence);
        DELETE FROM contexts
        WHERE NOT EXISTS (
            SELECT 1 FROM _live_ctx l
            WHERE l.book = contexts.book
              AND l.version = contexts.version
              AND l.unit = contexts.unit
              AND l.sentence = contexts.sentence
        );
        DROP TABLE _live_ctx;
        ",
    )?;

    let pending_hashes: Vec<(i64, Vec<u8>)> = {
        let mut stmt = tx.prepare("SELECT rowid, payload FROM contexts WHERE sentence_hash = 0")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    if !pending_hashes.is_empty() {
        let mut upd = tx.prepare("UPDATE contexts SET sentence_hash=?1 WHERE rowid=?2")?;
        for (rowid, payload) in pending_hashes {
            let hash = match rmp_serde::from_slice::<SentenceInput>(&payload) {
                Ok(sent) => dataset::hash_sentence_64(&dataset::normalize_sentence_key(
                    &sent.sentence_text,
                )),
                Err(_) => 0,
            };
            if hash != 0 {
                upd.execute(params![hash, rowid])?;
            }
        }
    }

    // 重建紧凑 samples 主表：移除 inline point BLOB 与旧表级 UNIQUE，补充 sentence_hash。
    tx.execute_batch(
        "
        DROP VIEW IF EXISTS pool;
        CREATE TABLE samples_v2 (
            id INTEGER PRIMARY KEY,
            book TEXT NOT NULL,
            version TEXT NOT NULL,
            unit INTEGER NOT NULL,
            sentence INTEGER NOT NULL,
            offset INTEGER NOT NULL,
            decision_id TEXT,
            layer TEXT NOT NULL,
            category TEXT NOT NULL,
            surface TEXT NOT NULL,
            excerpt TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            suggestion TEXT,
            reason TEXT,
            selected TEXT,
            scores TEXT,
            note TEXT NOT NULL DEFAULT '',
            context_version TEXT,
            origin TEXT,
            assisted INTEGER NOT NULL DEFAULT 0,
            provenance TEXT,
            model TEXT,
            confidence REAL,
            rubric_version INTEGER,
            stale INTEGER NOT NULL DEFAULT 0,
            rule_id TEXT,
            options TEXT,
            archived INTEGER NOT NULL DEFAULT 0,
            split TEXT,
            sentence_hash INTEGER NOT NULL DEFAULT 0
        );
        INSERT INTO samples_v2 (
            id, book, version, unit, sentence, offset, decision_id, layer, category,
            surface, excerpt, status, suggestion, reason, selected, scores, note,
            context_version, origin, assisted, provenance, model, confidence,
            rubric_version, stale, rule_id, options, archived, split, sentence_hash
        )
        SELECT s.id, coalesce(s.book,''), coalesce(s.version,''), coalesce(s.unit,0),
               coalesce(s.sentence,0), coalesce(s.offset,0), s.decision_id,
               coalesce(s.layer,''), coalesce(s.category,''), coalesce(s.surface,''),
               coalesce(s.excerpt,''), coalesce(s.status,'pending'), s.suggestion, s.reason,
               s.selected, s.scores, coalesce(s.note,''), s.context_version,
               s.origin, coalesce(s.assisted,0), s.provenance, s.model, s.confidence,
               s.rubric_version, CASE WHEN coalesce(s.stale,0) IN (1,3) THEN 0 ELSE coalesce(s.stale,0) END, s.rule_id, s.options,
               coalesce(s.archived,0), s.split,
               CASE WHEN coalesce(s.sentence_hash,0) != 0 THEN s.sentence_hash
                    ELSE coalesce(c.sentence_hash, 0) END
        FROM samples s
        LEFT JOIN contexts c
          ON c.book = s.book
         AND c.version = coalesce(s.context_version, s.version)
         AND c.unit = s.unit
         AND c.sentence = s.sentence;
        DROP TABLE samples;
        ALTER TABLE samples_v2 RENAME TO samples;
        ",
    )?;

    create_indexes_and_views(&tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;

    if has_rows {
        let _ = db.execute_batch("VACUUM; PRAGMA optimize;");
    }
    Ok(())
}

fn rule_id(point: &DecisionPoint) -> Option<&str> {
    match &point.target {
        DecisionTarget::L9Construction { rule_id, .. }
        | DecisionTarget::L9Relation { rule_id, .. }
        | DecisionTarget::L9MorphologyGroup { rule_id, .. } => Some(rule_id),
        _ => None,
    }
}

fn options(point: &DecisionPoint) -> String {
    point
        .options
        .iter()
        .map(|o| o.option_id.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

// 仅在检测到旧版 `{v}:<catalog>` 后缀数据时执行目录版本对齐迁移。
fn migrate_catalog_suffix_if_needed(tx: &Connection, book: &str, v: &str) -> Result<usize> {
    let prefix = format!("{v}:");
    let upper = format!("{v};");
    let needed: bool = tx.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM samples
            WHERE book=?1 AND version>=?2 AND version<?3 AND archived=0
         ) OR EXISTS(
            SELECT 1 FROM units
            WHERE book=?1 AND version>=?2 AND version<?3
         )",
        params![book, prefix, upper],
        |r| r.get(0),
    )?;
    if !needed {
        return Ok(0);
    }

    tx.execute(
        "UPDATE OR IGNORE units SET version=?1 WHERE book=?2 AND version>=?3 AND version<?4",
        params![v, book, prefix, upper],
    )?;
    tx.execute(
        "DELETE FROM units WHERE book=?1 AND version>=?2 AND version<?3",
        params![book, prefix, upper],
    )?;
    let mut query = tx.prepare(
        "SELECT s.id, s.offset, s.layer, s.category, s.surface, p.point, s.version, s.decision_id,
           s.status!='pending' OR s.suggestion IS NOT NULL OR s.selected IS NOT NULL
           OR s.scores IS NOT NULL OR s.note!='' OR s.reason IS NOT NULL AS edited
         FROM samples s
         JOIN sample_payloads p ON p.sample_id = s.id
         WHERE s.book=?1 AND s.version>=?2 AND s.version<?3 AND s.archived=0
         ORDER BY edited DESC, s.id DESC",
    )?;
    let ids = query
        .query_map(params![book, prefix, upper], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, usize>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Vec<u8>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, bool>(8)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut count = 0;
    for (id, offset, layer, category, surface, blob, old_version, decision, edited) in ids {
        use rusqlite::OptionalExtension;
        let target = tx
            .query_row(
                "SELECT s.id, p.point
                 FROM samples s
                 JOIN sample_payloads p ON p.sample_id = s.id
                 WHERE s.book=? AND s.version=? AND s.offset=? AND s.layer=?
                   AND s.category=? AND s.surface=? AND s.archived=0
                   AND s.context_version IS NOT ?
                 ORDER BY s.decision_id=? DESC, s.id DESC LIMIT 1",
                params![book, v, offset, layer, category, surface, old_version, decision],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?;
        let point: DecisionPoint = rmp_serde::from_slice(&blob)?;
        if let Some((new_id, _new_blob)) = target {
            if edited {
                count += tx.execute(
                    "UPDATE samples SET (status,suggestion,reason,selected,scores,note)=
                     (SELECT status,suggestion,reason,selected,scores,note FROM samples WHERE id=?),
                     stale=0,origin='legacy',provenance='legacy'
                     WHERE id=? AND status='pending' AND suggestion IS NULL AND selected IS NULL
                     AND scores IS NULL AND note='' AND reason IS NULL",
                    params![id, new_id],
                )?;
                tx.execute(
                    "UPDATE samples
                     SET archived = 1,
                         decision_id = CASE
                             WHEN decision_id IS NOT NULL AND decision_id LIKE '%#archived:' || id THEN decision_id
                             ELSE coalesce(decision_id, '') || '#archived:' || id
                         END
                     WHERE id = ?",
                    [id],
                )?;
            } else {
                tx.execute("DELETE FROM sample_payloads WHERE sample_id=?", [id])?;
                tx.execute("DELETE FROM samples WHERE id=?", [id])?;
            }
        } else {
            tx.execute(
                "UPDATE samples SET context_version=version,version=?,rule_id=?,options=?,
                 origin=CASE WHEN ? THEN 'legacy' END,provenance=CASE WHEN ? THEN 'legacy' END WHERE id=?",
                params![v, rule_id(&point), options(&point), edited, edited, id],
            )?;
            count += usize::from(edited);
        }
    }
    Ok(count)
}

impl Workspace {
    pub fn new(path: PathBuf) -> Self {
        let read_pool = SqliteReadPool::new_with_setup(path.clone(), register_sqlite_functions);
        Self {
            path,
            read_pool,
            write_conn: Mutex::new(None),
            plan: Mutex::new(None),
            recent_plans: Mutex::new(Vec::new()),
            display_versions: Mutex::new(HashMap::new()),
            batch_cancel: Arc::new(AtomicBool::new(false)),
            schema_ready: Mutex::new(false),
        }
    }

    pub fn db_path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn cancel_batch(&self) {
        self.batch_cancel.store(true, Ordering::SeqCst);
    }

    fn display_version_for(&self, book: &str) -> Result<String> {
        if let Some(v) = self.display_versions.lock().unwrap().get(book).cloned() {
            return Ok(v);
        }
        if let Ok(p) = self.plan(book) {
            return Ok(p.text_version.clone());
        }
        self.with_read_db(|db| {
            use rusqlite::OptionalExtension;
            db.query_row("SELECT version FROM corpus WHERE book=?", [book], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .ok_or_else(|| "请重新选择书籍".into())
        })
    }

    fn ensure_schema_once(&self, db: &mut Connection) -> Result<()> {
        let mut ready = self.schema_ready.lock().unwrap();
        if !*ready {
            ensure_schema(db, &self.path)?;
            *ready = true;
        }
        Ok(())
    }

    fn with_write_db<T>(&self, action: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut guard = self.write_conn.lock().unwrap();
        if guard.is_none() {
            let conn = Connection::open(&self.path)?;
            configure_wal_connection(&conn, false)?;
            register_sqlite_functions(&conn)?;
            *guard = Some(conn);
        }
        let db = guard.as_mut().unwrap();
        self.ensure_schema_once(db)?;
        action(db)
    }

    fn with_read_db<T>(&self, action: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        if !*self.schema_ready.lock().unwrap() {
            self.with_write_db(|_| Ok(()))?;
        }
        if self.path == std::path::Path::new(":memory:") {
            return self.with_write_db(|db| action(db));
        }
        let conn = self
            .read_pool
            .checkout()
            .map_err(|e| std::io::Error::other(e))?;
        action(&conn)
    }

    #[cfg(test)]
    fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        configure_wal_connection(&db, false)?;
        register_sqlite_functions(&db)?;
        Ok(db)
    }

    pub fn has_plan(&self, book: &str) -> bool {
        self.plan(book).is_ok()
    }

    fn plan(&self, book: &str) -> Result<Arc<DocumentPlan>> {
        self.plan
            .lock()
            .unwrap()
            .as_ref()
            .filter(|p| p.id == book)
            .cloned()
            .ok_or_else(|| "请重新选择书籍".into())
    }

    fn remember_plan(
        &self,
        plan: Arc<DocumentPlan>,
        chapters: Option<Value>,
        stamp: Option<FileStamp>,
    ) {
        let mut recent = self.recent_plans.lock().unwrap();
        let prev = recent
            .iter()
            .position(|p| p.plan.id == plan.id)
            .map(|idx| recent.remove(idx));
        let merged_chapters = chapters.or_else(|| {
            prev.as_ref()
                .filter(|old| old.plan.text_version == plan.text_version)
                .and_then(|old| old.chapters.clone())
        });
        let merged_stamp = stamp.or_else(|| {
            prev.as_ref()
                .filter(|old| old.plan.text_version == plan.text_version)
                .and_then(|old| old.stamp)
        });
        recent.push(CachedBookPlan {
            plan: Arc::clone(&plan),
            chapters: merged_chapters,
            stamp: merged_stamp,
        });
        while recent.len() > RECENT_PLANS_LIMIT {
            recent.remove(0);
        }
        *self.plan.lock().unwrap() = Some(plan);
    }

    /// 若缓存命中同 `(book, stamp)` 且文本版本未变，则直接复用已有 `DocumentPlan` 与章节目录打开工作台。
    pub fn open_cached(&self, book: &str, stamp: FileStamp) -> Result<Option<Value>> {
        let hit = {
            let recent = self.recent_plans.lock().unwrap();
            recent
                .iter()
                .find(|entry| entry.plan.id == book && entry.stamp == Some(stamp))
                .map(|entry| (Arc::clone(&entry.plan), entry.chapters.clone()))
        };
        let Some((plan, chapters)) = hit else {
            return Ok(None);
        };
        Ok(Some(self.open_plan(plan, chapters, Some(stamp))?))
    }

    pub fn open_with_chapters(
        &self,
        book: &str,
        text: &str,
        chapters: Value,
        stamp: Option<FileStamp>,
    ) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let cached = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| Arc::clone(&p.plan));
        let plan = match cached {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.open_plan(plan, Some(chapters), stamp)
    }

    pub fn open(&self, book: &str, text: &str) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let (cached_plan, cached_chapters, cached_stamp) = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| (Some(Arc::clone(&p.plan)), p.chapters.clone(), p.stamp))
            .unwrap_or((None, None, None));
        let plan = match cached_plan {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.open_plan(plan, cached_chapters, cached_stamp)
    }

    fn open_plan(
        &self,
        plan: Arc<DocumentPlan>,
        chapters: Option<Value>,
        stamp: Option<FileStamp>,
    ) -> Result<Value> {
        use rusqlite::OptionalExtension;

        let book = plan.id.clone();
        let cur_v = version(&plan);
        let prefix = format!("{cur_v}:");
        let upper = format!("{cur_v};");

        let fast_result = self.with_read_db(|db| -> Result<Option<(usize, String, Value, Vec<usize>, Value)>> {
            let migrate_needed: bool = db.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM samples
                    WHERE book=?1 AND version>=?2 AND version<?3 AND archived=0
                 ) OR EXISTS(
                    SELECT 1 FROM units
                    WHERE book=?1 AND version>=?2 AND version<?3
                 )",
                params![book, prefix, upper],
                |r| r.get(0),
            )?;
            if migrate_needed {
                return Ok(None);
            }
            let has_cur: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM samples WHERE book=?1 AND version=?2 AND archived=0)",
                params![book, cur_v],
                |r| r.get(0),
            )?;
            let legacy: Option<(String, usize, usize)> = if !has_cur {
                db.query_row(
                    "SELECT version, count(*),
                            count(*) FILTER (WHERE status!='pending' OR selected IS NOT NULL
                                             OR suggestion IS NOT NULL OR scores IS NOT NULL
                                             OR coalesce(note,'')!='' OR reason IS NOT NULL)
                     FROM samples
                     WHERE book=?1 AND archived=0 AND version!=?2
                     GROUP BY version
                     ORDER BY 3 DESC, 2 DESC LIMIT 1",
                    params![book, cur_v],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
            } else {
                None
            };
            let (display_v, version_status) = if let Some((old_v, old_count, old_edited)) = legacy {
                (
                    old_v.clone(),
                    json!({
                        "stale": true,
                        "legacy_version": old_v,
                        "legacy_samples": old_count,
                        "legacy_edited": old_edited,
                    }),
                )
            } else {
                (cur_v.clone(), json!({ "stale": false }))
            };
            let corpus_ver: Option<String> = db
                .query_row("SELECT version FROM corpus WHERE book=?1", [&book], |r| r.get(0))
                .optional()?;
            if corpus_ver.as_deref() != Some(display_v.as_str()) {
                return Ok(None);
            }
            let done = db
                .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
                .query_map(params![book, display_v], |r| r.get::<_, usize>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let page_data = Self::query_page_with_db(db, &book, &display_v, &PageQuery::default())?;
            Ok(Some((0, display_v, version_status, done, page_data)))
        })?;

        let (migrated, display_v, version_status, done, page_data) = if let Some(hit) = fast_result {
            hit
        } else {
            let (migrated, display_v, version_status) = self.with_write_db(|db| {
                let tx = db.transaction()?;
                let migrated = migrate_catalog_suffix_if_needed(&tx, &book, &cur_v)?;
                let has_cur: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM samples WHERE book=?1 AND version=?2 AND archived=0)",
                    params![book, cur_v],
                    |r| r.get(0),
                )?;
                let legacy: Option<(String, usize, usize)> = if !has_cur {
                    tx.query_row(
                        "SELECT version, count(*),
                                count(*) FILTER (WHERE status!='pending' OR selected IS NOT NULL
                                                 OR suggestion IS NOT NULL OR scores IS NOT NULL
                                                 OR coalesce(note,'')!='' OR reason IS NOT NULL)
                         FROM samples
                         WHERE book=?1 AND archived=0 AND version!=?2
                         GROUP BY version
                         ORDER BY 3 DESC, 2 DESC LIMIT 1",
                        params![book, cur_v],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?
                } else {
                    None
                };

                let (display_v, version_status) =
                    if let Some((old_v, old_count, old_edited)) = legacy {
                        tx.execute(
                            "INSERT INTO corpus(book, version) VALUES(?1, ?2)
                             ON CONFLICT(book) DO UPDATE SET version=excluded.version
                             WHERE corpus.version IS NOT excluded.version",
                            params![book, old_v],
                        )?;
                        (
                            old_v.clone(),
                            json!({
                                "stale": true,
                                "legacy_version": old_v,
                                "legacy_samples": old_count,
                                "legacy_edited": old_edited,
                            }),
                        )
                    } else {
                        tx.execute(
                            "INSERT INTO corpus(book, version) VALUES(?, ?)
                             ON CONFLICT(book) DO UPDATE SET version=excluded.version
                             WHERE corpus.version IS NOT excluded.version",
                            params![book, cur_v],
                        )?;
                        (cur_v.clone(), json!({ "stale": false }))
                    };
                tx.commit()?;
                Ok((migrated, display_v, version_status))
            })?;

            let (done, page_data) = self.with_read_db(|db| {
                let done = db
                    .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
                    .query_map(params![book, display_v], |r| r.get::<_, usize>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let page_data =
                    Self::query_page_with_db(db, &book, &display_v, &PageQuery::default())?;
                Ok((done, page_data))
            })?;
            (migrated, display_v, version_status, done, page_data)
        };

        self.display_versions
            .lock()
            .unwrap()
            .insert(book.clone(), display_v);
        self.remember_plan(Arc::clone(&plan), chapters.clone(), stamp);

        let effective_chapters = chapters.or_else(|| {
            self.recent_plans
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.plan.id == book && p.plan.text_version == cur_v)
                .and_then(|p| p.chapters.clone())
        });
        let mut resp = json!({
            "total": plan.units.len(),
            "done": done,
            "migrated": migrated,
            "book_version_status": version_status,
            "facets": page_data["facets"],
            "page": {
                "page": page_data["page"],
                "page_size": page_data["page_size"],
                "total": page_data["total"],
                "rows": page_data["rows"],
                "details": page_data["details"],
            }
        });
        if let Some(ch) = effective_chapters {
            resp["chapters"] = ch;
        }
        Ok(resp)
    }

    pub fn migrate_current_catalog(&self, book_filter: Option<&str>) -> Result<Value> {
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let targets = tx
                .prepare(
                    "SELECT DISTINCT book, substr(version, 1, instr(version, ':')-1) FROM samples
                     WHERE instr(version, ':')>0 AND archived=0 AND (?1 IS NULL OR book=?1)",
                )?
                .query_map([book_filter], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut count = 0;
            for (book, v) in &targets {
                count += migrate_catalog_suffix_if_needed(&tx, book, v)?;
            }
            tx.commit()?;
            Ok(json!({"targets": targets, "migrated": count}))
        })
    }

    pub fn current_rows(&self, book: &str) -> Result<Value> {
        let v = self.display_version_for(book)?;
        self.with_read_db(|db| Ok(json!(Self::rows(db, book, &v, None)?)))
    }

    pub fn close(&self, book: &str) {
        let mut plan = self.plan.lock().unwrap();
        if plan.as_ref().is_some_and(|p| p.id == book) {
            *plan = None;
        }
        // 保留 recent_plans LRU 缓存，切回工作台时免除重编译 Markdown 与全书切分。
    }

    const ROW_COLUMNS: &'static str =
        "id,unit,offset,layer,category,surface,excerpt,status,scores,book,stale,origin,provenance,selected,rule_id,options";

    fn compute_row_option_missing(
        layer: &str,
        rule_id: Option<&str>,
        selected: Option<&str>,
        scores_raw: Option<&str>,
        options_csv: Option<&str>,
    ) -> bool {
        let sel = selected.filter(|s| !s.is_empty());
        let score_keys: Vec<String> = match scores_raw.filter(|raw| !raw.trim().is_empty()) {
            Some(raw) => match serde_json::from_str::<Value>(raw) {
                Ok(Value::Object(map)) => map.keys().cloned().collect(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        if sel.is_none() && score_keys.is_empty() {
            return false;
        }
        let check = |valid: &dyn Fn(&str) -> bool| -> bool {
            if let Some(s) = sel {
                if !valid(s) {
                    return true;
                }
            }
            score_keys.iter().any(|k| !valid(k))
        };
        if matches!(layer, "relation" | "construction" | "group") {
            if let Some(rid) = rule_id {
                let probe_id = sel
                    .or_else(|| score_keys.first().map(String::as_str))
                    .unwrap_or("");
                if readux_nlp::construction::active_rule_has_option(rid, probe_id).is_some() {
                    return check(&|id| {
                        readux_nlp::construction::active_rule_has_option(rid, id).unwrap_or(false)
                    });
                }
            }
        }
        if let Some(csv) = options_csv {
            if !csv.is_empty() {
                return check(&|id| csv.split(',').any(|o| o == id));
            }
        }
        false
    }

    fn overlay_point_from_catalog(point: &mut DecisionPoint) {
        let Some((rule_id, entry_id)) = (match &point.target {
            DecisionTarget::L9Construction {
                rule_id, entry_id, ..
            }
            | DecisionTarget::L9Relation {
                rule_id, entry_id, ..
            }
            | DecisionTarget::L9MorphologyGroup {
                rule_id, entry_id, ..
            } => Some((rule_id.as_str(), entry_id.as_str())),
            _ => None,
        }) else {
            return;
        };
        let Some((live_tier, mut live_options)) =
            readux_nlp::construction::active_rule_disambiguation(rule_id, entry_id)
        else {
            return;
        };
        if live_options.is_empty() {
            return;
        }
        if let Some(fb) = point
            .options
            .iter()
            .find(|o| o.is_fallback)
            .map(|o| o.option_id.clone())
        {
            if live_options.iter().any(|o| o.option_id == fb) {
                for opt in &mut live_options {
                    opt.is_fallback = opt.option_id == fb;
                }
            }
        }
        point.initial_tier = live_tier;
        point.options = live_options;
    }

    fn compute_detail_option_missing(
        point: &DecisionPoint,
        selected: Option<&str>,
        scores: Option<&Value>,
    ) -> bool {
        let valid = |opt_id: &str| point.options.iter().any(|o| o.option_id == opt_id);
        if let Some(sel) = selected.filter(|s| !s.is_empty()) {
            if !valid(sel) {
                return true;
            }
        }
        if let Some(Value::Object(map)) = scores {
            if map.keys().any(|k| !valid(k)) {
                return true;
            }
        }
        false
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        let layer: String = r.get("layer")?;
        let category: String = r.get("category")?;
        let stale: i64 = r.get("stale")?;
        let selected: Option<String> = r.get("selected")?;
        let scores_raw: Option<String> = r.get("scores")?;
        let rule_id: Option<String> = r.get("rule_id")?;
        let options_csv: Option<String> = r.get("options")?;
        let option_missing = Self::compute_row_option_missing(
            &layer,
            rule_id.as_deref(),
            selected.as_deref(),
            scores_raw.as_deref(),
            options_csv.as_deref(),
        );
        Ok(json!({
            "id": r.get::<_, i64>("id")?,
            "unit": r.get::<_, usize>("unit")?,
            "offset": r.get::<_, usize>("offset")?,
            "layer": layer,
            "category": category,
            "surface": r.get::<_, String>("surface")?,
            "excerpt": r.get::<_, String>("excerpt")?,
            "status": r.get::<_, String>("status")?,
            "has_scores": scores_raw.is_some(),
            "book_id": r.get::<_, String>("book")?,
            "stale": stale,
            "unmatched": stale == 2,
            "option_missing": option_missing,
            "origin": r.get::<_, Option<String>>("origin")?,
            "provenance": r.get::<_, Option<String>>("provenance")?,
            "split": r.get::<_, Option<String>>("split")?
        }))
    }

    fn rows(db: &Connection, book: &str, v: &str, unit: Option<usize>) -> Result<Vec<Value>> {
        let sql = "SELECT s.id,s.unit,s.offset,s.layer,s.category,s.surface,s.excerpt,s.status,s.scores,s.book,s.stale,s.origin,s.provenance,s.selected,s.rule_id,s.options,
                          coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split
                   FROM samples s LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
                   WHERE s.book=?1 AND s.version=?2 AND (?3 IS NULL OR s.unit=?3)
                     AND s.archived=0 ORDER BY s.offset,s.id";
        let mut query = db.prepare(sql)?;
        let rows = query.query_map(params![book, v, unit], Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 服务端按筛选、排序与页码查询样本列表、聚合计数及当页详情。
    pub fn query_page(&self, book: &str, query: &PageQuery) -> Result<Value> {
        let v = self.display_version_for(book)?;
        self.with_read_db(|db| Self::query_page_with_db(db, book, &v, query))
    }

    fn escape_like(raw: &str) -> String {
        raw.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    }

    fn query_page_with_db(db: &Connection, book: &str, v: &str, q: &PageQuery) -> Result<Value> {
        use rusqlite::types::Value as SqlVal;

        let page_size = q.page_size.clamp(1, MAX_PAGE_SIZE);
        let search_trimmed = q.query.trim();
        let has_search = !search_trimmed.is_empty();
        let like_pat = if has_search {
            format!("%{}%", Self::escape_like(search_trimmed))
        } else {
            String::new()
        };

        let mut scope_sql = String::from(
            "s.book=? AND s.version=? AND s.archived=0",
        );
        let mut scope_params: Vec<SqlVal> = vec![book.to_owned().into(), v.to_owned().into()];

        if !q.layer.is_empty() {
            scope_sql.push_str(" AND s.layer=?");
            scope_params.push(q.layer.clone().into());
        }
        if !q.category.is_empty() {
            scope_sql.push_str(" AND s.category=?");
            scope_params.push(q.category.clone().into());
        }
        if let Some(start) = q.chapter_start {
            scope_sql.push_str(" AND s.offset>=?");
            scope_params.push((start as i64).into());
        }
        if let Some(end) = q.chapter_end {
            scope_sql.push_str(" AND s.offset<?");
            scope_params.push((end as i64).into());
        }
        if q.exclude_stale_2 {
            scope_sql.push_str(" AND s.stale!=2");
        }
        if has_search {
            scope_sql.push_str(
                " AND (s.excerpt LIKE ? ESCAPE '\\' OR s.surface LIKE ? ESCAPE '\\' OR s.category LIKE ? ESCAPE '\\'",
            );
            scope_params.push(like_pat.clone().into());
            scope_params.push(like_pat.clone().into());
            scope_params.push(like_pat.into());
            if !q.matching_categories.is_empty() {
                scope_sql.push_str(" OR s.category IN (");
                for (i, cat) in q.matching_categories.iter().enumerate() {
                    if i > 0 {
                        scope_sql.push(',');
                    }
                    scope_sql.push('?');
                    scope_params.push(cat.clone().into());
                }
                scope_sql.push(')');
            }
            scope_sql.push(')');
        }

        // 1) 覆盖索引聚合当前对象类型下的全部语法条目与状态计数（免回表、免临时 B-tree）
        let can_share_facet_scan = q.category.is_empty()
            && q.chapter_start.is_none()
            && q.chapter_end.is_none()
            && !q.exclude_stale_2
            && !has_search;
        let mut status_counts = BTreeMap::from([
            ("pending", 0usize),
            ("review", 0usize),
            ("doubt", 0usize),
            ("confirmed", 0usize),
            ("skipped", 0usize),
        ]);
        let mut cat_map: BTreeMap<String, (String, usize, usize)> = BTreeMap::new();
        {
            let mut cat_stmt = if q.layer.is_empty() {
                db.prepare_cached(
                    "SELECT layer, category, status, count(*)
                     FROM samples
                     WHERE book=?1 AND version=?2 AND archived=0
                     GROUP BY layer, category, status",
                )?
            } else {
                db.prepare_cached(
                    "SELECT ?3, category, status, count(*)
                     FROM samples
                     WHERE book=?1 AND version=?2 AND archived=0 AND layer=?3
                     GROUP BY category, status",
                )?
            };
            let mut rows = if q.layer.is_empty() {
                cat_stmt.query(params![book, v])?
            } else {
                cat_stmt.query(params![book, v, q.layer])?
            };
            while let Some(r) = rows.next()? {
                let row_layer: String = r.get(0)?;
                let row_cat: String = r.get(1)?;
                let row_status: String = r.get(2)?;
                let cnt: usize = r.get(3)?;
                if can_share_facet_scan {
                    if let Some(slot) = status_counts.get_mut(row_status.as_str()) {
                        *slot += cnt;
                    }
                }
                let entry = cat_map
                    .entry(row_cat)
                    .or_insert_with(|| (row_layer.clone(), 0, 0));
                if row_layer < entry.0 {
                    entry.0 = row_layer;
                }
                entry.1 += cnt;
                if q.status.is_empty() || row_status == q.status {
                    entry.2 += cnt;
                }
            }
        }
        let categories: Vec<Value> = cat_map
            .into_iter()
            .map(|(cat, (cat_layer, cat_total, cat_count))| {
                json!({
                    "category": cat,
                    "layer": cat_layer,
                    "total": cat_total,
                    "count": cat_count,
                })
            })
            .collect();

        // 2) 若存在章节/条目/关键词等细粒度筛选，则按 scope_sql 单独统计状态分布
        if !can_share_facet_scan {
            let status_sql = format!(
                "SELECT s.status, count(*) FROM samples s WHERE {scope_sql} GROUP BY s.status"
            );
            let mut stmt = db.prepare(&status_sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(scope_params.iter()))?;
            while let Some(r) = rows.next()? {
                let st: String = r.get(0)?;
                let cnt: usize = r.get(1)?;
                if let Some(slot) = status_counts.get_mut(st.as_str()) {
                    *slot = cnt;
                }
            }
        }
        let scope_total: usize = status_counts.values().sum();

        // 3) 整书未命中段落统计（命中局部覆盖索引 idx_samples_unmatched，常规书籍近零耗时）
        let (stale_unit_count, unmatched_count): (usize, usize) = db.query_row(
            "SELECT count(DISTINCT unit), count(*)
             FROM samples WHERE book=?1 AND version=?2 AND archived=0 AND stale=2",
            params![book, v],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        // 4) 当页行数与列表
        let mut page_sql_where = scope_sql;
        let mut page_params = scope_params;
        let filtered_total = if q.status.is_empty() {
            scope_total
        } else {
            page_sql_where.push_str(" AND s.status=?");
            page_params.push(q.status.clone().into());
            status_counts.get(q.status.as_str()).copied().unwrap_or(0)
        };

        let max_page = if filtered_total == 0 {
            0
        } else {
            (filtered_total - 1) / page_size
        };
        let effective_page = q.page.min(max_page);
        let offset = effective_page * page_size;

        let order_clause = if q.sort_mode == "random" {
            let seed_i64 = (q.random_seed & 0x7fff_ffff) as i64;
            page_params.push(seed_i64.into());
            "rand_rank(s.id, ?), s.id"
        } else {
            "s.offset, s.id"
        };

        let list_sql = format!(
            "SELECT s.id, s.unit, s.offset, s.layer, s.category, s.surface, s.excerpt, s.status, s.scores,
                    s.book, s.stale, s.origin, s.provenance, s.selected, s.rule_id, s.options,
                    coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split
             FROM samples s
             LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
             WHERE {page_sql_where}
             ORDER BY {order_clause}
             LIMIT ? OFFSET ?"
        );
        page_params.push((page_size as i64).into());
        page_params.push((offset as i64).into());

        let page_rows = {
            let mut stmt = db.prepare(&list_sql)?;
            let mapped = stmt.query_map(rusqlite::params_from_iter(page_params.iter()), Self::row)?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let details = if q.include_details && !page_rows.is_empty() {
            let ids: Vec<i64> = page_rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            Self::details_with_db(db, book, &ids)?
        } else {
            Vec::new()
        };

        Ok(json!({
            "page": effective_page,
            "page_size": page_size,
            "total": filtered_total,
            "rows": page_rows,
            "details": details,
            "facets": {
                "status_counts": {
                    "total": scope_total,
                    "pending": status_counts["pending"],
                    "review": status_counts["review"],
                    "doubt": status_counts["doubt"],
                    "confirmed": status_counts["confirmed"],
                    "skipped": status_counts["skipped"],
                },
                "categories": categories,
                "stale_unit_count": stale_unit_count,
                "unmatched_count": unmatched_count,
                "clearable_stale_count": 0,
            }
        }))
    }

    pub fn queue_rows(&self, ids: &[i64]) -> Result<Value> {
        use rusqlite::OptionalExtension;
        self.with_read_db(|db| {
            let sql = format!("SELECT {}, split FROM pool WHERE id=?", Self::ROW_COLUMNS);
            let mut query = db.prepare(&sql)?;
            let mut rows = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(row) = query.query_row([id], Self::row).optional()? {
                    rows.push(row);
                }
            }
            Ok(json!(rows))
        })
    }

    pub fn has_cached_plan(&self, book: &str, stamp: FileStamp) -> bool {
        self.recent_plans
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.plan.id == book && entry.stamp == Some(stamp))
    }

    fn verify_book_version_ready(&self, book: &str, text_version: &str) -> Result<()> {
        let display_v = self.display_version_for(book)?;
        if display_v != text_version {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }
        let exists = self.with_read_db(|db| {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM corpus WHERE book=? AND version=?)",
                params![book, text_version],
                |r| r.get::<_, bool>(0),
            )?)
        })?;
        if !exists {
            return Err("书籍正文已更新，请重新打开该书".into());
        }
        Ok(())
    }

    pub fn refresh_unit_cached(
        &self,
        service: &AnalysisService,
        book: &str,
        index: usize,
    ) -> Result<Value> {
        let plan = self.plan(book)?;
        self.verify_book_version_ready(book, &plan.text_version)?;
        self.extract_unit_with_mode(service, &plan, index, true)
    }

    pub fn refresh_unit(&self, service: &AnalysisService, book: &str, text: &str, index: usize) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let cached = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| Arc::clone(&p.plan));
        let plan = match cached {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.verify_book_version_ready(book, &plan.text_version)?;
        self.extract_unit_with_mode(service, &plan, index, true)
    }

    fn resolve_plan_for_book<F>(&self, book: &str, load_text: &F) -> Result<Arc<DocumentPlan>>
    where
        F: Fn(&str) -> Result<String>,
    {
        if let Ok(existing) = self.plan(book) {
            return Ok(existing);
        }
        if let Some(cached) = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book)
            .map(|p| Arc::clone(&p.plan))
        {
            return Ok(cached);
        }
        let text = load_text(book)?;
        Ok(Arc::new(DocumentPlan::new(
            Some(book.to_owned()),
            &text,
            Default::default(),
        )))
    }

    /// 并行分批分析指定文本段并按批次提交写入，支持取消标志与进度回调 `(done_units, total_units, processed_decisions)`。
    fn run_parallel_book_units<F>(
        &self,
        service: &AnalysisService,
        plan: &Arc<DocumentPlan>,
        targets: &[usize],
        bypass_layer_b: bool,
        run_catalog_migrate: bool,
        mut on_progress: F,
    ) -> Result<(usize, usize, usize, bool)>
    where
        F: FnMut(usize, usize, usize),
    {
        let valid_targets: Vec<usize> = targets
            .iter()
            .copied()
            .filter(|&u| u < plan.units.len())
            .collect();
        let total_units = valid_targets.len();
        if total_units == 0 {
            return Ok((0, 0, 0, false));
        }

        let book = &plan.id;
        let v = version(plan);
        let generation = service.cancellation().load(Ordering::Relaxed);
        let mut done_units = 0usize;
        let mut processed_decisions = 0usize;
        let mut syntax_ok_units = 0usize;
        let mut cancelled = false;
        let chunk_size = 16usize;

        for chunk in valid_targets.chunks(chunk_size) {
            if self.batch_cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let workers = std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4)
                .clamp(1, 8)
                .min(chunk.len());
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let analyzed: Mutex<
                Vec<
                    std::result::Result<
                        (usize, usize, [usize; 2], Arc<readux_nlp::model::UnifiedDocument>),
                        String,
                    >,
                >,
            > = Mutex::new(Vec::with_capacity(chunk.len()));

            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| loop {
                        if self.batch_cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let pos = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(&unit_idx) = chunk.get(pos) else {
                            break;
                        };
                        let unit = &plan.units[unit_idx];
                        let start = unit.context_range[0];
                        let range = unit.anchor.char_range.map(|x| x - start);
                        let (prepared, routing) = plan.unit_input(unit_idx);
                        let item = service
                            .engine()
                            .analyze_language_for_annotation(
                                &prepared,
                                routing,
                                range,
                                generation,
                                bypass_layer_b,
                            )
                            .map(|doc| (unit_idx, start, range, doc));
                        analyzed.lock().unwrap().push(item);
                    });
                }
            });

            let mut results = Vec::with_capacity(chunk.len());
            for item in analyzed.into_inner().unwrap() {
                results.push(item.map_err(std::io::Error::other)?);
            }
            results.sort_by_key(|(unit_idx, _, _, _)| *unit_idx);

            if !results.is_empty() {
                let mut chunk_decisions = 0usize;
                let mut chunk_syntax_ok = 0usize;
                let batch_count = results.len();
                self.with_write_db(|db| {
                    let tx = db.transaction()?;
                    if run_catalog_migrate {
                        migrate_catalog_suffix_if_needed(&tx, book, &v)?;
                    }
                    for (unit_idx, start, range, doc) in results {
                        if !doc.external_sources.is_empty() {
                            chunk_syntax_ok += 1;
                        }
                        let sentence_starts: Vec<_> = doc
                            .phrase
                            .logical_sentences
                            .iter()
                            .map(|s| s.char_range[0])
                            .collect();
                        chunk_decisions += doc
                            .disambiguation
                            .decisions
                            .iter()
                            .filter(|d| (range[0]..range[1]).contains(&d.point.target_char_range[0]))
                            .count();
                        Self::persist_unit_decisions(
                            &tx,
                            book,
                            &v,
                            unit_idx,
                            start,
                            range,
                            &doc.text,
                            &doc.disambiguation,
                            &sentence_starts,
                        )?;
                    }
                    tx.commit()?;
                    Ok(())
                })?;
                done_units += batch_count;
                processed_decisions += chunk_decisions;
                syntax_ok_units += chunk_syntax_ok;
                on_progress(done_units, total_units, processed_decisions);
            }

            if self.batch_cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
        }

        Ok((done_units, processed_decisions, syntax_ok_units, cancelled))
    }

    /// 后端并行分批抽取当前书籍文本段（支持仅待抽取或全书重抽），支持进度回调与取消。
    pub fn extract_batch<F>(
        &self,
        service: &AnalysisService,
        book: &str,
        max_units: Option<usize>,
        mode: &str,
        mut on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再抽取".into());
        }

        let already_done: std::collections::HashSet<usize> = self.with_read_db(|db| {
            let mut stmt = db.prepare("SELECT unit FROM units WHERE book=?1 AND version=?2")?;
            let units = stmt
                .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                .collect::<rusqlite::Result<std::collections::HashSet<usize>>>()?;
            Ok(units)
        })?;

        let include_all = mode == "all";
        let mut targets: Vec<usize> = (0..plan.units.len())
            .filter(|u| include_all || !already_done.contains(u))
            .collect();
        if let Some(limit) = max_units {
            targets.truncate(limit);
        }

        let (processed_units, decisions, _, cancelled) = self.run_parallel_book_units(
            service,
            &plan,
            &targets,
            false,
            false,
            &mut on_progress,
        )?;

        let done = self.with_read_db(|db| {
            let mut stmt =
                db.prepare("SELECT unit FROM units WHERE book=?1 AND version=?2 ORDER BY unit")?;
            let units = stmt
                .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                .collect::<rusqlite::Result<Vec<usize>>>()?;
            Ok(units)
        })?;

        Ok(json!({
            "done": done,
            "done_count": done.len(),
            "total": plan.units.len(),
            "processed_units": processed_units,
            "decisions": decisions,
            "cancelled": cancelled,
        }))
    }

    fn refresh_plan_targets<F>(
        &self,
        service: &AnalysisService,
        plan: &Arc<DocumentPlan>,
        targets: &[usize],
        mut on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        let (refreshed_units, decisions, syntax_ok_units, cancelled) = self
            .run_parallel_book_units(service, plan, targets, true, true, &mut on_progress)?;
        Ok(json!({
            "refreshed_units": refreshed_units,
            "target_units": targets.len(),
            "decisions": decisions,
            "syntax_ok_units": syntax_ok_units,
            "cancelled": cancelled,
        }))
    }

    /// 全书并行重析：绕过 Layer B 缓存重新分析当前书籍的全部文本段。
    pub fn refresh_all_units<F>(
        &self,
        service: &AnalysisService,
        book: &str,
        on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }
        let targets: Vec<usize> = (0..plan.units.len()).collect();
        self.refresh_plan_targets(service, &plan, &targets, on_progress)
    }

    /// 定向局部刷新：按词条/层级或当前页涉及文本段并行重析（绕过 Layer B 缓存）。
    pub fn refresh_units_targeted<F>(
        &self,
        service: &AnalysisService,
        book: &str,
        layer: &str,
        category: &str,
        unit_indices: Option<&[usize]>,
        on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }

        let targets: Vec<usize> = if let Some(explicit) = unit_indices {
            let mut set: Vec<usize> = explicit
                .iter()
                .copied()
                .filter(|&u| u < plan.units.len())
                .collect();
            set.sort_unstable();
            set.dedup();
            set
        } else {
            self.with_read_db(|db| {
                if !category.is_empty() || !layer.is_empty() {
                    let mut stmt = db.prepare(
                        "SELECT DISTINCT unit FROM samples
                         WHERE book=?1 AND version=?2 AND archived=0
                           AND (?3='' OR layer=?3) AND (?4='' OR category=?4)
                         ORDER BY unit",
                    )?;
                    let units = stmt
                        .query_map(params![book, cur_v, layer, category], |r| {
                            r.get::<_, usize>(0)
                        })?
                        .collect::<rusqlite::Result<Vec<usize>>>()?;
                    Ok(units)
                } else {
                    let mut stmt = db.prepare(
                        "SELECT DISTINCT unit FROM samples
                         WHERE book=?1 AND version=?2 AND archived=0 AND stale=2
                         ORDER BY unit",
                    )?;
                    let units = stmt
                        .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                        .collect::<rusqlite::Result<Vec<usize>>>()?;
                    Ok(units)
                }
            })?
        };

        self.refresh_plan_targets(service, &plan, &targets, on_progress)
    }

    /// 批量并行重析存在未命中样本（`stale = 2`）的文本段，显式绕过 Layer B 缓存以使用最新规则与分析代码。
    pub fn refresh_stale_units<F>(
        &self,
        service: &AnalysisService,
        book_filter: Option<&str>,
        load_text: F,
    ) -> Result<Value>
    where
        F: Fn(&str) -> Result<String>,
    {
        self.refresh_stale_units_with_progress(service, book_filter, load_text, |_, _, _| {})
    }

    /// 带进度回调的未命中段并行重析，支持按全库任务汇总进度与中途取消。
    pub fn refresh_stale_units_with_progress<F, P>(
        &self,
        service: &AnalysisService,
        book_filter: Option<&str>,
        load_text: F,
        mut on_progress: P,
    ) -> Result<Value>
    where
        F: Fn(&str) -> Result<String>,
        P: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let pairs: Vec<(String, usize)> = self.with_read_db(|db| {
            let rows = db
                .prepare(
                    "SELECT DISTINCT book, unit FROM samples
                     WHERE archived=0 AND stale=2 AND (?1 IS NULL OR book=?1)
                     ORDER BY book, unit",
                )?
                .query_map([book_filter], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;

        if pairs.is_empty() {
            return Ok(json!({ "refreshed_units": 0, "books": 0, "decisions": 0, "cancelled": false }));
        }

        let total_units = pairs.len();
        let mut by_book: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (book, unit) in pairs {
            by_book.entry(book).or_default().push(unit);
        }

        let mut total_done = 0usize;
        let mut total_decisions = 0usize;
        let mut total_syntax_ok = 0usize;
        let mut cancelled_all = false;
        let book_count = by_book.len();
        for (book, units) in by_book {
            let plan = self.resolve_plan_for_book(&book, &load_text)?;
            let done_base = total_done;
            let decisions_base = total_decisions;
            let (done, decisions, syntax_ok, cancelled) = self.run_parallel_book_units(
                service,
                &plan,
                &units,
                true,
                true,
                |book_done, _, book_decisions| {
                    on_progress(
                        done_base + book_done,
                        total_units,
                        decisions_base + book_decisions,
                    );
                },
            )?;
            total_done += done;
            total_decisions += decisions;
            total_syntax_ok += syntax_ok;
            if cancelled {
                cancelled_all = true;
                break;
            }
        }

        Ok(json!({
            "refreshed_units": total_done,
            "target_units": total_units,
            "books": book_count,
            "decisions": total_decisions,
            "syntax_ok_units": total_syntax_ok,
            "cancelled": cancelled_all,
        }))
    }

    /// 将历史版本的已标注/编辑样本按新正文重锚迁移至当前正文版本，物理清理旧版未编辑 pending 槽位。
    pub fn reanchor(&self, book: &str, text: Option<&str>) -> Result<Value> {
        use rusqlite::OptionalExtension;

        let plan = match text {
            Some(raw) => {
                let p = Arc::new(DocumentPlan::new(
                    Some(book.to_owned()),
                    raw,
                    Default::default(),
                ));
                self.remember_plan(Arc::clone(&p), None, None);
                p
            }
            None => self.plan(book)?,
        };
        let cur_v = version(&plan);

        struct LegacyRow {
            id: i64,
            old_v: String,
            unit: usize,
            sentence: usize,
            offset: usize,
            decision_id: Option<String>,
            surface: String,
            stale: i64,
            ctx_ver: Option<String>,
            ctx_origin: usize,
            ctx_payload: Vec<u8>,
            point_blob: Vec<u8>,
        }

        let legacy_rows: Vec<LegacyRow> = self.with_read_db(|db| {
            let mut stmt = db.prepare(
                "SELECT s.id, s.version, s.unit, s.sentence, s.offset, s.decision_id, s.surface, s.stale,
                        s.context_version, c.origin, c.payload, p.point
                 FROM samples s
                 JOIN sample_payloads p ON p.sample_id=s.id
                 JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
                  AND c.unit=s.unit AND c.sentence=s.sentence
                 WHERE s.book=?1 AND s.archived=0 AND s.version!=?2
                   AND (s.status!='pending' OR s.selected IS NOT NULL OR s.suggestion IS NOT NULL
                        OR s.scores IS NOT NULL OR coalesce(s.note,'')!='' OR s.reason IS NOT NULL)
                 ORDER BY s.offset, s.id",
            )?;
            let rows = stmt
                .query_map(params![book, cur_v], |r| {
                    Ok(LegacyRow {
                        id: r.get(0)?,
                        old_v: r.get(1)?,
                        unit: r.get(2)?,
                        sentence: r.get(3)?,
                        offset: r.get(4)?,
                        decision_id: r.get(5)?,
                        surface: r.get(6)?,
                        stale: r.get(7)?,
                        ctx_ver: r.get(8)?,
                        ctx_origin: r.get(9)?,
                        ctx_payload: r.get(10)?,
                        point_blob: r.get(11)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;

        let locator = ReanchorLocator::new(&plan.prepared.text);
        let new_chars = &locator.chars;

        enum ReanchorOutcome {
            Matched {
                id: i64,
                old_ctx_ver: String,
                old_unit: usize,
                old_sent: usize,
                decision_id: Option<String>,
                new_unit: usize,
                new_sent_origin: usize,
                new_sent_hash: i64,
                new_sentence_payload: Vec<u8>,
                new_offset: usize,
                new_excerpt: String,
                new_point_blob: Vec<u8>,
                preserve_stale_2: bool,
            },
            Unmatched {
                id: i64,
                old_offset: usize,
                decision_id: Option<String>,
                old_ctx_ver: String,
            },
        }

        let mut outcomes = Vec::with_capacity(legacy_rows.len());
        for row in legacy_rows {
            let old_ctx_ver = row.ctx_ver.unwrap_or_else(|| row.old_v.clone());
            let mut point: DecisionPoint = rmp_serde::from_slice(&row.point_blob)?;
            let mut sent: SentenceInput = rmp_serde::from_slice(&row.ctx_payload)?;
            let context_start = row.offset.saturating_sub(point.target_char_range[0]);
            let old_sent_global = context_start + row.ctx_origin;
            let old_target_in_sent = point.target_char_range[0].saturating_sub(row.ctx_origin);

            if let Some((new_sent_global, new_target_in_sent, new_sent_text)) = locator.locate(
                &sent.sentence_text,
                old_sent_global,
                old_target_in_sent,
                &row.surface,
            ) {
                let new_target_global = new_sent_global + new_target_in_sent;
                let new_unit = find_unit_for_char(&plan, new_target_global);
                let new_unit_start = plan.units[new_unit].context_range[0];
                let new_sent_origin = new_sent_global.saturating_sub(new_unit_start);
                let new_target_local = new_target_global.saturating_sub(new_unit_start);
                let delta = new_target_local as isize - point.target_char_range[0] as isize;
                let shift = |r: [usize; 2]| -> [usize; 2] {
                    [
                        (r[0] as isize + delta).max(0) as usize,
                        (r[1] as isize + delta).max(0) as usize,
                    ]
                };
                point.target_char_range = shift(point.target_char_range);
                if let Some(h) = point.head_char_range {
                    point.head_char_range = Some(shift(h));
                }
                for ch in &mut point.candidate_heads {
                    ch.head_char_range = shift(ch.head_char_range);
                }
                if sent.sentence_text != new_sent_text {
                    sent.sentence_text = new_sent_text.clone();
                }
                let surf_len = row.surface.chars().count();
                let ex_start = new_target_global.saturating_sub(20);
                let ex_end = (new_target_global + surf_len + 26).min(new_chars.len());
                let new_excerpt: String = new_chars[ex_start..ex_end].iter().collect();
                let new_sent_hash =
                    dataset::hash_sentence_64(&dataset::normalize_sentence_key(&new_sent_text));
                let new_point_blob = rmp_serde::to_vec_named(&point)?;
                let new_sentence_payload = rmp_serde::to_vec_named(&sent)?;

                outcomes.push(ReanchorOutcome::Matched {
                    id: row.id,
                    old_ctx_ver,
                    old_unit: row.unit,
                    old_sent: row.sentence,
                    decision_id: row.decision_id,
                    new_unit,
                    new_sent_origin,
                    new_sent_hash,
                    new_sentence_payload,
                    new_offset: new_target_global,
                    new_excerpt,
                    new_point_blob,
                    preserve_stale_2: row.stale == 2,
                });
            } else {
                outcomes.push(ReanchorOutcome::Unmatched {
                    id: row.id,
                    old_offset: row.offset,
                    decision_id: row.decision_id,
                    old_ctx_ver,
                });
            }
        }

        let (migrated, unmatched, deleted_pending) = self.with_write_db(|db| {
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO corpus(book, version) VALUES(?1, ?2)
                 ON CONFLICT(book) DO UPDATE SET version=excluded.version",
                params![book, cur_v],
            )?;

            // 删除旧版未编辑的机器 pending 槽位及冷负载
            tx.execute(
                "DELETE FROM sample_payloads
                 WHERE sample_id IN (
                     SELECT id FROM samples
                     WHERE book=?1 AND archived=0 AND version!=?2
                       AND status='pending' AND selected IS NULL AND suggestion IS NULL
                       AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL
                 )",
                params![book, cur_v],
            )?;
            let deleted_pending = tx.execute(
                "DELETE FROM samples
                 WHERE book=?1 AND archived=0 AND version!=?2
                   AND status='pending' AND selected IS NULL AND suggestion IS NULL
                   AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL",
                params![book, cur_v],
            )?;

            // 为 (new_unit, old_ctx_key) 分配互不冲突的新 sentence 序号，防止多旧单元落入同一新单元时撞键
            let mut next_sent_by_unit: HashMap<usize, usize> = HashMap::new();
            let mut assigned_ctx_map: HashMap<(usize, String, usize, usize), usize> =
                HashMap::new();

            let mut migrated = 0usize;
            let mut unmatched = 0usize;
            for item in outcomes {
                match item {
                    ReanchorOutcome::Matched {
                        id,
                        old_ctx_ver,
                        old_unit,
                        old_sent,
                        decision_id,
                        new_unit,
                        new_sent_origin,
                        new_sent_hash,
                        new_sentence_payload,
                        new_offset,
                        new_excerpt,
                        new_point_blob,
                        preserve_stale_2,
                    } => {
                        let conflict = if let Some(ref did) = decision_id {
                            tx.query_row(
                                "SELECT EXISTS(
                                    SELECT 1 FROM samples
                                    WHERE book=?1 AND version=?2 AND offset=?3 AND decision_id=?4
                                      AND archived=0 AND id!=?5
                                )",
                                params![book, cur_v, new_offset, did, id],
                                |r| r.get::<_, bool>(0),
                            )?
                        } else {
                            false
                        };
                        if conflict {
                            tx.execute(
                                "UPDATE samples
                                 SET archived=1, stale=0,
                                     decision_id=CASE
                                       WHEN decision_id IS NULL OR decision_id NOT LIKE '%#archived:'||id
                                       THEN coalesce(decision_id,'')||'#archived:'||id
                                       ELSE decision_id
                                     END
                                 WHERE id=?1",
                                [id],
                            )?;
                            continue;
                        }
                        let ctx_key = (new_unit, old_ctx_ver, old_unit, old_sent);
                        let new_sent_idx = if let Some(&existing_idx) =
                            assigned_ctx_map.get(&ctx_key)
                        {
                            existing_idx
                        } else {
                            let next_idx = match next_sent_by_unit.get(&new_unit).copied() {
                                Some(v) => v,
                                None => tx
                                    .query_row(
                                        "SELECT coalesce(max(sentence)+1, 0) FROM contexts
                                         WHERE book=?1 AND version=?2 AND unit=?3",
                                        params![book, cur_v, new_unit],
                                        |r| r.get::<_, usize>(0),
                                    )
                                    .optional()?
                                    .unwrap_or(0),
                            };
                            next_sent_by_unit.insert(new_unit, next_idx + 1);
                            assigned_ctx_map.insert(ctx_key, next_idx);
                            tx.execute(
                                "INSERT OR REPLACE INTO contexts(book, version, unit, sentence, payload, origin, sentence_hash)
                                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                                params![
                                    book,
                                    cur_v,
                                    new_unit,
                                    next_idx,
                                    new_sentence_payload,
                                    new_sent_origin,
                                    new_sent_hash
                                ],
                            )?;
                            next_idx
                        };
                        let new_stale = if preserve_stale_2 { 2 } else { 0 };
                        tx.execute(
                            "UPDATE samples SET version=?1, unit=?2, sentence=?3, offset=?4,
                             excerpt=?5, context_version=?1, sentence_hash=?6, stale=?7
                             WHERE id=?8",
                            params![
                                cur_v,
                                new_unit,
                                new_sent_idx,
                                new_offset,
                                new_excerpt,
                                new_sent_hash,
                                new_stale,
                                id
                            ],
                        )?;
                        tx.execute(
                            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?1, ?2)",
                            params![id, new_point_blob],
                        )?;
                        migrated += 1;
                    }
                    ReanchorOutcome::Unmatched {
                        id,
                        old_offset,
                        decision_id,
                        old_ctx_ver,
                    } => {
                        let conflict = if let Some(ref did) = decision_id {
                            tx.query_row(
                                "SELECT EXISTS(
                                    SELECT 1 FROM samples
                                    WHERE book=?1 AND version=?2 AND offset=?3 AND decision_id=?4
                                      AND archived=0 AND id!=?5
                                )",
                                params![book, cur_v, old_offset, did, id],
                                |r| r.get::<_, bool>(0),
                            )?
                        } else {
                            false
                        };
                        if conflict {
                            tx.execute(
                                "UPDATE samples
                                 SET archived=1, stale=0,
                                     decision_id=CASE
                                       WHEN decision_id IS NULL OR decision_id NOT LIKE '%#archived:'||id
                                       THEN coalesce(decision_id,'')||'#archived:'||id
                                       ELSE decision_id
                                     END
                                 WHERE id=?1",
                                [id],
                            )?;
                            continue;
                        }
                        tx.execute(
                            "UPDATE samples SET version=?1, stale=2, context_version=?2 WHERE id=?3",
                            params![cur_v, old_ctx_ver, id],
                        )?;
                        unmatched += 1;
                    }
                }
            }

            // 清理旧版本抽取进度记录与无样本引用的历史上下文载荷
            tx.execute(
                "DELETE FROM units WHERE book=?1 AND version!=?2",
                params![book, cur_v],
            )?;
            tx.execute(
                "DELETE FROM contexts AS c
                 WHERE c.book=?1
                   AND NOT EXISTS(
                       SELECT 1 FROM samples s
                       WHERE s.book=c.book
                         AND coalesce(s.context_version, s.version)=c.version
                         AND s.unit=c.unit
                         AND s.sentence=c.sentence
                   )",
                params![book],
            )?;
            tx.commit()?;
            Ok((migrated, unmatched, deleted_pending))
        })?;

        self.display_versions
            .lock()
            .unwrap()
            .insert(book.to_owned(), cur_v.clone());

        Ok(json!({
            "version": cur_v,
            "migrated": migrated,
            "unmatched": unmatched,
            "deleted_pending": deleted_pending,
        }))
    }

    /// 清除挂起的未命中/过期标记。
    pub fn clear_stale(&self, book_filter: Option<&str>) -> Result<Value> {
        self.with_write_db(|db| {
            let cleared = db.execute(
                "UPDATE samples SET stale=0
                 WHERE archived=0 AND stale!=0 AND (?1 IS NULL OR book=?1)",
                [book_filter],
            )?;
            Ok(json!({ "cleared": cleared }))
        })
    }

    pub fn extract(&self, service: &AnalysisService, book: &str, index: usize) -> Result<Value> {
        let plan = self.plan(book)?;
        self.extract_unit_with_mode(service, &plan, index, false)
    }

    fn extract_unit_with_mode(
        &self,
        service: &AnalysisService,
        plan: &DocumentPlan,
        index: usize,
        bypass_layer_b: bool,
    ) -> Result<Value> {
        let book = &plan.id;
        let v = version(plan);
        let unit = plan.units.get(index).ok_or("分析范围超出正文")?;
        let start = unit.context_range[0];
        let range = unit.anchor.char_range.map(|x| x - start);
        let (prepared, routing) = plan.unit_input(index);
        let generation = service.cancellation().load(Ordering::Relaxed);
        let doc = service
            .engine()
            .analyze_language_for_annotation(&prepared, routing, range, generation, bypass_layer_b)?;
        let rows = self.with_write_db(|db| {
            let tx = db.transaction()?;
            let sentence_starts: Vec<_> = doc
                .phrase
                .logical_sentences
                .iter()
                .map(|s| s.char_range[0])
                .collect();
            Self::persist_unit_decisions(
                &tx,
                book,
                &v,
                index,
                start,
                range,
                &doc.text,
                &doc.disambiguation,
                &sentence_starts,
            )?;
            tx.commit()?;
            Self::rows(db, book, &v, Some(index))
        })?;
        Ok(json!({"rows": rows, "syntax": !doc.external_sources.is_empty()}))
    }

    /// 将单个分析单元的裁决点写入事务，分离冷负载并物理清理未编辑的失效待标注行。
    fn persist_unit_decisions(
        tx: &Connection,
        book: &str,
        v: &str,
        index: usize,
        start: usize,
        range: [usize; 2],
        text: &str,
        disambiguation: &readux_nlp::disambiguation::DisambiguationArtifact,
        sentence_starts: &[usize],
    ) -> Result<()> {
        use rusqlite::OptionalExtension;

        let chars: Vec<_> = text.chars().collect();
        let slice = |a: usize, b: usize| chars[a..b].iter().collect::<String>();

        tx.execute(
            "UPDATE samples SET stale=stale+10 WHERE book=? AND version=? AND unit=? AND archived=0",
            params![book, v, index],
        )?;

        // 仅当本段存在人工触碰过的历史样本且旧句子载体发生变化时，才分配独立 context_version，否则直接复用主版本号。
        let has_edited_existing: bool = tx.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM samples
                WHERE book=?1 AND version=?2 AND unit=?3 AND archived=0
                  AND (status!='pending' OR selected IS NOT NULL OR suggestion IS NOT NULL
                       OR scores IS NOT NULL OR coalesce(note,'')!='' OR reason IS NOT NULL)
            )",
            params![book, v, index],
            |r| r.get(0),
        )?;

        let mut context_ver = v.to_owned();
        let mut allocated_fresh = false;
        let mut prepared_sentences: HashMap<usize, (Vec<u8>, i64)> = HashMap::new();

        for record in &disambiguation.decisions {
            let point = &record.point;
            let [a, _b] = point.target_char_range;
            if !(range[0]..range[1]).contains(&a) {
                continue;
            }
            let i = point.logical_sentence_idx;
            let sentence = &disambiguation.sentences[i];
            if !prepared_sentences.contains_key(&i) {
                let payload = rmp_serde::to_vec_named(sentence)?;
                let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(
                    &sentence.sentence_text,
                ));
                if has_edited_existing && !allocated_fresh {
                    let existing: Option<(Vec<u8>, usize)> = tx
                        .query_row(
                            "SELECT payload, origin FROM contexts
                             WHERE book=?1 AND version=?2 AND unit=?3 AND sentence=?4",
                            params![book, v, index, i],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    if let Some((old_payload, old_origin)) = existing {
                        if old_payload != payload || old_origin != sentence_starts[i] {
                            let next_seq: i64 = tx.query_row(
                                "SELECT coalesce(max(rowid),0)+1 FROM contexts",
                                [],
                                |r| r.get(0),
                            )?;
                            context_ver = format!("{v}/{next_seq}");
                            allocated_fresh = true;
                        }
                    }
                }
                prepared_sentences.insert(i, (payload, sent_hash));
            }
        }

        let mut inserted_contexts: HashMap<usize, i64> = HashMap::new();
        for (&i, (payload, sent_hash)) in &prepared_sentences {
            tx.execute(
                "INSERT OR REPLACE INTO contexts(book, version, unit, sentence, payload, origin, sentence_hash)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![book, &context_ver, index, i, payload, sentence_starts[i], *sent_hash],
            )?;
            inserted_contexts.insert(i, *sent_hash);
        }

        let mut match_stmt = tx.prepare_cached(
            "SELECT id FROM samples WHERE book=?1 AND version=?2 AND offset=?3
             AND layer=?4 AND category=?5 AND surface=?6 AND archived=0 AND stale>=10
             ORDER BY decision_id=?7 DESC, id LIMIT 1",
        )?;
        let mut update_sample_stmt = tx.prepare_cached(
            "UPDATE samples SET unit=?1, sentence=?2, excerpt=?3, rule_id=?4,
             stale=0, options=?5, decision_id=?6, context_version=?7, sentence_hash=?8
             WHERE id=?9",
        )?;
        let mut insert_sample_stmt = tx.prepare_cached(
            "INSERT INTO samples(book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,context_version,sentence_hash)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )?;
        let mut upsert_payload_stmt = tx.prepare_cached(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?1, ?2)",
        )?;

        for record in &disambiguation.decisions {
            let point = &record.point;
            let [a, b] = point.target_char_range;
            if !(range[0]..range[1]).contains(&a) {
                continue;
            }
            let i = point.logical_sentence_idx;
            let sent_hash = inserted_contexts[&i];
            let (layer, category) = match &point.target {
                DecisionTarget::L7Attachment { pattern, .. } => ("attachment", pattern.as_str()),
                DecisionTarget::L9Relation { entry_id, .. } => ("relation", entry_id.as_str()),
                DecisionTarget::L9Construction { entry_id, .. } => {
                    ("construction", entry_id.as_str())
                }
                DecisionTarget::L9MorphologyGroup { entry_id, .. } => ("group", entry_id.as_str()),
                DecisionTarget::L4Operator { .. } => ("voice", "passive_potential"),
            };
            let surface = slice(a, b);
            let excerpt = slice(a.saturating_sub(20), (b + 26).min(chars.len()));
            let point_blob = rmp_serde::to_vec_named(point)?;
            let matched_id: Option<i64> = match_stmt
                .query_row(
                    params![
                        book,
                        v,
                        start + a,
                        layer,
                        category,
                        &surface,
                        &point.decision_id
                    ],
                    |r| r.get(0),
                )
                .optional()?;

            if let Some(sid) = matched_id {
                update_sample_stmt.execute(params![
                    index,
                    i,
                    excerpt,
                    rule_id(point),
                    options(point),
                    point.decision_id,
                    &context_ver,
                    sent_hash,
                    sid
                ])?;
                upsert_payload_stmt.execute(params![sid, point_blob])?;
            } else {
                insert_sample_stmt.execute(params![
                    book,
                    v,
                    index,
                    i,
                    start + a,
                    point.decision_id,
                    layer,
                    category,
                    surface,
                    excerpt,
                    rule_id(point),
                    options(point),
                    &context_ver,
                    sent_hash
                ])?;
                let sid = tx.last_insert_rowid();
                upsert_payload_stmt.execute(params![sid, point_blob])?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO units VALUES(?,?,?)",
            params![book, v, index],
        )?;
        tx.execute(
            "DELETE FROM sample_payloads
             WHERE sample_id IN (
                 SELECT id FROM samples
                 WHERE book=?1 AND version=?2 AND unit=?3 AND archived=0 AND stale>=10
                   AND status='pending' AND selected IS NULL AND suggestion IS NULL
                   AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL
             )",
            params![book, v, index],
        )?;
        tx.execute(
            "DELETE FROM samples
             WHERE book=?1 AND version=?2 AND unit=?3 AND archived=0 AND stale>=10
               AND status='pending' AND selected IS NULL AND suggestion IS NULL
               AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL",
            params![book, v, index],
        )?;
        tx.execute(
            "UPDATE samples SET stale=2 WHERE book=? AND version=? AND unit=? AND archived=0 AND stale>=10",
            params![book, v, index],
        )?;
        tx.execute(
            "DELETE FROM contexts AS c
             WHERE c.book=?1 AND c.unit=?2
               AND NOT EXISTS(
                   SELECT 1 FROM samples s
                   WHERE s.book=c.book
                     AND coalesce(s.context_version, s.version)=c.version
                     AND s.unit=c.unit
                     AND s.sentence=c.sentence
               )",
            params![book, index],
        )?;
        Ok(())
    }

    const SAMPLE_SELECT: &str = "SELECT s.id,s.unit,p.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,
            coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS effective_split,
            b.author,b.split AS book_split
            FROM samples s
            JOIN sample_payloads p ON p.sample_id=s.id
            JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
            AND c.unit=s.unit AND c.sentence=s.sentence JOIN corpus b ON b.book=s.book AND b.version=s.version";

    const SAMPLE_SQL: &str = "SELECT s.id,s.unit,p.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,
            coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS effective_split,
            b.author,b.split AS book_split
            FROM samples s
            JOIN sample_payloads p ON p.sample_id=s.id
            JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
            AND c.unit=s.unit AND c.sentence=s.sentence JOIN corpus b ON b.book=s.book AND b.version=s.version
            WHERE s.id=?1 AND (?2='' OR s.book=?2) AND s.archived=0";

    fn row_to_sample(row: &rusqlite::Row<'_>) -> Result<Value> {
        let id: i64 = row.get(0)?;
        let unit: usize = row.get(1)?;
        let mut point: DecisionPoint = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(2)?)?;
        Self::overlay_point_from_catalog(&mut point);
        let sentence: SentenceInput = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(3)?)?;
        let sentence_start: usize = row.get(10)?;
        let context_start = row.get::<_,usize>(9)?.saturating_sub(point.target_char_range[0]);
        let scores = match row.get::<_, Option<String>>(11)? {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(&raw)?,
            _ => Value::Null,
        };
        let selected: Option<String> = row.get(7)?;
        let stale: i64 = row.get(21)?;
        let option_missing = Self::compute_detail_option_missing(
            &point,
            selected.as_deref(),
            if scores.is_null() { None } else { Some(&scores) },
        );
        Ok(
            json!({"id":id,"book_id":row.get::<_,String>(12)?,"text_version":row.get::<_,String>(13)?,"unit":unit,"context_start":context_start,
            "category":row.get::<_,String>(14)?,"layer":row.get::<_,String>(15)?,
            "origin":row.get::<_,Option<String>>(16)?,"provenance":row.get::<_,Option<String>>(17)?,
            "model":row.get::<_,Option<String>>(18)?,"confidence":row.get::<_,Option<f64>>(19)?,
            "rubric_version":row.get::<_,Option<i64>>(20)?,"stale":stale,
            "unmatched":stale == 2,"option_missing":option_missing,
            "genre":row.get::<_,Option<String>>(22)?,"split":row.get::<_,Option<String>>(23)?,"author":row.get::<_,Option<String>>(24)?,
            "book_split":row.get::<_,Option<String>>(25)?,
            "offset":row.get::<_,usize>(9)?,"sentence_start":sentence_start,"decision_id":point.decision_id,"point":point,"sentence":sentence,
            "status":row.get::<_,String>(4)?,"suggestion":row.get::<_,Option<String>>(5)?,
            "reason":row.get::<_,Option<String>>(6)?,"selected_option_id":selected,
            "confidence_scores":scores,"note":row.get::<_,String>(8)?}),
        )
    }

    fn sample(db: &Connection, book: &str, id: i64) -> Result<Value> {
        let mut query = db.prepare_cached(Self::SAMPLE_SQL)?;
        let mut rows = query.query(params![id,book])?;
        Self::row_to_sample(rows.next()?.ok_or("样本不存在")?)
    }

    fn details_with_db(db: &Connection, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        use rusqlite::types::Value as SqlVal;
        let placeholders = std::iter::repeat("?")
            .take(ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "{} WHERE s.id IN ({placeholders}) AND (?='' OR s.book=?) AND s.archived=0",
            Self::SAMPLE_SELECT
        );
        let mut params_vec: Vec<SqlVal> = Vec::with_capacity(ids.len() + 2);
        for &id in ids {
            params_vec.push(id.into());
        }
        params_vec.push(book.to_owned().into());
        params_vec.push(book.to_owned().into());

        let mut by_id: HashMap<i64, Value> = HashMap::with_capacity(ids.len());
        let mut stmt = db.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(params_vec.iter()))?;
        while let Some(row) = rows.next()? {
            let item = Self::row_to_sample(row)?;
            if let Some(id) = item["id"].as_i64() {
                by_id.insert(id, item);
            }
        }
        Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }

    pub fn detail(&self, book: &str, id: i64) -> Result<Value> {
        self.with_read_db(|db| Self::sample(db, book, id))
    }

    pub fn details(&self, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        self.with_read_db(|db| Self::details_with_db(db, book, ids))
    }

    pub fn review(
        &self,
        book: &str,
        id: i64,
        status: &str,
        choice: Option<String>,
        scores: Option<BTreeMap<String, f64>>,
        note: &str,
    ) -> Result<Value> {
        self.with_write_db(|db| {
            let sample = Self::sample(db, book, id)?;
            if status == "archived" {
                db.execute(
                    "UPDATE samples
                     SET archived=1, stale=0,
                         decision_id=CASE
                           WHEN decision_id IS NULL OR decision_id NOT LIKE '%#archived:'||id
                           THEN coalesce(decision_id,'')||'#archived:'||id
                           ELSE decision_id
                         END
                     WHERE id=?1 AND (?2='' OR book=?2) AND archived=0",
                    params![id, book],
                )?;
                return Ok(json!({ "id": id, "archived": true }));
            }
            if status == "keep_unmatched" {
                db.execute(
                    "UPDATE samples SET stale=0 WHERE id=?1 AND (?2='' OR book=?2) AND archived=0",
                    params![id, book],
                )?;
                return Self::sample(db, book, id);
            }
            let (selected, scores_json) = match status {
                "confirmed" => match scores.filter(|m| !m.is_empty()) {
                    Some(raw) => {
                        let normalized = normalize_scores(&sample, &raw)?;
                        let top = top_option_from_scores(&sample, &normalized, choice.as_deref())?;
                        (Some(top), Some(serde_json::to_string(&normalized)?))
                    }
                    None => (
                        Some(
                            valid_choice(&sample, choice.as_deref().ok_or("请选择候选")?)?
                                .to_owned(),
                        ),
                        None,
                    ),
                },
                "review" => {
                    if !sample["suggestion"].is_string() {
                        return Err("当前样本无模型建议".into());
                    }
                    (None, None)
                }
                "doubt" => match scores.filter(|m| !m.is_empty()) {
                    Some(raw) => {
                        let normalized = normalize_scores(&sample, &raw)?;
                        let top = top_option_from_scores(&sample, &normalized, choice.as_deref())?;
                        (Some(top), Some(serde_json::to_string(&normalized)?))
                    }
                    None => (
                        choice
                            .as_deref()
                            .filter(|c| !c.is_empty())
                            .map(|c| valid_choice(&sample, c))
                            .transpose()?
                            .map(str::to_owned),
                        None,
                    ),
                },
                "pending" | "skipped" => (None, None),
                _ => return Err("无效的标注状态".into()),
            };
            db.execute(
                "UPDATE samples SET status=?1,
                 selected=CASE WHEN ?1='review' AND origin='synthesis' THEN suggestion ELSE ?2 END,
                 scores=?3,note=?4,
                 origin=coalesce(origin,'manual'),
                 suggestion=CASE WHEN ?1='pending' THEN NULL ELSE suggestion END,
                 reason=CASE WHEN ?1='pending' THEN NULL ELSE reason END,
                 confidence=CASE WHEN ?1='pending' THEN NULL ELSE confidence END,
                 model=CASE WHEN ?1='pending' THEN NULL ELSE model END,
                 rubric_version=CASE WHEN ?1='pending' THEN NULL ELSE rubric_version END,
                 provenance=CASE WHEN ?1='pending' THEN NULL
                   WHEN suggestion IS NULL AND assisted=1 THEN 'assisted'
                   WHEN suggestion IS NULL THEN 'human'
                   WHEN ?1!='confirmed' AND origin='synthesis' THEN 'llm_synth'
                   WHEN ?1!='confirmed' THEN 'llm_assist'
                   WHEN ?2=suggestion AND ?3 IS NULL THEN 'llm_verified' ELSE 'llm_corrected' END,
                 stale=CASE WHEN ?1='confirmed' THEN 0 ELSE stale END WHERE id=?5",
                params![status, selected, scores_json, note, id],
            )?;
            Self::sample(db, book, id)
        })
    }

    pub fn suggest(&self, book: &str, id: i64, option: &str, reason: &str) -> Result<Value> {
        self.record_prediction(book, id, option, reason, "deepseek-flash", None, 0, false)
    }

    pub fn record_prediction(
        &self,
        book: &str,
        id: i64,
        option: &str,
        reason: &str,
        model: &str,
        confidence: Option<f64>,
        revision: i64,
        synthesis: bool,
    ) -> Result<Value> {
        self.with_write_db(|db| {
            let sample = Self::sample(db, book, id)?;
            if sample["stale"] == 2 {
                return Err("当前规则不再命中该样本，请先核对、归档或刷新文本段".into());
            }
            if synthesis {
                let st = sample["status"].as_str().unwrap_or_default();
                if st != "pending" {
                    return Err("批量合成仅支持待标注状态的样本".into());
                }
                if sample["split"].as_str() != Some("train") {
                    return Err("批量合成仅限训练集样本，评估集仅限人工标注".into());
                }
                if !sample["origin"].is_null() && sample["origin"] != "synthesis" {
                    return Err("该样本已分配至其他人工抽样队列，不可用于批量合成".into());
                }
            }
            let option = valid_choice(&sample, option)?;
            if db.execute(
                "UPDATE samples SET suggestion=?1,reason=?2,model=?3,confidence=?4,rubric_version=?5,
                 status=CASE WHEN status='doubt' THEN 'doubt' ELSE 'review' END,
                 origin=CASE WHEN ?6 THEN 'synthesis' ELSE coalesce(origin,'manual') END,
                 provenance=CASE WHEN ?6 OR origin='synthesis' THEN 'llm_synth' ELSE 'llm_assist' END,assisted=1,
                 selected=CASE WHEN ?6 OR origin='synthesis' THEN ?1 ELSE selected END
                 WHERE id=?7 AND stale!=2 AND status IN ('pending','review','doubt')",
                params![option, reason, model, confidence, revision, synthesis, id],
            )? == 0
            {
                return Err("仅待标注、待审校或存疑样本支持生成模型建议".into());
            }
            Self::sample(db, book, id)
        })
    }

    pub fn export_status(&self, book: &str, status: &str, mut output: impl Write) -> Result<usize> {
        if !matches!(status, "confirmed" | "doubt") {
            return Err("仅支持导出已确认或疑问样本".into());
        }
        let v = self.display_version_for(book)?;
        self.with_read_db(|db| {
            let mut query = db.prepare(
                "SELECT id FROM samples WHERE book=? AND version=? AND status=? AND archived=0 ORDER BY offset,id",
            )?;
            let ids = query.query_map(params![book, v, status], |r| r.get::<_, i64>(0))?;
            let mut count = 0;
            for id in ids {
                let sample = Self::sample(db, book, id?)?;
                serde_json::to_writer(&mut output, &sample)?;
                writeln!(output)?;
                count += 1;
            }
            output.flush()?;
            Ok(count)
        })
    }

    pub fn export(&self, book: &str, output: impl Write) -> Result<usize> {
        self.export_status(book, "confirmed", output)
    }
}

fn valid_choice<'a>(sample: &Value, id: &'a str) -> Result<&'a str> {
    if sample["point"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["option_id"] == id)
    {
        Ok(id)
    } else {
        Err("选择超出当前候选范围".into())
    }
}

fn normalize_scores(
    sample: &Value,
    raw: &BTreeMap<String, f64>,
) -> Result<BTreeMap<String, f64>> {
    let mut positive = BTreeMap::new();
    let mut sum = 0.0_f64;
    for (id, &val) in raw {
        valid_choice(sample, id)?;
        if !val.is_finite() || val < 0.0 {
            return Err("置信度数值无效".into());
        }
        if val > 0.0 {
            positive.insert(id.clone(), val);
            sum += val;
        }
    }
    if sum <= 0.0 || positive.is_empty() {
        return Err("置信度总和须大于 0".into());
    }
    let mut normalized = BTreeMap::new();
    let mut total_rounded = 0.0_f64;
    let mut max_key = String::new();
    let mut max_val = -1.0_f64;
    for (id, val) in positive {
        let ratio = ((val / sum) * 10000.0).round() / 10000.0;
        if ratio > 0.0 {
            if ratio > max_val {
                max_val = ratio;
                max_key = id.clone();
            }
            total_rounded += ratio;
            normalized.insert(id, ratio);
        }
    }
    if normalized.is_empty() {
        return Err("置信度总和须大于 0".into());
    }
    let drift = ((1.0 - total_rounded) * 10000.0).round() / 10000.0;
    if drift.abs() > 0.0 {
        if let Some(entry) = normalized.get_mut(&max_key) {
            *entry = (((*entry + drift) * 10000.0).round() / 10000.0).clamp(0.0, 1.0);
        }
    }
    Ok(normalized)
}

fn top_option_from_scores(
    sample: &Value,
    scores: &BTreeMap<String, f64>,
    preferred: Option<&str>,
) -> Result<String> {
    let max_score = scores
        .values()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    if let Some(pref) = preferred {
        if let Some(&val) = scores.get(pref) {
            if (val - max_score).abs() < 1e-6 {
                return Ok(pref.to_owned());
            }
        }
    }
    let options = sample["point"]["options"]
        .as_array()
        .ok_or("无效候选项")?;
    for opt in options {
        if let Some(id) = opt["option_id"].as_str() {
            if let Some(&val) = scores.get(id) {
                if (val - max_score).abs() < 1e-6 {
                    return Ok(id.to_owned());
                }
            }
        }
    }
    scores
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(k, _)| k.clone())
        .ok_or_else(|| "请选择候选".into())
}

fn find_unit_for_char(plan: &DocumentPlan, global_char: usize) -> usize {
    if let Some(pos) = plan
        .units
        .iter()
        .position(|u| u.anchor.char_range[0] <= global_char && global_char < u.anchor.char_range[1])
    {
        return pos;
    }
    if let Some(pos) = plan
        .units
        .iter()
        .position(|u| u.context_range[0] <= global_char && global_char < u.context_range[1])
    {
        return pos;
    }
    plan.units
        .iter()
        .enumerate()
        .min_by_key(|(_, u)| {
            let mid = (u.anchor.char_range[0] + u.anchor.char_range[1]) / 2;
            mid.abs_diff(global_char)
        })
        .map(|(idx, _)| idx)
        .unwrap_or(0)
}

/// 基于字符与去空白规范化串的新旧正文句段定位器（用于 `reanchor` 坐标重映射）。
struct ReanchorLocator<'a> {
    text: &'a str,
    chars: Vec<char>,
    char_bytes: Vec<usize>,
    norm_str: String,
    norm_byte_offsets: Vec<usize>,
    norm_orig_chars: Vec<usize>,
}

impl<'a> ReanchorLocator<'a> {
    fn new(text: &'a str) -> Self {
        let mut chars = Vec::new();
        let mut char_bytes = Vec::new();
        let mut norm_str = String::new();
        let mut norm_byte_offsets = Vec::new();
        let mut norm_orig_chars = Vec::new();

        for (idx, (byte_pos, ch)) in text.char_indices().enumerate() {
            chars.push(ch);
            char_bytes.push(byte_pos);
            if !ch.is_whitespace() {
                norm_byte_offsets.push(norm_str.len());
                norm_orig_chars.push(idx);
                norm_str.push(ch);
            }
        }
        char_bytes.push(text.len());
        norm_byte_offsets.push(norm_str.len());

        Self {
            text,
            chars,
            char_bytes,
            norm_str,
            norm_byte_offsets,
            norm_orig_chars,
        }
    }

    fn byte_to_char(&self, byte_idx: usize) -> usize {
        self.char_bytes.binary_search(&byte_idx).unwrap_or_else(|x| x)
    }

    fn norm_byte_to_norm_char(&self, byte_idx: usize) -> usize {
        self.norm_byte_offsets
            .binary_search(&byte_idx)
            .unwrap_or_else(|x| x)
    }

    fn slice_chars(&self, a: usize, b: usize) -> String {
        let start = a.min(self.chars.len());
        let end = b.min(self.chars.len());
        self.chars[start..end].iter().collect()
    }

    fn find_surface_in_chars(
        span: &[char],
        surface: &[char],
        expected_pos: usize,
    ) -> Option<usize> {
        if surface.is_empty() {
            return Some(expected_pos.min(span.len()));
        }
        if span.len() < surface.len() {
            return None;
        }
        span.windows(surface.len())
            .enumerate()
            .filter(|(_, w)| *w == surface)
            .min_by_key(|(pos, _)| pos.abs_diff(expected_pos))
            .map(|(pos, _)| pos)
    }

    fn dice_similarity(a: &str, b: &str) -> f64 {
        let a_chars: Vec<char> = a.chars().collect();
        let b_chars: Vec<char> = b.chars().collect();
        if a_chars.is_empty() || b_chars.is_empty() {
            return 0.0;
        }
        let mut counts: HashMap<char, usize> = HashMap::with_capacity(a_chars.len());
        for &c in &a_chars {
            *counts.entry(c).or_insert(0) += 1;
        }
        let mut common = 0usize;
        for &c in &b_chars {
            if let Some(cnt) = counts.get_mut(&c) {
                if *cnt > 0 {
                    *cnt -= 1;
                    common += 1;
                }
            }
        }
        (2.0 * common as f64) / ((a_chars.len() + b_chars.len()) as f64)
    }

    fn locate(
        &self,
        old_sent: &str,
        old_sent_global: usize,
        old_target_in_sent: usize,
        surface: &str,
    ) -> Option<(usize, usize, String)> {
        let surf_chars: Vec<char> = surface.chars().collect();

        // 1) 原文精确串匹配（择邻近 old_sent_global 者）
        if !old_sent.is_empty() {
            if let Some((best_char, _)) = self
                .text
                .match_indices(old_sent)
                .map(|(byte_pos, _)| {
                    let c = self.byte_to_char(byte_pos);
                    (c, c.abs_diff(old_sent_global))
                })
                .min_by_key(|(_, dist)| *dist)
            {
                let sent_chars = old_sent.chars().count();
                let target_in_sent = Self::find_surface_in_chars(
                    &self.chars[best_char..(best_char + sent_chars).min(self.chars.len())],
                    &surf_chars,
                    old_target_in_sent,
                )
                .unwrap_or_else(|| old_target_in_sent.min(sent_chars));
                return Some((best_char, target_in_sent, old_sent.to_owned()));
            }
        }

        // 2) 去空白规范化串匹配（容忍换行、空格调整）
        let norm_key = dataset::normalize_sentence_key(old_sent);
        let norm_key_len = norm_key.chars().count();
        if !norm_key.is_empty() && norm_key_len > 0 {
            if let Some((start_char, end_char, _)) = self
                .norm_str
                .match_indices(&norm_key)
                .filter_map(|(norm_byte_pos, _)| {
                    let norm_start = self.norm_byte_to_norm_char(norm_byte_pos);
                    let norm_end = norm_start + norm_key_len;
                    let orig_start = *self.norm_orig_chars.get(norm_start)?;
                    let orig_end = *self.norm_orig_chars.get(norm_end.saturating_sub(1))? + 1;
                    Some((orig_start, orig_end, orig_start.abs_diff(old_sent_global)))
                })
                .min_by_key(|(_, _, dist)| *dist)
            {
                let new_sent_text = self.slice_chars(start_char, end_char);
                let target_in_sent = Self::find_surface_in_chars(
                    &self.chars[start_char..end_char],
                    &surf_chars,
                    old_target_in_sent,
                )?;
                return Some((start_char, target_in_sent, new_sent_text));
            }
        }

        // 3) 局部窗口模糊匹配（容忍句内错别字或小幅润色修改，要求目标表层仍在句内）
        if surf_chars.is_empty() || self.chars.is_empty() {
            return None;
        }
        let old_sent_len = old_sent.chars().count();
        let win_start = old_sent_global.saturating_sub(2500);
        let win_end = (old_sent_global + old_sent_len + 2500).min(self.chars.len());
        if win_start >= win_end {
            return None;
        }

        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut span_start = win_start;
        for idx in win_start..win_end {
            let ch = self.chars[idx];
            if matches!(ch, '。' | '！' | '？' | '\n') {
                let end = if ch == '\n' { idx } else { idx + 1 };
                if end > span_start {
                    spans.push((span_start, end));
                }
                span_start = idx + 1;
            }
        }
        if span_start < win_end {
            spans.push((span_start, win_end));
        }

        let min_threshold = if norm_key_len <= 6 { 0.35 } else { 0.45 };
        let mut best: Option<(f64, usize, usize, usize, String)> = None;
        for (raw_a, b) in spans {
            let mut a = raw_a;
            while a < b && self.chars[a].is_whitespace() {
                a += 1;
            }
            if a >= b {
                continue;
            }
            let Some(target_in_span) =
                Self::find_surface_in_chars(&self.chars[a..b], &surf_chars, old_target_in_sent)
            else {
                continue;
            };
            let span_text = self.slice_chars(a, b);
            let span_norm = dataset::normalize_sentence_key(&span_text);
            let score = Self::dice_similarity(&norm_key, &span_norm);
            if score < min_threshold {
                continue;
            }
            let dist = a.abs_diff(old_sent_global);
            let better = match &best {
                None => true,
                Some((best_score, best_dist, ..)) => {
                    score > best_score + 0.02
                        || ((score - best_score).abs() <= 0.02 && dist < *best_dist)
                }
            };
            if better {
                best = Some((score, dist, a, target_in_span, span_text));
            }
        }
        best.map(|(_, _, a, pos, text)| (a, pos, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use readux_nlp::disambiguation::{DecisionKind, DecisionOption, DecisionTier};

    fn seed_sample(work: &Workspace, book: &str, id: i64, decision_id: &str) {
        let plan = work.plan(book).unwrap();
        let v = version(&plan);
        let db = work.db().unwrap();
        let sentence = SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: "家で本を読む。".into(),
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: Vec::new(),
            pred_absent: false,
            nested_coordination: false,
        };
        let point = DecisionPoint {
            decision_id: decision_id.into(),
            target: DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.de".into(),
                entry_id: "で".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [1, 2],
            head_morpheme_range: Some([4, 5]),
            target_char_range: [1, 2],
            head_char_range: Some([4, 6]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: vec![
                DecisionOption {
                    option_id: "loc".into(),
                    global_slot_key: None,
                    label: "场所".into(),
                    gloss: "动作发生地点".into(),
                    is_fallback: true,
                },
                DecisionOption {
                    option_id: "means".into(),
                    global_slot_key: None,
                    label: "手段".into(),
                    gloss: "工具方法".into(),
                    is_fallback: false,
                },
            ],
        };
        let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(
            &sentence.sentence_text,
        ));
        db.execute(
            "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
             VALUES(?,?,?,?,?,?,?)",
            params![
                book,
                &v,
                0usize,
                0usize,
                rmp_serde::to_vec_named(&sentence).unwrap(),
                0usize,
                sent_hash
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,sentence_hash)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                id,
                book,
                &v,
                0usize,
                0usize,
                1usize,
                decision_id,
                "relation",
                "で",
                "で",
                "家で本を読む。",
                sent_hash
            ],
        )
        .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
            params![id, rmp_serde::to_vec_named(&point).unwrap()],
        )
        .unwrap();
    }

    #[test]
    fn details_and_review_restore_work_with_wal() {
        let dir = std::env::temp_dir().join(format!(
            "readux_ann_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("annotations.sqlite");
        let work = Workspace::new(db_path);
        work.open("book1", "家で本を読む。").unwrap();
        seed_sample(&work, "book1", 10, "d1");
        seed_sample(&work, "book1", 11, "d2");

        // 批量读取仅返回存在样本，保持请求顺序
        let batch = work.details("book1", &[11, 999, 10]).unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0]["id"], 11);
        assert_eq!(batch[1]["id"], 10);

        // 无建议时不能退回 review 状态
        assert!(work.review("book1", 10, "review", None, None, "").is_err());

        // 生成模型建议 -> 确认 -> 撤回至 review 仍保留 suggestion 与 reason
        work.suggest("book1", 10, "loc", "地点名词后接で").unwrap();
        let confirmed = work
            .review("book1", 10, "confirmed", Some("means".into()), None, "备注")
            .unwrap();
        assert_eq!(confirmed["status"], "confirmed");
        assert_eq!(confirmed["selected_option_id"], "means");
        assert_eq!(confirmed["confidence_scores"], Value::Null);
        assert_eq!(confirmed["suggestion"], "loc");

        let restored = work.review("book1", 10, "review", None, None, "").unwrap();
        assert_eq!(restored["status"], "review");
        assert_eq!(restored["selected_option_id"], Value::Null);
        assert_eq!(restored["confidence_scores"], Value::Null);
        assert_eq!(restored["suggestion"], "loc");
        assert_eq!(restored["reason"], "地点名词后接で");

        // 置信度分布保存：自动归一化并推导主选；改回单选时清除分布
        let mut raw = BTreeMap::new();
        raw.insert("loc".into(), 3.0);
        raw.insert("means".into(), 7.0);
        let soft = work
            .review("book1", 11, "confirmed", None, Some(raw), "")
            .unwrap();
        assert_eq!(soft["selected_option_id"], "means");
        assert_eq!(soft["confidence_scores"]["loc"], 0.3);
        assert_eq!(soft["confidence_scores"]["means"], 0.7);

        let hard = work
            .review("book1", 11, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        assert_eq!(hard["selected_option_id"], "loc");
        assert_eq!(hard["confidence_scores"], Value::Null);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn insert_versioned_sample(
        db: &Connection,
        id: i64,
        book: &str,
        ver: &str,
        offset: usize,
        decision_id: &str,
        options: &[&str],
        status: &str,
        selected: Option<&str>,
        scores: Option<&str>,
        note: &str,
    ) {
        let sentence = SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: "家で本を読む。".into(),
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: Vec::new(),
            pred_absent: false,
            nested_coordination: false,
        };
        let point = DecisionPoint {
            decision_id: decision_id.into(),
            target: DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.de".into(),
                entry_id: "で".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [1, 2],
            head_morpheme_range: Some([4, 5]),
            target_char_range: [1, 2],
            head_char_range: Some([4, 6]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: options
                .iter()
                .enumerate()
                .map(|(i, id)| DecisionOption {
                    option_id: (*id).into(),
                    global_slot_key: None,
                    label: (*id).into(),
                    gloss: String::new(),
                    is_fallback: i == 0,
                })
                .collect(),
        };
        let has_inline_point: bool = db
            .prepare("PRAGMA table_info(samples)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .filter_map(|r| r.ok())
            .any(|c| c == "point");
        if has_inline_point {
            db.execute(
                "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin) VALUES(?,?,?,?,?,?)",
                params![book, ver, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize],
            )
            .unwrap();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,status,selected,scores,note)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    book,
                    ver,
                    0usize,
                    0usize,
                    offset,
                    decision_id,
                    "relation",
                    "で",
                    "で",
                    "家で本を読む。",
                    rmp_serde::to_vec_named(&point).unwrap(),
                    status,
                    selected,
                    scores,
                    note
                ],
            )
            .unwrap();
        } else {
            let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(
                &sentence.sentence_text,
            ));
            db.execute(
                "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                 VALUES(?,?,?,?,?,?,?)",
                params![book, ver, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize, sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,status,selected,scores,note,sentence_hash)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    book,
                    ver,
                    0usize,
                    0usize,
                    offset,
                    decision_id,
                    "relation",
                    "で",
                    "で",
                    "家で本を読む。",
                    status,
                    selected,
                    scores,
                    note,
                    sent_hash
                ],
            )
            .unwrap();
            db.execute(
                "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
                params![id, rmp_serde::to_vec_named(&point).unwrap()],
            )
            .unwrap();
        }
    }

    #[test]
    fn migrates_compatible_annotations_across_catalog_revisions() {
        let dir = std::env::temp_dir().join(format!(
            "readux_ann_migrate_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("annotations.sqlite");
        let work = Workspace::new(db_path);
        let text = "家で本を読む。";
        let opened = work.open("book1", text).unwrap();
        assert_eq!(opened["migrated"], 0);

        let plan = work.plan("book1").unwrap();
        let cur_v = version(&plan);
        let old_v = format!("{}:old_rev_0001", plan.text_version);
        let db = work.db().unwrap();

        // 1) 兼容的 confirmed + note（decision_id 变化但位置、对象、候选一致）
        insert_versioned_sample(&db, 1, "book1", &old_v, 1, "old_d1", &["loc", "means"], "confirmed", Some("means"), None, "手段用法");
        insert_versioned_sample(&db, 101, "book1", &cur_v, 1, "new_d1", &["loc", "means"], "pending", None, None, "");

        // 2) 兼容的带置信度分布样本
        insert_versioned_sample(&db, 2, "book1", &old_v, 3, "old_d2", &["loc", "means"], "confirmed", Some("loc"), Some("{\"loc\":0.8,\"means\":0.2}"), "");
        insert_versioned_sample(&db, 102, "book1", &cur_v, 3, "new_d2", &["loc", "means"], "pending", None, None, "");

        // 3) 候选发生变化时保留原判断，等待复核。
        insert_versioned_sample(&db, 3, "book1", &old_v, 5, "old_d3", &["loc", "obsolete"], "confirmed", Some("obsolete"), None, "旧备注");
        insert_versioned_sample(&db, 103, "book1", &cur_v, 5, "new_d3", &["loc", "means"], "pending", None, None, "");

        // 4) 新版本已有人工修改时不被覆盖
        insert_versioned_sample(&db, 4, "book1", &old_v, 7, "old_d4", &["loc", "means"], "confirmed", Some("loc"), None, "旧");
        insert_versioned_sample(&db, 104, "book1", &cur_v, 7, "new_d4", &["loc", "means"], "confirmed", Some("means"), None, "新");

        drop(db);

        // open 时自动执行迁移
        let reopened = work.open("book1", text).unwrap();
        assert_eq!(reopened["migrated"], 3);

        let d1 = work.detail("book1", 101).unwrap();
        assert_eq!(d1["status"], "confirmed");
        assert_eq!(d1["selected_option_id"], "means");
        assert_eq!(d1["note"], "手段用法");

        let d2 = work.detail("book1", 102).unwrap();
        assert_eq!(d2["status"], "confirmed");
        assert_eq!(d2["selected_option_id"], "loc");
        assert_eq!(d2["confidence_scores"]["loc"], 0.8);

        let d3 = work.detail("book1", 103).unwrap();
        assert_eq!(d3["status"], "confirmed");
        assert_eq!(d3["selected_option_id"], "obsolete");
        assert_eq!(d3["stale"], 0);
        assert_eq!(d3["option_missing"], true);
        assert_eq!(d3["note"], "旧备注");

        let d4 = work.detail("book1", 104).unwrap();
        assert_eq!(d4["selected_option_id"], "means");
        assert_eq!(d4["note"], "新");

        // 幂等性：再次 open 不会重复迁移
        let again = work.open("book1", text).unwrap();
        assert_eq!(again["migrated"], 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doubt_status_supports_llm_suggest_and_export() {
        let dir = std::env::temp_dir().join(format!(
            "readux_ann_doubt_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("annotations.sqlite");
        let work = Workspace::new(db_path);
        work.open("book1", "家で本を読む。").unwrap();
        seed_sample(&work, "book1", 20, "d20");
        seed_sample(&work, "book1", 21, "d21");

        // 标为疑问（可不选候选，也可带暂选与备注）
        let d20 = work
            .review("book1", 20, "doubt", None, None, "需再核对语境")
            .unwrap();
        assert_eq!(d20["status"], "doubt");
        assert_eq!(d20["selected_option_id"], Value::Null);
        assert_eq!(d20["note"], "需再核对语境");

        // 对疑问样本调用 LLM 建议：保留 doubt 状态并写入建议理由
        let suggested = work
            .suggest("book1", 20, "means", "上下文更偏手段")
            .unwrap();
        assert_eq!(suggested["status"], "doubt");
        assert_eq!(suggested["suggestion"], "means");
        assert_eq!(suggested["reason"], "上下文更偏手段");

        // 另一条为 confirmed，对比导出过滤
        work.review("book1", 21, "confirmed", Some("loc".into()), None, "")
            .unwrap();

        let mut doubt_buf = Vec::new();
        let doubt_n = work.export_status("book1", "doubt", &mut doubt_buf).unwrap();
        assert_eq!(doubt_n, 1);
        let doubt_line: Value = serde_json::from_slice(doubt_buf.split(|&b| b == b'\n').next().unwrap()).unwrap();
        assert_eq!(doubt_line["id"], 20);
        assert_eq!(doubt_line["status"], "doubt");
        assert_eq!(doubt_line["model"], "deepseek-flash");

        let mut confirmed_buf = Vec::new();
        let confirmed_n = work.export("book1", &mut confirmed_buf).unwrap();
        assert_eq!(confirmed_n, 1);
        let conf_line: Value = serde_json::from_slice(confirmed_buf.split(|&b| b == b'\n').next().unwrap()).unwrap();
        assert_eq!(conf_line["id"], 21);

        let _ = std::fs::remove_dir_all(&dir);
    }

    struct TempWorkspace {
        dir: PathBuf,
        work: Workspace,
    }

    impl TempWorkspace {
        fn new(prefix: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "{prefix}_{}_{}_{}",
                std::process::id(),
                seq,
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let work = Workspace::new(dir.join("annotations.sqlite"));
            Self { dir, work }
        }
    }

    impl Drop for TempWorkspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn make_sentence(text: &str) -> SentenceInput {
        SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: text.into(),
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: Vec::new(),
            pred_absent: false,
            nested_coordination: false,
        }
    }

    fn make_point(decision_id: &str, options: &[&str]) -> DecisionPoint {
        DecisionPoint {
            decision_id: decision_id.into(),
            target: DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.de".into(),
                entry_id: "で".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [1, 2],
            head_morpheme_range: Some([4, 5]),
            target_char_range: [1, 2],
            head_char_range: Some([4, 6]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: options
                .iter()
                .enumerate()
                .map(|(i, id)| DecisionOption {
                    option_id: (*id).into(),
                    global_slot_key: None,
                    label: (*id).into(),
                    gloss: String::new(),
                    is_fallback: i == 0,
                })
                .collect(),
        }
    }

    fn seed_sample_text(
        work: &Workspace,
        book: &str,
        id: i64,
        offset: usize,
        decision_id: &str,
        sent_text: &str,
    ) {
        let plan = work.plan(book).unwrap();
        let v = version(&plan);
        let db = work.db().unwrap();
        let sentence = make_sentence(sent_text);
        let point = make_point(decision_id, &["loc", "means"]);
        let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(
            &sentence.sentence_text,
        ));
        db.execute(
            "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
             VALUES(?,?,?,?,?,?,?)",
            params![
                book,
                &v,
                0usize,
                0usize,
                rmp_serde::to_vec_named(&sentence).unwrap(),
                0usize,
                sent_hash
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                id,
                book,
                &v,
                0usize,
                0usize,
                offset,
                decision_id,
                "relation",
                "で",
                "で",
                sent_text,
                "rule.de",
                "loc,means",
                sent_hash
            ],
        )
        .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
            params![id, rmp_serde::to_vec_named(&point).unwrap()],
        )
        .unwrap();
    }

    fn seed_sample_at(work: &Workspace, book: &str, id: i64, offset: usize, decision_id: &str) {
        seed_sample_text(work, book, id, offset, decision_id, "家で本を読む。");
    }

    #[test]
    fn archived_rows_avoid_unique_conflict_and_queue_rows_skips_missing() {
        // 1) 模拟旧版建表（含全表级 UNIQUE(book,version,offset,decision_id)）的存量库
        let tmp = TempWorkspace::new("readux_ann_legacy_unique");
        let legacy_text = "家で本を読む。";
        let plan = DocumentPlan::new(Some("book1".into()), legacy_text, Default::default());
        let cur_v = version(&plan);
        let old_v = format!("{cur_v}:old_rev");
        {
            let db = tmp.work.db().unwrap();
            db.execute_batch(
                "CREATE TABLE units (
                    book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
                 CREATE TABLE contexts (
                    book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                    PRIMARY KEY(book,version,unit,sentence));
                 CREATE TABLE samples (
                    id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                    offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                    status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
                    archived INTEGER DEFAULT 0,
                    UNIQUE(book,version,offset,decision_id));",
            )
            .unwrap();
            insert_versioned_sample(
                &db,
                1,
                "book1",
                &cur_v,
                1,
                "d_dup",
                &["loc", "means"],
                "confirmed",
                Some("loc"),
                None,
                "已归档副本",
            );
            db.execute("UPDATE samples SET archived=1 WHERE id=1", [])
                .unwrap();
            insert_versioned_sample(
                &db,
                2,
                "book1",
                &old_v,
                1,
                "d_dup",
                &["loc", "means"],
                "confirmed",
                Some("means"),
                None,
                "待迁移",
            );
        }

        // open() 会补齐索引并将已归档行 decision_id 加后缀，使 migrate() 与后续提取均不冲突
        let opened = tmp.work.open("book1", legacy_text).unwrap();
        assert_eq!(opened["migrated"], 1);
        let migrated = tmp.work.detail("book1", 2).unwrap();
        assert_eq!(migrated["selected_option_id"], "means");

        // 同位置再次执行单元裁决持久化：已有 archived=1 行时不应冲突，且仍能更新活跃行
        {
            let mut db = tmp.work.db().unwrap();
            let tx = db.transaction().unwrap();
            let artifact = readux_nlp::disambiguation::DisambiguationArtifact {
                schema: "v1".into(),
                sentences: vec![make_sentence(legacy_text)],
                decisions: vec![readux_nlp::disambiguation::DecisionRecord {
                    point: make_point("d_dup", &["loc", "means"]),
                    outcome: None,
                    tier: DecisionTier::FastLocal,
                    applied: false,
                }],
            };
            Workspace::persist_unit_decisions(
                &tx,
                "book1",
                &cur_v,
                0,
                0,
                [0, legacy_text.chars().count()],
                legacy_text,
                &artifact,
                &[0],
            )
            .unwrap();
            tx.commit().unwrap();
        }

        // 2) 新建库允许 archived=1 与 archived=0 同位共存，但禁止两条 archived=0 冲突
        let fresh = TempWorkspace::new("readux_ann_fresh_unique");
        fresh.work.open("book1", "家で本を読む。").unwrap();
        fresh.work.register("book1", "著者A", "小説", "train").unwrap();
        seed_sample_at(&fresh.work, "book1", 10, 1, "same_d");
        seed_sample_at(&fresh.work, "book1", 11, 2, "other_d");
        {
            let db = fresh.work.db().unwrap();
            db.execute("UPDATE samples SET archived=1 WHERE id=10", [])
                .unwrap();
        }
        // 新库部分唯一索引允许与 archived=1 同键插入
        seed_sample_at(&fresh.work, "book1", 12, 1, "same_d");
        let fv = version(&fresh.work.plan("book1").unwrap());
        {
            let db = fresh.work.db().unwrap();
            let dup = db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt)
                 VALUES(13,'book1',?,0,0,1,'same_d','relation','で','で','家で本を読む。')",
                [&fv],
            );
            assert!(dup.is_err());
        }

        // 3) queue_rows 遇到已归档或不存在的 id 时应跳过而非报错
        let rows = fresh.work.queue_rows(&[10, 999_999, 12, 11]).unwrap();
        let arr = rows.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["id"], 12);
        assert_eq!(arr[1]["id"], 11);
    }

    #[test]
    fn register_allows_updating_and_cross_split_author_while_blocking_duplicate_text() {
        let tmp = TempWorkspace::new("readux_ann_register");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        tmp.work.register("b1", "Natsume", "小説", "train").unwrap();

        // 允许同作者跨数据集（例如对比同作者跨书评估），不再强锁同一 split
        tmp.work.open("b2", "公園で友達と話す。").unwrap();
        tmp.work.register("b2", "natsume", "小説", "blind_test").unwrap();

        // 已入池书籍可随时调整作者、体裁与集合归属，也可移出后再重新入池
        tmp.work
            .register("b1", "夏目漱石", "現代小説", "calibration")
            .unwrap();
        tmp.work.unregister("b1").unwrap();
        tmp.work.register("b1", "夏目漱石", "現代小説", "train").unwrap();

        // 相同正文的不同书籍 ID 仍禁止同时入池
        tmp.work.open("b3", "家で本を読む。").unwrap();
        assert!(tmp.work.register("b3", "別著者", "小説", "train").is_err());
    }

    #[test]
    fn pilot_and_synthesis_queues_prevent_duplicate_claims_and_leaks() {
        let tmp = TempWorkspace::new("readux_ann_queue");
        tmp.work.open("t1", "家で本を読む。").unwrap();
        tmp.work.register("t1", "著者1", "小説", "train").unwrap();
        seed_sample_at(&tmp.work, "t1", 1, 1, "t1_d1");
        seed_sample_at(&tmp.work, "t1", 2, 3, "t1_d2");

        tmp.work.open("t2", "駅で新聞を買う。").unwrap();
        tmp.work.register("t2", "著者2", "小説", "train").unwrap();
        seed_sample_at(&tmp.work, "t2", 3, 1, "t2_d1");
        seed_sample_at(&tmp.work, "t2", 4, 3, "t2_d2");

        tmp.work.open("bt", "海で泳ぐ。").unwrap();
        tmp.work.register("bt", "著者3", "小説", "blind_test").unwrap();
        seed_sample_at(&tmp.work, "bt", 5, 1, "bt_d1");

        // 盲测集禁止领取 synthesis / uncertain / audit 队列
        assert!(tmp.work.queue("で", "小説", "blind_test", "synthesis", 1).is_err());
        assert!(tmp.work.queue("で", "小説", "blind_test", "uncertain", 1).is_err());
        assert!(tmp.work.queue("で", "小説", "blind_test", "audit", 1).is_err());

        // 首次抽取 2 条先导配额：应跨两本书各取 1 条，并锁定 origin='random'
        let first = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
        let first_arr = first.as_array().unwrap();
        assert_eq!(first_arr.len(), 2);
        let first_ids: std::collections::BTreeSet<i64> =
            first_arr.iter().map(|r| r["id"].as_i64().unwrap()).collect();
        let first_books: std::collections::BTreeSet<&str> = first_arr
            .iter()
            .map(|r| r["book_id"].as_str().unwrap())
            .collect();
        assert_eq!(first_books.len(), 2);
        assert!(first_arr.iter().all(|r| r["origin"] == "random"));

        // 未确认前重复抽取：应优先返回已锁定配额，不得重复占用剩余样本
        let repeat = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
        let repeat_ids: std::collections::BTreeSet<i64> = repeat
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect();
        assert_eq!(repeat_ids, first_ids);

        // synthesis 队列不得抽取已被先导配额锁定的样本
        let synth = tmp.work.queue("で", "小説", "train", "synthesis", 10).unwrap();
        let synth_ids: std::collections::BTreeSet<i64> = synth
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect();
        assert_eq!(synth_ids.len(), 2);
        assert!(synth_ids.is_disjoint(&first_ids));

        // 确认 1 条先导样本后，剩余配额自动缩减为 1，再确认第 2 条后归零
        let mut iter = first_ids.iter().copied();
        let id_a = iter.next().unwrap();
        let id_b = iter.next().unwrap();
        let book_a = first_arr
            .iter()
            .find(|r| r["id"] == id_a)
            .unwrap()["book_id"]
            .as_str()
            .unwrap();
        let book_b = first_arr
            .iter()
            .find(|r| r["id"] == id_b)
            .unwrap()["book_id"]
            .as_str()
            .unwrap();
        tmp.work
            .review(book_a, id_a, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        let left = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
        let left_arr = left.as_array().unwrap();
        assert_eq!(left_arr.len(), 1);
        assert_eq!(left_arr[0]["id"], id_b);

        tmp.work
            .review(book_b, id_b, "confirmed", Some("means".into()), None, "")
            .unwrap();
        let empty = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
        assert_eq!(empty.as_array().unwrap().len(), 0);
    }

    #[test]
    fn export_sets_isolates_blind_test_and_calibration_from_non_human_sources() {
        let tmp = TempWorkspace::new("readux_ann_export_sets");

        // 训练集：包含 random/human、random/llm_verified、manual/human、synthesis/llm_synth
        tmp.work.open("tr", "家で本を読む。").unwrap();
        tmp.work.register("tr", "著者T", "小説", "train").unwrap();
        seed_sample_at(&tmp.work, "tr", 101, 1, "tr_pilot");
        seed_sample_at(&tmp.work, "tr", 102, 2, "tr_llm_ver");
        seed_sample_at(&tmp.work, "tr", 103, 3, "tr_manual");
        seed_sample_at(&tmp.work, "tr", 104, 4, "tr_synth");
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET origin='random' WHERE id IN (101,102)", [])
                .unwrap();
        }
        tmp.work
            .review("tr", 101, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        tmp.work
            .record_prediction("tr", 102, "means", "r", "m", Some(0.9), 1, false)
            .unwrap();
        tmp.work
            .review("tr", 102, "confirmed", Some("means".into()), None, "")
            .unwrap();
        tmp.work
            .review("tr", 103, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        tmp.work
            .record_prediction("tr", 104, "loc", "synth", "m", Some(0.8), 1, true)
            .unwrap();

        // 盲测集与校准集：仅允许 origin='random' AND provenance='human' AND stale=0
        for (book, author, text, base_id, split) in [
            ("cal", "著者C", "森で鳥が鳴く。", 200i64, "calibration"),
            ("bt", "著者B", "川で魚が跳ねる。", 300i64, "blind_test"),
        ] {
            tmp.work.open(book, text).unwrap();
            tmp.work.register(book, author, "小説", split).unwrap();
            seed_sample_text(&tmp.work, book, base_id + 1, 1, &format!("{book}_pure"), text);
            seed_sample_text(&tmp.work, book, base_id + 2, 2, &format!("{book}_manual"), text);
            seed_sample_text(&tmp.work, book, base_id + 3, 3, &format!("{book}_llm_ver"), text);
            seed_sample_text(&tmp.work, book, base_id + 4, 4, &format!("{book}_assisted"), text);
            seed_sample_text(&tmp.work, book, base_id + 5, 5, &format!("{book}_synth_leak"), text);
            {
                let db = tmp.work.db().unwrap();
                db.execute(
                    "UPDATE samples SET origin='random' WHERE id IN (?,?,?)",
                    params![base_id + 1, base_id + 3, base_id + 4],
                )
                .unwrap();
            }
            // 纯人工先导
            tmp.work
                .review(book, base_id + 1, "confirmed", Some("loc".into()), None, "")
                .unwrap();
            // 手动浏览来源
            tmp.work
                .review(book, base_id + 2, "confirmed", Some("loc".into()), None, "")
                .unwrap();
            // 经过模型建议确认（llm_verified）
            tmp.work
                .record_prediction(book, base_id + 3, "loc", "r", "m", Some(0.9), 1, false)
                .unwrap();
            tmp.work
                .review(book, base_id + 3, "confirmed", Some("loc".into()), None, "")
                .unwrap();
            // 模型提示后退回 pending 再人工确认（provenance='assisted'）
            tmp.work
                .record_prediction(book, base_id + 4, "loc", "r", "m", Some(0.9), 1, false)
                .unwrap();
            tmp.work
                .review(book, base_id + 4, "pending", None, None, "")
                .unwrap();
            tmp.work
                .review(book, base_id + 4, "confirmed", Some("means".into()), None, "")
                .unwrap();
            // 即使底层异常存在 synthesis/llm_synth 行，导出也必须阻断
            {
                let db = tmp.work.db().unwrap();
                db.execute(
                    "UPDATE samples SET origin='synthesis',status='review',provenance='llm_synth',selected='loc' WHERE id=?",
                    [base_id + 5],
                )
                .unwrap();
            }
        }

        let read_ids = |p: PathBuf| -> Vec<i64> {
            std::fs::read_to_string(p)
                .unwrap()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| serde_json::from_str::<Value>(l).unwrap()["id"].as_i64().unwrap())
                .collect()
        };

        let out_strict = tmp.dir.join("out_strict");
        std::fs::create_dir_all(&out_strict).unwrap();
        let stats_strict = tmp.work.export_sets(&out_strict, false, false).unwrap();
        assert_eq!(stats_strict["train"], 2);
        assert_eq!(stats_strict["calibration"], 1);
        assert_eq!(stats_strict["blind_test"], 1);
        assert_eq!(stats_strict["blind_test_scopes"]["cross_author"], 1);
        assert_eq!(read_ids(out_strict.join("train.jsonl")), vec![101, 102]);
        assert_eq!(read_ids(out_strict.join("calibration.jsonl")), vec![201]);
        assert_eq!(read_ids(out_strict.join("blind_test.jsonl")), vec![301]);

        // 开启 include_synth 与 include_manual 时，仅训练集放开，校准与盲测仍严格隔离
        let out_full = tmp.dir.join("out_full");
        std::fs::create_dir_all(&out_full).unwrap();
        let stats_full = tmp.work.export_sets(&out_full, true, true).unwrap();
        assert_eq!(stats_full["train"], 4);
        assert_eq!(stats_full["calibration"], 1);
        assert_eq!(stats_full["blind_test"], 1);
        assert_eq!(read_ids(out_full.join("train.jsonl")), vec![101, 102, 103, 104]);
        assert_eq!(read_ids(out_full.join("calibration.jsonl")), vec![201]);
        assert_eq!(read_ids(out_full.join("blind_test.jsonl")), vec![301]);
    }

    #[test]
    fn split_book_and_export_enforce_zero_sentence_overlap_and_eval_scopes() {
        let tmp = TempWorkspace::new("readux_ann_split_and_overlap");
        tmp.work.open("mix", "家で本を読む。森で鳥が鳴く。川で魚が跳ねる。山で風が吹く。").unwrap();
        tmp.work.register("mix", "著者M", "小説", "train").unwrap();

        let seed_with_sentence = |book: &str, id: i64, sent_idx: usize, offset: usize, sent_text: &str, did: &str| {
            let plan = tmp.work.plan(book).unwrap();
            let v = version(&plan);
            let db = tmp.work.db().unwrap();
            let sentence = make_sentence(sent_text);
            let point = make_point(did, &["loc", "means"]);
            let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(sent_text));
            db.execute(
                "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                 VALUES(?,?,?,?,?,?,?)",
                params![book, &v, 0usize, sent_idx, rmp_serde::to_vec_named(&sentence).unwrap(), offset, sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![id, book, &v, 0usize, sent_idx, offset, did, "relation", "で", "で", sent_text, "rule.de", "loc,means", sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
                params![id, rmp_serde::to_vec_named(&point).unwrap()],
            )
            .unwrap();
        };

        // 同一句子内的两个裁决点必须同属一个集合；另外 3 句分别承载训练/校准/盲测
        seed_with_sentence("mix", 1, 0, 1, "家で本を読む。", "m_s0_a");
        seed_with_sentence("mix", 2, 0, 2, "家で本を読む。", "m_s0_b");
        seed_with_sentence("mix", 3, 1, 10, "森で鳥が鳴く。", "m_s1");
        seed_with_sentence("mix", 4, 2, 20, "川で魚が跳ねる。", "m_s2");
        seed_with_sentence("mix", 5, 3, 30, "山で風が吹く。", "m_s3");

        // 书内按句切分，同句 sample 1 和 2 必须落在同一个 split
        let split_res = tmp.work.split_book("mix", 50, 25, 25, Some(7)).unwrap();
        assert_eq!(split_res["sentences"], 4);
        let d1 = tmp.work.detail("mix", 1).unwrap();
        let d2 = tmp.work.detail("mix", 2).unwrap();
        assert_eq!(d1["split"], d2["split"]);
        assert_eq!(d1["book_split"], "mixed");

        // 手动按句指定：句 0 -> train，句 1 -> blind_test（同书），并加入一本同句重复的训练集书与一本跨作者盲测书
        tmp.work.set_sample_split("mix", 1, Some("train")).unwrap();
        assert_eq!(tmp.work.detail("mix", 2).unwrap()["split"], "train");
        tmp.work.set_sample_split("mix", 3, Some("blind_test")).unwrap();
        tmp.work.set_sample_split("mix", 4, Some("calibration")).unwrap();
        tmp.work.set_sample_split("mix", 5, Some("train")).unwrap();

        for id in [1i64, 2, 3, 4, 5] {
            tmp.work.review("mix", id, "confirmed", Some("loc".into()), None, "").unwrap();
        }
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET origin='random' WHERE id IN (1,2,3,4,5)", []).unwrap();
        }

        // 另一本训练集书籍包含与 blind_test 相同的句子「森で鳥が鳴く。」以及独立句子「空で星が光る。」
        tmp.work.open("tr_dup", "森で鳥が鳴く。空で星が光る。").unwrap();
        tmp.work.register("tr_dup", "著者X", "随筆", "train").unwrap();
        seed_with_sentence("tr_dup", 10, 0, 1, "森で鳥が鳴く。", "dup_overlap");
        seed_with_sentence("tr_dup", 11, 1, 10, "空で星が光る。", "dup_clean");
        for id in [10i64, 11] {
            tmp.work.review("tr_dup", id, "confirmed", Some("means".into()), None, "").unwrap();
        }
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET origin='random' WHERE id IN (10,11)", []).unwrap();
        }

        // 跨作者盲测书籍
        tmp.work.open("bt_cross", "海で波が立つ。").unwrap();
        tmp.work.register("bt_cross", "著者Y", "随筆", "blind_test").unwrap();
        seed_with_sentence("bt_cross", 20, 0, 1, "海で波が立つ。", "bt_cross_1");
        tmp.work.review("bt_cross", 20, "confirmed", Some("loc".into()), None, "").unwrap();
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET origin='random' WHERE id=20", []).unwrap();
        }

        // overview 统计应检测出 1 条跨集重叠句
        let ov = tmp.work.overview().unwrap();
        assert_eq!(ov["summary"]["overlap_sentences"], 1);
        assert_eq!(ov["summary"]["eval_breakdown"]["blind_test"]["in_book"], 1);
        assert_eq!(ov["summary"]["eval_breakdown"]["blind_test"]["cross_author"], 1);

        // 导出：优先级 blind_test > calibration > train，重叠句「森で鳥が鳴く。」自动从 train 剔除
        let out = tmp.dir.join("out_disjoint");
        std::fs::create_dir_all(&out).unwrap();
        let stats = tmp.work.export_sets_with_options(&out, false, false, false).unwrap();
        assert_eq!(stats["overlap_dropped"]["train"], 1);
        assert_eq!(stats["blind_test"], 2);
        assert_eq!(stats["blind_test_scopes"]["in_book"], 1);
        assert_eq!(stats["blind_test_scopes"]["cross_author"], 1);
        assert_eq!(stats["train"], 4);

        let read_lines = |p: PathBuf| -> Vec<Value> {
            std::fs::read_to_string(p)
                .unwrap()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| serde_json::from_str::<Value>(l).unwrap())
                .collect()
        };
        let train_items = read_lines(out.join("train.jsonl"));
        let blind_items = read_lines(out.join("blind_test.jsonl"));
        let cal_items = read_lines(out.join("calibration.jsonl"));

        let sents_of = |items: &[Value]| -> std::collections::BTreeSet<String> {
            items
                .iter()
                .map(|v| v["sentence"]["sentence_text"].as_str().unwrap().trim().to_owned())
                .collect()
        };
        let tr_s = sents_of(&train_items);
        let bl_s = sents_of(&blind_items);
        let ca_s = sents_of(&cal_items);
        assert!(tr_s.is_disjoint(&bl_s));
        assert!(tr_s.is_disjoint(&ca_s));
        assert!(bl_s.is_disjoint(&ca_s));

        // 分别产出书中盲测与跨书盲测子集文件
        let bt_in_book = read_lines(out.join("blind_test_in_book.jsonl"));
        let bt_cross_book = read_lines(out.join("blind_test_cross_book.jsonl"));
        assert_eq!(bt_in_book.len(), 1);
        assert_eq!(bt_in_book[0]["eval_scope"], "in_book");
        assert_eq!(bt_cross_book.len(), 1);
        assert_eq!(bt_cross_book[0]["eval_scope"], "cross_author");
    }

    #[test]
    fn runtime_catalog_overlay_reflects_live_options_and_flags_option_missing_without_db_writes() {
        struct CatalogReset;
        impl Drop for CatalogReset {
            fn drop(&mut self) {
                let _ = readux_nlp::construction::reload_catalog_from_str(
                    readux_nlp::construction::CATALOG_SOURCE,
                );
            }
        }
        let _reset = CatalogReset;

        let base: Value = serde_json::from_str(readux_nlp::construction::CATALOG_SOURCE).unwrap();
        let make_catalog_with_rule = |candidates: &[&str], loc_label: &str, loc_gloss: &str| {
            let mut doc = base.clone();
            let mut display = serde_json::Map::new();
            for &c in candidates {
                if c == "loc" {
                    display.insert(c.into(), json!({"label": loc_label, "gloss": loc_gloss}));
                } else {
                    display.insert(c.into(), json!({"label": c, "gloss": format!("{c}_gloss")}));
                }
            }
            let mut synthetic = doc["relation_rules"].as_array().unwrap()[0].clone();
            synthetic["id"] = json!("rule.test.overlay");
            synthetic["entry_id"] = json!("で");
            synthetic["disambiguation_pool"] = json!({
                "default_tier": "fast_local",
                "default_sense_id": candidates[0],
                "candidate_pool": candidates,
                "hard_branches": [],
                "sense_display_map": display
            });
            doc["relation_rules"].as_array_mut().unwrap().push(synthetic);
            serde_json::to_string(&doc).unwrap()
        };

        readux_nlp::construction::reload_catalog_from_str(&make_catalog_with_rule(
            &["loc", "means"],
            "场所",
            "旧地点释义",
        ))
        .unwrap();

        let tmp = TempWorkspace::new("readux_ann_overlay");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        tmp.work.register("b1", "著者", "小説", "train").unwrap();
        let plan = tmp.work.plan("b1").unwrap();
        let v = version(&plan);
        {
            let db = tmp.work.db().unwrap();
            let sentence = make_sentence("家で本を読む。");
            let mut point = make_point("d_overlay", &["loc", "means"]);
            point.target = DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.test.overlay".into(),
                entry_id: "で".into(),
            };
            let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key("家で本を読む。"));
            db.execute(
                "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                 VALUES(?,?,?,?,?,?,?)",
                params!["b1", &v, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize, sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                 VALUES(1,'b1',?,0,0,1,'d_overlay','relation','で','で','家で本を読む。','rule.test.overlay','loc,means',?)",
                params![&v, sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT INTO sample_payloads(sample_id, point) VALUES(1, ?)",
                params![rmp_serde::to_vec_named(&point).unwrap()],
            )
            .unwrap();
        }
        tmp.work
            .review("b1", 1, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET origin='random' WHERE id=1", []).unwrap();
        }

        // 1) 修改词条文案与新增候选后，零 DB 写入即可读到最新 label/gloss/options，且 stale 仍为 0
        readux_nlp::construction::reload_catalog_from_str(&make_catalog_with_rule(
            &["loc", "means", "cause"],
            "空间场所",
            "新版释义",
        ))
        .unwrap();
        let updated_detail = tmp.work.detail("b1", 1).unwrap();
        assert_eq!(updated_detail["stale"], 0);
        assert_eq!(updated_detail["option_missing"], false);
        let opts = updated_detail["point"]["options"].as_array().unwrap();
        assert_eq!(opts.len(), 3);
        assert_eq!(opts[0]["label"], "空间场所");
        assert_eq!(opts[0]["gloss"], "新版释义");

        // 2) 若当前目录移除已选选项 loc，读时计算 option_missing=true，统计不丢失，导出严格拦截并报告
        readux_nlp::construction::reload_catalog_from_str(&make_catalog_with_rule(
            &["means", "cause"],
            "空间场所",
            "新版释义",
        ))
        .unwrap();
        let missing_detail = tmp.work.detail("b1", 1).unwrap();
        assert_eq!(missing_detail["option_missing"], true);
        assert_eq!(missing_detail["stale"], 0);
        let page = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
        assert_eq!(page["rows"][0]["option_missing"], true);

        let ov = tmp.work.overview().unwrap();
        assert_eq!(ov["books"][0]["confirmed"], 1);

        let export_dir = tmp.dir.join("out");
        std::fs::create_dir_all(&export_dir).unwrap();
        let exp = tmp.work.export_sets(&export_dir, false, false).unwrap();
        assert_eq!(exp["train"], 0);
        assert_eq!(exp["skipped"]["option_missing"], 1);

        // 3) 若仅软分布 scores 中包含已下线选项，列表行与详情均应一致标出 option_missing=true
        readux_nlp::construction::reload_catalog_from_str(&make_catalog_with_rule(
            &["loc", "means", "cause"],
            "空间场所",
            "新版释义",
        ))
        .unwrap();
        let mut dist = BTreeMap::new();
        dist.insert("means".to_string(), 0.7);
        dist.insert("cause".to_string(), 0.3);
        tmp.work
            .review("b1", 1, "confirmed", Some("means".into()), Some(dist), "")
            .unwrap();
        readux_nlp::construction::reload_catalog_from_str(&make_catalog_with_rule(
            &["loc", "means"],
            "空间场所",
            "新版释义",
        ))
        .unwrap();
        let dist_detail = tmp.work.detail("b1", 1).unwrap();
        assert_eq!(dist_detail["option_missing"], true);
        let dist_page = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
        assert_eq!(dist_page["rows"][0]["option_missing"], true);

        // 4) 点击任意新选项即可直接覆写恢复
        let fixed = tmp
            .work
            .review("b1", 1, "confirmed", Some("means".into()), None, "")
            .unwrap();
        assert_eq!(fixed["option_missing"], false);
    }

    #[test]
    fn persist_unit_decisions_archives_unmatched_pending_and_supports_manual_archive() {
        let tmp = TempWorkspace::new("readux_ann_archive_unmatched");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d_pending");
        seed_sample_at(&tmp.work, "b1", 2, 3, "d_confirmed");
        tmp.work
            .review("b1", 2, "confirmed", Some("loc".into()), None, "")
            .unwrap();

        let empty_artifact = readux_nlp::disambiguation::DisambiguationArtifact {
            schema: "test".into(),
            sentences: vec![readux_nlp::disambiguation::SentenceInput {
                logical_sentence_idx: 0,
                sentence_text: "家で本を読む。".into(),
                prev_sentence: None,
                next_sentence: None,
                previous_tokens: Vec::new(),
                morpheme_start: 0,
                pred_absent: false,
                nested_coordination: false,
                tokens: Vec::new(),
            }],
            decisions: Vec::new(),
        };
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        let v = version(&tmp.work.plan("b1").unwrap());
        Workspace::persist_unit_decisions(
            &tx,
            "b1",
            &v,
            0,
            0,
            [0, 7],
            "家で本を読む。",
            &empty_artifact,
            &[0],
        )
        .unwrap();
        tx.commit().unwrap();
        drop(db);

        // 未标注样本未再次命中时直接物理清理，不堆积垃圾归档行；已标注样本标 stale=2 并支持手动归档
        assert!(tmp.work.detail("b1", 1).is_err());
        assert_eq!(
            tmp.work
                .db()
                .unwrap()
                .query_row("SELECT count(*) FROM samples WHERE id=1", [], |r| r.get::<_, usize>(0))
                .unwrap(),
            0
        );
        let d2 = tmp.work.detail("b1", 2).unwrap();
        assert_eq!(d2["stale"], 2);
        let archived = tmp
            .work
            .review("b1", 2, "archived", None, None, "")
            .unwrap();
        assert_eq!(archived["archived"], true);
        assert!(tmp.work.detail("b1", 2).is_err());
    }

    #[test]
    fn v2_to_v3_migration_clears_legacy_stale_1_3_and_drops_sync_tables() {
        let tmp = TempWorkspace::new("readux_ann_v2_v3_mig");
        let text = "家で本を読む。";
        let plan = DocumentPlan::new(Some("b1".into()), text, Default::default());
        let cur_v = version(&plan);
        {
            let db = tmp.work.db().unwrap();
            create_fresh_schema(&db).unwrap();
            db.execute_batch(
                "ALTER TABLE samples ADD COLUMN policy INTEGER;
                 CREATE TABLE IF NOT EXISTS rule_cache (id TEXT PRIMARY KEY, policy TEXT);
                 CREATE TABLE IF NOT EXISTS rule_shapes (id TEXT PRIMARY KEY, shape TEXT);",
            )
            .unwrap();
            db.pragma_update(None, "user_version", 2i64).unwrap();
        }
        tmp.work.open("b1", text).unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d_s1");
        seed_sample_at(&tmp.work, "b1", 2, 2, "d_s2");
        seed_sample_at(&tmp.work, "b1", 3, 3, "d_s3");
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET stale=1 WHERE id=1", []).unwrap();
            db.execute("UPDATE samples SET stale=2 WHERE id=2", []).unwrap();
            db.execute("UPDATE samples SET stale=3 WHERE id=3", []).unwrap();
            db.pragma_update(None, "user_version", 2i64).unwrap();
        }

        // 重建 Workspace 以触发 v2 -> v3 升级
        let work_v3 = Workspace::new(tmp.dir.join("annotations.sqlite"));
        let reopened = work_v3.open("b1", text).unwrap();
        assert_eq!(reopened["page"]["total"], 3);
        assert_eq!(work_v3.detail("b1", 1).unwrap()["stale"], 0);
        assert_eq!(work_v3.detail("b1", 2).unwrap()["stale"], 2);
        assert_eq!(work_v3.detail("b1", 2).unwrap()["unmatched"], true);
        assert_eq!(work_v3.detail("b1", 3).unwrap()["stale"], 0);

        let db = work_v3.db().unwrap();
        let ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        let has_rule_cache: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='rule_cache')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!has_rule_cache);
        let has_policy: bool = db
            .prepare("PRAGMA table_info(samples)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .any(|name| name.as_deref() == Ok("policy"));
        assert!(!has_policy);
        let _ = cur_v;
    }

    #[test]
    fn keep_unmatched_and_prediction_rules_work_without_stale_3_blocking() {
        let tmp = TempWorkspace::new("readux_ann_stale_relax");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d1");
        seed_sample_at(&tmp.work, "b1", 2, 2, "d2");
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET stale=2 WHERE id=2", []).unwrap();
        }

        // 1) 未命中样本 (stale=2) 禁止写入模型建议，正常样本允许
        let pred = tmp
            .work
            .record_prediction("b1", 1, "loc", "依据", "m1", Some(0.9), 1, false)
            .unwrap();
        assert_eq!(pred["status"], "review");
        assert!(tmp
            .work
            .record_prediction("b1", 2, "loc", "依据", "m1", Some(0.9), 1, false)
            .is_err());

        // 2) keep_unmatched 可将未命中标记清除以保留人工标注
        let kept = tmp
            .work
            .review("b1", 2, "keep_unmatched", None, None, "")
            .unwrap();
        assert_eq!(kept["stale"], 0);
        assert_eq!(kept["unmatched"], false);
    }

    #[test]
    fn v1_to_v2_migration_splits_payloads_cleans_dead_archived_and_computes_hashes() {
        let tmp = TempWorkspace::new("readux_ann_v1_v2_mig");
        let text = "家で本を読む。森で鳥が鳴く。";
        let plan = DocumentPlan::new(Some("b1".into()), text, Default::default());
        let cur_v = version(&plan);

        {
            let db = tmp.work.db().unwrap();
            db.execute_batch(
                "CREATE TABLE units (
                    book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
                 CREATE TABLE contexts (
                    book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                    PRIMARY KEY(book,version,unit,sentence));
                 CREATE TABLE samples (
                    id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                    offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                    status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
                    archived INTEGER DEFAULT 0, UNIQUE(book,version,offset,decision_id));",
            )
            .unwrap();

            // 1) 活跃样本 2 条（1 已确认、1 待标注）
            insert_versioned_sample(&db, 1, "b1", &cur_v, 1, "active_1", &["loc", "means"], "confirmed", Some("loc"), None, "保留");
            insert_versioned_sample(&db, 2, "b1", &cur_v, 10, "active_2", &["loc", "means"], "pending", None, None, "");
            // 2) 曾编辑过的归档样本 1 条（必须保留）
            insert_versioned_sample(&db, 3, "b1", &cur_v, 2, "arch_edited", &["loc", "means"], "confirmed", Some("means"), None, "历史记录");
            db.execute("UPDATE samples SET archived=1 WHERE id=3", []).unwrap();
            // 3) 未触碰的死归档 pending 行 5 条（应被物理删除）
            for i in 0..5 {
                let sid = 10 + i;
                insert_versioned_sample(&db, sid, "b1", &cur_v, 20 + i as usize, &format!("dead_{i}"), &["loc", "means"], "pending", None, None, "");
                db.execute("UPDATE samples SET archived=1 WHERE id=?", [sid]).unwrap();
            }
            // 4) 孤立死 context 1 条（应被清理）
            db.execute(
                "INSERT INTO contexts VALUES('b1', 'dead_ctx_ver', 9, 0, ?, 0)",
                [rmp_serde::to_vec_named(&make_sentence("孤立句子。")).unwrap()],
            )
            .unwrap();
        }

        let opened = tmp.work.open("b1", text).unwrap();
        assert_eq!(opened["page"]["total"], 2);
        assert_eq!(opened["page"]["rows"].as_array().unwrap().len(), 2);
        assert_eq!(opened["page"]["details"].as_array().unwrap().len(), 2);

        // 验证备份文件已生成
        assert!(tmp.dir.join("annotations.sqlite.v1.bak").is_file());

        let db = tmp.work.db().unwrap();
        let user_ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(user_ver, SCHEMA_VERSION);

        // 验证死归档行被删除，已编辑归档行与活跃行共 3 条完整保留且冷负载落入 sample_payloads
        let total_samples: usize = db.query_row("SELECT count(*) FROM samples", [], |r| r.get(0)).unwrap();
        let total_payloads: usize = db.query_row("SELECT count(*) FROM sample_payloads", [], |r| r.get(0)).unwrap();
        let archived_kept: usize = db.query_row("SELECT count(*) FROM samples WHERE archived=1", [], |r| r.get(0)).unwrap();
        let dead_ctx: usize = db.query_row("SELECT count(*) FROM contexts WHERE version='dead_ctx_ver'", [], |r| r.get(0)).unwrap();
        let zero_hash: usize = db.query_row("SELECT count(*) FROM samples WHERE sentence_hash=0", [], |r| r.get(0)).unwrap();
        assert_eq!(total_samples, 3);
        assert_eq!(total_payloads, 3);
        assert_eq!(archived_kept, 1);
        assert_eq!(dead_ctx, 0);
        assert_eq!(zero_hash, 0);
    }

    #[test]
    fn query_page_paginates_filters_and_sorts_deterministically() {
        let tmp = TempWorkspace::new("readux_ann_query_page");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        for i in 1..=95i64 {
            seed_sample_at(&tmp.work, "b1", i, i as usize, &format!("d_{i}"));
        }
        tmp.work.review("b1", 5, "confirmed", Some("loc".into()), None, "").unwrap();
        tmp.work.review("b1", 10, "doubt", None, None, "疑问").unwrap();

        let p0 = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
        let p1 = tmp.work.query_page("b1", &PageQuery { page: 1, ..Default::default() }).unwrap();
        let p2 = tmp.work.query_page("b1", &PageQuery { page: 2, ..Default::default() }).unwrap();
        assert_eq!(p0["total"], 95);
        assert_eq!(p0["rows"].as_array().unwrap().len(), 40);
        assert_eq!(p0["details"].as_array().unwrap().len(), 40);
        assert_eq!(p1["rows"].as_array().unwrap().len(), 40);
        assert_eq!(p2["rows"].as_array().unwrap().len(), 15);
        assert_eq!(p0["facets"]["status_counts"]["confirmed"], 1);
        assert_eq!(p0["facets"]["status_counts"]["doubt"], 1);
        assert_eq!(p0["facets"]["status_counts"]["pending"], 93);

        // 随机分页稳定性：同种子跨 3 页覆盖全部 95 个 ID 且无重复
        let mut seen = std::collections::BTreeSet::new();
        for pg in 0..3 {
            let res = tmp.work.query_page(
                "b1",
                &PageQuery {
                    sort_mode: "random".into(),
                    random_seed: 42,
                    page: pg,
                    include_details: false,
                    ..Default::default()
                },
            ).unwrap();
            for r in res["rows"].as_array().unwrap() {
                seen.insert(r["id"].as_i64().unwrap());
            }
        }
        assert_eq!(seen.len(), 95);

        // 状态筛选
        let confirmed_only = tmp.work.query_page(
            "b1",
            &PageQuery { status: "confirmed".into(), ..Default::default() },
        ).unwrap();
        assert_eq!(confirmed_only["total"], 1);
        assert_eq!(confirmed_only["rows"][0]["id"], 5);
    }

    #[test]
    fn open_plan_tolerates_book_edit_and_reanchor_migrates_edited_samples() {
        let tmp = TempWorkspace::new("readux_ann_reanchor");
        let old_text = "前置き。家で本を読む。消える段落で食べる。";
        tmp.work.open("b1", old_text).unwrap();

        let seed_sentence = |id: i64, sent_text: &str, sent_origin: usize, target_start: usize, surface: &str| {
            let v = version(&tmp.work.plan("b1").unwrap());
            let mut sent_input = SentenceInput {
                logical_sentence_idx: 0,
                sentence_text: sent_text.to_owned(),
                prev_sentence: None,
                next_sentence: None,
                previous_tokens: Vec::new(),
                morpheme_start: 0,
                tokens: Vec::new(),
                pred_absent: false,
                nested_coordination: false,
            };
            sent_input.sentence_text = sent_text.to_owned();
            let sent_blob = rmp_serde::to_vec_named(&sent_input).unwrap();
            let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(sent_text));
            let surf_len = surface.chars().count();
            let point = DecisionPoint {
                decision_id: format!("d_{id}"),
                target: DecisionTarget::L9Relation {
                    relation_id: "r1".into(),
                    l7_ref_id: "l1".into(),
                    rule_id: "rule.de".into(),
                    entry_id: "で".into(),
                },
                kind: DecisionKind::SelectSense,
                initial_tier: DecisionTier::FastLocal,
                logical_sentence_idx: 0,
                dep_morpheme_range: [1, 2],
                head_morpheme_range: Some([4, 5]),
                target_char_range: [target_start, target_start + surf_len],
                head_char_range: Some([4, 6]),
                candidate_heads: Vec::new(),
                quote_depth: 0,
                options: vec![
                    DecisionOption {
                        option_id: "loc".into(),
                        global_slot_key: None,
                        label: "场所".into(),
                        gloss: "动作发生地点".into(),
                        is_fallback: true,
                    },
                    DecisionOption {
                        option_id: "means".into(),
                        global_slot_key: None,
                        label: "手段".into(),
                        gloss: "工具方法".into(),
                        is_fallback: false,
                    },
                ],
            };
            let point_blob = rmp_serde::to_vec_named(&point).unwrap();
            tmp.work.with_write_db(|db| {
                db.execute(
                    "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                     VALUES('b1', ?, 0, ?, ?, 0, ?)",
                    params![v, id as usize, sent_blob, sent_hash],
                )?;
                db.execute(
                    "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                     VALUES(?1,'b1',?2,0,?3,?4,?5,'attachment','np_to_vp',?6,'','r1','loc,mod',?7)",
                    params![id, v, id as usize, target_start, format!("d_{id}"), surface, sent_hash],
                )?;
                db.execute(
                    "INSERT INTO sample_payloads(sample_id,point) VALUES(?1,?2)",
                    params![id, point_blob],
                )?;
                Ok(())
            }).unwrap();
            let _ = sent_origin;
        };

        // id=1: 人工确认，目标句为 "家で本を読む。" (offset=5, "で")
        seed_sentence(1, "家で本を読む。", 0, 5, "で");
        tmp.work.review("b1", 1, "confirmed", Some("loc".into()), None, "已确认").unwrap();
        // id=2: 人工疑问，目标句将从正文中被删掉 -> 重锚后应保留并标记 stale=2
        seed_sentence(2, "消える段落で食べる。", 0, 16, "で");
        tmp.work.review("b1", 2, "doubt", None, None, "待确认").unwrap();
        // id=3: 未编辑机器 pending 槽位 -> 重锚后应被物理删除
        seed_sentence(3, "前置き。", 0, 1, "置");

        // 修改正文：在开头插入新段，并顺手修改空格/标点（未改 "家で本を読む。"，删除了 "消える段落で食べる。"）
        let new_text = "冒頭に追加した新しい段落です。\n\n前置き。家で　本を読む。";
        let opened = tmp.work.open("b1", new_text).unwrap();
        assert_eq!(opened["book_version_status"]["stale"], true);
        assert_eq!(opened["book_version_status"]["legacy_samples"], 3);
        assert_eq!(opened["book_version_status"]["legacy_edited"], 2);
        // 未重锚前仍能浏览和读取旧版标注列表与详情
        assert_eq!(opened["page"]["total"], 3);
        assert!(tmp.work.detail("b1", 1).is_ok());

        // 执行重锚
        let res = tmp.work.reanchor("b1", None).unwrap();
        assert_eq!(res["migrated"], 1);
        assert_eq!(res["unmatched"], 1);
        assert_eq!(res["deleted_pending"], 1);

        // 重锚后再次打开最新版应不再提示 stale，且仅保留 2 条人工样本
        let reopened = tmp.work.open("b1", new_text).unwrap();
        assert_eq!(reopened["book_version_status"]["stale"], false);
        assert_eq!(reopened["page"]["total"], 2);

        let d1 = tmp.work.detail("b1", 1).unwrap();
        let expected_offset = new_text.chars().collect::<Vec<_>>().windows(1).enumerate()
            .find(|(idx, _)| new_text.chars().skip(*idx).take(4).collect::<String>() == "で　本を")
            .unwrap().0;
        assert_eq!(d1["offset"], expected_offset);
        assert_eq!(d1["stale"], 0);
        assert_eq!(d1["status"], "confirmed");

        let d2 = tmp.work.detail("b1", 2).unwrap();
        assert_eq!(d2["stale"], 2);
        assert_eq!(d2["unmatched"], true);
        assert_eq!(d2["status"], "doubt");
    }

    #[test]
    fn extract_batch_and_targeted_refresh_enforce_reanchor_and_run_units() {
        let tmp = TempWorkspace::new("readux_ann_batch");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d_1");
        tmp.work.review("b1", 1, "confirmed", Some("loc".into()), None, "").unwrap();

        // 若正文发生改动但未重锚，定向刷新应明确拦截提示重锚
        tmp.work.open("b1", "追記。\n家で本を読む。").unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let service = AnalysisService::new(crate::analysis::ResourcePaths::development(root));
        let blocked = tmp.work.refresh_units_targeted(&service, "b1", "", "", None, |_, _, _| {});
        assert!(blocked.is_err());

        // 重锚并准备可实际分析时验证 extract_batch / refresh_units_targeted / cancel_batch
        tmp.work.reanchor("b1", None).unwrap();
        tmp.work.cancel_batch();
        // 目标为空时也应安全返回且重置取消状态
        let noop = tmp
            .work
            .refresh_units_targeted(&service, "b1", "", "not_existing_cat", None, |_, _, _| {})
            .unwrap();
        assert_eq!(noop["refreshed_units"], 0);
        assert_eq!(noop["target_units"], 0);
    }

    #[test]
    fn open_plan_syncs_corpus_version_on_legacy_fallback_and_reanchor_guards_duplicates() {
        let tmp = TempWorkspace::new("readux_ann_reanchor_dedup");
        let old_text = "家で本を読む。家で本を読む。";
        tmp.work.open("b1", old_text).unwrap();
        let old_v = version(&tmp.work.plan("b1").unwrap());

        for (id, offset) in [(1i64, 1usize), (2i64, 8usize)] {
            let sent = make_sentence("家で本を読む。");
            let mut point = make_point("dup_decision", &["loc", "means"]);
            point.target_char_range = [1, 2];
            let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key("家で本を読む。"));
            tmp.work
                .with_write_db(|db| {
                    db.execute(
                        "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                         VALUES('b1',?,0,?,?,0,?)",
                        params![old_v, id as usize, rmp_serde::to_vec_named(&sent)?, sent_hash],
                    )?;
                    db.execute(
                        "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                         VALUES(?1,'b1',?2,0,?3,?4,'dup_decision','attachment','np_to_vp','で','家で本を読む。','r1','loc,means',?5)",
                        params![id, old_v, id as usize, offset, sent_hash],
                    )?;
                    db.execute(
                        "INSERT INTO sample_payloads(sample_id,point) VALUES(?1,?2)",
                        params![id, rmp_serde::to_vec_named(&point)?],
                    )?;
                    Ok(())
                })
                .unwrap();
            tmp.work
                .review("b1", id, "confirmed", Some("loc".into()), None, "")
                .unwrap();
        }

        // 模拟 corpus 曾记录为新版，但新版尚无样本时的旧版回退打开
        let new_text = "家で本を読む。";
        let new_v = readux_nlp::external::text_digest(new_text);
        tmp.work
            .with_write_db(|db| {
                db.execute("UPDATE corpus SET version=?1 WHERE book='b1'", [&new_v])?;
                Ok(())
            })
            .unwrap();
        let opened = tmp.work.open("b1", new_text).unwrap();
        assert_eq!(opened["book_version_status"]["stale"], true);
        assert!(tmp.work.detail("b1", 1).is_ok());

        // 两句合并为一句后重锚，重复的 (offset, decision_id) 应自动归档去重而非冲突报错
        let reanchored = tmp.work.reanchor("b1", None).unwrap();
        assert_eq!(reanchored["migrated"], 1);
        let active_count: usize = tmp
            .work
            .db()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM samples WHERE book='b1' AND archived=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_count, 1);
    }

    #[test]
    fn v3_to_v4_migration_and_readonly_open_work() {
        let tmp = TempWorkspace::new("readux_ann_v3_v4_mig");
        let text = "家で本を読む。";
        tmp.work.open("b1", text).unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d_1");
        seed_sample_at(&tmp.work, "b1", 2, 3, "d_2");
        tmp.work
            .review("b1", 2, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET stale=2 WHERE id=2", []).unwrap();
            db.execute("DROP INDEX IF EXISTS idx_samples_unmatched", []).unwrap();
            db.pragma_update(None, "user_version", 3i64).unwrap();
        }

        let work_v4 = Workspace::new(tmp.dir.join("annotations.sqlite"));
        let opened = work_v4.open("b1", text).unwrap();
        assert_eq!(opened["page"]["total"], 2);
        assert_eq!(opened["facets"]["stale_unit_count"], 1);
        assert_eq!(opened["facets"]["unmatched_count"], 1);
        assert_eq!(opened["facets"]["status_counts"]["pending"], 1);
        assert_eq!(opened["facets"]["status_counts"]["confirmed"], 1);

        let db = work_v4.db().unwrap();
        let ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        let has_idx: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name='idx_samples_unmatched')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(has_idx);

        // 再次打开应走纯只读快路径且返回一致分页结果
        let reopened = work_v4.open("b1", text).unwrap();
        assert_eq!(reopened["page"]["total"], 2);
        assert_eq!(reopened["page"]["details"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn v4_to_v5_indexes_and_duplicate_suffix_units_cleanup_work() {
        let tmp = TempWorkspace::new("readux_ann_v4_v5_mig");
        let text = "家で本を読む。";
        tmp.work.open("b1", text).unwrap();
        let cur_v = version(&tmp.work.plan("b1").unwrap());
        {
            let db = tmp.work.db().unwrap();
            db.execute("INSERT OR IGNORE INTO units(book,version,unit) VALUES('b1',?,0)", [&cur_v])
                .unwrap();
            db.execute(
                "INSERT OR IGNORE INTO units(book,version,unit) VALUES('b1',?,0)",
                [format!("{cur_v}:old_cat")],
            )
            .unwrap();
            for idx in [
                "idx_samples_book_unit",
                "idx_samples_match",
                "idx_samples_ctx_ref",
                "idx_contexts_book_unit",
            ] {
                db.execute(&format!("DROP INDEX IF EXISTS {idx}"), []).unwrap();
            }
            db.pragma_update(None, "user_version", 4i64).unwrap();
        }

        let work_v5 = Workspace::new(tmp.dir.join("annotations.sqlite"));
        work_v5.open("b1", text).unwrap();

        let db = work_v5.db().unwrap();
        let ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        for idx in [
            "idx_samples_book_unit",
            "idx_samples_match",
            "idx_samples_ctx_ref",
            "idx_contexts_book_unit",
        ] {
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",
                    [idx],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(exists, "缺少索引 {idx}");
        }
        let leftover_suffix_units: i64 = db
            .query_row(
                "SELECT count(*) FROM units WHERE book='b1' AND instr(version, ':')>0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftover_suffix_units, 0);
    }
}
