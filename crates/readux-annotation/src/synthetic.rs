use super::*;

fn analyze_example(
    service: &dyn AnnotationAnalyzer,
    line: &str,
    category: &str,
    sense: &str,
) -> Result<(AnnotationL9Output, String)> {
    let fields = line.split('\t').map(str::trim).collect::<Vec<_>>();
    let (prev, sentence, next, reason) = match fields.as_slice() {
        [sentence] => ("", *sentence, "", ""),
        [prev, sentence, next, reason] => (*prev, *sentence, *next, *reason),
        _ => return Err("请填写本句或四列 TSV".into()),
    };
    let (before, rest) = sentence.split_once('【').ok_or("缺少【目标】")?;
    let (target, after) = rest.split_once('】').ok_or("缺少右括号】")?;
    let start = prev.chars().count() + before.chars().count();
    let range = [start, start + target.chars().count()];
    let text = format!("{prev}{before}{target}{after}{next}");
    let input = readux_nlp::prepare::prepare_text(&text);
    let routing = readux_nlp::routing::route_text(&input.text, Default::default());
    let mut out = service.analyze_l9_for_annotation(
        &input,
        &routing,
        service.cancellation_generation(),
        false,
    )?;
    let decisions = &mut out.disambiguation.decisions;
    decisions.retain(|record| {
        let point = &record.point;
        let [a, b] = point.target_char_range;
        range[0] <= a
            && b <= range[1]
            && readux_nlp::disambiguation::target_layer_and_category(&point.target).1 == category
    });
    if decisions.len() > 1 && decisions.iter().any(|d| d.point.target_char_range == range) {
        decisions.retain(|d| d.point.target_char_range == range);
    }
    if let [record] = decisions.as_mut_slice() {
        Workspace::overlay_point_from_catalog(&mut record.point);
    } else if decisions.is_empty() {
        return Err(format!("标记「{target}」内未识别到条目 {category}").into());
    } else {
        return Err("标记内有多个相同条目，请缩小范围".into());
    }
    let point = &out.disambiguation.decisions[0].point;
    if !point.options.iter().any(|o| o.option_id == sense) {
        return Err(format!("当前候选义项中缺少 {sense}").into());
    }
    Ok((out, reason.to_owned()))
}

impl Workspace {
    pub fn refresh_examples(
        &self,
        service: &dyn AnnotationAnalyzer,
        units: &[usize],
    ) -> Result<Value> {
        let examples = self.with_read_db(|db| {
            let mut query = db.prepare(
                "SELECT e.unit,e.original,s.category,e.sense FROM synthetic_examples e
                 JOIN samples s ON s.book='synthetic' AND s.version='1' AND s.unit=e.unit
                 WHERE s.archived=0 AND e.unit IN (SELECT value FROM json_each(?))",
            )?;
            let rows = query.query_map([serde_json::to_string(units)?], |r| {
                Ok((
                    r.get::<_, usize>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        let mut updates = Vec::new();
        let mut errors = Vec::new();
        for (unit, line, category, sense) in examples {
            match analyze_example(service, &line, &category, &sense) {
                Ok((out, _)) => updates.push((unit, out)),
                Err(e) => errors.push(format!("第 {unit} 段：{e}")),
            }
        }
        if updates.is_empty() && !errors.is_empty() {
            return Err(errors.join("；").into());
        }
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let count = updates.len();
            for (unit, out) in updates {
                Self::persist_example(&tx, unit, &out)?;
            }
            tx.commit()?;
            let rows = if units.len() == 1 {
                Self::rows(db, "synthetic", "1", Some(units[0]))?
            } else {
                Vec::new()
            };
            Ok(json!({"rows":rows,"decisions":count,"errors":errors}))
        })
    }

    fn persist_example(tx: &Connection, unit: usize, out: &AnnotationL9Output) -> Result<()> {
        Self::persist_unit_decisions_with_scope(
            tx,
            "synthetic",
            "1",
            unit,
            0,
            [0, out.text.chars().count()],
            &out.text,
            &out.disambiguation,
            &out.sentence_starts,
            &RefreshScope::All,
            None,
        )
    }

    pub fn import_examples(
        &self,
        service: &dyn AnnotationAnalyzer,
        request: &Value,
    ) -> Result<Value> {
        let field = |key: &str| request[key].as_str().unwrap_or_default();
        let category = field("category");
        let sense = field("sense");
        let method = field("method");
        let model = field("model");
        let mut existing_keys: std::collections::HashSet<(i64, usize, usize)> = self.with_read_db(|db| {
            let mut q = db.prepare(
                "SELECT s.sentence_hash, sp.point FROM samples s
                 JOIN sample_payloads sp ON sp.sample_id = s.id
                 WHERE s.archived = 0 AND s.category = ?1 AND s.sentence_hash IS NOT NULL",
            )?;
            let mut set = std::collections::HashSet::new();
            let mut rows = q.query([category])?;
            while let Some(r) = rows.next()? {
                let h: i64 = r.get(0)?;
                let blob: Vec<u8> = r.get(1)?;
                if let Ok(pt) = rmp_serde::from_slice::<readux_nlp::disambiguation::DecisionPoint>(&blob) {
                    let [a, b] = pt.target_char_range;
                    set.insert((h, a, b));
                }
            }
            Ok(set)
        })?;
        let mut accepted = Vec::new();
        let mut errors = Vec::new();
        for (i, line) in field("text").lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match analyze_example(service, line, category, sense) {
                Ok((out, reason)) => {
                    let rec = &out.disambiguation.decisions[0];
                    let sent_idx = rec.point.logical_sentence_idx;
                    let sent_text = out
                        .disambiguation
                        .sentences
                        .get(sent_idx)
                        .map(|s| s.sentence_text.as_str())
                        .unwrap_or(out.text.as_str());
                    let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(sent_text));
                    let [a, b] = rec.point.target_char_range;
                    if !existing_keys.insert((sent_hash, a, b)) {
                        errors.push(json!({"line":line,"number":i+1,"error":"库中或本批已存在相同句子与目标区间，已跳过重复"}));
                        continue;
                    }
                    accepted.push((line, out, reason));
                }
                Err(e) => errors.push(json!({"line":line,"number":i+1,"error":e.to_string()})),
            }
        }
        let count = accepted.len();
        if count > 0 {
            self.with_write_db(|db| {
                let tx = db.transaction()?;
                tx.execute(
                    "INSERT OR IGNORE INTO corpus(book,version,author,genre,split)
                     VALUES('synthetic','1','','合成例句','train')",
                    [],
                )?;
                let batch: usize = tx.query_row(
                    "SELECT coalesce(max(unit),0)+1 FROM synthetic_examples",
                    [],
                    |r| r.get(0),
                )?;
                for (i, (line, out, reason)) in accepted.into_iter().enumerate() {
                    let unit = batch + i;
                    Self::persist_example(&tx, unit, &out)?;
                    tx.prepare_cached(
                        "INSERT INTO synthetic_examples(unit,batch,method,model,original,sense)
                         VALUES(?,?,?,?,?,?)",
                    )?
                    .execute(params![unit, batch, method, model, line, sense])?;
                    tx.prepare_cached(
                        "UPDATE samples SET status='review',suggestion=?1,selected=?1,reason=?2,
                         origin='synthesis',provenance='llm_synth',assisted=1,
                         model=CASE WHEN ?3!='manual' THEN ?3||':'||?4 END,rubric_version=?5
                         WHERE book='synthetic' AND version='1' AND unit=?6 AND archived=0",
                    )?
                    .execute(params![
                        sense,
                        reason,
                        method,
                        model,
                        request["revision"].as_i64(),
                        unit
                    ])?;
                }
                record_workspace_meta(&tx)?;
                tx.commit()?;
                Ok(())
            })?;
        }
        Ok(json!({"count":count,"errors":errors}))
    }
}
