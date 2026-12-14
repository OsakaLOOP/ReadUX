//! 入池、分层抽样、复核和导出共用同一批有效正文。
use super::*;
use std::{fs::File, io::BufWriter, path::Path};

impl Workspace {
    pub fn register(&self, book: &str, author: &str, genre: &str, split: &str) -> Result<()> {
        let plan = self.plan(book)?;
        let author = author.trim();
        let genre = genre.trim();
        if genre.is_empty()
            || author.is_empty()
            || !matches!(split, "train" | "calibration" | "blind_test")
        {
            return Err("请填写作者或来源组、体裁及数据集".into());
        }
        let db = self.db()?;
        if db.execute(
            "UPDATE corpus SET author=?1,genre=?2,split=?3 WHERE book=?4 AND version=?5 AND split IS NULL
             AND NOT EXISTS (SELECT 1 FROM corpus WHERE split IS NOT NULL
               AND ((author=?1 COLLATE NOCASE AND split!=?3) OR version=?5))",
            params![author,genre,split,book,plan.text_version],
        )? == 0 {
            return Err("书籍已入池、正文重复或同一作者已分配到其他集合".into());
        }
        Ok(())
    }

    pub fn set_quota(&self, category: &str, genre: &str, split: &str, target: Option<usize>) -> Result<()> {
        let db = self.db()?;
        if let Some(n) = target {
            db.execute("INSERT OR REPLACE INTO quotas VALUES(?,?,?,?)", params![category,genre,split,n])?;
        } else {
            db.execute("DELETE FROM quotas WHERE category=? AND genre=? AND split=?", [category,genre,split])?;
        }
        Ok(())
    }

    pub fn overview(&self) -> Result<Value> {
        let db = self.db()?;
        let books = db
            .prepare("SELECT book,author,genre,split FROM corpus WHERE split IS NOT NULL")?
            .query_map([], |r| {
                Ok(
                    json!({"book":r.get::<_,String>(0)?,"author":r.get::<_,String>(1)?,
                "genre":r.get::<_,String>(2)?,"split":r.get::<_,String>(3)?}),
                )
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let groups = db.prepare(
            "SELECT category,genre,split,count(DISTINCT book),count(*),
             count(*) FILTER (WHERE status='pending' AND stale=0 AND (origin IS NULL OR origin='random')),
             sum(status='confirmed' AND origin='random' AND provenance='human' AND stale=0),
             sum(status='doubt'),sum(status='review' AND provenance='llm_synth' AND stale=0),
             sum(stale!=0),max(target),sum(status='confirmed' AND stale=0),
             sum(status='pending' AND stale=0 AND (origin IS NULL OR origin='synthesis')),
             count(*) FILTER (WHERE status='pending' AND origin='random' AND stale=0),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND origin IN ('manual','legacy')),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND provenance='llm_verified'),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND provenance='llm_corrected')
             FROM pool LEFT JOIN quotas USING(category,genre,split)
             GROUP BY category,genre,split ORDER BY category,split,genre",
        )?.query_map([], |r| Ok(json!({
            "category":r.get::<_,String>(0)?, "genre":r.get::<_,String>(1)?, "split":r.get::<_,String>(2)?,
            "books":r.get::<_,usize>(3)?, "total":r.get::<_,usize>(4)?, "todo":r.get::<_,usize>(5)?,
            "pilot":r.get::<_,usize>(6)?, "doubt":r.get::<_,usize>(7)?, "review":r.get::<_,usize>(8)?,
            "stale":r.get::<_,usize>(9)?, "target":r.get::<_,Option<usize>>(10)?,
            "confirmed":r.get::<_,usize>(11)?, "available":r.get::<_,usize>(12)?, "reserved":r.get::<_,usize>(13)?,
            "manual":r.get::<_,usize>(14)?, "verified":r.get::<_,usize>(15)?, "corrected":r.get::<_,usize>(16)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"books":books,"groups":groups}))
    }

    pub fn queue(
        &self,
        category: &str,
        genre: &str,
        split: &str,
        mode: &str,
        amount: usize,
    ) -> Result<Value> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let group = [category, genre, split];
        let mut limit = amount;
        let mut order = "random()";
        let mut source = None;
        let selection = match mode {
            "pilot" => {
                // 已完成的独立人工判断计入先导配额。
                let done: usize = tx.query_row(
                    "SELECT count(*) FROM pool WHERE category=? AND genre=? AND split=?
                    AND status='confirmed' AND origin='random' AND provenance='human' AND stale=0",
                    group,
                    |r| r.get(0),
                )?;
                limit = amount.saturating_sub(done);
                source = Some("random");
                // 按每本书的已抽取数轮流分配，同书内随机排列。
                order = "origin IS NULL,
                    row_number() OVER (PARTITION BY book ORDER BY origin IS NULL, random()) + coalesce(done,0), random()";
                "status='pending' AND stale=0 AND (origin IS NULL OR origin='random')"
            }
            "synthesis" if split == "train" => {
                order = "row_number() OVER (PARTITION BY book ORDER BY random()) + coalesce(done,0),random()";
                "status='pending' AND stale=0 AND (origin IS NULL OR origin='synthesis')"
            }
            "uncertain" | "audit" if split == "train" => {
                if mode == "audit" {
                    let n: usize = tx.query_row(
                        "SELECT count(*) FROM pool WHERE category=? AND genre=? AND split=?
                        AND status='review' AND provenance='llm_synth' AND stale=0",
                        group,
                        |r| r.get(0),
                    )?;
                    limit = (n * amount.min(100)).div_ceil(100);
                } else {
                    order = "confidence IS NULL,confidence ASC,random()";
                }
                "status='review' AND provenance='llm_synth' AND stale=0"
            }
            "doubt" => "status='doubt'",
            "stale" => "stale!=0",
            "browse" => "1",
            _ => return Err("请选择适用的抽样方式".into()),
        };
        let sql = format!(
            "SELECT s.id,s.unit,s.offset,s.layer,s.category,s.surface,s.excerpt,s.status,s.scores,
                    s.book,s.stale,s.origin,s.provenance FROM pool s LEFT JOIN (SELECT book,count(*) done FROM pool
            WHERE category=?1 AND origin=?4 AND status!='pending' GROUP BY book) USING(book)
            WHERE category=?1 AND genre=?2 AND split=?3
                           AND ({selection}) ORDER BY {order} LIMIT ?"
        );
        let mut rows = tx
            .prepare(&sql)?
            .query_map(params![category, genre, split, source.unwrap_or(mode), limit], Self::row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(origin) = source {
            let mut claim =
                tx.prepare("UPDATE samples SET origin=? WHERE id=? AND origin IS NULL")?;
            for row in &mut rows {
                claim.execute(params![origin, row["id"].as_i64()])?;
                row["origin"] = json!(origin);
            }
        }
        tx.commit()?;
        Ok(json!(rows))
    }

    pub fn export_sets(
        &self,
        dir: &Path,
        include_synth: bool,
        include_manual: bool,
    ) -> Result<Value> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let mut stats = json!({});
        for split in ["train", "calibration", "blind_test"] {
            let mut out = BufWriter::new(File::create(dir.join(format!("{split}.jsonl")))?);
            let mut query = tx.prepare(
                "SELECT id FROM pool WHERE split=?1 AND stale=0 AND selected IS NOT NULL AND (
                 (status='confirmed' AND origin='random' AND provenance='human')
                 OR (split='train' AND (origin IN ('random','synthesis') OR (?2 AND origin IN ('manual','legacy')))
                 AND ((status='confirmed' AND provenance IN ('human','assisted','llm_verified','llm_corrected','legacy'))
                    OR (?3 AND origin='synthesis' AND status='review' AND provenance='llm_synth'))))
                 ORDER BY category,book,offset,id",
            )?;
            let mut count = 0;
            for id in query.query_map(params![split, include_manual, include_synth], |r| {
                r.get::<_, i64>(0)
            })? {
                let sample = Self::sample(&tx, "", id?)?;
                serde_json::to_writer(&mut out, &sample)?;
                writeln!(out)?;
                count += 1;
            }
            out.flush()?;
            stats[split] = json!(count);
        }
        Ok(stats)
    }

    // 只更新发生变化的候选池。匹配条件变化留待单元重新分析。
    pub fn sync_catalog(&self, matcher: &Value, embedded: &Value) -> Result<usize> {
        use rusqlite::OptionalExtension;
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let mut changed = 0;
        fn rules(doc: &Value) -> BTreeMap<&str, &Value> {
            ["rules", "relation_rules", "morphology_group_rules"]
                .iter()
                .flat_map(|k| doc[*k].as_array().into_iter().flatten())
                .map(|r| (r["id"].as_str().unwrap(), r))
                .collect()
        }
        let live = rules(matcher);
        let built = rules(embedded);
        let ids = tx
            .prepare(
                "SELECT DISTINCT rule_id FROM samples WHERE rule_id IS NOT NULL AND archived=0",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            let rule = live.get(id.as_str()).copied().unwrap_or(&Value::Null);
            let pool = &rule["disambiguation_pool"];
            let mut shape = rule.clone();
            let mut engine = built.get(id.as_str()).copied().cloned().unwrap_or_default();
            for item in [&mut shape, &mut engine] {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("disambiguation_pool");
                    obj.remove("deterministic");
                }
            }
            if let Some(obj) = shape.as_object_mut() {
                obj.insert("hard_branches".into(), pool["hard_branches"].clone());
            }
            if let Some(obj) = engine.as_object_mut() {
                let built_pool =
                    &built.get(id.as_str()).copied().unwrap_or(&Value::Null)["disambiguation_pool"];
                obj.insert("hard_branches".into(), built_pool["hard_branches"].clone());
            }
            let policy = pool.to_string();
            let signature = shape.to_string();
            let last: Option<String> = tx
                .query_row("SELECT shape FROM rule_shapes WHERE id=?", [&id], |r| {
                    r.get(0)
                })
                .optional()?;
            if last.as_ref() != Some(&signature) {
                if last.is_some() {
                    changed += tx.execute(
                        "UPDATE samples SET stale=3 WHERE rule_id=? AND policy IS NOT NULL
                        AND stale NOT IN (2,3) AND archived=0",
                        [&id],
                    )?;
                }
                tx.execute(
                    "INSERT OR REPLACE INTO rule_shapes VALUES(?,?)",
                    params![id, signature],
                )?;
            }
            let previous: Option<String> = tx
                .query_row("SELECT policy FROM rule_cache WHERE id=?", [&id], |r| {
                    r.get(0)
                })
                .optional()?;
            let same = previous.as_deref() == Some(&policy);
            if pool.is_null() || shape != engine
            {
                changed+=tx.execute("UPDATE samples SET stale=3 WHERE rule_id=? AND stale NOT IN (2,3) AND archived=0",[&id])?;
                continue;
            }
            if !same {
                tx.execute(
                    "INSERT OR REPLACE INTO rule_cache VALUES(?,?)",
                    params![id, policy],
                )?;
            }
            // 先收集待同步行再执行写回，避免按 sample_rule(rule_id,policy) 扫描时因更新 policy=1 触发重复命中。
            let matched = tx
                .prepare(
                    "SELECT id,point,status,stale,category FROM samples WHERE rule_id=?
                    AND archived=0 AND stale NOT IN (2,3) AND (policy IS NULL OR ?=0)",
                )?
                .query_map(params![id, same], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (sid, blob, status, stale, category) in matched {
                if category != rule["entry_id"] {
                    tx.execute("UPDATE samples SET stale=3 WHERE id=?", [sid])?;
                    continue;
                }
                let mut point: DecisionPoint = rmp_serde::from_slice(&blob)?;
                let before = options(&point);
                point.initial_tier = serde_json::from_value(pool["default_tier"].clone())?;
                let fallback = point
                    .options
                    .iter()
                    .find(|o| o.is_fallback)
                    .map(|o| o.option_id.clone());
                point.options = pool["candidate_pool"]
                    .as_array()
                    .ok_or("缺少候选")?
                    .iter()
                    .map(|key| {
                        let key = key.as_str().unwrap();
                        let display = &pool["sense_display_map"][key];
                        readux_nlp::disambiguation::DecisionOption {
                            option_id: key.to_owned(),
                            global_slot_key: Some(format!("{category}::{key}")),
                            label: display["label"].as_str().unwrap_or_default().into(),
                            gloss: display["gloss"].as_str().unwrap_or_default().into(),
                            is_fallback: fallback.as_deref() == Some(key),
                        }
                    })
                    .collect();
                let after = options(&point);
                let review = stale == 1 || (before != after && status != "pending");
                changed += tx.execute(
                    "UPDATE samples SET point=?,options=?,stale=?,policy=1 WHERE id=?",
                    params![rmp_serde::to_vec_named(&point)?, after, review, sid],
                )?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }
}
