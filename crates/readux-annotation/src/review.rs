//! 人工审核提交、模型建议记录、过期标记清理与按状态导出。
use super::*;

impl Workspace {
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

    pub fn save_note(&self, book: &str, id: i64, note: &str) -> Result<Value> {
        self.with_write_db(|db| {
            let changed = db.execute(
                "UPDATE samples SET note=?1, updated_at=?2 WHERE book=?3 AND id=?4 AND archived=0",
                params![note, now_epoch_secs(), book, id],
            )?;
            Ok(json!(changed == 1))
        })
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
                let now = now_epoch_secs();
                db.execute(
                    "UPDATE samples
                     SET archived=1, stale=0, archive_reason='manual', updated_at=?1
                     WHERE id=?2 AND (?3='' OR book=?3) AND archived=0",
                    params![now, id, book],
                )?;
                return Ok(json!({ "id": id, "archived": true }));
            }
            if status == "keep_unmatched" {
                let now = now_epoch_secs();
                db.execute(
                    "UPDATE samples SET stale=0, suppressed_by=NULL, updated_at=?1
                     WHERE id=?2 AND (?3='' OR book=?3) AND archived=0",
                    params![now, id, book],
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
            db.prepare_cached(
                "UPDATE samples SET status=?1,
                 selected=CASE WHEN ?1='review' AND origin='synthesis' THEN suggestion ELSE ?2 END,
                 scores=?3,note=?4,
                 origin=CASE WHEN ?1='pending' AND origin IN ('synthesis','chat_reserved') THEN NULL WHEN origin='chat_reserved' THEN 'manual' ELSE coalesce(origin,'manual') END,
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
                 stale=CASE WHEN ?1='confirmed' THEN 0 ELSE stale END,
                 updated_at=?6 WHERE id=?5",
            )?.execute(params![status, selected, scores_json, note, id, now_epoch_secs()])?;
            db.prepare_cached(
                "UPDATE model_predictions
                 SET disagree_label = CASE
                     WHEN ?1='confirmed' AND ?2 IS NOT NULL AND pred_option!=?2 THEN 1
                     ELSE 0
                 END
                 WHERE sample_id=?3",
            )?
            .execute(params![status, selected, id])?;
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
            if db.prepare_cached(
                "UPDATE samples SET suggestion=?1,reason=?2,model=?3,confidence=?4,rubric_version=?5,
                 status=CASE WHEN status='doubt' THEN 'doubt' ELSE 'confirmed' END,
                 origin=CASE WHEN ?6 THEN 'synthesis' ELSE coalesce(origin,'manual') END,
                 provenance=CASE WHEN ?6 OR origin='synthesis' THEN 'llm_synth' ELSE 'llm_assist' END,assisted=1,
                 selected=CASE WHEN status='doubt' THEN selected ELSE ?1 END,
                 stale=CASE WHEN status='doubt' THEN stale ELSE 0 END
                 WHERE id=?7 AND stale!=2 AND status IN ('pending','review','doubt')",
            )?.execute(params![option, reason, format!("api:{model}"), confidence, revision, synthesis, id]
            )? == 0
            {
                return Err("仅待标注或存疑样本支持生成模型标注".into());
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

fn normalize_scores(sample: &Value, raw: &BTreeMap<String, f64>) -> Result<BTreeMap<String, f64>> {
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
    let max_score = scores.values().copied().fold(f64::NEG_INFINITY, f64::max);
    if let Some(pref) = preferred {
        if let Some(&val) = scores.get(pref) {
            if (val - max_score).abs() < 1e-6 {
                return Ok(pref.to_owned());
            }
        }
    }
    let options = sample["point"]["options"].as_array().ok_or("无效候选项")?;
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
