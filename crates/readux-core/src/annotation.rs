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
            status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
            UNIQUE(book,version,offset,decision_id));",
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
    ] {
        if !columns.iter().any(|c| c == name) {
            db.execute(&format!("ALTER TABLE samples ADD COLUMN {name} {decl}"), [])?;
        }
    }
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS corpus(
           book TEXT PRIMARY KEY, version TEXT NOT NULL, author TEXT, genre TEXT, split TEXT);
         CREATE TABLE IF NOT EXISTS rule_cache(id TEXT PRIMARY KEY, policy TEXT);
         CREATE TABLE IF NOT EXISTS rule_shapes(id TEXT PRIMARY KEY, shape TEXT);
         CREATE INDEX IF NOT EXISTS sample_rule ON samples(rule_id,policy);
         CREATE TABLE IF NOT EXISTS quotas(
           category TEXT, genre TEXT, split TEXT, target INTEGER,
           PRIMARY KEY(category,genre,split));
         CREATE INDEX IF NOT EXISTS sample_position ON samples(book,version,offset,layer,category);
         CREATE INDEX IF NOT EXISTS sample_queue ON samples(category,status,book,version);
         CREATE VIEW IF NOT EXISTS pool AS
           SELECT s.*,b.author,b.genre,b.split FROM samples s JOIN corpus b USING(book,version)
           WHERE b.split IS NOT NULL AND s.archived=0;",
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
            tx.execute("UPDATE samples SET archived=1 WHERE id=?", [id])?;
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
        }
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
        let plan = Arc::new(DocumentPlan::new(
            Some(book.to_owned()),
            text,
            Default::default(),
        ));
        let mut db = self.db()?;
        ensure_schema(&db)?;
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
        *self.plan.lock().unwrap() = Some(plan);
        Ok(json!({"rows":rows,"done":done,"total":count,"migrated":migrated}))
    }

    pub fn migrate_current_catalog(&self, book_filter: Option<&str>) -> Result<Value> {
        let mut db = self.db()?;
        ensure_schema(&db)?;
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
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id":r.get::<_,i64>("id")?, "unit":r.get::<_,usize>("unit")?,
            "offset":r.get::<_,usize>("offset")?, "layer":r.get::<_,String>("layer")?,
            "category":r.get::<_,String>("category")?, "surface":r.get::<_,String>("surface")?,
            "excerpt":r.get::<_,String>("excerpt")?, "status":r.get::<_,String>("status")?,
            "has_scores":r.get::<_,Option<String>>("scores")?.is_some(),
            "book_id":r.get::<_,String>("book")?, "stale":r.get::<_,i64>("stale")?,
            "origin":r.get::<_,Option<String>>("origin")?, "provenance":r.get::<_,Option<String>>("provenance")?
        }))
    }

    fn rows(db: &Connection, book: &str, v: &str, unit: Option<usize>) -> Result<Vec<Value>> {
        let mut query = db.prepare(
            "SELECT * FROM samples WHERE book=?1 AND version=?2 AND (?3 IS NULL OR unit=?3)
             AND archived=0 ORDER BY offset,id",
        )?;
        let rows = query.query_map(params![book,v,unit],Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn queue_rows(&self, ids: &[i64]) -> Result<Value> {
        let db = self.db()?;
        let mut query = db.prepare("SELECT * FROM pool WHERE id=?")?;
        let mut rows = Vec::with_capacity(ids.len());
        for id in ids {
            rows.push(query.query_row([id], Self::row)?);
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
        let chars: Vec<_> = doc.text.chars().collect();
        let slice = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let mut db = self.db()?;
        let tx = db.transaction()?;
        // 新分析使用独立的句子坐标，未再次命中的样本保留原句。
        let context = format!("{v}/{}", tx.query_row("SELECT coalesce(max(rowid),0)+1 FROM contexts", [], |r| r.get::<_,i64>(0))?);
        tx.execute("UPDATE samples SET stale=stale+10 WHERE book=? AND version=? AND unit=?",params![book,v,index])?;
        let mut keep = Vec::new();
        for record in &doc.disambiguation.decisions {
            let point = &record.point;
            let [a, b] = point.target_char_range;
            if !(range[0]..range[1]).contains(&a) {
                continue;
            }
            let i = point.logical_sentence_idx;
            let sentence = &doc.disambiguation.sentences[i];
            if !keep.contains(&i) {
                tx.execute(
                    "INSERT OR REPLACE INTO contexts VALUES(?,?,?,?,?,?)",
                    params![
                        book,
                        context,
                        index,
                        i,
                        rmp_serde::to_vec_named(sentence)?,
                        doc.phrase.logical_sentences[i].char_range[0]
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
            let surface = slice(a,b);
            let excerpt = slice(a.saturating_sub(20),(b+26).min(chars.len()));
            let updated = tx.execute(
                "UPDATE samples SET unit=?1,sentence=?2,point=?3,excerpt=?4,rule_id=?5,
                 stale=CASE WHEN (stale=11 OR options IS NOT ?6) AND status!='pending' THEN 1 ELSE 0 END,
                 options=?6,decision_id=?7,context_version=?14,policy=NULL
                 WHERE id=(SELECT id FROM samples WHERE book=?8 AND version=?9 AND offset=?10
                 AND layer=?11 AND category=?12 AND surface=?13 AND stale>=10
                 ORDER BY decision_id=?7 DESC,id LIMIT 1)",
                params![index,i,rmp_serde::to_vec_named(point)?,excerpt,rule_id(point),options(point),
                    point.decision_id,book,v,start+a,layer,category,surface,context],
            )?;
            if updated == 0 {
                tx.execute("INSERT INTO samples(book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,rule_id,options,context_version)
                    VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![book,v,index,i,start+a,point.decision_id,layer,category,surface,
                        excerpt,rmp_serde::to_vec_named(point)?,rule_id(point),options(point),context])?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO units VALUES(?,?,?)",
            params![book, v, index],
        )?;
        tx.execute("UPDATE samples SET stale=2 WHERE book=? AND version=? AND unit=? AND stale>=10",params![book,v,index])?;
        tx.execute("DELETE FROM contexts AS c WHERE book=? AND unit=? AND version LIKE ?
            AND NOT EXISTS(SELECT 1 FROM samples s WHERE s.book=c.book AND s.version=? AND s.unit=c.unit
            AND s.context_version=c.version AND s.sentence=c.sentence)", params![book,index,format!("{v}/%"),v])?;
        tx.commit()?;
        Ok(
            json!({"rows":Self::rows(&db,book,&v,Some(index))?,"syntax":!doc.external_sources.is_empty()}),
        )
    }

    const SAMPLE_SQL: &str = "SELECT s.id,s.unit,s.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,b.split,b.author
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
             stale=CASE WHEN stale=1 AND ?1='confirmed' THEN 0 ELSE stale END WHERE id=?5",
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
             WHERE id=?7 AND stale=0 AND status IN ('pending','review','doubt')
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
}
