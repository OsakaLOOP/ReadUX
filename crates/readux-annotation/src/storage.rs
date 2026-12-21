//! SQLite 模式定义、历史版本迁移、连接与读写事务管理。
use super::*;

pub(super) const SCHEMA_VERSION: i64 = 15;
const SLOT_QUOTAS_TABLE: &str = "CREATE TABLE IF NOT EXISTS slot_quotas(
  category TEXT NOT NULL,
  sense TEXT NOT NULL,
  target INTEGER,
  min_floor INTEGER NOT NULL DEFAULT 0,
  synthetic_cap REAL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(category, sense)
);";

const EXAMPLES: &str = "CREATE TABLE IF NOT EXISTS rule_additions(
    sample_id INTEGER PRIMARY KEY REFERENCES samples(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS synthetic_examples(
    unit INTEGER PRIMARY KEY, batch INTEGER, method TEXT, model TEXT, original TEXT, sense TEXT
)";

const MODEL_TABLES: &str = "CREATE TABLE IF NOT EXISTS model_registry(
    model_sha256 TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    resolver_id TEXT NOT NULL,
    dir_path TEXT NOT NULL,
    registered_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS model_predictions(
    model_sha256 TEXT NOT NULL,
    sample_id INTEGER NOT NULL REFERENCES samples(id) ON DELETE CASCADE,
    pred_option TEXT NOT NULL,
    confidence REAL NOT NULL,
    second_option TEXT,
    margin REAL NOT NULL,
    scores_json TEXT NOT NULL,
    disagree_rule INTEGER NOT NULL DEFAULT 0,
    disagree_label INTEGER NOT NULL DEFAULT 0,
    inferred_at INTEGER NOT NULL,
    PRIMARY KEY(model_sha256, sample_id)
);
CREATE INDEX IF NOT EXISTS idx_mp_err
    ON model_predictions(model_sha256, disagree_label, confidence DESC);
CREATE INDEX IF NOT EXISTS idx_mp_margin
    ON model_predictions(model_sha256, margin ASC, sample_id);
CREATE INDEX IF NOT EXISTS idx_mp_sample
    ON model_predictions(sample_id);
CREATE TABLE IF NOT EXISTS error_audits(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    model_sha256 TEXT NOT NULL,
    sample_id INTEGER NOT NULL REFERENCES samples(id) ON DELETE CASCADE,
    pred_option TEXT NOT NULL,
    pred_confidence REAL NOT NULL,
    label_before TEXT,
    label_after TEXT,
    verdict TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    audited_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ea_model_sample
    ON error_audits(model_sha256, sample_id, audited_at DESC);
CREATE INDEX IF NOT EXISTS idx_ea_sample
    ON error_audits(sample_id, audited_at DESC);";

pub(super) fn fallback_option_of(point: &DecisionPoint) -> Option<String> {
    point.options.iter().find(|o| o.is_fallback).map(|o| o.option_id.clone())
}

pub(super) fn now_epoch_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 与前端 `hashRowRank` 保持同分布的确定性行排序哈希，用于随机分页稳定性。
fn rand_rank(id: i64, seed: i64) -> i64 {
    let mut x = ((id as u32).wrapping_mul(0x9e37_79b1)) ^ (seed as u32);
    x = (x ^ (x >> 16)).wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2_ae35);
    (x ^ (x >> 16)) as i64
}

pub(super) fn register_sqlite_functions(db: &Connection) -> rusqlite::Result<()> {
    // 跨书抽样会随机访问分散的句子和候选页，使用 SQLite 的只读页映射。
    db.pragma_update(None, "mmap_size", 2_147_483_648_i64)?;
    db.pragma_update(None, "cache_size", -65536_i64)?;
    db.create_scalar_function("fallback_option", 1, rusqlite::functions::FunctionFlags::SQLITE_UTF8, |ctx| {
        let bytes: Vec<u8> = ctx.get(0)?;
        let mut point: DecisionPoint = rmp_serde::from_slice(&bytes)
            .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?;
        Workspace::overlay_point_from_catalog(&mut point);
        Ok(point.options.into_iter().find(|o| o.is_fallback).map(|o| o.option_id))
    })?;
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

pub(super) fn create_fresh_schema(db: &Connection) -> Result<()> {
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
            anchor_id TEXT NOT NULL DEFAULT '',
            analysis_sig TEXT,
            branch_id TEXT,
            suppressed_by TEXT,
            archive_reason TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0,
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
            fallback_option TEXT,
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
        CREATE TABLE IF NOT EXISTS workspace_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        ",
    )?;
    create_indexes_and_views(db)?;
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

pub(super) fn create_indexes_and_views(db: &Connection) -> Result<()> {
    db.execute_batch(EXAMPLES)?;
    db.execute_batch(MODEL_TABLES)?;
    db.execute_batch(SLOT_QUOTAS_TABLE)?;
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS chat_batches (
            id INTEGER PRIMARY KEY, category TEXT NOT NULL, revision INTEGER NOT NULL,
            model TEXT NOT NULL, items TEXT NOT NULL, remaining INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS corpus_periods (book TEXT PRIMARY KEY, period TEXT NOT NULL);
        DROP INDEX IF EXISTS sample_active_unique;
        CREATE UNIQUE INDEX IF NOT EXISTS sample_anchor_active_unique
            ON samples(book, version, unit, anchor_id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_book_order
            ON samples(book, version, offset, id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_book_filter
            ON samples(book, version, layer, category, status, offset, id) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_book_cat_unit
            ON samples(book, version, category, unit) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_training
            ON samples(category,status,book,version,origin,assisted,stale,split,layer,sentence_hash,note) WHERE archived=0;
        CREATE INDEX IF NOT EXISTS idx_samples_fallback
            ON samples(category,fallback_option,status) WHERE archived=0 AND fallback_option IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_samples_eval_sentence
            ON samples(sentence_hash,book,version,split) WHERE archived=0 AND (split IS NULL OR split IN ('calibration','blind_test'));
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
                   s.anchor_id, s.analysis_sig, s.branch_id, s.suppressed_by,
                   s.layer, s.category, s.surface, s.excerpt, s.status,
                   s.suggestion, s.reason, s.selected, s.scores, s.note,
                   s.context_version, s.origin, s.assisted, s.provenance,
                   s.model, s.confidence, s.rubric_version, s.stale, s.rule_id,
                   s.options, s.fallback_option, s.archived, s.sentence_hash,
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

fn backup_database_with_suffix(
    db: &Connection,
    path: &std::path::Path,
    suffix: &str,
) -> Result<()> {
    if path == std::path::Path::new(":memory:") {
        return Ok(());
    }
    let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
        return Ok(());
    };
    let backup_path = path.with_file_name(format!("{file_name}.{suffix}.bak"));
    if backup_path.exists() {
        return Ok(());
    }
    let mut dst = Connection::open(&backup_path)?;
    let backup = rusqlite::backup::Backup::new(db, &mut dst)?;
    backup.run_to_completion(512, std::time::Duration::ZERO, None)?;
    Ok(())
}

fn backup_v1_database(db: &Connection, path: &std::path::Path) -> Result<()> {
    backup_database_with_suffix(db, path, "v1")
}

/// 将 v2–v5 结构无损升级至 v6：新增稳定主键 anchor_id、分析指纹与写保护元数据表，并去重极端活跃碰撞。
fn migrate_to_v6(db: &mut Connection, path: &std::path::Path) -> Result<()> {
    let has_rows: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM samples)", [], |r| r.get(0))?;
    if has_rows {
        backup_database_with_suffix(db, path, "v5")?;
    }

    let tx = db.transaction()?;
    let existing_cols: std::collections::HashSet<String> = tx
        .prepare("PRAGMA table_info(samples)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<_>>()?;
    for (col, ddl) in [
        (
            "anchor_id",
            "ALTER TABLE samples ADD COLUMN anchor_id TEXT NOT NULL DEFAULT ''",
        ),
        (
            "analysis_sig",
            "ALTER TABLE samples ADD COLUMN analysis_sig TEXT",
        ),
        ("branch_id", "ALTER TABLE samples ADD COLUMN branch_id TEXT"),
        (
            "suppressed_by",
            "ALTER TABLE samples ADD COLUMN suppressed_by TEXT",
        ),
        (
            "archive_reason",
            "ALTER TABLE samples ADD COLUMN archive_reason TEXT",
        ),
        (
            "updated_at",
            "ALTER TABLE samples ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "fallback_option",
            "ALTER TABLE samples ADD COLUMN fallback_option TEXT",
        ),
    ] {
        if !existing_cols.contains(col) {
            tx.execute(ddl, [])?;
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspace_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );",
    )?;

    // 回填历史样本的稳定 anchor_id；先读出后批量更新，保留所有人工标注零丢失。
    let rows_to_backfill: Vec<(
        i64,
        String,
        String,
        usize,
        String,
        String,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<usize>,
        bool,
        i64,
        usize,
    )> = {
        let mut stmt = tx.prepare(
            "SELECT s.id, s.book, s.version, s.offset, s.layer, s.category,
                    p.point, c.payload, c.origin,
                    (s.status!='pending' OR s.selected IS NOT NULL OR s.suggestion IS NOT NULL
                     OR s.scores IS NOT NULL OR coalesce(s.note,'')!='' OR s.reason IS NOT NULL) AS edited,
                    s.archived, s.unit
             FROM samples s
             LEFT JOIN sample_payloads p ON p.sample_id = s.id
             LEFT JOIN contexts c
               ON c.book = s.book
              AND c.version = coalesce(s.context_version, s.version)
              AND c.unit = s.unit
              AND c.sentence = s.sentence
             WHERE coalesce(s.anchor_id, '') = ''
             ORDER BY edited DESC, s.id DESC",
        )?;
        let collected = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        collected
    };

    let mut seen_active: std::collections::HashSet<(String, String, String, usize)> =
        std::collections::HashSet::new();
    {
        let mut existing_stmt = tx.prepare(
            "SELECT book, version, anchor_id, unit FROM samples WHERE archived=0 AND coalesce(anchor_id,'')!=''",
        )?;
        for row in existing_stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, usize>(3)?,
            ))
        })? {
            seen_active.insert(row?);
        }
    }

    let now = now_epoch_secs();
    {
        let mut upd_anchor = tx.prepare(
            "UPDATE samples SET anchor_id=?1, updated_at=CASE WHEN updated_at=0 THEN ?2 ELSE updated_at END WHERE id=?3",
        )?;
        let mut upd_dedup = tx.prepare(
            "UPDATE samples SET anchor_id=?1, archived=1, stale=0, archive_reason='migration_dedup', updated_at=?2 WHERE id=?3",
        )?;
        for (
            id,
            book,
            ver,
            offset,
            layer,
            category,
            pt_blob,
            ctx_blob,
            ctx_origin,
            _edited,
            archived,
            unit,
        ) in rows_to_backfill
        {
            let computed = match (pt_blob.as_deref(), ctx_blob.as_deref(), ctx_origin) {
                (Some(pb), Some(cb), Some(origin)) => {
                    match (
                        rmp_serde::from_slice::<DecisionPoint>(pb),
                        rmp_serde::from_slice::<SentenceInput>(cb),
                    ) {
                        (Ok(pt), Ok(sent)) => {
                            if !pt.anchor_id.is_empty() {
                                pt.anchor_id
                            } else {
                                let sent_start = if sent.sentence_char_start > 0 {
                                    sent.sentence_char_start
                                } else {
                                    origin
                                };
                                readux_nlp::disambiguation::compute_anchor_id(
                                    &sent.sentence_text,
                                    sent_start,
                                    pt.target_char_range,
                                    &layer,
                                    &category,
                                )
                            }
                        }
                        _ => format!("legacy:{offset}:{layer}:{category}:{id}"),
                    }
                }
                _ => format!("legacy:{offset}:{layer}:{category}:{id}"),
            };

            if archived == 0 {
                let key = (book, ver, computed.clone(), unit);
                if seen_active.insert(key) {
                    upd_anchor.execute(params![computed, now, id])?;
                } else {
                    // 已按 edited DESC, id DESC 排序，较早/未编辑的重复副本安全归档。
                    upd_dedup.execute(params![computed, now, id])?;
                }
            } else {
                upd_anchor.execute(params![computed, now, id])?;
            }
        }
    }

    create_indexes_and_views(&tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

pub(super) fn check_write_protection(
    db: &Connection,
    allow_older: bool,
) -> Result<WriteProtectionStatus> {
    use rusqlite::OptionalExtension;
    if allow_older {
        return Ok(WriteProtectionStatus::Writable);
    }
    let has_meta: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='workspace_meta')",
        [],
        |r| r.get(0),
    )?;
    if !has_meta {
        return Ok(WriteProtectionStatus::Writable);
    }
    let db_gen: u64 = db
        .query_row(
            "SELECT value FROM workspace_meta WHERE key='catalog_generated_at'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let cur_gen = readux_construction::construction::catalog_generated_at();
    if db_gen > 0 && cur_gen > 0 && cur_gen < db_gen {
        let db_rev: Option<String> = db
            .query_row(
                "SELECT value FROM workspace_meta WHERE key='catalog_revision'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let last_repo: Option<String> = db
            .query_row(
                "SELECT value FROM workspace_meta WHERE key='last_writer_repo'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        return Ok(WriteProtectionStatus::ReadOnlyProtected {
            db_catalog_generated_at: db_gen,
            current_catalog_generated_at: cur_gen,
            db_catalog_revision: db_rev,
            last_writer_repo: last_repo,
            reason: format!(
                "当前进程规则目录版本（{cur_gen}）低于数据库记录版本（{db_gen}），已进入只读保护模式以防止旧分支回写覆盖"
            ),
        });
    }
    Ok(WriteProtectionStatus::Writable)
}

pub(super) fn record_workspace_meta(tx: &Connection) -> Result<()> {
    use rusqlite::OptionalExtension;
    let cur_gen = readux_construction::construction::catalog_generated_at();
    let db_gen: u64 = tx
        .query_row(
            "SELECT value FROM workspace_meta WHERE key='catalog_generated_at'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if cur_gen < db_gen && db_gen > 0 {
        return Ok(());
    }
    let now = now_epoch_secs();
    let rev = readux_construction::construction::catalog_revision();
    let repo = std::env::var("READUX_REPO_ROOT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").to_owned());
    let mut stmt = tx.prepare_cached(
        "INSERT INTO workspace_meta(key, value, updated_at) VALUES(?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
    )?;
    if cur_gen > 0 {
        stmt.execute(params!["catalog_generated_at", cur_gen.to_string(), now])?;
    }
    stmt.execute(params!["catalog_revision", rev, now])?;
    stmt.execute(params!["last_writer_repo", repo, now])?;
    stmt.execute(params![
        "last_writer_schema_version",
        SCHEMA_VERSION.to_string(),
        now
    ])?;
    Ok(())
}

pub(super) fn ensure_schema(db: &mut Connection, path: &std::path::Path) -> Result<()> {
    let user_ver: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if user_ver == SCHEMA_VERSION {
        return Ok(());
    }
    if matches!(user_ver, 11 | 12 | 13 | 14) {
        let tx = db.transaction()?;
        tx.execute_batch(EXAMPLES)?;
        tx.execute_batch(MODEL_TABLES)?;
        tx.execute_batch(SLOT_QUOTAS_TABLE)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        return Ok(());
    }

    if matches!(user_ver, 6 | 7 | 8 | 9 | 10) {
        // 同一句可在书中多次出现，标注位置在各段内独立编号；v10 物化 fallback_option 列消除查询期 BLOB 反序列化。
        let tx = db.transaction()?;
        let has_fallback: bool = tx
            .prepare("PRAGMA table_info(samples)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .any(|name| name.as_deref() == Ok("fallback_option"));
        if !has_fallback {
            tx.execute("ALTER TABLE samples ADD COLUMN fallback_option TEXT", [])?;
        }
        if user_ver < 10 {
            let mut sel = tx.prepare(
                "SELECT s.id, p.point FROM samples s
                 JOIN sample_payloads p ON p.sample_id = s.id
                 WHERE s.archived=0 AND s.fallback_option IS NULL",
            )?;
            let pairs = sel
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(sel);
            let mut upd = tx.prepare("UPDATE samples SET fallback_option=?1 WHERE id=?2")?;
            for (id, blob) in pairs {
                if let Ok(mut pt) = rmp_serde::from_slice::<DecisionPoint>(&blob) {
                    Workspace::overlay_point_from_catalog(&mut pt);
                    if let Some(fb) = fallback_option_of(&pt) {
                        upd.execute(params![fb, id])?;
                    }
                }
            }
        }
        if user_ver < 11 {
            // 取消独立「待审校」流程：将历史 status='review' 样本直接固定为 confirmed，保留 origin/provenance/model 溯源。
            tx.execute(
                "UPDATE samples
                 SET selected = coalesce(selected, suggestion),
                     status = CASE WHEN coalesce(selected, suggestion) IS NOT NULL THEN 'confirmed' ELSE 'pending' END,
                     stale = CASE WHEN coalesce(selected, suggestion) IS NOT NULL THEN 0 ELSE stale END
                 WHERE status = 'review'",
                [],
            )?;
        }
        tx.execute_batch("DROP INDEX IF EXISTS sample_anchor_active_unique;")?;
        create_indexes_and_views(&tx)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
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

    // v5 -> v6：直接执行无损增量升级。
    if user_ver == 5 {
        return migrate_to_v6(db, path);
    }

    // v3/v4 -> v6：先补齐索引再执行 v6 升级。
    if user_ver == 3 || user_ver == 4 {
        return migrate_to_v6(db, path);
    }

    // v2 -> v6：清理历史 stale=1/3 与冗余 policy 列后再升级 v6。
    if user_ver == 2 {
        {
            let tx = db.transaction()?;
            tx.execute("UPDATE samples SET stale=0 WHERE stale IN (1, 3)", [])?;
            let has_policy: bool = tx
                .prepare("PRAGMA table_info(samples)")?
                .query_map([], |r| r.get::<_, String>(1))?
                .any(|name| name.as_deref() == Ok("policy"));
            if has_policy {
                tx.execute("ALTER TABLE samples DROP COLUMN policy", [])?;
            }
            tx.commit()?;
        }
        return migrate_to_v6(db, path);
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
                Ok(sent) => {
                    dataset::hash_sentence_64(&dataset::normalize_sentence_key(&sent.sentence_text))
                }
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
            anchor_id TEXT NOT NULL DEFAULT '',
            analysis_sig TEXT,
            branch_id TEXT,
            suppressed_by TEXT,
            archive_reason TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0,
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

    tx.pragma_update(None, "user_version", 5)?;
    tx.commit()?;

    migrate_to_v6(db, path)?;

    if has_rows {
        let _ = db.execute_batch("VACUUM; PRAGMA optimize;");
    }
    Ok(())
}

pub(super) fn rule_id(point: &DecisionPoint) -> Option<&str> {
    match &point.target {
        DecisionTarget::L9Construction { rule_id, .. }
        | DecisionTarget::L9Relation { rule_id, .. }
        | DecisionTarget::L9MorphologyGroup { rule_id, .. } => Some(rule_id),
        _ => None,
    }
}

pub(super) fn options(point: &DecisionPoint) -> String {
    point
        .options
        .iter()
        .map(|o| o.option_id.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

// 仅在检测到旧版 `{v}:<catalog>` 后缀数据时执行目录版本对齐迁移。
pub(super) fn migrate_catalog_suffix_if_needed(
    tx: &Connection,
    book: &str,
    v: &str,
) -> Result<usize> {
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
                params![
                    book,
                    v,
                    offset,
                    layer,
                    category,
                    surface,
                    old_version,
                    decision
                ],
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
    pub(super) fn ensure_schema_once(&self, db: &mut Connection) -> Result<()> {
        let mut ready = self.schema_ready.lock().unwrap();
        if !*ready {
            ensure_schema(db, &self.path)?;
            *ready = true;
        }
        Ok(())
    }

    pub(super) fn with_write_db<T>(
        &self,
        action: impl FnOnce(&mut Connection) -> Result<T>,
    ) -> Result<T> {
        let mut guard = self.write_conn.lock().unwrap();
        if guard.is_none() {
            let conn = Connection::open(&self.path)?;
            configure_wal_connection(&conn, false)?;
            register_sqlite_functions(&conn)?;
            *guard = Some(conn);
        }
        let db = guard.as_mut().unwrap();
        self.ensure_schema_once(db)?;
        if let WriteProtectionStatus::ReadOnlyProtected { reason, .. } =
            check_write_protection(db, self.allow_older_catalog.load(Ordering::Relaxed))?
        {
            return Err(reason.into());
        }
        action(db)
    }

    pub(super) fn with_read_db<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        if !*self.schema_ready.lock().unwrap() {
            let mut guard = self.write_conn.lock().unwrap();
            if guard.is_none() {
                let conn = Connection::open(&self.path)?;
                configure_wal_connection(&conn, false)?;
                register_sqlite_functions(&conn)?;
                *guard = Some(conn);
            }
            let db = guard.as_mut().unwrap();
            self.ensure_schema_once(db)?;
        }
        if self.path == std::path::Path::new(":memory:") {
            let mut guard = self.write_conn.lock().unwrap();
            let db = guard.as_mut().unwrap();
            return action(db);
        }
        let conn = self
            .read_pool
            .checkout()
            .map_err(|e| std::io::Error::other(e))?;
        action(&conn)
    }

    #[cfg(test)]
    pub(super) fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        configure_wal_connection(&db, false)?;
        register_sqlite_functions(&db)?;
        Ok(db)
    }
}
