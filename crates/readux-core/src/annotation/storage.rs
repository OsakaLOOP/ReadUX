//! SQLite 模式定义、历史版本迁移、连接与读写事务管理。
use super::*;

pub(super) const SCHEMA_VERSION: i64 = 5;

/// 与前端 `hashRowRank` 保持同分布的确定性行排序哈希，用于随机分页稳定性。
fn rand_rank(id: i64, seed: i64) -> i64 {
    let mut x = ((id as u32).wrapping_mul(0x9e37_79b1)) ^ (seed as u32);
    x = (x ^ (x >> 16)).wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2_ae35);
    (x ^ (x >> 16)) as i64
}

pub(super) fn register_sqlite_functions(db: &Connection) -> rusqlite::Result<()> {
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

pub(super) fn create_indexes_and_views(db: &Connection) -> Result<()> {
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

pub(super) fn ensure_schema(db: &mut Connection, path: &std::path::Path) -> Result<()> {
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
        action(db)
    }

    pub(super) fn with_read_db<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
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
    pub(super) fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        configure_wal_connection(&db, false)?;
        register_sqlite_functions(&db)?;
        Ok(db)
    }
}
