//! 按书和正文版本保存消歧样本。相邻分析窗口只收录各自正文范围内起始的目标。
use crate::{analysis::AnalysisService, document_plan::DocumentPlan};
use readux_nlp::disambiguation::{DecisionPoint, DecisionTarget, SentenceInput};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::PathBuf,
    sync::{atomic::Ordering, Arc, Mutex},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Workspace {
    path: PathBuf,
    plan: Mutex<Option<Arc<DocumentPlan>>>,
}

fn version(plan: &DocumentPlan) -> String {
    format!(
        "{}:{}",
        plan.text_version,
        readux_nlp::construction::catalog_revision()
    )
}

impl Workspace {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            plan: Mutex::new(None),
        }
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
        let db = Connection::open(&self.path)?;
        crate::sqlite_pool::configure_wal_connection(&db, false)?;
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS units (
                book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
            CREATE TABLE IF NOT EXISTS contexts (
                book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                PRIMARY KEY(book,version,unit,sentence));
            CREATE TABLE IF NOT EXISTS samples (
                id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, note TEXT DEFAULT '',
                UNIQUE(book,version,offset,decision_id));")?;
        let v = version(&plan);
        let done = db
            .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
            .query_map(params![book, v], |r| r.get::<_, usize>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let rows = Self::rows(&db, book, &v, None)?;
        let count = plan.units.len();
        *self.plan.lock().unwrap() = Some(plan);
        Ok(json!({"rows":rows,"done":done,"total":count}))
    }

    pub fn close(&self, book: &str) {
        let mut plan = self.plan.lock().unwrap();
        if plan.as_ref().is_some_and(|p| p.id == book) {
            *plan = None;
        }
    }

    fn rows(db: &Connection, book: &str, v: &str, unit: Option<usize>) -> Result<Vec<Value>> {
        let mut query = db.prepare(
            "SELECT id,unit,offset,layer,category,surface,excerpt,status FROM samples
            WHERE book=?1 AND version=?2 AND (?3 IS NULL OR unit=?3) ORDER BY offset,id",
        )?;
        let rows=query.query_map(params![book,v,unit],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"unit":r.get::<_,usize>(1)?,"offset":r.get::<_,usize>(2)?,
            "layer":r.get::<_,String>(3)?,"category":r.get::<_,String>(4)?,"surface":r.get::<_,String>(5)?,
            "excerpt":r.get::<_,String>(6)?,"status":r.get::<_,String>(7)?
        })))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn extract(&self, service: &AnalysisService, book: &str, index: usize) -> Result<Value> {
        let plan = self.plan(book)?;
        let v = version(&plan);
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
        let mut db = Connection::open(&self.path)?;
        let tx = db.transaction()?;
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
                        v,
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
            tx.execute("INSERT INTO samples(book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point)
                VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(book,version,offset,decision_id) DO UPDATE SET
                unit=excluded.unit,sentence=excluded.sentence,point=excluded.point,excerpt=excluded.excerpt",
                params![book,v,index,i,start+a,point.decision_id,layer,category,slice(a,b),
                    slice(a.saturating_sub(20),(b+26).min(chars.len())),rmp_serde::to_vec_named(point)?])?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO units VALUES(?,?,?)",
            params![book, v, index],
        )?;
        tx.commit()?;
        Ok(
            json!({"rows":Self::rows(&db,book,&v,Some(index))?,"syntax":!doc.external_sources.is_empty()}),
        )
    }

    fn sample(db: &Connection, plan: &DocumentPlan, id: i64) -> Result<Value> {
        let mut query=db.prepare("SELECT s.unit,s.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin
            FROM samples s JOIN contexts c USING(book,version,unit,sentence) WHERE s.id=? AND s.book=? AND s.version=?")?;
        let mut rows = query.query(params![id, plan.id, version(plan)])?;
        let row = rows.next()?.ok_or("样本不存在")?;
        let unit: usize = row.get(0)?;
        let point: DecisionPoint = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(1)?)?;
        let sentence: SentenceInput = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(2)?)?;
        let sentence_start: usize = row.get(9)?;
        let context_start = plan.units[unit].context_range[0];
        Ok(
            json!({"id":id,"book_id":plan.id,"text_version":plan.text_version,"unit":unit,"context_start":context_start,
            "offset":row.get::<_,usize>(8)?,"sentence_start":sentence_start,"decision_id":point.decision_id,"point":point,"sentence":sentence,
            "status":row.get::<_,String>(3)?,"suggestion":row.get::<_,Option<String>>(4)?,
            "reason":row.get::<_,Option<String>>(5)?,"selected_option_id":row.get::<_,Option<String>>(6)?,"note":row.get::<_,String>(7)?}),
        )
    }

    pub fn detail(&self, book: &str, id: i64) -> Result<Value> {
        Self::sample(
            &Connection::open(&self.path)?,
            self.plan(book)?.as_ref(),
            id,
        )
    }

    pub fn review(
        &self,
        book: &str,
        id: i64,
        status: &str,
        choice: Option<String>,
        note: &str,
    ) -> Result<Value> {
        let plan = self.plan(book)?;
        let db = Connection::open(&self.path)?;
        let sample = Self::sample(&db, &plan, id)?;
        let selected = match status {
            "confirmed" => Some(valid_choice(
                &sample,
                choice.as_deref().ok_or("请选择候选")?,
            )?),
            "pending" | "skipped" => None,
            _ => return Err("无效的标注状态".into()),
        };
        db.execute(
            "UPDATE samples SET status=?,selected=?,note=?,
            suggestion=CASE WHEN ?='pending' THEN NULL ELSE suggestion END,
            reason=CASE WHEN ?='pending' THEN NULL ELSE reason END WHERE id=?",
            params![status, selected, note, status, status, id],
        )?;
        Self::sample(&db, &plan, id)
    }

    pub fn suggest(&self, book: &str, id: i64, option: &str, reason: &str) -> Result<Value> {
        let plan = self.plan(book)?;
        let db = Connection::open(&self.path)?;
        let sample = Self::sample(&db, &plan, id)?;
        let option = valid_choice(&sample, option)?;
        if db.execute("UPDATE samples SET suggestion=?,reason=?,status='review' WHERE id=? AND status IN ('pending','review')",
            params![option,reason,id])?==0{return Err("样本已由人工处理".into())}
        Self::sample(&db, &plan, id)
    }

    pub fn export(&self, book: &str, mut output: impl Write) -> Result<usize> {
        let plan = self.plan(book)?;
        let db = Connection::open(&self.path)?;
        let mut query=db.prepare("SELECT id FROM samples WHERE book=? AND version=? AND status='confirmed' ORDER BY offset,id")?;
        let ids = query.query_map(params![book, version(&plan)], |r| r.get::<_, i64>(0))?;
        let mut count = 0;
        for id in ids {
            let mut sample = Self::sample(&db, &plan, id?)?;
            sample["model"] = if sample["suggestion"].is_string() {
                json!("deepseek-flash")
            } else {
                Value::Null
            };
            serde_json::to_writer(&mut output, &sample)?;
            writeln!(output)?;
            count += 1;
        }
        output.flush()?;
        Ok(count)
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
