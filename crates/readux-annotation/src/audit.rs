//! 只读沙盒影响面审计：在不写入标注数据库的前提下，基于 Layer B1 重跑 L9 并输出目标词条分流 Diff 与跨词条回归报告。
use super::*;
use std::collections::HashSet;

#[derive(Debug, Clone)]
struct StoredSampleSummary {
    id: i64,
    unit: usize,
    offset: usize,
    anchor_id: String,
    analysis_sig: Option<String>,
    category: String,
    surface: String,
    excerpt: String,
    status: String,
    selected: Option<String>,
    edited: bool,
}

#[derive(Debug, Clone)]
struct FreshPointSummary {
    unit: usize,
    offset: usize,
    anchor_id: String,
    analysis_sig: String,
    branch_id: Option<String>,
    surface: String,
    excerpt: String,
    option_ids: Vec<String>,
}

#[derive(Debug, Default)]
struct SuppressionAccumulator {
    anchors: HashMap<(usize, String), String>,
    total: usize,
    by_rule: BTreeMap<String, usize>,
    by_divert_to: BTreeMap<String, usize>,
    samples: Vec<Value>,
}

impl Workspace {
    /// 对指定书籍和目标词条执行只读影响面审计，并校对 `--guard` 基准词条是否出现非预期漂移。
    pub fn audit_entry(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        entry_id: &str,
        guard_entries: &[String],
        bypass_layer_b1: bool,
    ) -> Result<Value> {
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        let query_v = if display_v.is_empty() {
            cur_v.clone()
        } else {
            display_v
        };

        let mut watched_categories: HashSet<String> = HashSet::new();
        watched_categories.insert(entry_id.to_owned());
        for g in guard_entries {
            if !g.trim().is_empty() {
                watched_categories.insert(g.trim().to_owned());
            }
        }

        // 1. 纯只读加载数据库中相关词条的当前活跃记录。
        let stored_rows: Vec<StoredSampleSummary> = self.with_read_db(|db| {
            let mut stmt = db.prepare(
                "SELECT id, unit, offset, anchor_id, analysis_sig, category, surface, excerpt, status, selected,
                        (status!='pending' OR selected IS NOT NULL OR suggestion IS NOT NULL
                         OR scores IS NOT NULL OR coalesce(note,'')!='' OR reason IS NOT NULL) AS edited
                 FROM samples
                 WHERE book=?1 AND version=?2 AND archived=0",
            )?;
            let rows = stmt
                .query_map(params![book, &query_v], |r| {
                    Ok(StoredSampleSummary {
                        id: r.get(0)?,
                        unit: r.get(1)?,
                        offset: r.get(2)?,
                        anchor_id: r.get(3)?,
                        analysis_sig: r.get(4)?,
                        category: r.get(5)?,
                        surface: r.get(6)?,
                        excerpt: r.get(7)?,
                        status: r.get(8)?,
                        selected: r.get(9)?,
                        edited: r.get(10)?,
                    })
                })?
                .filter_map(|r| r.ok())
                .filter(|r| watched_categories.contains(&r.category))
                .collect::<Vec<_>>();
            Ok(rows)
        })?;

        let mut stored_by_cat: HashMap<String, HashMap<(usize, String), StoredSampleSummary>> =
            HashMap::new();
        for row in stored_rows {
            stored_by_cat
                .entry(row.category.clone())
                .or_default()
                .insert((row.unit, row.anchor_id.clone()), row);
        }

        // 2. 并行复用 Layer B1 仅重跑 L9，全过程零数据库写入。
        let total_units = plan.units.len();
        let generation = service.cancellation_generation();
        let workers = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4)
            .clamp(1, 8)
            .min(total_units.max(1));
        let cursor = std::sync::atomic::AtomicUsize::new(0);
        let b1_hits = std::sync::atomic::AtomicUsize::new(0);
        let fresh_by_cat: Mutex<HashMap<String, HashMap<(usize, String), FreshPointSummary>>> =
            Mutex::new(HashMap::new());
        let suppression_stats: Mutex<SuppressionAccumulator> =
            Mutex::new(SuppressionAccumulator::default());
        let first_err: Mutex<Option<String>> = Mutex::new(None);

        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    if first_err.lock().unwrap().is_some() {
                        break;
                    }
                    let unit_idx = cursor.fetch_add(1, Ordering::Relaxed);
                    if unit_idx >= total_units {
                        break;
                    }
                    let unit = &plan.units[unit_idx];
                    let start = unit.context_range[0];
                    let range = unit.anchor.char_range.map(|x| x - start);
                    let (prepared, routing) = plan.unit_input(unit_idx);
                    let out = match service.analyze_l9_for_annotation(
                        &prepared,
                        &routing,
                        generation,
                        bypass_layer_b1,
                    ) {
                        Ok(o) => o,
                        Err(e) => {
                            let mut err_guard = first_err.lock().unwrap();
                            if err_guard.is_none() {
                                *err_guard = Some(e);
                            }
                            break;
                        }
                    };
                    if out.hit_layer_b1 {
                        b1_hits.fetch_add(1, Ordering::Relaxed);
                    }
                    let chars: Vec<char> = out.text.chars().collect();
                    let slice = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
                    let mut local_points: Vec<(String, FreshPointSummary)> = Vec::new();
                    for rec in &out.disambiguation.decisions {
                        let pt = &rec.point;
                        let [a, b] = pt.target_char_range;
                        if !(range[0]..range[1]).contains(&a) {
                            continue;
                        }
                        let (layer, category) =
                            readux_nlp::disambiguation::target_layer_and_category(&pt.target);
                        if !watched_categories.contains(category) {
                            continue;
                        }
                        let sent_origin = out
                            .sentence_starts
                            .get(pt.logical_sentence_idx)
                            .copied()
                            .unwrap_or(0);
                        let anchor_id = if !pt.anchor_id.is_empty() {
                            pt.anchor_id.clone()
                        } else {
                            let sent = &out.disambiguation.sentences[pt.logical_sentence_idx];
                            readux_nlp::disambiguation::compute_anchor_id(
                                &sent.sentence_text,
                                sent_origin,
                                pt.target_char_range,
                                layer,
                                category,
                            )
                        };
                        let analysis_sig = if !pt.analysis_sig.is_empty() {
                            pt.analysis_sig.clone()
                        } else {
                            readux_nlp::disambiguation::compute_analysis_sig(
                                &readux_construction::construction::entry_revision(category),
                                pt,
                            )
                        };
                        let surface = slice(a, b);
                        let excerpt = slice(a.saturating_sub(20), (b + 26).min(chars.len()));
                        let option_ids = pt.options.iter().map(|o| o.option_id.clone()).collect();
                        local_points.push((
                            category.to_owned(),
                            FreshPointSummary {
                                unit: unit_idx,
                                offset: start + a,
                                anchor_id,
                                analysis_sig,
                                branch_id: pt.branch_id.clone(),
                                surface,
                                excerpt,
                                option_ids,
                            },
                        ));
                    }
                    if !local_points.is_empty() {
                        let mut map = fresh_by_cat.lock().unwrap();
                        for (cat, item) in local_points {
                            map.entry(cat)
                                .or_default()
                                .insert((item.unit, item.anchor_id.clone()), item);
                        }
                    }
                    let mut local_suppressed: Vec<(&str, Option<&str>, usize, String, String)> =
                        Vec::new();
                    for sup in &out.construction.suppressed_relations {
                        let [sa, sb] = sup.representative_range;
                        if sup.entry_id != entry_id || !(range[0]..range[1]).contains(&sa) {
                            continue;
                        }
                        let excerpt = slice(sa.saturating_sub(20), (sb + 26).min(chars.len()));
                        local_suppressed.push((
                            sup.suppressed_by.as_str(),
                            sup.divert_to.as_deref(),
                            start + sa,
                            sup.representative_surface.clone(),
                            excerpt,
                        ));
                    }
                    if !local_suppressed.is_empty() {
                        let anchors = Self::build_suppressed_anchor_map(&out);
                        let mut stats = suppression_stats.lock().unwrap();
                        stats.anchors.extend(
                            anchors.into_iter().map(|(a, reason)| ((unit_idx, a), reason)),
                        );
                        for (sup_by, divert, off, surf, exc) in local_suppressed {
                            stats.total += 1;
                            *stats.by_rule.entry(sup_by.to_owned()).or_insert(0) += 1;
                            let dkey = divert.unwrap_or("none").to_owned();
                            *stats.by_divert_to.entry(dkey).or_insert(0) += 1;
                            if stats.samples.len() < 20 {
                                stats.samples.push(json!({
                                    "unit": unit_idx,
                                    "offset": off,
                                    "suppressed_by": sup_by,
                                    "divert_to": divert,
                                    "surface": surf,
                                    "excerpt": exc,
                                }));
                            }
                        }
                    }
                });
            }
        });
        if let Some(err) = first_err.into_inner().unwrap() {
            return Err(err.into());
        }
        let mut fresh_by_cat = fresh_by_cat.into_inner().unwrap();
        // 与刷新保持一致，人工归档的同段同位置不再计为新增候选。
        self.with_read_db(|db| {
            let mut stmt = db.prepare(
                "SELECT category, unit, anchor_id FROM samples
                 WHERE book=?1 AND version=?2 AND archived=1 AND archive_reason='manual'
                   AND coalesce(anchor_id,'')!=''",
            )?;
            let mut rows = stmt.query(params![book, &query_v])?;
            while let Some(row) = rows.next()? {
                if let Some(points) = fresh_by_cat.get_mut(&row.get::<_, String>(0)?) {
                    points.remove(&(row.get(1)?, row.get(2)?));
                }
            }
            Ok(())
        })?;
        let suppression_stats = suppression_stats.into_inner().unwrap();

        // 3. 汇总目标词条的详细分流 Diff 与人工标注冲突清单。
        let old_target = stored_by_cat.get(entry_id);
        let new_target = fresh_by_cat.get(entry_id);
        let old_map = old_target.cloned().unwrap_or_default();
        let new_map = new_target.cloned().unwrap_or_default();

        let mut added_samples: Vec<Value> = Vec::new();
        let mut added_count = 0usize;
        let mut sig_changed_count = 0usize;
        let mut option_missing_conflicts: Vec<Value> = Vec::new();
        let mut branch_distribution: BTreeMap<String, usize> = BTreeMap::new();

        for (anchor, fresh) in &new_map {
            let bkey = fresh
                .branch_id
                .clone()
                .unwrap_or_else(|| "default".to_owned());
            *branch_distribution.entry(bkey).or_insert(0) += 1;
            match old_map.get(anchor) {
                None => {
                    added_count += 1;
                    if added_samples.len() < 20 {
                        added_samples.push(json!({
                            "unit": fresh.unit,
                            "offset": fresh.offset,
                            "anchor_id": fresh.anchor_id,
                            "surface": fresh.surface,
                            "excerpt": fresh.excerpt,
                            "branch_id": fresh.branch_id,
                        }));
                    }
                }
                Some(old) => {
                    if old.analysis_sig.as_deref() != Some(fresh.analysis_sig.as_str()) {
                        sig_changed_count += 1;
                    }
                    if let Some(sel) = old.selected.as_deref() {
                        if !fresh.option_ids.iter().any(|o| o == sel) {
                            option_missing_conflicts.push(json!({
                                "id": old.id,
                                "unit": old.unit,
                                "offset": old.offset,
                                "anchor_id": old.anchor_id,
                                "selected": sel,
                                "new_options": fresh.option_ids,
                                "excerpt": old.excerpt,
                            }));
                        }
                    }
                }
            }
        }

        let mut removed_pending_count = 0usize;
        let mut confirmed_unmatched_conflicts: Vec<Value> = Vec::new();
        let mut suppressed_edits = Vec::new();
        for (anchor, old) in &old_map {
            if !new_map.contains_key(anchor) {
                if old.edited {
                    if let Some(reason) = suppression_stats.anchors.get(anchor) {
                        suppressed_edits.push(json!({
                            "id": old.id, "unit": old.unit, "anchor_id": old.anchor_id,
                            "status": old.status, "selected": old.selected,
                            "excerpt": old.excerpt, "suppressed_by": reason,
                        }));
                        continue;
                    }
                    confirmed_unmatched_conflicts.push(json!({
                        "id": old.id,
                        "unit": old.unit,
                        "offset": old.offset,
                        "anchor_id": old.anchor_id,
                        "status": old.status,
                        "selected": old.selected,
                        "surface": old.surface,
                        "excerpt": old.excerpt,
                    }));
                } else {
                    removed_pending_count += 1;
                }
            }
        }

        // 4. 跨词条回归检测（Guardrail）：检查每个已定型基准词条是否出现样本增删或漂移。
        let mut guard_reports: Vec<Value> = Vec::new();
        let mut all_guards_passed = true;
        for g in guard_entries {
            let g_old = stored_by_cat.get(g);
            let g_new = fresh_by_cat.get(g);
            let g_old_len = g_old.map_or(0, HashMap::len);
            let g_new_len = g_new.map_or(0, HashMap::len);
            let mut g_added = 0usize;
            let mut g_removed = 0usize;
            let mut g_sig_changed = 0usize;
            let mut sample_diffs: Vec<Value> = Vec::new();
            if let Some(nm) = g_new {
                for (a, f) in nm {
                    match g_old.and_then(|om| om.get(a)) {
                        None => {
                            g_added += 1;
                            if sample_diffs.len() < 10 {
                                sample_diffs.push(json!({
                                    "kind": "added",
                                    "unit": f.unit,
                                    "offset": f.offset,
                                    "excerpt": f.excerpt,
                                }));
                            }
                        }
                        Some(o) => {
                            if o.analysis_sig.as_deref() != Some(f.analysis_sig.as_str()) {
                                g_sig_changed += 1;
                            }
                        }
                    }
                }
            }
            if let Some(om) = g_old {
                for (a, o) in om {
                    if !g_new.is_some_and(|nm| nm.contains_key(a)) {
                        g_removed += 1;
                        if sample_diffs.len() < 10 {
                            sample_diffs.push(json!({
                                "kind": "removed",
                                "id": o.id,
                                "unit": o.unit,
                                "offset": o.offset,
                                "status": o.status,
                                "excerpt": o.excerpt,
                            }));
                        }
                    }
                }
            }
            let passed = g_added == 0 && g_removed == 0;
            if !passed {
                all_guards_passed = false;
            }
            guard_reports.push(json!({
                "entry_id": g,
                "stored_count": g_old_len,
                "fresh_count": g_new_len,
                "added": g_added,
                "removed": g_removed,
                "sig_changed": g_sig_changed,
                "passed": passed,
                "sample_diffs": sample_diffs,
            }));
        }

        Ok(json!({
            "book_id": book,
            "entry_id": entry_id,
            "entry_revision": readux_construction::construction::entry_revision(entry_id),
            "catalog_revision": readux_construction::construction::catalog_revision(),
            "units_analyzed": total_units,
            "b1_cache_hits": b1_hits.load(Ordering::Relaxed),
            "stored_count": old_map.len(),
            "fresh_count": new_map.len(),
            "branch_distribution": branch_distribution,
            "suppression_distribution": {
                "total": suppression_stats.total,
                "by_rule": suppression_stats.by_rule,
                "by_divert_to": suppression_stats.by_divert_to,
                "samples": suppression_stats.samples,
            },
            "diff": {
                "added_count": added_count,
                "removed_pending_count": removed_pending_count,
                "sig_changed_count": sig_changed_count,
                "confirmed_unmatched_count": confirmed_unmatched_conflicts.len(),
                "suppressed_edited_count": suppressed_edits.len(),
                "suppressed_edits": suppressed_edits,
                "option_missing_count": option_missing_conflicts.len(),
                "added_samples": added_samples,
                "confirmed_unmatched_conflicts": confirmed_unmatched_conflicts,
                "option_missing_conflicts": option_missing_conflicts,
            },
            "guards_passed": all_guards_passed,
            "guard_reports": guard_reports,
        }))
    }
}
