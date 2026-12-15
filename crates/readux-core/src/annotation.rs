//! 按书和正文版本保存消歧样本。相邻分析窗口只收录各自正文范围内起始的目标。
use crate::{analysis::AnalysisService, document_plan::DocumentPlan};
use readux_nlp::disambiguation::{DecisionPoint, DecisionTarget, SentenceInput};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{atomic::Ordering, Arc, Mutex},
};

mod dataset;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Workspace {
    path: PathBuf,
    plan: Mutex<Option<Arc<DocumentPlan>>>,
    recent_plans: Mutex<Vec<Arc<DocumentPlan>>>,
    schema_ready: Mutex<bool>,
}

fn version(plan: &DocumentPlan) -> String {
    plan.text_version.clone()
}

fn ensure_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS units (
            book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
        CREATE TABLE IF NOT EXISTS contexts (
            book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
            PRIMARY KEY(book,version,unit,sentence));
        CREATE TABLE IF NOT EXISTS samples (
            id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
            offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
            status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '');",
    )?;
    let columns = db
        .prepare("PRAGMA table_info(samples)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (name, decl) in [
        ("policy","INTEGER"), ("scores","TEXT"), ("context_version","TEXT"), ("origin","TEXT"),
        ("assisted","INTEGER DEFAULT 0"),
        ("provenance","TEXT"), ("model","TEXT"), ("confidence","REAL"),
        ("rubric_version","INTEGER"), ("stale","INTEGER DEFAULT 0"),
        ("rule_id","TEXT"), ("options","TEXT"), ("archived","INTEGER DEFAULT 0"),
        ("split","TEXT"),
    ] {
        if !columns.iter().any(|c| c == name) {
            db.execute(&format!("ALTER TABLE samples ADD COLUMN {name} {decl}"), [])?;
        }
    }
    // 兼容旧库表级 UNIQUE 约束：已归档行追加唯一后缀，新建或升级库均使用活跃行部分唯一索引。
    db.execute(
        "UPDATE samples
         SET decision_id = coalesce(decision_id, '') || '#archived:' || id
         WHERE archived = 1
           AND (decision_id IS NULL OR decision_id NOT LIKE '%#archived:' || id)",
        [],
    )?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS corpus(
           book TEXT PRIMARY KEY, version TEXT NOT NULL, author TEXT, genre TEXT, split TEXT);
         CREATE TABLE IF NOT EXISTS rule_cache(id TEXT PRIMARY KEY, policy TEXT);
         CREATE TABLE IF NOT EXISTS rule_shapes(id TEXT PRIMARY KEY, shape TEXT);
         CREATE UNIQUE INDEX IF NOT EXISTS sample_active_unique
           ON samples(book,version,offset,decision_id) WHERE archived=0;
         CREATE INDEX IF NOT EXISTS sample_rule ON samples(rule_id,policy);
         CREATE TABLE IF NOT EXISTS quotas(
           category TEXT, genre TEXT, split TEXT, target INTEGER,
           PRIMARY KEY(category,genre,split));
         CREATE INDEX IF NOT EXISTS sample_position ON samples(book,version,offset,layer,category);
         CREATE INDEX IF NOT EXISTS sample_queue ON samples(category,status,book,version);
         CREATE INDEX IF NOT EXISTS sample_archived ON samples(archived) WHERE archived=1;
         CREATE INDEX IF NOT EXISTS sample_unsynced ON samples(rule_id) WHERE archived=0 AND stale NOT IN (2,3) AND policy IS NULL;
         CREATE INDEX IF NOT EXISTS sample_pool_agg ON samples(book,version,category,status,stale,origin,provenance) WHERE archived=0;
         CREATE INDEX IF NOT EXISTS sample_split ON samples(book,version,split) WHERE archived=0;
         DROP VIEW IF EXISTS pool;
         CREATE VIEW pool AS
           SELECT s.id,s.book,s.version,s.unit,s.sentence,s.offset,s.decision_id,
                  s.layer,s.category,s.surface,s.excerpt,s.point,s.status,
                  s.suggestion,s.reason,s.selected,s.scores,s.note,
                  s.policy,s.context_version,s.origin,s.assisted,s.provenance,
                  s.model,s.confidence,s.rubric_version,s.stale,s.rule_id,
                  s.options,s.archived,
                  b.author,b.genre,
                  coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split,
                  b.split AS book_split
           FROM samples s JOIN corpus b USING(book,version)
           WHERE s.archived=0
             AND coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) IS NOT NULL;",
    )?;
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
    point.options.iter().map(|o| o.option_id.as_str()).collect::<Vec<_>>().join(",")
}

// 旧上下文沿用原键。只移动样本索引，保留同位置的历史副本供核对。
fn migrate(tx: &Connection, book: &str, v: &str) -> Result<usize> {
    let prefix = format!("{v}:%");
    tx.execute("UPDATE samples SET origin=NULL WHERE book=? AND version=? AND origin='synthesis'
        AND status='pending' AND assisted=0",params![book,v])?;
    tx.execute("UPDATE samples SET provenance='llm_assist' WHERE book=? AND version=?
        AND provenance='llm_synth' AND origin!='synthesis'",params![book,v])?;
    tx.execute(
        "UPDATE OR IGNORE units SET version=?1 WHERE book=?2 AND version LIKE ?3",
        params![v,book,prefix],
    )?;
    let mut query = tx.prepare(
        "SELECT id,offset,layer,category,surface,point,version,decision_id,
           status!='pending' OR suggestion IS NOT NULL OR selected IS NOT NULL
           OR scores IS NOT NULL OR note!='' OR reason IS NOT NULL AS edited
         FROM samples WHERE book=? AND version LIKE ? AND archived=0
         ORDER BY edited DESC,id DESC",
    )?;
    let ids = query.query_map(params![book,prefix], |r| Ok((
        r.get::<_,i64>(0)?, r.get::<_,usize>(1)?, r.get::<_,String>(2)?,
        r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Vec<u8>>(5)?,r.get::<_,String>(6)?,r.get::<_,String>(7)?,r.get::<_,bool>(8)?
    )))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut count = 0;
    for (id,offset,layer,category,surface,blob,old_version,decision,edited) in ids {
        use rusqlite::OptionalExtension;
        let target = tx.query_row(
            "SELECT id,point FROM samples WHERE book=? AND version=? AND offset=? AND layer=?
             AND category=? AND surface=? AND archived=0
             AND context_version IS NOT ? ORDER BY decision_id=? DESC,id DESC LIMIT 1",
            params![book,v,offset,layer,category,surface,old_version,decision],
            |r| Ok((r.get::<_,i64>(0)?,r.get::<_,Vec<u8>>(1)?)),
        ).optional()?;
        let point: DecisionPoint = rmp_serde::from_slice(&blob)?;
        if let Some((new_id, new_blob)) = target {
            if edited {
                let new: DecisionPoint = rmp_serde::from_slice(&new_blob)?;
                count += tx.execute(
                    "UPDATE samples SET (status,suggestion,reason,selected,scores,note)=
                     (SELECT status,suggestion,reason,selected,scores,note FROM samples WHERE id=?),
                     stale=?,origin='legacy',provenance='legacy'
                     WHERE id=? AND status='pending' AND suggestion IS NULL AND selected IS NULL
                     AND scores IS NULL AND note='' AND reason IS NULL",
                    params![id,options(&point)!=options(&new),new_id],
                )?;
            }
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
            tx.execute(
                "UPDATE samples SET context_version=version,version=?,rule_id=?,options=?,
                 origin=CASE WHEN ? THEN 'legacy' END,provenance=CASE WHEN ? THEN 'legacy' END WHERE id=?",
                params![v,rule_id(&point),options(&point),edited,edited,id],
            )?;
            count += usize::from(edited);
        }
    }
    Ok(count)
}

impl Workspace {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            plan: Mutex::new(None),
            recent_plans: Mutex::new(Vec::new()),
            schema_ready: Mutex::new(false),
        }
    }

    fn ensure_schema_once(&self, db: &Connection) -> Result<()> {
        let mut ready = self.schema_ready.lock().unwrap();
        if !*ready {
            ensure_schema(db)?;
            *ready = true;
        }
        Ok(())
    }

    fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        crate::sqlite_pool::configure_wal_connection(&db, false)?;
        Ok(db)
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

    pub fn open(&self, book: &str, text: &str) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let plan = {
            let cached = self
                .recent_plans
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.id == book && p.text_version == digest)
                .cloned();
            match cached {
                Some(existing) => existing,
                None => Arc::new(DocumentPlan::new(
                    Some(book.to_owned()),
                    text,
                    Default::default(),
                )),
            }
        };
        let mut db = self.db()?;
        self.ensure_schema_once(&db)?;
        let v = version(&plan);
        let tx = db.transaction()?;
        let migrated = migrate(&tx, book, &v)?;
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM corpus WHERE book!=? AND version=? AND split IS NOT NULL)
             AND EXISTS(SELECT 1 FROM corpus WHERE book=? AND split IS NOT NULL)",
             params![book,v,book],|r|r.get::<_,bool>(0))? {
            return Err("更新后的正文与已入池书籍重复".into());
        }
        tx.execute("INSERT INTO corpus(book,version) VALUES(?,?)
            ON CONFLICT(book) DO UPDATE SET version=excluded.version",
            params![book,v])?;
        tx.commit()?;
        let done = db
            .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
            .query_map(params![book, v], |r| r.get::<_, usize>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let rows = Self::rows(&db, book, &v, None)?;
        let count = plan.units.len();
        {
            let mut recent = self.recent_plans.lock().unwrap();
            recent.retain(|p| p.id != book);
            recent.push(Arc::clone(&plan));
            if recent.len() > 6 {
                recent.remove(0);
            }
        }
        *self.plan.lock().unwrap() = Some(plan);
        Ok(json!({"rows":rows,"done":done,"total":count,"migrated":migrated}))
    }

    pub fn migrate_current_catalog(&self, book_filter: Option<&str>) -> Result<Value> {
        let mut db = self.db()?;
        self.ensure_schema_once(&db)?;
        let tx = db.transaction()?;
        let targets = tx.prepare(
            "SELECT DISTINCT book,substr(version,1,instr(version,':')-1) FROM samples
             WHERE instr(version,':')>0 AND archived=0 AND (?1 IS NULL OR book=?1)",
        )?.query_map([book_filter], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
          .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut count = 0;
        for (book,v) in &targets {
            count += migrate(&tx,book,v)?;
        }
        tx.commit()?;
        Ok(json!({"targets":targets,"migrated":count}))
    }

    pub fn current_rows(&self, book: &str) -> Result<Value> {
        let plan = self.plan(book)?;
        Ok(json!(Self::rows(&self.db()?, book, &plan.text_version, None)?))
    }

    pub fn close(&self, book: &str) {
        let mut plan = self.plan.lock().unwrap();
        if plan.as_ref().is_some_and(|p| p.id == book) {
            *plan = None;
        }
        self.recent_plans.lock().unwrap().clear();
    }

    const ROW_COLUMNS: &'static str =
        "id,unit,offset,layer,category,surface,excerpt,status,scores,book,stale,origin,provenance";

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id":r.get::<_,i64>("id")?, "unit":r.get::<_,usize>("unit")?,
            "offset":r.get::<_,usize>("offset")?, "layer":r.get::<_,String>("layer")?,
            "category":r.get::<_,String>("category")?, "surface":r.get::<_,String>("surface")?,
            "excerpt":r.get::<_,String>("excerpt")?, "status":r.get::<_,String>("status")?,
            "has_scores":r.get::<_,Option<String>>("scores")?.is_some(),
            "book_id":r.get::<_,String>("book")?, "stale":r.get::<_,i64>("stale")?,
            "origin":r.get::<_,Option<String>>("origin")?, "provenance":r.get::<_,Option<String>>("provenance")?,
            "split":r.get::<_,Option<String>>("split")?
        }))
    }

    fn rows(db: &Connection, book: &str, v: &str, unit: Option<usize>) -> Result<Vec<Value>> {
        let sql = "SELECT s.id,s.unit,s.offset,s.layer,s.category,s.surface,s.excerpt,s.status,s.scores,s.book,s.stale,s.origin,s.provenance,
                          coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split
                   FROM samples s LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
                   WHERE s.book=?1 AND s.version=?2 AND (?3 IS NULL OR s.unit=?3)
                     AND s.archived=0 ORDER BY s.offset,s.id";
        let mut query = db.prepare(sql)?;
        let rows = query.query_map(params![book,v,unit],Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn queue_rows(&self, ids: &[i64]) -> Result<Value> {
        use rusqlite::OptionalExtension;
        let db = self.db()?;
        let sql = format!("SELECT {},split FROM pool WHERE id=?", Self::ROW_COLUMNS);
        let mut query = db.prepare(&sql)?;
        let mut rows = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(row) = query.query_row([id], Self::row).optional()? {
                rows.push(row);
            }
        }
        Ok(json!(rows))
    }

    pub fn refresh_unit(&self, service: &AnalysisService, book: &str, text: &str, index: usize) -> Result<Value> {
        let plan = DocumentPlan::new(Some(book.to_owned()), text, Default::default());
        if !self.db()?.query_row("SELECT EXISTS(SELECT 1 FROM corpus WHERE book=? AND version=?)",
            params![book,plan.text_version], |r| r.get::<_,bool>(0))? {
            return Err("正文已更新，请重新打开该书".into());
        }
        self.extract_unit(service, &plan, index)
    }

    /// 批量并行重析存在 `stale IN (2, 3)` 样本的文本段，在单事务中完成更新与待标注归档。
    pub fn refresh_stale_units<F>(
        &self,
        service: &AnalysisService,
        book_filter: Option<&str>,
        load_text: F,
    ) -> Result<Value>
    where
        F: Fn(&str) -> Result<String>,
    {
        let db = self.db()?;
        self.ensure_schema_once(&db)?;
        let pairs: Vec<(String, usize)> = db
            .prepare(
                "SELECT DISTINCT book, unit FROM samples
                 WHERE archived=0 AND stale IN (2, 3) AND (?1 IS NULL OR book=?1)
                 ORDER BY book, unit",
            )?
            .query_map([book_filter], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(db);

        if pairs.is_empty() {
            return Ok(json!({ "refreshed_units": 0, "books": 0 }));
        }

        let mut by_book: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (book, unit) in pairs {
            by_book.entry(book).or_default().push(unit);
        }

        let mut total_units = 0usize;
        let book_count = by_book.len();
        let generation = service.cancellation().load(Ordering::Relaxed);

        for (book, units) in by_book {
            let plan = if let Ok(existing) = self.plan(&book) {
                existing
            } else if let Some(cached) = self
                .recent_plans
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.id == book)
                .cloned()
            {
                cached
            } else {
                let text = load_text(&book)?;
                Arc::new(DocumentPlan::new(Some(book.clone()), &text, Default::default()))
            };

            let targets: Vec<usize> = units
                .into_iter()
                .filter(|&u| u < plan.units.len())
                .collect();
            if targets.is_empty() {
                continue;
            }

            let workers = std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4)
                .clamp(1, 8)
                .min(targets.len());
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let analyzed: Mutex<
                Vec<
                    std::result::Result<
                        (usize, usize, [usize; 2], Arc<readux_nlp::model::UnifiedDocument>),
                        String,
                    >,
                >,
            > = Mutex::new(Vec::with_capacity(targets.len()));

            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| loop {
                        let pos = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(&unit_idx) = targets.get(pos) else {
                            break;
                        };
                        let unit = &plan.units[unit_idx];
                        let start = unit.context_range[0];
                        let range = unit.anchor.char_range.map(|x| x - start);
                        let (prepared, routing) = plan.unit_input(unit_idx);
                        let item = service
                            .engine()
                            .analyze_complete(&prepared, routing, range, generation)
                            .map(|res| (unit_idx, start, range, res.0));
                        analyzed.lock().unwrap().push(item);
                    });
                }
            });

            let mut results = Vec::with_capacity(targets.len());
            for item in analyzed.into_inner().unwrap() {
                results.push(item.map_err(std::io::Error::other)?);
            }
            results.sort_by_key(|(unit_idx, _, _, _)| *unit_idx);

            let v = version(&plan);
            let mut db = self.db()?;
            let tx = db.transaction()?;
            migrate(&tx, &book, &v)?;
            for (unit_idx, start, range, doc) in results {
                let sentence_starts: Vec<_> = doc
                    .phrase
                    .logical_sentences
                    .iter()
                    .map(|s| s.char_range[0])
                    .collect();
                Self::persist_unit_decisions(
                    &tx,
                    &book,
                    &v,
                    unit_idx,
                    start,
                    range,
                    &doc.text,
                    &doc.disambiguation,
                    &sentence_starts,
                )?;
                total_units += 1;
            }
            tx.commit()?;
        }

        Ok(json!({ "refreshed_units": total_units, "books": book_count }))
    }

    /// 将当前仍命中规则但挂起 `stale IN (1, 3)` 的样本标记直接归零，保留已同步的最新候选项。
    pub fn clear_stale(&self, book_filter: Option<&str>) -> Result<Value> {
        let db = self.db()?;
        self.ensure_schema_once(&db)?;
        let cleared = db.execute(
            "UPDATE samples SET stale=0
             WHERE archived=0 AND stale IN (1, 3) AND (?1 IS NULL OR book=?1)",
            [book_filter],
        )?;
        Ok(json!({ "cleared": cleared }))
    }

    pub fn extract(&self, service: &AnalysisService, book: &str, index: usize) -> Result<Value> {
        let plan = self.plan(book)?;
        self.extract_unit(service, &plan, index)
    }

    fn extract_unit(&self, service: &AnalysisService, plan: &DocumentPlan, index: usize) -> Result<Value> {
        let book = &plan.id;
        let v = version(plan);
        let unit = plan.units.get(index).ok_or("分析范围超出正文")?;
        let start = unit.context_range[0];
        let range = unit.anchor.char_range.map(|x| x - start);
        let (prepared, routing) = plan.unit_input(index);
        let generation = service.cancellation().load(Ordering::Relaxed);
        let doc = service
            .engine()
            .analyze_complete(&prepared, routing, range, generation)?
            .0;
        let mut db = self.db()?;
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
        Ok(
            json!({"rows":Self::rows(&db,book,&v,Some(index))?,"syntax":!doc.external_sources.is_empty()}),
        )
    }

    /// 将单个分析单元的裁决点写入事务，仅更新或归属未归档样本。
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
        let chars: Vec<_> = text.chars().collect();
        let slice = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        // 新分析使用独立的句子坐标，未再次命中的样本保留原句。
        let context = format!(
            "{v}/{}",
            tx.query_row("SELECT coalesce(max(rowid),0)+1 FROM contexts", [], |r| {
                r.get::<_, i64>(0)
            })?
        );
        tx.execute(
            "UPDATE samples SET stale=stale+10 WHERE book=? AND version=? AND unit=? AND archived=0",
            params![book, v, index],
        )?;
        let mut keep = Vec::new();
        for record in &disambiguation.decisions {
            let point = &record.point;
            let [a, b] = point.target_char_range;
            if !(range[0]..range[1]).contains(&a) {
                continue;
            }
            let i = point.logical_sentence_idx;
            let sentence = &disambiguation.sentences[i];
            if !keep.contains(&i) {
                tx.execute(
                    "INSERT OR REPLACE INTO contexts VALUES(?,?,?,?,?,?)",
                    params![
                        book,
                        context,
                        index,
                        i,
                        rmp_serde::to_vec_named(sentence)?,
                        sentence_starts[i]
                    ],
                )?;
                keep.push(i);
            }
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
            let updated = tx.execute(
                "UPDATE samples SET unit=?1,sentence=?2,point=?3,excerpt=?4,rule_id=?5,
                 stale=CASE WHEN (stale=11 OR options IS NOT ?6) AND status!='pending' THEN 1 ELSE 0 END,
                 options=?6,decision_id=?7,context_version=?14,policy=NULL
                 WHERE id=(SELECT id FROM samples WHERE book=?8 AND version=?9 AND offset=?10
                 AND layer=?11 AND category=?12 AND surface=?13 AND archived=0 AND stale>=10
                 ORDER BY decision_id=?7 DESC,id LIMIT 1)",
                params![
                    index,
                    i,
                    rmp_serde::to_vec_named(point)?,
                    excerpt,
                    rule_id(point),
                    options(point),
                    point.decision_id,
                    book,
                    v,
                    start + a,
                    layer,
                    category,
                    surface,
                    context
                ],
            )?;
            if updated == 0 {
                tx.execute(
                    "INSERT INTO samples(book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,rule_id,options,context_version)
                     VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![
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
                        rmp_serde::to_vec_named(point)?,
                        rule_id(point),
                        options(point),
                        context
                    ],
                )?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO units VALUES(?,?,?)",
            params![book, v, index],
        )?;
        tx.execute(
            "UPDATE samples
             SET archived=1, stale=0,
                 decision_id=coalesce(decision_id,'')||'#archived:'||id
             WHERE book=? AND version=? AND unit=? AND archived=0 AND stale>=10 AND status='pending'",
            params![book, v, index],
        )?;
        tx.execute(
            "UPDATE samples SET stale=2 WHERE book=? AND version=? AND unit=? AND archived=0 AND stale>=10",
            params![book, v, index],
        )?;
        tx.execute(
            "DELETE FROM contexts AS c WHERE book=? AND unit=? AND version LIKE ?
             AND NOT EXISTS(SELECT 1 FROM samples s WHERE s.book=c.book AND s.version=? AND s.unit=c.unit
             AND s.context_version=c.version AND s.sentence=c.sentence)",
            params![book, index, format!("{v}/%"), v],
        )?;
        Ok(())
    }

    const SAMPLE_SQL: &str = "SELECT s.id,s.unit,s.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,
            coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS effective_split,
            b.author,b.split AS book_split
            FROM samples s JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
            AND c.unit=s.unit AND c.sentence=s.sentence JOIN corpus b ON b.book=s.book AND b.version=s.version
            WHERE s.id=?1 AND (?2='' OR s.book=?2) AND s.archived=0";

    fn row_to_sample(row: &rusqlite::Row<'_>) -> Result<Value> {
        let id: i64 = row.get(0)?;
        let unit: usize = row.get(1)?;
        let point: DecisionPoint = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(2)?)?;
        let sentence: SentenceInput = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(3)?)?;
        let sentence_start: usize = row.get(10)?;
        let context_start = row.get::<_,usize>(9)?.saturating_sub(point.target_char_range[0]);
        let scores = match row.get::<_, Option<String>>(11)? {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(&raw)?,
            _ => Value::Null,
        };
        Ok(
            json!({"id":id,"book_id":row.get::<_,String>(12)?,"text_version":row.get::<_,String>(13)?,"unit":unit,"context_start":context_start,
            "category":row.get::<_,String>(14)?,"layer":row.get::<_,String>(15)?,
            "origin":row.get::<_,Option<String>>(16)?,"provenance":row.get::<_,Option<String>>(17)?,
            "model":row.get::<_,Option<String>>(18)?,"confidence":row.get::<_,Option<f64>>(19)?,
            "rubric_version":row.get::<_,Option<i64>>(20)?,"stale":row.get::<_,i64>(21)?,
            "genre":row.get::<_,Option<String>>(22)?,"split":row.get::<_,Option<String>>(23)?,"author":row.get::<_,Option<String>>(24)?,
            "book_split":row.get::<_,Option<String>>(25)?,
            "offset":row.get::<_,usize>(9)?,"sentence_start":sentence_start,"decision_id":point.decision_id,"point":point,"sentence":sentence,
            "status":row.get::<_,String>(4)?,"suggestion":row.get::<_,Option<String>>(5)?,
            "reason":row.get::<_,Option<String>>(6)?,"selected_option_id":row.get::<_,Option<String>>(7)?,
            "confidence_scores":scores,"note":row.get::<_,String>(8)?}),
        )
    }

    fn sample(db: &Connection, book: &str, id: i64) -> Result<Value> {
        let mut query = db.prepare_cached(Self::SAMPLE_SQL)?;
        let mut rows = query.query(params![id,book])?;
        Self::row_to_sample(rows.next()?.ok_or("样本不存在")?)
    }

    pub fn detail(&self, book: &str, id: i64) -> Result<Value> {
        Self::sample(&self.db()?, book, id)
    }

    pub fn details(&self, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        let db = self.db()?;
        let mut query = db.prepare(Self::SAMPLE_SQL)?;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let mut rows = query.query(params![id,book])?;
            if let Some(row) = rows.next()? {
                out.push(Self::row_to_sample(row)?);
            }
        }
        Ok(out)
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
        let db = self.db()?;
        let sample = Self::sample(&db, book, id)?;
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
        let (selected, scores_json) = match status {
            "confirmed" => match scores.filter(|m| !m.is_empty()) {
                Some(raw) => {
                    let normalized = normalize_scores(&sample, &raw)?;
                    let top = top_option_from_scores(&sample, &normalized, choice.as_deref())?;
                    (Some(top), Some(serde_json::to_string(&normalized)?))
                }
                None => (
                    Some(
                        valid_choice(&sample, choice.as_deref().ok_or("请选择候选")?)?.to_owned(),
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
        Self::sample(&db, book, id)
    }

    pub fn suggest(&self, book: &str, id: i64, option: &str, reason: &str) -> Result<Value> {
        self.record_prediction(book,id,option,reason,"deepseek-flash",None,0,false)
    }

    pub fn record_prediction(&self, book: &str, id: i64, option: &str, reason: &str,
        model:&str, confidence:Option<f64>, revision:i64, synthesis:bool) -> Result<Value> {
        let db = self.db()?;
        let sample = Self::sample(&db, book, id)?;
        let option = valid_choice(&sample, option)?;
        if db.execute(
            "UPDATE samples SET suggestion=?1,reason=?2,model=?3,confidence=?4,rubric_version=?5,
             status=CASE WHEN status='doubt' THEN 'doubt' ELSE 'review' END,
             origin=CASE WHEN ?6 THEN 'synthesis' ELSE coalesce(origin,'manual') END,
             provenance=CASE WHEN ?6 OR origin='synthesis' THEN 'llm_synth' ELSE 'llm_assist' END,assisted=1,
             selected=CASE WHEN ?6 OR origin='synthesis' THEN ?1 ELSE selected END
             WHERE id=?7 AND stale!=2 AND status IN ('pending','review','doubt')
             AND (?6=0 OR (status='pending' AND (origin IS NULL OR origin='synthesis') AND id IN
              (SELECT id FROM pool WHERE split='train')))",
            params![option,reason,model,confidence,revision,synthesis,id],
        )? == 0 {
            return Err("请核对样本状态与所属数据集".into());
        }
        Self::sample(&db,book,id)
    }

    pub fn export_status(&self, book: &str, status: &str, mut output: impl Write) -> Result<usize> {
        if !matches!(status, "confirmed" | "doubt") {
            return Err("仅支持导出已确认或疑问样本".into());
        }
        let plan = self.plan(book)?;
        let db = self.db()?;
        let mut query = db.prepare(
            "SELECT id FROM samples WHERE book=? AND version=? AND status=? AND archived=0 ORDER BY offset,id",
        )?;
        let ids = query.query_map(params![book, version(&plan), status], |r| {
            r.get::<_, i64>(0)
        })?;
        let mut count = 0;
        for id in ids {
            let sample = Self::sample(&db, book, id?)?;
            serde_json::to_writer(&mut output, &sample)?;
            writeln!(output)?;
            count += 1;
        }
        output.flush()?;
        Ok(count)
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
        db.execute(
            "INSERT OR REPLACE INTO contexts VALUES(?,?,?,?,?,?)",
            params![book, &v, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point)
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
                rmp_serde::to_vec_named(&point).unwrap()
            ],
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
        db.execute(
            "INSERT OR IGNORE INTO contexts VALUES(?,?,?,?,?,?)",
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
        assert_eq!(d3["stale"], 1);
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
        db.execute(
            "INSERT OR IGNORE INTO contexts VALUES(?,?,?,?,?,?)",
            params![
                book,
                &v,
                0usize,
                0usize,
                rmp_serde::to_vec_named(&sentence).unwrap(),
                0usize
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,rule_id,options)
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
                rmp_serde::to_vec_named(&point).unwrap(),
                "rule.de",
                "loc,means"
            ],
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
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point)
                 VALUES(13,'book1',?,0,0,1,'same_d','relation','で','で','家で本を読む。',X'80')",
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
            db.execute(
                "INSERT OR REPLACE INTO contexts VALUES(?,?,?,?,?,?)",
                params![book, &v, 0usize, sent_idx, rmp_serde::to_vec_named(&sentence).unwrap(), offset],
            )
            .unwrap();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,rule_id,options)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![id, book, &v, 0usize, sent_idx, offset, did, "relation", "で", "で", sent_text, rmp_serde::to_vec_named(&point).unwrap(), "rule.de", "loc,means"],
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
    fn sync_catalog_marks_stale_1_on_option_change_and_stale_3_on_shape_change() {
        let tmp = TempWorkspace::new("readux_ann_sync_catalog");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d_pending");
        seed_sample_at(&tmp.work, "b1", 2, 3, "d_confirmed");
        tmp.work
            .review("b1", 2, "confirmed", Some("loc".into()), None, "")
            .unwrap();

        let make_matcher = |candidates: &[&str], hard: &[&str], trigger: &str| {
            let mut display = serde_json::Map::new();
            for c in candidates {
                display.insert((*c).into(), json!({"label": c, "gloss": c}));
            }
            json!({
                "rules": [],
                "relation_rules": [{
                    "id": "rule.de",
                    "entry_id": "で",
                    "trigger": trigger,
                    "disambiguation_pool": {
                        "default_tier": "fast_local",
                        "default_sense_id": "loc",
                        "candidate_pool": candidates,
                        "hard_branches": hard,
                        "sense_display_map": display
                    }
                }],
                "morphology_group_rules": []
            })
        };

        // 1) 初始同步：仅填充 policy 与候选显示，不触发 stale
        let m1 = make_matcher(&["loc", "means"], &[], "v1");
        let n1 = tmp.work.sync_catalog(&m1, &m1).unwrap();
        assert_eq!(n1, 2);
        assert_eq!(tmp.work.detail("b1", 1).unwrap()["stale"], 0);
        assert_eq!(tmp.work.detail("b1", 2).unwrap()["stale"], 0);

        // 2) 候选池增减：已确认样本标为 stale=1，待标注样本静默更新候选并保持 stale=0
        let m2 = make_matcher(&["loc", "means", "cause"], &[], "v1");
        let n2 = tmp.work.sync_catalog(&m2, &m2).unwrap();
        assert_eq!(n2, 2);
        let d_pending = tmp.work.detail("b1", 1).unwrap();
        assert_eq!(d_pending["stale"], 0);
        assert_eq!(d_pending["point"]["options"].as_array().unwrap().len(), 3);
        let d_confirmed = tmp.work.detail("b1", 2).unwrap();
        assert_eq!(d_confirmed["stale"], 1);
        assert_eq!(d_confirmed["point"]["options"].as_array().unwrap().len(), 3);

        // 3) 匹配条件 / hard_branches 变化：标记 stale=3 等待重分析，但仍同步更新候选选项避免列表选项数不一致
        let m3 = make_matcher(&["loc", "means", "cause", "scope"], &["cause"], "v2");
        let n3 = tmp.work.sync_catalog(&m3, &m3).unwrap();
        assert!(n3 >= 2);
        let d_stale3_pending = tmp.work.detail("b1", 1).unwrap();
        let d_stale3_confirmed = tmp.work.detail("b1", 2).unwrap();
        assert_eq!(d_stale3_pending["stale"], 3);
        assert_eq!(d_stale3_confirmed["stale"], 3);
        assert_eq!(d_stale3_pending["point"]["options"].as_array().unwrap().len(), 4);
        assert_eq!(d_stale3_confirmed["point"]["options"].as_array().unwrap().len(), 4);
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

        // 未标注样本未再次命中时自动归档；已标注样本标 stale=2 并支持手动归档
        assert!(tmp.work.detail("b1", 1).is_err());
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
    fn sync_catalog_if_needed_skips_unchanged_and_syncs_unsynced_rows() {
        let tmp = TempWorkspace::new("readux_ann_sync_sig");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d1");

        let matcher = json!({
            "rules": [],
            "relation_rules": [{
                "id": "rule.de",
                "entry_id": "で",
                "trigger": "v1",
                "disambiguation_pool": {
                    "default_tier": "fast_local",
                    "default_sense_id": "loc",
                    "candidate_pool": ["loc", "means"],
                    "hard_branches": [],
                    "sense_display_map": {
                        "loc": {"label": "场所", "gloss": "地点"},
                        "means": {"label": "手段", "gloss": "方式"}
                    }
                }
            }],
            "morphology_group_rules": []
        });

        // 首次带签名同步：写入 policy=1 并记录目录签名
        assert_eq!(tmp.work.sync_catalog_if_needed(&matcher, &matcher, "sig_v1").unwrap(), 1);
        // 签名未变且无新增 policy IS NULL 行：直接跳过
        assert_eq!(tmp.work.sync_catalog_if_needed(&matcher, &matcher, "sig_v1").unwrap(), 0);

        // 模拟提取新增一条 policy IS NULL 的样本：同签名下仍能补齐该行
        seed_sample_at(&tmp.work, "b1", 2, 3, "d2");
        assert_eq!(tmp.work.sync_catalog_if_needed(&matcher, &matcher, "sig_v1").unwrap(), 1);
        assert_eq!(tmp.work.sync_catalog_if_needed(&matcher, &matcher, "sig_v1").unwrap(), 0);

        // 重复打开同书（复用缓存 Plan）结果稳定
        let reopened = tmp.work.open("b1", "家で本を読む。").unwrap();
        assert_eq!(reopened["rows"].as_array().unwrap().len(), 2);
        assert_eq!(reopened["total"], 1);
    }

    #[test]
    fn confirmed_review_and_prediction_do_not_block_on_stale_1_or_3() {
        let tmp = TempWorkspace::new("readux_ann_stale_relax");
        tmp.work.open("b1", "家で本を読む。").unwrap();
        seed_sample_at(&tmp.work, "b1", 1, 1, "d1");
        seed_sample_at(&tmp.work, "b1", 2, 2, "d2");
        seed_sample_at(&tmp.work, "b1", 3, 3, "d3");
        {
            let db = tmp.work.db().unwrap();
            db.execute("UPDATE samples SET stale=3 WHERE id=1", []).unwrap();
            db.execute("UPDATE samples SET stale=2 WHERE id=2", []).unwrap();
            db.execute("UPDATE samples SET stale=3 WHERE id=3", []).unwrap();
        }

        // 1) stale=3 允许写入模型建议，仅 stale=2 禁止
        let pred = tmp
            .work
            .record_prediction("b1", 1, "loc", "依据", "m1", Some(0.9), 1, false)
            .unwrap();
        assert_eq!(pred["status"], "review");
        assert!(tmp
            .work
            .record_prediction("b1", 2, "loc", "依据", "m1", Some(0.9), 1, false)
            .is_err());

        // 2) 人工确认直接将 stale=3 清零；clear_stale 清空 stale=1/3 但保留 stale=2
        let confirmed = tmp
            .work
            .review("b1", 1, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        assert_eq!(confirmed["stale"], 0);

        let cleared = tmp.work.clear_stale(Some("b1")).unwrap();
        assert_eq!(cleared["cleared"], 1);
        assert_eq!(tmp.work.detail("b1", 3).unwrap()["stale"], 0);
        assert_eq!(tmp.work.detail("b1", 2).unwrap()["stale"], 2);
    }
}
