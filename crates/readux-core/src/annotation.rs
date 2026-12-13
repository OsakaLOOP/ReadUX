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
        let db = self.db()?;
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS units (
                book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
            CREATE TABLE IF NOT EXISTS contexts (
                book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                PRIMARY KEY(book,version,unit,sentence));
            CREATE TABLE IF NOT EXISTS samples (
                id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
                UNIQUE(book,version,offset,decision_id));")?;
        let has_scores = db
            .prepare("PRAGMA table_info(samples)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|col| col == "scores");
        if !has_scores {
            db.execute("ALTER TABLE samples ADD COLUMN scores TEXT", [])?;
        }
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
            "SELECT id,unit,offset,layer,category,surface,excerpt,status,scores FROM samples
            WHERE book=?1 AND version=?2 AND (?3 IS NULL OR unit=?3) ORDER BY offset,id",
        )?;
        let rows=query.query_map(params![book,v,unit],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"unit":r.get::<_,usize>(1)?,"offset":r.get::<_,usize>(2)?,
            "layer":r.get::<_,String>(3)?,"category":r.get::<_,String>(4)?,"surface":r.get::<_,String>(5)?,
            "excerpt":r.get::<_,String>(6)?,"status":r.get::<_,String>(7)?,
            "has_scores":r.get::<_,Option<String>>(8)?.is_some()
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
        let mut db = self.db()?;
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

    const SAMPLE_SQL: &str = "SELECT s.id,s.unit,s.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores
            FROM samples s JOIN contexts c USING(book,version,unit,sentence) WHERE s.id=? AND s.book=? AND s.version=?";

    fn row_to_sample(plan: &DocumentPlan, row: &rusqlite::Row<'_>) -> Result<Value> {
        let id: i64 = row.get(0)?;
        let unit: usize = row.get(1)?;
        let point: DecisionPoint = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(2)?)?;
        let sentence: SentenceInput = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(3)?)?;
        let sentence_start: usize = row.get(10)?;
        let context_start = plan.units[unit].context_range[0];
        let scores = match row.get::<_, Option<String>>(11)? {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(&raw)?,
            _ => Value::Null,
        };
        Ok(
            json!({"id":id,"book_id":plan.id,"text_version":plan.text_version,"unit":unit,"context_start":context_start,
            "offset":row.get::<_,usize>(9)?,"sentence_start":sentence_start,"decision_id":point.decision_id,"point":point,"sentence":sentence,
            "status":row.get::<_,String>(4)?,"suggestion":row.get::<_,Option<String>>(5)?,
            "reason":row.get::<_,Option<String>>(6)?,"selected_option_id":row.get::<_,Option<String>>(7)?,
            "confidence_scores":scores,"note":row.get::<_,String>(8)?}),
        )
    }

    fn sample(db: &Connection, plan: &DocumentPlan, id: i64) -> Result<Value> {
        let mut query = db.prepare(Self::SAMPLE_SQL)?;
        let mut rows = query.query(params![id, plan.id, version(plan)])?;
        let row = rows.next()?.ok_or("样本不存在")?;
        Self::row_to_sample(plan, row)
    }

    pub fn detail(&self, book: &str, id: i64) -> Result<Value> {
        Self::sample(&self.db()?, self.plan(book)?.as_ref(), id)
    }

    /// 批量读取指定样本详情，供问卷模式按页展示，避免逐行往返查询。
    pub fn details(&self, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let plan = self.plan(book)?;
        let db = self.db()?;
        let v = version(&plan);
        let mut query = db.prepare(Self::SAMPLE_SQL)?;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let mut rows = query.query(params![id, plan.id, &v])?;
            if let Some(row) = rows.next()? {
                out.push(Self::row_to_sample(&plan, row)?);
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
        let plan = self.plan(book)?;
        let db = self.db()?;
        let sample = Self::sample(&db, &plan, id)?;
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
            "pending" | "skipped" => (None, None),
            _ => return Err("无效的标注状态".into()),
        };
        db.execute(
            "UPDATE samples SET status=?,selected=?,scores=?,note=?,
            suggestion=CASE WHEN ?='pending' THEN NULL ELSE suggestion END,
            reason=CASE WHEN ?='pending' THEN NULL ELSE reason END WHERE id=?",
            params![status, selected, scores_json, note, status, status, id],
        )?;
        Self::sample(&db, &plan, id)
    }

    pub fn suggest(&self, book: &str, id: i64, option: &str, reason: &str) -> Result<Value> {
        let plan = self.plan(book)?;
        let db = self.db()?;
        let sample = Self::sample(&db, &plan, id)?;
        let option = valid_choice(&sample, option)?;
        if db.execute("UPDATE samples SET suggestion=?,reason=?,status='review' WHERE id=? AND status IN ('pending','review')",
            params![option,reason,id])?==0{return Err("样本已由人工处理".into())}
        Self::sample(&db, &plan, id)
    }

    pub fn export(&self, book: &str, mut output: impl Write) -> Result<usize> {
        let plan = self.plan(book)?;
        let db = self.db()?;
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
}
