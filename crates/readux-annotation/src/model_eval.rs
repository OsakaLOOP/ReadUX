//! 本地 ONNX 模型登记、批量推理存取、错误核查归因与两轮模型效果对比。
use super::*;
use rusqlite::types::Value as SqlVal;
use std::collections::{BTreeMap, HashMap, HashSet};

/// 按句分组的待推理样本集合，确保同一句子只做一次编码。
#[derive(Debug, Clone)]
pub struct ScanSentenceGroup {
    pub sentence: SentenceInput,
    pub items: Vec<ScanSampleItem>,
}

#[derive(Debug, Clone)]
pub struct ScanSampleItem {
    pub sample_id: i64,
    pub point: DecisionPoint,
    pub selected: Option<String>,
    pub fallback_option: Option<String>,
}

/// 单条样本的 ONNX 推理落盘记录。
#[derive(Debug, Clone)]
pub struct ModelPredictionInput {
    pub sample_id: i64,
    pub pred_option: String,
    pub confidence: f64,
    pub second_option: Option<String>,
    pub margin: f64,
    pub scores_json: String,
    pub disagree_rule: bool,
    pub disagree_label: bool,
}

/// 构造共享的模型筛选 SQL 片段（同时服务于单书分页 `query_page` 与跨书 `training_draw`）。
/// `sample_alias` 为主表别名（如 `"s"` 或 `"pool"`）。
pub(super) fn build_model_filter_sql(
    sample_alias: &str,
    model_sha: &str,
    compare_sha: &str,
    mode: &str,
    threshold: f64,
    params: &mut Vec<SqlVal>,
) -> Option<String> {
    let sha = model_sha.trim();
    let mode = mode.trim();
    if sha.is_empty() || mode.is_empty() {
        return None;
    }
    let cmp = compare_sha.trim();
    match mode {
        "high_conf_err" => {
            params.push(sha.to_owned().into());
            params.push(threshold.into());
            Some(format!(
                "EXISTS(SELECT 1 FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id={sample_alias}.id AND mp.disagree_label=1 AND mp.confidence>=?)"
            ))
        }
        "unaudited_err" => {
            params.push(sha.to_owned().into());
            params.push(threshold.into());
            params.push(sha.to_owned().into());
            Some(format!(
                "EXISTS(SELECT 1 FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id={sample_alias}.id AND mp.disagree_label=1 AND mp.confidence>=?) \
                 AND NOT EXISTS(SELECT 1 FROM error_audits ea WHERE ea.model_sha256=? AND ea.sample_id={sample_alias}.id)"
            ))
        }
        "disagree_rule" => {
            params.push(sha.to_owned().into());
            params.push(threshold.into());
            Some(format!(
                "EXISTS(SELECT 1 FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id={sample_alias}.id AND mp.disagree_rule=1 AND mp.confidence>=?)"
            ))
        }
        "low_margin" => {
            params.push(sha.to_owned().into());
            Some(format!(
                "EXISTS(SELECT 1 FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id={sample_alias}.id AND mp.margin<=0.25)"
            ))
        }
        "regression" if !cmp.is_empty() => {
            // 旧模型(cmp)对，新模型(sha)错
            params.push(sha.to_owned().into());
            params.push(cmp.to_owned().into());
            Some(format!(
                "{sample_alias}.status='confirmed' \
                 AND EXISTS(SELECT 1 FROM model_predictions mp_new WHERE mp_new.model_sha256=? AND mp_new.sample_id={sample_alias}.id AND mp_new.disagree_label=1) \
                 AND EXISTS(SELECT 1 FROM model_predictions mp_old WHERE mp_old.model_sha256=? AND mp_old.sample_id={sample_alias}.id AND mp_old.disagree_label=0)"
            ))
        }
        "fixed" if !cmp.is_empty() => {
            // 旧模型(cmp)错，新模型(sha)对
            params.push(sha.to_owned().into());
            params.push(cmp.to_owned().into());
            Some(format!(
                "{sample_alias}.status='confirmed' \
                 AND EXISTS(SELECT 1 FROM model_predictions mp_new WHERE mp_new.model_sha256=? AND mp_new.sample_id={sample_alias}.id AND mp_new.disagree_label=0) \
                 AND EXISTS(SELECT 1 FROM model_predictions mp_old WHERE mp_old.model_sha256=? AND mp_old.sample_id={sample_alias}.id AND mp_old.disagree_label=1)"
            ))
        }
        "prev_model_err" => {
            let target_sha = if cmp.is_empty() { sha } else { cmp };
            params.push(target_sha.to_owned().into());
            Some(format!(
                "EXISTS(SELECT 1 FROM error_audits ea WHERE ea.model_sha256=? AND ea.sample_id={sample_alias}.id AND ea.verdict='model_error')"
            ))
        }
        "audited" => {
            params.push(sha.to_owned().into());
            Some(format!(
                "EXISTS(SELECT 1 FROM error_audits ea WHERE ea.model_sha256=? AND ea.sample_id={sample_alias}.id)"
            ))
        }
        _ => None,
    }
}

impl Workspace {
    /// 登记或更新本地 ONNX 模型记录。
    pub fn register_onnx_model(
        &self,
        model_sha256: &str,
        name: &str,
        resolver_id: &str,
        dir_path: &str,
    ) -> Result<Value> {
        let now = now_epoch_secs();
        let base_name = name.trim();
        let short_sha: String = model_sha256.chars().take(6).collect();
        self.with_write_db(|db| {
            // 若已有其他模型占用同名，自动追加短哈希避免下拉列表无法分辨
            let dup: i64 = db.query_row(
                "SELECT count(*) FROM model_registry WHERE name=?1 AND model_sha256!=?2",
                params![base_name, model_sha256],
                |r| r.get(0),
            )?;
            let final_name = if dup > 0 && !short_sha.is_empty() && !base_name.contains(&short_sha) {
                format!("{base_name} ({short_sha})")
            } else {
                base_name.to_owned()
            };
            db.execute(
                "INSERT INTO model_registry(model_sha256, name, resolver_id, dir_path, registered_at)
                 VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(model_sha256) DO UPDATE SET
                   name=CASE WHEN model_registry.name != '' THEN model_registry.name ELSE excluded.name END,
                   resolver_id=excluded.resolver_id,
                   dir_path=excluded.dir_path",
                params![model_sha256, &final_name, resolver_id, dir_path, now],
            )?;
            let stored_name: String = db.query_row(
                "SELECT name FROM model_registry WHERE model_sha256=?1",
                [model_sha256],
                |r| r.get(0),
            )?;
            Ok(json!({
                "model_sha256": model_sha256,
                "name": stored_name,
                "resolver_id": resolver_id,
                "dir_path": dir_path,
                "registered_at": now,
            }))
        })
    }

    /// 重命名已登记的本地 ONNX 模型。
    pub fn rename_onnx_model(&self, model_sha256: &str, name: &str) -> Result<Value> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("模型名称不能为空".into());
        }
        self.with_write_db(|db| {
            let updated = db.execute(
                "UPDATE model_registry SET name=?1 WHERE model_sha256=?2",
                params![trimmed, model_sha256],
            )?;
            if updated == 0 {
                return Err(format!("未找到模型记录：{model_sha256}").into());
            }
            Ok(json!({
                "model_sha256": model_sha256,
                "name": trimmed,
            }))
        })
    }

    /// 获取已登记模型的本地目录路径。
    pub fn get_onnx_model_dir(&self, model_sha256: &str) -> Result<String> {
        self.with_read_db(|db| {
            let path: String = db
                .query_row(
                    "SELECT dir_path FROM model_registry WHERE model_sha256=?1",
                    [model_sha256],
                    |r| r.get(0),
                )
                .map_err(|_| format!("未找到模型记录：{model_sha256}"))?;
            Ok(path)
        })
    }

    /// 列出所有已登记的本地 ONNX 模型及其推理、高置信错与核查计数。
    pub fn list_onnx_models(&self) -> Result<Value> {
        self.with_read_db(|db| {
            let mut stmt = db.prepare(
                "SELECT m.model_sha256, m.name, m.resolver_id, m.dir_path, m.registered_at,
                        (SELECT count(*) FROM model_predictions mp WHERE mp.model_sha256=m.model_sha256) AS pred_count,
                        (SELECT count(*) FROM model_predictions mp
                         JOIN samples s ON s.id=mp.sample_id
                         WHERE mp.model_sha256=m.model_sha256 AND s.archived=0 AND s.status='confirmed'
                           AND mp.disagree_label=1 AND mp.confidence>=0.85) AS hce_count,
                        (SELECT count(DISTINCT ea.sample_id) FROM error_audits ea WHERE ea.model_sha256=m.model_sha256) AS audit_count
                 FROM model_registry m
                 ORDER BY m.registered_at DESC",
            )?;
            let list = stmt
                .query_map([], |r| {
                    Ok(json!({
                        "model_sha256": r.get::<_, String>(0)?,
                        "name": r.get::<_, String>(1)?,
                        "resolver_id": r.get::<_, String>(2)?,
                        "dir_path": r.get::<_, String>(3)?,
                        "registered_at": r.get::<_, i64>(4)?,
                        "pred_count": r.get::<_, usize>(5)?,
                        "hce_count": r.get::<_, usize>(6)?,
                        "audit_count": r.get::<_, usize>(7)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Value::Array(list))
        })
    }

    /// 删除模型登记及其关联的推理缓存与核查记录。
    pub fn delete_onnx_model(&self, model_sha256: &str) -> Result<Value> {
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            tx.execute("DELETE FROM model_predictions WHERE model_sha256=?1", [model_sha256])?;
            tx.execute("DELETE FROM error_audits WHERE model_sha256=?1", [model_sha256])?;
            let removed = tx.execute("DELETE FROM model_registry WHERE model_sha256=?1", [model_sha256])?;
            tx.commit()?;
            Ok(json!({ "deleted": removed > 0 }))
        })
    }

    /// 收集待推理样本，按 `(book, ctx_version, unit, sentence)` 分组，同句共享一次编码。
    pub fn collect_scan_groups(
        &self,
        model_sha256: &str,
        book_filter: Option<&str>,
        category_filter: Option<&str>,
        scope: &str,
        force: bool,
    ) -> Result<Vec<ScanSentenceGroup>> {
        self.with_read_db(|db| {
            let mut where_sql = String::from("s.archived=0 AND s.stale=0 AND s.layer!='attachment'");
            let mut sql_params: Vec<SqlVal> = Vec::new();
            if scope != "all" {
                where_sql.push_str(" AND s.status IN ('confirmed','review','doubt')");
            }
            if let Some(book) = book_filter.filter(|b| !b.is_empty()) {
                where_sql.push_str(" AND s.book=?");
                sql_params.push(book.to_owned().into());
            }
            if let Some(cat) = category_filter.filter(|c| !c.is_empty()) {
                where_sql.push_str(" AND s.category=?");
                sql_params.push(cat.to_owned().into());
            }
            if !force {
                where_sql.push_str(
                    " AND NOT EXISTS(SELECT 1 FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=s.id)",
                );
                sql_params.push(model_sha256.to_owned().into());
            }

            let sql = format!(
                "SELECT s.id, s.book, coalesce(s.context_version, s.version) AS ctx_ver,
                        s.unit, s.sentence, CASE WHEN s.status='confirmed' THEN s.selected ELSE NULL END, s.fallback_option,
                        p.point, c.payload
                 FROM samples s
                 JOIN sample_payloads p ON p.sample_id = s.id
                 JOIN contexts c
                   ON c.book = s.book
                  AND c.version = coalesce(s.context_version, s.version)
                  AND c.unit = s.unit
                  AND c.sentence = s.sentence
                 WHERE {where_sql}
                 ORDER BY s.book, ctx_ver, s.unit, s.sentence, s.id"
            );
            let mut stmt = db.prepare(&sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(sql_params.iter()))?;

            let mut groups: Vec<ScanSentenceGroup> = Vec::new();
            let mut current_key: Option<(String, String, usize, usize)> = None;

            while let Some(r) = rows.next()? {
                let sample_id: i64 = r.get(0)?;
                let book: String = r.get(1)?;
                let ctx_ver: String = r.get(2)?;
                let unit: usize = r.get(3)?;
                let sentence_idx: usize = r.get(4)?;
                let selected: Option<String> = r.get(5)?;
                let fallback_option: Option<String> = r.get(6)?;
                let point_blob: Vec<u8> = r.get(7)?;
                let ctx_blob: Vec<u8> = r.get(8)?;

                let Ok(mut point) = rmp_serde::from_slice::<DecisionPoint>(&point_blob) else {
                    continue;
                };
                Workspace::overlay_point_from_catalog(&mut point);
                let fb = fallback_option.or_else(|| fallback_option_of(&point));

                let key = (book, ctx_ver, unit, sentence_idx);
                if current_key.as_ref() != Some(&key) {
                    let Ok(sentence) = rmp_serde::from_slice::<SentenceInput>(&ctx_blob) else {
                        continue;
                    };
                    current_key = Some(key);
                    groups.push(ScanSentenceGroup {
                        sentence,
                        items: Vec::new(),
                    });
                }
                if let Some(last) = groups.last_mut() {
                    last.items.push(ScanSampleItem {
                        sample_id,
                        point,
                        selected,
                        fallback_option: fb,
                    });
                }
            }
            Ok(groups)
        })
    }

    /// 批量写入 ONNX 推理结果。
    pub fn save_model_predictions(
        &self,
        model_sha256: &str,
        preds: &[ModelPredictionInput],
    ) -> Result<usize> {
        if preds.is_empty() {
            return Ok(0);
        }
        let now = now_epoch_secs();
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            {
                let mut stmt = tx.prepare_cached(
                    "INSERT INTO model_predictions(
                        model_sha256, sample_id, pred_option, confidence,
                        second_option, margin, scores_json,
                        disagree_rule, disagree_label, inferred_at
                     ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                     ON CONFLICT(model_sha256, sample_id) DO UPDATE SET
                        pred_option=excluded.pred_option,
                        confidence=excluded.confidence,
                        second_option=excluded.second_option,
                        margin=excluded.margin,
                        scores_json=excluded.scores_json,
                        disagree_rule=excluded.disagree_rule,
                        disagree_label=excluded.disagree_label,
                        inferred_at=excluded.inferred_at",
                )?;
                for p in preds {
                    stmt.execute(params![
                        model_sha256,
                        p.sample_id,
                        p.pred_option,
                        p.confidence,
                        p.second_option,
                        p.margin,
                        p.scores_json,
                        i32::from(p.disagree_rule),
                        i32::from(p.disagree_label),
                        now,
                    ])?;
                }
            }
            tx.commit()?;
            Ok(preds.len())
        })
    }

    /// 记录人工对模型错误的核查归因；若归因为 `label_error` 且提供新义项，则同步更新 `samples`。
    pub fn record_error_audit(
        &self,
        book: &str,
        model_sha256: &str,
        sample_id: i64,
        verdict: &str,
        choice: Option<String>,
        note: &str,
    ) -> Result<Value> {
        if !matches!(
            verdict,
            "model_error" | "label_error" | "ambiguous" | "rule_issue"
        ) {
            return Err("无效的核查归类".into());
        }

        // 先读取当前样本与模型预测快照
        let (label_before, existing_note, pred_option, pred_confidence) = self.with_read_db(|db| {
            use rusqlite::OptionalExtension;
            let (sel, cur_note): (Option<String>, String) = db
                .query_row(
                    "SELECT selected, coalesce(note, '') FROM samples WHERE id=?1 AND archived=0",
                    [sample_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|_| "未找到对应样本")?;
            let pred: Option<(String, f64)> = db
                .query_row(
                    "SELECT pred_option, confidence FROM model_predictions WHERE model_sha256=?1 AND sample_id=?2",
                    params![model_sha256, sample_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (po, pc) = pred.unwrap_or_else(|| (String::new(), 0.0));
            Ok((sel, cur_note, po, pc))
        })?;

        let label_after = if verdict == "label_error" {
            let new_opt = choice
                .filter(|c| !c.trim().is_empty())
                .or_else(|| (!pred_option.is_empty()).then(|| pred_option.clone()))
                .ok_or("改标需要指定正确的义项")?;
            let merged_note = if note.trim().is_empty() {
                existing_note
            } else {
                note.trim().to_owned()
            };
            self.review(
                book,
                sample_id,
                "confirmed",
                Some(new_opt.clone()),
                None,
                &merged_note,
            )?;
            Some(new_opt)
        } else {
            label_before.clone()
        };

        let now = now_epoch_secs();
        self.with_write_db(|db| {
            db.execute(
                "INSERT INTO error_audits(
                    model_sha256, sample_id, pred_option, pred_confidence,
                    label_before, label_after, verdict, note, audited_at
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    model_sha256,
                    sample_id,
                    pred_option,
                    pred_confidence,
                    label_before,
                    label_after,
                    verdict,
                    note.trim(),
                    now,
                ],
            )?;
            let sample = Self::sample(db, book, sample_id)?;
            Ok(json!({
                "sample": sample,
                "audit": {
                    "model_sha256": model_sha256,
                    "sample_id": sample_id,
                    "pred_option": pred_option,
                    "pred_confidence": pred_confidence,
                    "label_before": label_before,
                    "label_after": label_after,
                    "verdict": verdict,
                    "note": note.trim(),
                    "audited_at": now,
                }
            }))
        })
    }

    /// 批量读取指定样本集合的 ONNX 预测、最新核查记录及可选的对比模型预测。
    pub fn model_predictions_for_ids(
        &self,
        model_sha256: &str,
        compare_sha256: Option<&str>,
        ids: &[i64],
    ) -> Result<Value> {
        if model_sha256.trim().is_empty() || ids.is_empty() {
            return Ok(json!({}));
        }
        let ids_json = serde_json::to_string(ids)?;
        self.with_read_db(|db| {
            let mut map: serde_json::Map<String, Value> = serde_json::Map::new();
            {
                let mut stmt = db.prepare(
                    "SELECT sample_id, pred_option, confidence, second_option, margin,
                            scores_json, disagree_rule, disagree_label
                     FROM model_predictions
                     WHERE model_sha256=?1 AND sample_id IN (SELECT value FROM json_each(?2))",
                )?;
                let mut rows = stmt.query(params![model_sha256, &ids_json])?;
                while let Some(r) = rows.next()? {
                    let sid: i64 = r.get(0)?;
                    let scores_str: String = r.get(5)?;
                    let scores: Value = serde_json::from_str(&scores_str).unwrap_or_else(|_| json!({}));
                    map.insert(
                        sid.to_string(),
                        json!({
                            "pred_option": r.get::<_, String>(1)?,
                            "confidence": r.get::<_, f64>(2)?,
                            "second_option": r.get::<_, Option<String>>(3)?,
                            "margin": r.get::<_, f64>(4)?,
                            "scores": scores,
                            "disagree_rule": r.get::<_, i32>(6)? != 0,
                            "disagree_label": r.get::<_, i32>(7)? != 0,
                            "audit": Value::Null,
                            "compare": Value::Null,
                        }),
                    );
                }
            }
            // 最新核查记录
            {
                let mut stmt = db.prepare(
                    "SELECT ea.sample_id, ea.verdict, ea.note, ea.audited_at, ea.label_before, ea.label_after
                     FROM error_audits ea
                     WHERE ea.model_sha256=?1
                       AND ea.sample_id IN (SELECT value FROM json_each(?2))
                     ORDER BY ea.audited_at DESC, ea.id DESC",
                )?;
                let mut rows = stmt.query(params![model_sha256, &ids_json])?;
                let mut seen: HashSet<i64> = HashSet::new();
                while let Some(r) = rows.next()? {
                    let sid: i64 = r.get(0)?;
                    if !seen.insert(sid) {
                        continue;
                    }
                    let audit_val = json!({
                        "verdict": r.get::<_, String>(1)?,
                        "note": r.get::<_, String>(2)?,
                        "audited_at": r.get::<_, i64>(3)?,
                        "label_before": r.get::<_, Option<String>>(4)?,
                        "label_after": r.get::<_, Option<String>>(5)?,
                    });
                    if let Some(entry) = map.get_mut(&sid.to_string()) {
                        entry["audit"] = audit_val;
                    }
                }
            }
            // 可选对比模型（旧版）的预测结果
            if let Some(cmp_sha) = compare_sha256.filter(|s| !s.trim().is_empty()) {
                let mut stmt = db.prepare(
                    "SELECT sample_id, pred_option, confidence, disagree_label
                     FROM model_predictions
                     WHERE model_sha256=?1 AND sample_id IN (SELECT value FROM json_each(?2))",
                )?;
                let mut rows = stmt.query(params![cmp_sha, &ids_json])?;
                while let Some(r) = rows.next()? {
                    let sid: i64 = r.get(0)?;
                    let cmp_val = json!({
                        "pred_option": r.get::<_, String>(1)?,
                        "confidence": r.get::<_, f64>(2)?,
                        "disagree_label": r.get::<_, i32>(3)? != 0,
                    });
                    if let Some(entry) = map.get_mut(&sid.to_string()) {
                        entry["compare"] = cmp_val;
                    }
                }
            }
            Ok(Value::Object(map))
        })
    }

    /// 汇总单个模型按词条的表现，以及（当指定 `compare_sha256` 旧模型时）两轮之间针对改过数据与条目的效果对比。
    pub fn model_summary(
        &self,
        model_sha256: &str,
        compare_sha256: Option<&str>,
        split_filter: &str,
        threshold: f64,
    ) -> Result<Value> {
        let cmp = compare_sha256
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != model_sha256);

        self.with_read_db(|db| {
            use rusqlite::OptionalExtension;
            let cmp_registered_at: Option<i64> = if let Some(c) = cmp {
                db.query_row(
                    "SELECT registered_at FROM model_registry WHERE model_sha256=?1",
                    [c],
                    |r| r.get(0),
                )
                .optional()?
            } else {
                None
            };

            // 预读取旧模型下的核查记录（用于统计上轮「模型错」解决率与「标错已修」命中率）
            let mut prev_audits: HashMap<i64, String> = HashMap::new();
            if let Some(c) = cmp {
                let mut astmt = db.prepare(
                    "SELECT sample_id, verdict FROM error_audits WHERE model_sha256=?1 ORDER BY audited_at ASC, id ASC",
                )?;
                let mut arows = astmt.query([c])?;
                while let Some(r) = arows.next()? {
                    prev_audits.insert(r.get(0)?, r.get(1)?);
                }
            }

            // 预读取当前模型下的最新核查记录
            let mut cur_audits: HashMap<i64, String> = HashMap::new();
            {
                let mut astmt = db.prepare(
                    "SELECT sample_id, verdict FROM error_audits WHERE model_sha256=?1 ORDER BY audited_at ASC, id ASC",
                )?;
                let mut arows = astmt.query([model_sha256])?;
                while let Some(r) = arows.next()? {
                    cur_audits.insert(r.get(0)?, r.get(1)?);
                }
            }

            let split_clause = match split_filter.trim() {
                "train" => "AND eff_split='train'",
                "calibration" => "AND eff_split='calibration'",
                "blind_test" => "AND eff_split='blind_test'",
                "eval" => "AND eff_split IN ('calibration','blind_test')",
                _ => "",
            };

            #[derive(Default)]
            struct CatAcc {
                total: usize,
                correct: usize,
                high_conf_total: usize,
                high_conf_correct: usize,
                hce_count: usize,
                unaudited_hce: usize,
                rule_fixes: usize,
                rule_errs: usize,
                // 两版对比（基于共同覆盖的固定样本）
                cmp_shared: usize,
                cmp_old_correct: usize,
                cmp_new_correct: usize,
                cmp_old_hce: usize,
                cmp_new_hce: usize,
                cmp_fixed: usize,
                cmp_regression: usize,
                // 针对改动数据
                prev_model_err_total: usize,
                prev_model_err_fixed: usize,
                prev_label_err_total: usize,
                prev_label_err_matched: usize,
                changed_or_new_total: usize,
                changed_or_new_correct: usize,
            }

            let mut overall = CatAcc::default();
            let mut by_cat: BTreeMap<String, CatAcc> = BTreeMap::new();

            let sql = format!(
                "WITH base AS (
                    SELECT s.id, s.category, s.selected, s.fallback_option, s.updated_at,
                           coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS eff_split
                    FROM samples s
                    LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
                    WHERE s.archived=0 AND s.stale=0 AND s.status='confirmed' AND s.selected IS NOT NULL
                 )
                 SELECT base.id, base.category, base.selected, base.fallback_option, base.updated_at,
                        mp.pred_option, mp.confidence, mp.disagree_label,
                        cmp_mp.pred_option, cmp_mp.confidence, cmp_mp.disagree_label
                 FROM base
                 JOIN model_predictions mp ON mp.model_sha256=?1 AND mp.sample_id=base.id
                 LEFT JOIN model_predictions cmp_mp ON cmp_mp.model_sha256=?2 AND cmp_mp.sample_id=base.id
                 WHERE 1=1 {split_clause}"
            );
            let cmp_param = cmp.unwrap_or("");
            let mut stmt = db.prepare(&sql)?;
            let mut rows = stmt.query(params![model_sha256, cmp_param])?;

            while let Some(r) = rows.next()? {
                let sid: i64 = r.get(0)?;
                let cat: String = r.get(1)?;
                let selected: String = r.get(2)?;
                let fallback: Option<String> = r.get(3)?;
                let updated_at: i64 = r.get(4)?;
                let pred_new: String = r.get(5)?;
                let conf_new: f64 = r.get(6)?;
                let is_correct_new = pred_new == selected;
                let is_hc_new = conf_new >= threshold;
                let is_hce_new = !is_correct_new && is_hc_new;

                let pred_old: Option<String> = r.get(8)?;
                let conf_old: Option<f64> = r.get(9)?;

                let audited_cur = cur_audits.contains_key(&sid);
                let prev_verdict = prev_audits.get(&sid).map(String::as_str);

                let is_changed_or_new = match (pred_old.is_some(), cmp_registered_at) {
                    (false, _) if cmp.is_some() => true,
                    (true, Some(reg_at)) => updated_at > reg_at || prev_verdict == Some("label_error"),
                    _ => false,
                };

                let update = |acc: &mut CatAcc| {
                    acc.total += 1;
                    if is_correct_new {
                        acc.correct += 1;
                    }
                    if is_hc_new {
                        acc.high_conf_total += 1;
                        if is_correct_new {
                            acc.high_conf_correct += 1;
                        } else {
                            acc.hce_count += 1;
                            if !audited_cur {
                                acc.unaudited_hce += 1;
                            }
                        }
                        if let Some(fb) = fallback.as_deref() {
                            if pred_new != fb {
                                if is_correct_new {
                                    acc.rule_fixes += 1;
                                } else if fb == selected {
                                    acc.rule_errs += 1;
                                }
                            }
                        }
                    }

                    if cmp.is_some() {
                        if let (Some(po), Some(co)) = (pred_old.as_deref(), conf_old) {
                            let is_correct_old = po == selected;
                            let is_hce_old = !is_correct_old && co >= threshold;
                            if !is_changed_or_new {
                                acc.cmp_shared += 1;
                                if is_correct_old {
                                    acc.cmp_old_correct += 1;
                                }
                                if is_correct_new {
                                    acc.cmp_new_correct += 1;
                                }
                                if is_hce_old {
                                    acc.cmp_old_hce += 1;
                                }
                                if is_hce_new {
                                    acc.cmp_new_hce += 1;
                                }
                                if !is_correct_old && is_correct_new {
                                    acc.cmp_fixed += 1;
                                } else if is_correct_old && !is_correct_new {
                                    acc.cmp_regression += 1;
                                }
                            }
                        }
                        if prev_verdict == Some("model_error") {
                            acc.prev_model_err_total += 1;
                            if is_correct_new {
                                acc.prev_model_err_fixed += 1;
                            }
                        }
                        if prev_verdict == Some("label_error") {
                            acc.prev_label_err_total += 1;
                            if is_correct_new {
                                acc.prev_label_err_matched += 1;
                            }
                        }
                        if is_changed_or_new {
                            acc.changed_or_new_total += 1;
                            if is_correct_new {
                                acc.changed_or_new_correct += 1;
                            }
                        }
                    }
                };

                update(&mut overall);
                update(by_cat.entry(cat).or_default());
            }

            let ratio = |num: usize, den: usize| -> Option<f64> {
                if den == 0 {
                    None
                } else {
                    Some((num as f64 / den as f64 * 10000.0).round() / 10000.0)
                }
            };

            let to_json = |acc: &CatAcc| -> Value {
                json!({
                    "total": acc.total,
                    "correct": acc.correct,
                    "acc": ratio(acc.correct, acc.total),
                    "high_conf_total": acc.high_conf_total,
                    "high_conf_cov": ratio(acc.high_conf_total, acc.total),
                    "high_conf_prec": ratio(acc.high_conf_correct, acc.high_conf_total),
                    "hce_count": acc.hce_count,
                    "unaudited_hce": acc.unaudited_hce,
                    "rule_fixes": acc.rule_fixes,
                    "rule_errs": acc.rule_errs,
                    "rule_net": acc.rule_fixes as isize - acc.rule_errs as isize,
                    "compare": cmp.map(|_| json!({
                        "shared": acc.cmp_shared,
                        "old_acc": ratio(acc.cmp_old_correct, acc.cmp_shared),
                        "new_acc": ratio(acc.cmp_new_correct, acc.cmp_shared),
                        "old_hce": acc.cmp_old_hce,
                        "new_hce": acc.cmp_new_hce,
                        "fixed": acc.cmp_fixed,
                        "regression": acc.cmp_regression,
                        "prev_model_err_total": acc.prev_model_err_total,
                        "prev_model_err_fixed": acc.prev_model_err_fixed,
                        "prev_label_err_total": acc.prev_label_err_total,
                        "prev_label_err_matched": acc.prev_label_err_matched,
                        "changed_or_new_total": acc.changed_or_new_total,
                        "changed_or_new_acc": ratio(acc.changed_or_new_correct, acc.changed_or_new_total),
                    })),
                })
            };

            let categories: Vec<Value> = by_cat
                .iter()
                .map(|(cat, acc)| {
                    let mut v = to_json(acc);
                    v["category"] = json!(cat);
                    v
                })
                .collect();

            Ok(json!({
                "model_sha256": model_sha256,
                "compare_sha256": cmp,
                "split": split_filter,
                "threshold": threshold,
                "overall": to_json(&overall),
                "categories": categories,
            }))
        })
    }
}
