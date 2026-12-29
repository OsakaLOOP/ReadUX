//! 训练集抽样与对话标注批次。
use super::*;
use std::collections::HashSet;

const EVAL_HASHES_CTE: &str = "WITH eval_hashes AS MATERIALIZED (
    SELECT DISTINCT e.sentence_hash
    FROM samples e
    JOIN corpus c ON c.book=e.book AND c.version=e.version
    WHERE e.archived=0
      AND e.sentence_hash!=0
      AND (e.split IS NULL OR e.split IN ('calibration','blind_test'))
      AND coalesce(e.split, c.split) IN ('calibration','blind_test')
)";

const TRAIN_BASE: &str = "pool.split='train' AND pool.stale=0 AND pool.layer!='attachment'";
const TRAIN_NO_EVAL_OVERLAP: &str =
    "pool.split='train' AND pool.stale=0 AND pool.layer!='attachment' AND (pool.sentence_hash=0 OR eh.sentence_hash IS NULL)";

const TRAIN: &str = "split='train' AND stale=0 AND layer!='attachment'
 AND (sentence_hash=0 OR NOT EXISTS (
 SELECT 1 FROM samples e JOIN corpus c ON c.book=e.book AND c.version=e.version
 WHERE e.archived=0 AND e.sentence_hash=pool.sentence_hash
 AND (e.split IS NULL OR e.split IN ('calibration','blind_test'))
 AND coalesce(e.split,c.split) IN ('calibration','blind_test')))";

const AVAILABLE: &str = "pool.status='pending' AND pool.origin IS NULL AND pool.assisted=0 AND pool.note=''";

const KIND: &str = "CASE
 WHEN pool.status='pending' AND pool.origin IS NULL AND pool.assisted=0 AND pool.note='' THEN 'available'
 WHEN pool.status='pending' AND pool.origin IN ('manual','random','chat_reserved') THEN 'reserved'
 WHEN pool.status='confirmed' THEN CASE
   WHEN pool.provenance='human' THEN 'human'
   WHEN pool.model LIKE 'chat:%' THEN 'chat'
   WHEN pool.model LIKE 'api:%' THEN 'api'
   ELSE 'other' END END";

const CHANNEL: &str = "CASE WHEN pool.model LIKE 'chat:%' OR pool.origin='chat_reserved' THEN 'chat'
 WHEN pool.model LIKE 'api:%' THEN 'api' WHEN pool.status='confirmed' THEN 'human' ELSE 'other' END";

/// 轻量 SplitMix64 伪随机数生成器，避免抽样循环逐条调用 SQLite `SELECT random()`。
struct FastRng(u64);

impl FastRng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_index(&mut self, len: usize) -> usize {
        (self.next_u64() as usize) % len
    }
}

fn batch_rows(db: &Connection, items: &[Value]) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT {},split FROM pool WHERE id IN (SELECT value FROM json_each(?))",
        Workspace::ROW_COLUMNS
    );
    let ids = items
        .iter()
        .filter_map(|item| item["id"].as_i64())
        .collect::<Vec<_>>();
    let mut stmt = db.prepare(&sql)?;
    let mut rows = HashMap::new();
    for row in stmt.query_map([serde_json::to_string(&ids)?], Workspace::row)? {
        let row = row?;
        rows.insert(row["id"].as_i64().unwrap(), row);
    }
    Ok(items
        .iter()
        .filter_map(|item| {
            let mut row = rows.remove(&item["id"].as_i64()?)?;
            if row["book_id"] != item["book"] || row["anchor_id"] != item["anchor"] {
                return None;
            }
            row["number"] = item["number"].clone();
            Some(row)
        })
        .collect())
}

fn snapshot(s: &Value) -> Result<Value> {
    let id = &s["id"];
    if s["status"] != "pending"
        || s["split"] != "train"
        || s["stale"] != 0
        || s["point"]["initial_tier"] != "fast_local"
        || s["point"]["kind"] != "select_sense"
    {
        return Err(format!("样本 {id} 已移出可用训练池").into());
    }
    let p = &s["point"];
    let sentence = &s["sentence"];
    let chars: Vec<_> = sentence["sentence_text"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .collect();
    let start = s["sentence_start"].as_u64().unwrap();
    let range = |r: &Value| {
        let pos = |i: usize| {
            (r[i].as_u64().unwrap_or_default().saturating_sub(start) as usize).min(chars.len())
        };
        pos(0)..pos(1)
    };
    let target = range(&p["target_char_range"]);
    if target.is_empty() {
        return Err(format!("样本 {id} 目标超出句子范围").into());
    }
    let marked = format!(
        "{}【{}】{}",
        chars[..target.start].iter().collect::<String>(),
        chars[target.clone()].iter().collect::<String>(),
        chars[target.end..].iter().collect::<String>()
    );
    let head = chars
        .get(range(&p["head_char_range"]))
        .unwrap_or_default()
        .iter()
        .collect::<String>();
    let choices: BTreeMap<_, _> = p["options"]
        .as_array()
        .ok_or("缺少候选项")?
        .iter()
        .map(|o| {
            (
                o["option_id"].as_str().unwrap(),
                json!([o["label"], o["gloss"]]),
            )
        })
        .collect();
    Ok(json!({
        "id": id,
        "book": s["book_id"],
        "anchor": s["anchor_id"],
        "category": s["category"],
        "version": s["text_version"],
        "choices": choices,
        "text": marked,
        "head": head,
        "prev": sentence["prev_sentence"],
        "next": sentence["next_sentence"]
    }))
}

impl Workspace {
    pub fn set_slot_quota(
        &self,
        category: &str,
        sense: &str,
        target: Option<i64>,
        min_floor: Option<i64>,
        synthetic_cap: Option<f64>,
    ) -> Result<Value> {
        let cat = category.trim();
        let sn = sense.trim();
        if cat.is_empty() || sn.is_empty() {
            return Err("缺少条目或义项标识".into());
        }
        let now = now_epoch_secs();
        self.with_write_db(|db| {
            let floor = min_floor.unwrap_or(0).max(0);
            let cap = synthetic_cap.map(|v| v.clamp(0.0, 1.0));
            if target.is_none() && floor == 0 && cap.is_none() {
                db.execute(
                    "DELETE FROM slot_quotas WHERE category=?1 AND sense=?2",
                    params![cat, sn],
                )?;
            } else {
                let t = target.map(|v| v.max(0));
                db.execute(
                    "INSERT INTO slot_quotas(category, sense, target, min_floor, synthetic_cap, updated_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(category, sense) DO UPDATE SET
                       target=excluded.target,
                       min_floor=excluded.min_floor,
                       synthetic_cap=excluded.synthetic_cap,
                       updated_at=excluded.updated_at",
                    params![cat, sn, t, floor, cap, now],
                )?;
            }
            Ok(Value::Array(Self::read_slot_quotas(db)?))
        })
    }

    fn read_slot_quotas(db: &Connection) -> rusqlite::Result<Vec<Value>> {
        let mut q = db.prepare(
            "SELECT category, sense, target, min_floor, synthetic_cap, updated_at FROM slot_quotas",
        )?;
        let rows = q.query_map([], |r| {
            Ok(json!({
                "category": r.get::<_, String>(0)?,
                "sense": r.get::<_, String>(1)?,
                "target": r.get::<_, Option<i64>>(2)?,
                "min_floor": r.get::<_, i64>(3)?,
                "synthetic_cap": r.get::<_, Option<f64>>(4)?,
                "updated_at": r.get::<_, i64>(5)?,
            }))
        })?;
        rows.collect()
    }

    pub fn set_period(&self, book: &str, period: &str) -> Result<()> {
        self.with_write_db(|db| {
            db.execute(
                "INSERT OR REPLACE INTO corpus_periods VALUES(?,?)",
                params![book, period.trim()],
            )?;
            Ok(())
        })
    }

    pub fn pending_batches(&self) -> Result<Value> {
        self.with_read_db(|db| {
            let mut q = db.prepare(
                "SELECT id,category,model,remaining,revision FROM chat_batches WHERE remaining>0 ORDER BY id DESC",
            )?;
            let batches = q
                .query_map([], |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "category": r.get::<_, String>(1)?,
                        "model": r.get::<_, String>(2)?,
                        "remaining": r.get::<_, usize>(3)?,
                        "revision": r.get::<_, i64>(4)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Value::Array(batches))
        })
    }

    pub fn training_stats(&self, books: &[String]) -> Result<Value> {
        self.with_read_db(|db| {
            let sql = format!(
                "{EVAL_HASHES_CTE}
                 SELECT pool.category, pool.selected, {KIND} AS kind, count(*), pool.provenance, {CHANNEL} AS channel, pool.status,
                        sum(pool.book='synthetic')
                 FROM pool
                 LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                 WHERE {TRAIN_NO_EVAL_OVERLAP}
                   AND (json_array_length(?1)=0 OR pool.book IN (SELECT value FROM json_each(?1)))
                 GROUP BY pool.category, pool.selected, kind, pool.provenance, channel, pool.status"
            );
            let mut q = db.prepare(&sql)?;
            let counts = q
                .query_map([serde_json::to_string(books)?], |r| {
                    Ok(json!({
                        "category": r.get::<_, String>(0)?,
                        "sense": r.get::<_, Option<String>>(1)?,
                        "kind": r.get::<_, Option<String>>(2)?,
                        "n": r.get::<_, usize>(3)?,
                        "provenance": r.get::<_, Option<String>>(4)?,
                        "channel": r.get::<_, String>(5)?,
                        "status": r.get::<_, String>(6)?,
                        "synthetic": r.get::<_, usize>(7)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut q = db.prepare(
                "SELECT id,category,model,remaining,revision FROM chat_batches WHERE remaining>0 ORDER BY id DESC",
            )?;
            let batches = q
                .query_map([], |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "category": r.get::<_, String>(1)?,
                        "model": r.get::<_, String>(2)?,
                        "remaining": r.get::<_, usize>(3)?,
                        "revision": r.get::<_, i64>(4)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let slot_quotas = Self::read_slot_quotas(db)?;
            Ok(json!({"counts": counts, "batches": batches, "slot_quotas": slot_quotas}))
        })
    }

    pub fn training_draw(&self, req: &Value, guide: &Value) -> Result<Value> {
        let mode = req["mode"].as_str().ok_or("缺少抽样方式")?;
        let category = req["category"].as_str().ok_or("缺少条目")?;
        let model = req["model"].as_str().unwrap_or_default().trim();
        let limit = req["amount"].as_u64().filter(|n| *n > 0).ok_or("请填写正整数")?;
        let books = serde_json::to_string(&req["books"])?;
        let field = |key: &str| req[key].as_str().unwrap_or("");
        let focus = field("focus");
        let keyword = field("keyword");
        let rule = field("rule");
        let condition = match mode {
            "browse" => "1",
            "chat" | "pilot" | "synthesis" | "al_boundary" | "al_rare_hunt" | "al_quota_draw" => AVAILABLE,
            "audit" | "uncertain" => "pool.status='confirmed' AND pool.provenance='llm_synth'",
            "doubt" => "pool.status='doubt' AND pool.model LIKE 'chat:%' AND pool.reason NOT LIKE 'X：%'",
            "exclude" => "pool.status='doubt' AND pool.model LIKE 'chat:%' AND pool.reason LIKE 'X：%'",
            _ => return Err("未知队列".into()),
        };

        let mut extra_filter = format!(
            "({condition}) AND (json_array_length(?1)=0 OR pool.book IN (SELECT value FROM json_each(?1)))"
        );
        let mut args = vec![books];
        for (value, clause) in [
            (category, "pool.category=?"),
            (keyword, "instr(pool.excerpt,?)>0"),
            (rule, "instr(pool.rule_id,?)>0"),
            (field("layer"), "pool.layer=?"),
            (field("sense"), "pool.selected=?"),
            (field("source"), &format!("({CHANNEL})=?")),
            (field("kind"), &format!("({KIND})=?")),
            (field("modelFilter"), "instr(pool.model,?)>0"),
            (field("confidence"), "pool.confidence<=cast(? as real)"),
        ] {
            if !value.is_empty() {
                extra_filter.push_str(" AND ");
                extra_filter.push_str(clause);
                args.push(value.to_owned());
            }
        }
        if field("textSource") == "rule_addition" {
            extra_filter.push_str(" AND pool.id IN (SELECT sample_id FROM rule_additions)");
        }
        if field("textSource") == "synthetic" {
            extra_filter.push_str(" AND pool.book='synthetic'");
        }
        if !focus.is_empty() {
            extra_filter.push_str(
                " AND (pool.fallback_option=? OR (pool.fallback_option IS NULL AND EXISTS(SELECT 1 FROM sample_payloads p WHERE p.sample_id=pool.id AND fallback_option(p.point)=?)))",
            );
            args.push(focus.to_owned());
            args.push(focus.to_owned());
        }

        let model_sha = field("modelSha");
        let compare_sha = field("compareSha");
        let model_filter_mode = field("modelFilterMode");
        let model_threshold = req["modelThreshold"].as_f64().unwrap_or(0.85);
        let mut browse_sql_params: Vec<rusqlite::types::Value> =
            args.iter().map(|s| rusqlite::types::Value::Text(s.clone())).collect();
        let has_model_filter = if let Some(clause) = model_eval::build_model_filter_sql(
            "pool",
            model_sha,
            compare_sha,
            model_filter_mode,
            model_threshold,
            &mut browse_sql_params,
        ) {
            extra_filter.push_str(" AND ");
            extra_filter.push_str(&clause);
            true
        } else {
            false
        };

        if mode == "browse" {
            return self.with_read_db(|db| {
                let offset = req["offset"].as_u64().unwrap_or(0);
                let include_details = req["includeDetails"].as_bool().unwrap_or(true);
                let status = match field("status") {
                    "pending" | "confirmed" | "doubt" | "skipped" | "review" => {
                        format!(" AND pool.status='{}'", field("status"))
                    }
                    _ => String::new(),
                };
                let (cte, join, base) = match field("split") {
                    "calibration" => ("", "", "pool.split='calibration'"),
                    "blind_test" => ("", "", "pool.split='blind_test'"),
                    "eval" => ("", "", "pool.split IN ('calibration','blind_test')"),
                    "all" => ("", "", "1"),
                    _ => (
                        EVAL_HASHES_CTE,
                        "LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash",
                        TRAIN_NO_EVAL_OVERLAP,
                    ),
                };
                let where_clause = format!("{base} AND {extra_filter}");
                let mut page_params = browse_sql_params.clone();
                let (inner_order, outer_order) = if has_model_filter
                    && matches!(model_filter_mode, "high_conf_err" | "unaudited_err" | "disagree_rule" | "regression")
                {
                    page_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    page_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    (
                        "(SELECT mp.confidence FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=pool.id) DESC, pool.id",
                        "(SELECT mp.confidence FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=pool.id) DESC, id",
                    )
                } else if has_model_filter && model_filter_mode == "low_margin" {
                    page_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    page_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    (
                        "(SELECT mp.margin FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=pool.id) ASC, pool.id",
                        "(SELECT mp.margin FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=pool.id) ASC, id",
                    )
                } else {
                    ("pool.id", "id")
                };
                let page_sql = format!(
                    "{cte}
                     SELECT {}, split FROM pool
                     WHERE id IN (
                         SELECT pool.id FROM pool {join}
                         WHERE {where_clause}{status}
                         ORDER BY {inner_order} LIMIT {limit} OFFSET {offset}
                     )
                     ORDER BY {outer_order}",
                    Self::ROW_COLUMNS
                );
                let mut q = db.prepare(&page_sql)?;
                let rows = q
                    .query_map(rusqlite::params_from_iter(page_params.iter()), Self::row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;

                let mut counts = json!({"pending": 0, "review": 0, "confirmed": 0, "skipped": 0, "doubt": 0});
                let mut total: usize = 0;
                let stats_sql = format!(
                    "{cte}
                     SELECT pool.status, count(*) FROM pool {join}
                     WHERE {where_clause}
                     GROUP BY pool.status"
                );
                let mut stats = db.prepare(&stats_sql)?;
                let mut groups = stats.query(rusqlite::params_from_iter(browse_sql_params.iter()))?;
                while let Some(row) = groups.next()? {
                    let n: usize = row.get(1)?;
                    total += n;
                    counts[row.get::<_, String>(0)?] = json!(n);
                }

                let details = if include_details && !rows.is_empty() {
                    let row_ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
                    Self::details_with_db(db, "", &row_ids)?
                } else {
                    Vec::new()
                };
                Ok(json!({
                    "total": total,
                    "rows": rows,
                    "details": details,
                    "counts": counts
                }))
            });
        }

        let strategy = field("strategy");
        let effective_strategy = if matches!(mode, "chat" | "pilot") {
            match strategy {
                "" | "weighted" => "weighted",
                "al_quota_draw" | "al_boundary" | "al_rare_hunt" => strategy,
                _ => return Err("未知抽样策略".into()),
            }
        } else {
            mode
        };
        if mode == "chat" && model.is_empty() {
            return Err("请填写模型名".into());
        }
        let batch_count = if mode == "chat" {
            req["batches"].as_u64().unwrap_or(1).clamp(1, 20) as usize
        } else {
            1usize
        };
        let total_limit = (limit as usize).saturating_mul(batch_count);

        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let ids = if effective_strategy == "al_quota_draw" {
                // 基于槽位缺口向量的联合主动抽样：优先捞高缺口槽位或低 margin 边界样本，抑制已饱和多数类。
                let mut goals: HashMap<String, f64> = HashMap::new();
                if let Some(obj) = req.get("senseGoals").and_then(|v| v.as_object()) {
                    for (k, v) in obj {
                        if let Some(g) = v.as_f64().filter(|x| *x > 0.0) {
                            goals.insert(k.clone(), g);
                        }
                    }
                }
                {
                    let mut sq = tx.prepare(
                        "SELECT sense, target, min_floor FROM slot_quotas WHERE category=?1",
                    )?;
                    let mut srows = sq.query([category])?;
                    while let Some(r) = srows.next()? {
                        let s: String = r.get(0)?;
                        let t: Option<i64> = r.get(1)?;
                        let fl: i64 = r.get(2)?;
                        let eff = t.unwrap_or(0).max(fl);
                        if eff > 0 {
                            goals.insert(s, eff as f64);
                        }
                    }
                }
                let mut done_by_sense: HashMap<String, f64> = HashMap::new();
                {
                    let mut dq = tx.prepare(&format!(
                        "{EVAL_HASHES_CTE}
                         SELECT pool.selected, count(*) FROM pool
                         LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                         WHERE {TRAIN_NO_EVAL_OVERLAP} AND pool.category=?1 AND pool.status='confirmed' AND pool.selected IS NOT NULL
                         GROUP BY pool.selected"
                    ))?;
                    let mut drows = dq.query([category])?;
                    while let Some(r) = drows.next()? {
                        done_by_sense.insert(r.get::<_, String>(0)?, r.get::<_, i64>(1)? as f64);
                    }
                }
                let mut need: HashMap<String, f64> = HashMap::new();
                for (s, &g) in &goals {
                    let d = *done_by_sense.get(s).unwrap_or(&0.0);
                    need.insert(s.clone(), ((g - d).max(0.0) / g.max(1.0)).clamp(0.0, 1.0));
                }
                let has_any_need = need.values().any(|&v| v > 0.0);
                let mut scored: Vec<(f64, i64)> = Vec::new();
                if !model_sha.trim().is_empty() {
                    let mut al_params = browse_sql_params.clone();
                    al_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    let sql = format!(
                        "{EVAL_HASHES_CTE}
                         SELECT pool.id, mp.scores_json, mp.margin, mp.pred_option, mp.confidence
                         FROM pool
                         LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                         JOIN model_predictions mp ON mp.sample_id = pool.id
                         WHERE {TRAIN_NO_EVAL_OVERLAP} AND {extra_filter} AND mp.model_sha256 = ?"
                    );
                    let mut q = tx.prepare(&sql)?;
                    let mut rows = q.query(rusqlite::params_from_iter(al_params.iter()))?;
                    while let Some(r) = rows.next()? {
                        let id: i64 = r.get(0)?;
                        let scores_str: String = r.get(1)?;
                        let margin: f64 = r.get(2)?;
                        let pred_opt: String = r.get(3)?;
                        let conf: f64 = r.get(4)?;
                        let scores: HashMap<String, f64> = serde_json::from_str(&scores_str).unwrap_or_default();
                        let mut expected_need = 0.0f64;
                        for (s, p) in &scores {
                            let w = need.get(s).copied().unwrap_or(if has_any_need { 0.0 } else { 0.5 });
                            expected_need += w * (*p);
                        }
                        let mut priority = expected_need + 0.25 * (1.0 - margin.clamp(0.0, 1.0));
                        let pred_saturated = has_any_need && need.get(&pred_opt).copied().unwrap_or(0.0) <= 0.0;
                        if pred_saturated && conf >= 0.90 {
                            priority *= 0.15;
                        }
                        scored.push((priority, id));
                    }
                    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                    scored.truncate(total_limit);
                }
                if !scored.is_empty() {
                    scored.into_iter().map(|(_, id)| id).collect()
                } else {
                    // 无模型扫描缓存时：跳过规则默认即落在已饱和槽位的样本，优先抽取非饱和候选
                    let saturated: HashSet<String> = if has_any_need {
                        need.iter().filter(|(_, &v)| v <= 0.0).map(|(k, _)| k.clone()).collect()
                    } else {
                        HashSet::new()
                    };
                    let sql = format!(
                        "{EVAL_HASHES_CTE}
                         SELECT pool.id, pool.fallback_option FROM pool
                         LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                         WHERE {TRAIN_NO_EVAL_OVERLAP} AND {extra_filter}
                         ORDER BY random()"
                    );
                    let mut q = tx.prepare(&sql)?;
                    let mut rows = q.query(rusqlite::params_from_iter(browse_sql_params.iter()))?;
                    let mut primary = Vec::new();
                    let mut secondary = Vec::new();
                    while let Some(r) = rows.next()? {
                        let id: i64 = r.get(0)?;
                        let fb: Option<String> = r.get(1)?;
                        if fb.as_deref().is_some_and(|f| saturated.contains(f)) {
                            secondary.push(id);
                        } else {
                            primary.push(id);
                        }
                        if primary.len() >= total_limit {
                            break;
                        }
                    }
                    if primary.len() < total_limit {
                        primary.extend(secondary.into_iter().take(total_limit - primary.len()));
                    }
                    primary
                }
            } else if matches!(effective_strategy, "al_boundary" | "al_rare_hunt") {
                if model_sha.trim().is_empty() {
                    return Err("请先选择并扫描本地 ONNX 模型".into());
                }
                let mut al_params = browse_sql_params.clone();
                let sql = if effective_strategy == "al_boundary" {
                    al_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    format!(
                        "{EVAL_HASHES_CTE}
                         SELECT pool.id FROM pool
                         LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                         JOIN model_predictions mp ON mp.sample_id = pool.id
                         WHERE {TRAIN_NO_EVAL_OVERLAP} AND {extra_filter} AND mp.model_sha256 = ?
                         ORDER BY mp.margin ASC, random() LIMIT {total_limit}"
                    )
                } else {
                    let target_sense = field("targetSense");
                    if target_sense.is_empty() {
                        return Err("请指定要打捞的目标义项".into());
                    }
                    al_params.push(rusqlite::types::Value::Text(model_sha.trim().to_owned()));
                    al_params.push(rusqlite::types::Value::Text(format!("$.{target_sense}")));
                    format!(
                        "{EVAL_HASHES_CTE}
                         SELECT pool.id FROM pool
                         LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                         JOIN model_predictions mp ON mp.sample_id = pool.id
                         WHERE {TRAIN_NO_EVAL_OVERLAP} AND {extra_filter} AND mp.model_sha256 = ?
                         ORDER BY coalesce(cast(json_extract(mp.scores_json, ?) as real), 0.0) DESC, random() LIMIT {total_limit}"
                    )
                };
                let mut q = tx.prepare(&sql)?;
                let rows = q.query_map(rusqlite::params_from_iter(al_params.iter()), |r| r.get::<_, i64>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            } else if matches!(mode, "audit" | "uncertain") {
                let order = if mode == "audit" {
                    "random()"
                } else {
                    "pool.confidence IS NULL, pool.confidence, random()"
                };
                let sql = format!(
                    "{EVAL_HASHES_CTE}
                     SELECT pool.id FROM pool
                     LEFT JOIN eval_hashes eh ON eh.sentence_hash = pool.sentence_hash
                     WHERE {TRAIN_NO_EVAL_OVERLAP} AND {extra_filter}
                     ORDER BY {order} LIMIT {limit}"
                );
                let mut q = tx.prepare(&sql)?;
                let rows = q.query_map(rusqlite::params_from_iter(&args), |r| r.get::<_, i64>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                // 每本书按分析段数加权，体裁份额自然等于所属书籍份额之和。
                let sql = format!(
                    "SELECT pool.id, pool.book FROM pool WHERE {TRAIN_BASE} AND {extra_filter}"
                );
                let mut q = tx.prepare(&sql)?;
                let mut cursor = q.query(rusqlite::params_from_iter(&args))?;
                let mut buckets: HashMap<String, Vec<i64>> = HashMap::new();
                while let Some(row) = cursor.next()? {
                    buckets.entry(row.get(1)?).or_default().push(row.get(0)?);
                }
                drop(cursor);
                drop(q);

                let mut books = Vec::new();
                let mut counts = tx.prepare(
                    "SELECT c.book, (SELECT count(*) FROM units u WHERE u.book=c.book AND u.version=c.version),
                     (SELECT count(*) FROM samples s WHERE s.book=c.book AND s.version=c.version
                      AND s.category=? AND s.archived=0 AND s.stale=0 AND coalesce(s.split,c.split)='train'
                      AND (s.origin IS NOT NULL OR s.status!='pending'))
                     FROM corpus c",
                )?;
                let mut rows = counts.query([category])?;
                while let Some(row) = rows.next()? {
                    if let Some(ids) = buckets.remove(&row.get::<_, String>(0)?) {
                        let weight = row.get::<_, f64>(1)?.max(1.0).powf(0.7);
                        books.push((ids, weight, row.get::<_, f64>(2)?));
                    }
                }
                drop(rows);
                drop(counts);
                let seed = tx.query_row("SELECT random()", [], |r| r.get::<_, i64>(0))? as u64;
                let mut rng = FastRng::new(seed);
                let mut ids = Vec::with_capacity(total_limit);
                let mut check = tx.prepare(&format!(
                    "SELECT id FROM pool WHERE id IN (SELECT value FROM json_each(?)) AND {TRAIN}"
                ))?;
                while !books.is_empty() && ids.len() < total_limit {
                    let mut batch = Vec::with_capacity(total_limit - ids.len());
                    while !books.is_empty() && batch.len() < total_limit - ids.len() {
                        let i = books.iter().enumerate().min_by(|(_, a), (_, b)| {
                            ((a.2 + 0.5) / a.1).total_cmp(&((b.2 + 0.5) / b.1))
                        }).unwrap().0;
                        let (book, _, done) = &mut books[i];
                        let n = rng.next_index(book.len());
                        batch.push(book.swap_remove(n));
                        *done += 1.0;
                        if book.is_empty() {
                            books.swap_remove(i);
                        }
                    }
                    let valid: HashSet<i64> = check
                        .query_map([serde_json::to_string(&batch)?], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    ids.extend(batch.into_iter().filter(|id| valid.contains(id)));
                }
                ids
            };

            let keys = serde_json::to_string(&ids)?;
            if matches!(mode, "pilot" | "chat") {
                let origin = if mode == "chat" {
                    "chat_reserved"
                } else if effective_strategy == "weighted"
                    && focus.is_empty()
                    && keyword.is_empty()
                    && rule.is_empty()
                {
                    "random"
                } else {
                    "manual"
                };
                tx.execute(
                    "UPDATE samples SET origin=? WHERE id IN (SELECT value FROM json_each(?))",
                    params![origin, keys],
                )?;
            }
            let rows = || -> Result<Vec<Value>> {
                let mut q = tx.prepare(&format!(
                    "SELECT {},split FROM pool WHERE id IN (SELECT value FROM json_each(?))",
                    Self::ROW_COLUMNS
                ))?;
                let mut map = HashMap::new();
                for row in q.query_map([&keys], Self::row)? {
                    let row = row?;
                    map.insert(row["id"].as_i64().unwrap(), row);
                }
                Ok(ids.iter().filter_map(|id| map.remove(id)).collect())
            };
            if mode != "chat" {
                let result = rows()?;
                tx.commit()?;
                return Ok(json!(result));
            }
            if ids.is_empty() {
                return Err("没有符合条件的待标注样本".into());
            }
            let details = Self::details_with_db(&tx, "", &ids)?;
            if details.len() != ids.len() {
                return Err("样本详情缺失".into());
            }
            let revision = guide["version"].as_i64().unwrap_or_default();
            let chunk_size = (limit as usize).max(1);
            let mut created = Vec::new();
            let mut first_opened: Option<Value> = None;
            let all_rows = if req["includeRows"] == true {
                Some(rows()?)
            } else {
                None
            };
            let mut offset = 0usize;
            for chunk in details.chunks(chunk_size) {
                let mut items = Vec::with_capacity(chunk.len());
                for detail in chunk {
                    let mut item = snapshot(detail)?;
                    item["number"] = json!(items.len() + 1);
                    items.push(item);
                }
                tx.execute(
                    "INSERT INTO chat_batches(category,revision,model,items,remaining) VALUES(?,?,?,?,?)",
                    params![
                        category,
                        revision,
                        model,
                        serde_json::to_string(&items)?,
                        items.len()
                    ],
                )?;
                let id = tx.last_insert_rowid();
                let summary = json!({
                    "id": id,
                    "revision": revision,
                    "model": model,
                    "category": category,
                    "remaining": items.len(),
                });
                if first_opened.is_none() && req["includeRows"] == true {
                    let mut opened = summary.clone();
                    opened["prompt"] = guide["prompt"].clone();
                    opened["items"] = Value::Array(items);
                    let chunk_rows = all_rows
                        .as_ref()
                        .map(|r| r[offset..offset + chunk.len()].to_vec())
                        .unwrap_or_default();
                    opened["rows"] = Value::Array(chunk_rows);
                    opened["details"] = Value::Array(chunk.iter().take(40).cloned().collect());
                    first_opened = Some(opened);
                }
                created.push(summary);
                offset += chunk.len();
            }
            tx.commit()?;
            let result = if batch_count == 1 {
                if let Some(opened) = first_opened {
                    opened
                } else {
                    created[0]["id"].clone()
                }
            } else {
                json!({
                    "batches": created,
                    "first": first_opened,
                    "total_items": ids.len(),
                })
            };
            Ok(result)
        })
    }

    /// 按每行第一列 `<batch_id>-<nnn>` 自动分流导入多个并行对话批次。
    pub fn import_chat_batches(&self, text: &str) -> Result<Value> {
        let mut grouped: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        let mut invalid: Vec<&str> = Vec::new();
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("~~~") && !l.starts_with("```"))
        {
            let key = line
                .split('\t')
                .next()
                .unwrap_or("")
                .trim()
                .trim_start_matches('\u{feff}');
            if matches!(key, "编号" | "完整编号" | "序号") || key.eq_ignore_ascii_case("id") {
                continue;
            }
            if let Some((bid_raw, seq_raw)) = key.split_once('-') {
                if let (Ok(bid), true) = (
                    bid_raw.parse::<i64>(),
                    seq_raw.len() == 3 && seq_raw.chars().all(|c| c.is_ascii_digit()),
                ) {
                    grouped.entry(bid).or_default().push(line);
                    continue;
                }
            }
            invalid.push(line);
        }

        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let mut total_imported = 0usize;
            let mut total_skipped = 0usize;
            let mut batches_out = Vec::new();
            for (bid, lines) in grouped {
                let exists: Option<usize> = tx
                    .query_row(
                        "SELECT remaining FROM chat_batches WHERE id=?",
                        [bid],
                        |r| r.get(0),
                    )
                    .ok();
                if exists.is_none() {
                    invalid.extend(lines);
                    continue;
                }
                let joined = lines.join("\n");
                let res = Self::import_into_batch_tx(&tx, bid, &joined)?;
                total_imported += res["imported"].as_u64().unwrap_or(0) as usize;
                total_skipped += res["skipped"].as_u64().unwrap_or(0) as usize;
                batches_out.push(json!({
                    "id": bid,
                    "imported": res["imported"],
                    "skipped": res["skipped"],
                    "remaining": res["remaining"],
                    "numbers": res["numbers"],
                    "invalid": res["invalid"],
                }));
            }
            tx.commit()?;
            let mut all_invalid: Vec<String> = invalid.into_iter().map(str::to_owned).collect();
            for b in &batches_out {
                if let Some(arr) = b["invalid"].as_array() {
                    for v in arr {
                        if let Some(s) = v.as_str() {
                            all_invalid.push(s.to_owned());
                        }
                    }
                }
            }
            Ok(json!({
                "imported": total_imported,
                "skipped": total_skipped,
                "invalid": all_invalid,
                "batches": batches_out,
            }))
        })
    }

    fn import_into_batch_tx(tx: &Connection, id: i64, text: &str) -> Result<Value> {
        let (category, revision, model, raw) = tx.query_row(
            "SELECT category,revision,model,items FROM chat_batches WHERE id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )?;
        let mut items: Vec<Value> = serde_json::from_str(&raw)?;
        let original_len = items.len();
        let mut invalid = Vec::new();
        let (mut imported, mut skipped) = (0, 0);
        let mut positions = items
            .iter()
            .enumerate()
            .map(|(pos, v)| (format!("{id}-{:03}", v["number"].as_u64().unwrap()), pos))
            .collect::<HashMap<_, _>>();
        let mut seen_ids = HashSet::new();
        let ids = text
            .lines()
            .filter_map(|line| {
                let key = line.split('\t').next()?.trim().trim_start_matches('\u{feff}');
                let sid = items[*positions.get(key)?]["id"].as_i64()?;
                seen_ids.insert(sid).then_some(sid)
            })
            .collect::<Vec<_>>();
        let mut current_items = HashMap::new();
        let mut valid = tx.prepare_cached(&format!(
            "SELECT id FROM pool WHERE id IN (SELECT value FROM json_each(?))
             AND {TRAIN} AND category=? AND origin='chat_reserved' AND status='pending'"
        ))?;
        let valid_ids = valid
            .query_map(params![serde_json::to_string(&ids)?, category], |r| {
                r.get::<_, i64>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for detail in Self::details_with_db(tx, "", &valid_ids)? {
            if let Ok(s) = snapshot(&detail) {
                current_items.insert(s["id"].as_i64().unwrap(), s);
            }
        }
        let mut update = tx.prepare_cached(
            "UPDATE samples SET origin='synthesis',assisted=1,provenance='llm_synth',
             status=?1,model=?2,confidence=?3,reason=?4,selected=?5,suggestion=?5,rubric_version=?6,updated_at=?7 WHERE id=?8",
        )?;
        let stamp = now_epoch_secs();
        let channel = format!("chat:{model}");
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("~~~") && !l.starts_with("```"))
        {
            let mut cols = line.splitn(4, '\t').map(str::trim);
            let key = cols.next().unwrap().trim_start_matches('\u{feff}');
            if matches!(key, "编号" | "完整编号" | "序号") || key.eq_ignore_ascii_case("id") {
                continue;
            }
            let Some(&pos) = positions.get(key) else {
                if key
                    .strip_prefix(&format!("{id}-"))
                    .is_some_and(|n| n.len() == 3 && n.parse::<u32>().is_ok())
                {
                    skipped += 1;
                } else {
                    invalid.push(line);
                }
                continue;
            };
            let item = &items[pos];
            let sid = item["id"].as_i64().unwrap();
            let choice = cols.next().unwrap_or("");
            let doubt = matches!(choice, "?" | "X");
            let current = current_items.get(&sid).filter(|s| {
                s["book"] == item["book"]
                    && s["version"] == item["version"]
                    && s["anchor"] == item["anchor"]
            });
            if current.as_ref().is_none_or(|s| {
                s["text"] != item["text"]
                    || (!doubt
                        && item["choices"].get(choice).is_some()
                        && s["choices"].get(choice).is_none())
            }) {
                tx.execute(
                    "UPDATE samples SET origin=NULL WHERE id=? AND book=? AND anchor_id=? AND status='pending' AND origin='chat_reserved'",
                    params![sid, item["book"].as_str(), item["anchor"].as_str()],
                )?;
                positions.remove(key);
                items[pos] = Value::Null;
                skipped += 1;
                continue;
            }
            let raw = cols.next().unwrap_or("");
            let score = match raw {
                "" => Some(0.5),
                v => match v.strip_suffix(['%', '％']) {
                    Some(p) => p.trim().parse::<f64>().ok().map(|n| n / 100.0),
                    None => v.parse::<f64>().ok(),
                },
            };
            let Some(confidence) = score.filter(|v| (0.0..=1.0).contains(v)) else {
                invalid.push(line);
                continue;
            };
            if !doubt && item["choices"].get(choice).is_none() {
                invalid.push(line);
                continue;
            }
            let reason = cols.next().unwrap_or("");
            let selected = (!doubt).then_some(choice);
            let reason = if doubt {
                format!("{choice}：{reason}")
            } else {
                reason.to_string()
            };
            update.execute(params![
                if doubt { "doubt" } else { "confirmed" },
                channel,
                confidence,
                reason,
                selected,
                revision,
                stamp,
                sid
            ])?;
            positions.remove(key);
            items[pos] = Value::Null;
            imported += 1;
        }
        items.retain(|item| !item.is_null());
        if items.len() != original_len {
            tx.execute(
                "UPDATE chat_batches SET items=?,remaining=? WHERE id=?",
                params![serde_json::to_string(&items)?, items.len(), id],
            )?;
        }
        let numbers = items.iter().map(|v| &v["number"]).collect::<Vec<_>>();
        Ok(json!({
            "imported": imported,
            "skipped": skipped,
            "invalid": invalid,
            "remaining": items.len(),
            "numbers": numbers,
        }))
    }

    pub fn chat_batch(&self, id: i64, guide: &Value, action: &str, text: &str) -> Result<Value> {
        if action == "import_auto" {
            return self.import_chat_batches(text);
        }
        if action == "open" {
            return self.with_read_db(|db| {
                let raw: String =
                    db.query_row("SELECT items FROM chat_batches WHERE id=?", [id], |r| r.get(0))?;
                let items: Vec<Value> = serde_json::from_str(&raw)?;
                let rows = batch_rows(db, &items)?;
                let preview_ids: Vec<i64> = rows
                    .iter()
                    .take(40)
                    .filter_map(|r| r["id"].as_i64())
                    .collect();
                let details = Self::details_with_db(db, "", &preview_ids)?;
                Ok(json!({
                    "prompt": guide["prompt"],
                    "rows": rows,
                    "items": items,
                    "details": details
                }))
            });
        }
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let result = if action == "release" {
                let raw: String =
                    tx.query_row("SELECT items FROM chat_batches WHERE id=?", [id], |r| {
                        r.get(0)
                    })?;
                let items: Vec<Value> = serde_json::from_str(&raw)?;
                let keys = items
                    .iter()
                    .map(|v| json!([v["id"], v["book"], v["anchor"]]))
                    .collect::<Vec<_>>();
                tx.execute(
                    "UPDATE samples SET origin=NULL WHERE origin='chat_reserved' AND status='pending'
                     AND (id,book,anchor_id) IN (SELECT value->>0,value->>1,value->>2 FROM json_each(?))",
                    [serde_json::to_string(&keys)?],
                )?;
                tx.execute("UPDATE chat_batches SET items='[]',remaining=0 WHERE id=?", [id])?;
                json!({
                    "imported": 0,
                    "skipped": 0,
                    "invalid": [],
                    "remaining": 0,
                    "numbers": [],
                })
            } else if action == "import" {
                Self::import_into_batch_tx(&tx, id, text)?
            } else {
                return Err("未知批次操作".into());
            };
            tx.commit()?;
            Ok(result)
        })
    }
}
