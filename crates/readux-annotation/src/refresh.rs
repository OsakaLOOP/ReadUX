//! 并行文本段提取、定向局部刷新、全书重析与裁决点持久化。
use super::*;

impl Workspace {
    pub fn has_cached_plan(&self, book: &str, stamp: FileStamp) -> bool {
        self.recent_plans
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.plan.id == book && entry.stamp == Some(stamp))
    }

    pub(super) fn verify_book_version_ready(&self, book: &str, text_version: &str) -> Result<()> {
        let display_v = self.display_version_for(book)?;
        if display_v != text_version {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }
        let exists = self.with_read_db(|db| {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM corpus WHERE book=? AND version=?)",
                params![book, text_version],
                |r| r.get::<_, bool>(0),
            )?)
        })?;
        if !exists {
            return Err("书籍正文已更新，请重新打开该书".into());
        }
        Ok(())
    }

    pub fn refresh_unit_cached(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        index: usize,
    ) -> Result<Value> {
        let plan = self.plan(book)?;
        self.verify_book_version_ready(book, &plan.text_version)?;
        self.extract_unit_with_mode(service, &plan, index, true)
    }

    pub fn refresh_unit(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        text: &str,
        index: usize,
    ) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let cached = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| Arc::clone(&p.plan));
        let plan = match cached {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.verify_book_version_ready(book, &plan.text_version)?;
        self.extract_unit_with_mode(service, &plan, index, true)
    }

    pub(super) fn resolve_plan_for_book<F>(
        &self,
        book: &str,
        load_text: &F,
    ) -> Result<Arc<DocumentPlan>>
    where
        F: Fn(&str) -> Result<String>,
    {
        if let Ok(existing) = self.plan(book) {
            return Ok(existing);
        }
        if let Some(cached) = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book)
            .map(|p| Arc::clone(&p.plan))
        {
            return Ok(cached);
        }
        let text = load_text(book)?;
        Ok(Arc::new(DocumentPlan::new(
            Some(book.to_owned()),
            &text,
            Default::default(),
        )))
    }

    /// 并行分批分析指定文本段并按批次提交写入，支持作用域过滤、取消标志与进度回调 `(done_units, total_units, processed_decisions)`。
    pub(super) fn run_parallel_book_units<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        plan: &Arc<DocumentPlan>,
        targets: &[usize],
        bypass_layer_b: bool,
        run_catalog_migrate: bool,
        scope: &RefreshScope,
        mut on_progress: F,
    ) -> Result<(usize, usize, usize, bool)>
    where
        F: FnMut(usize, usize, usize),
    {
        let valid_targets: Vec<usize> = targets
            .iter()
            .copied()
            .filter(|&u| u < plan.units.len())
            .collect();
        let total_units = valid_targets.len();
        if total_units == 0 {
            return Ok((0, 0, 0, false));
        }

        let book = &plan.id;
        let v = version(plan);
        let generation = service.cancellation_generation();
        let mut done_units = 0usize;
        let mut processed_decisions = 0usize;
        let mut syntax_ok_units = 0usize;
        let mut cancelled = false;
        let chunk_size = 16usize;

        for chunk in valid_targets.chunks(chunk_size) {
            if self.batch_cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let workers = std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4)
                .clamp(1, 8)
                .min(chunk.len());
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let analyzed: Mutex<
                Vec<
                    std::result::Result<
                        (
                            usize,
                            usize,
                            [usize; 2],
                            AnnotationL9Output,
                        ),
                        String,
                    >,
                >,
            > = Mutex::new(Vec::with_capacity(chunk.len()));

            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| loop {
                        if self.batch_cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let pos = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(&unit_idx) = chunk.get(pos) else {
                            break;
                        };
                        let unit = &plan.units[unit_idx];
                        let start = unit.context_range[0];
                        let range = unit.anchor.char_range.map(|x| x - start);
                        let (prepared, routing) = plan.unit_input(unit_idx);
                        let item = service
                            .analyze_l9_for_annotation(
                                &prepared,
                                &routing,
                                generation,
                                bypass_layer_b,
                            )
                            .map(|out| (unit_idx, start, range, out));
                        analyzed.lock().unwrap().push(item);
                    });
                }
            });

            let mut results = Vec::with_capacity(chunk.len());
            for item in analyzed.into_inner().unwrap() {
                results.push(item.map_err(std::io::Error::other)?);
            }
            results.sort_by_key(|(unit_idx, _, _, _)| *unit_idx);

            if !results.is_empty() {
                let mut chunk_decisions = 0usize;
                let mut chunk_syntax_ok = 0usize;
                let batch_count = results.len();
                self.with_write_db(|db| {
                    let tx = db.transaction()?;
                    if run_catalog_migrate {
                        migrate_catalog_suffix_if_needed(&tx, book, &v)?;
                    }
                    for (unit_idx, start, range, out) in results {
                        if out.has_external_sources {
                            chunk_syntax_ok += 1;
                        }
                        chunk_decisions += out
                            .disambiguation
                            .decisions
                            .iter()
                            .filter(|d| {
                                if !(range[0]..range[1]).contains(&d.point.target_char_range[0]) {
                                    return false;
                                }
                                let (layer, category) =
                                    readux_nlp::disambiguation::target_layer_and_category(
                                        &d.point.target,
                                    );
                                scope.matches(layer, category)
                            })
                            .count();
                        let suppressed_map = Self::build_suppressed_anchor_map(&out);
                        Self::persist_unit_decisions_with_scope(
                            &tx,
                            book,
                            &v,
                            unit_idx,
                            start,
                            range,
                            &out.text,
                            &out.disambiguation,
                            &out.sentence_starts,
                            scope,
                            (!suppressed_map.is_empty()).then_some(&suppressed_map),
                        )?;
                    }
                    record_workspace_meta(&tx)?;
                    tx.commit()?;
                    Ok(())
                })?;
                done_units += batch_count;
                processed_decisions += chunk_decisions;
                syntax_ok_units += chunk_syntax_ok;
                on_progress(done_units, total_units, processed_decisions);
            }

            if self.batch_cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
        }

        Ok((done_units, processed_decisions, syntax_ok_units, cancelled))
    }

    /// 后端并行分批抽取当前书籍文本段（支持仅待抽取或全书重抽），支持进度回调与取消。
    pub fn extract_batch<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        max_units: Option<usize>,
        mode: &str,
        mut on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再抽取".into());
        }

        let already_done: std::collections::HashSet<usize> = self.with_read_db(|db| {
            let mut stmt = db.prepare("SELECT unit FROM units WHERE book=?1 AND version=?2")?;
            let units = stmt
                .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                .collect::<rusqlite::Result<std::collections::HashSet<usize>>>()?;
            Ok(units)
        })?;

        let include_all = mode == "all";
        let mut targets: Vec<usize> = (0..plan.units.len())
            .filter(|u| include_all || !already_done.contains(u))
            .collect();
        if let Some(limit) = max_units {
            targets.truncate(limit);
        }

        let (processed_units, decisions, _, cancelled) = self.run_parallel_book_units(
            service,
            &plan,
            &targets,
            false,
            false,
            &RefreshScope::All,
            &mut on_progress,
        )?;

        let done = self.with_read_db(|db| {
            let mut stmt =
                db.prepare("SELECT unit FROM units WHERE book=?1 AND version=?2 ORDER BY unit")?;
            let units = stmt
                .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                .collect::<rusqlite::Result<Vec<usize>>>()?;
            Ok(units)
        })?;

        Ok(json!({
            "done": done,
            "done_count": done.len(),
            "total": plan.units.len(),
            "processed_units": processed_units,
            "decisions": decisions,
            "cancelled": cancelled,
        }))
    }

    pub(super) fn refresh_plan_targets<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        plan: &Arc<DocumentPlan>,
        targets: &[usize],
        scope: &RefreshScope,
        mut on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        // L9 刷新优先命中 Layer B1（L1–L7 基座）缓存；L4/L7 改动时 B1 键随 revision 自动失效重建。
        let (refreshed_units, decisions, syntax_ok_units, cancelled) = self
            .run_parallel_book_units(
                service,
                plan,
                targets,
                false,
                true,
                scope,
                &mut on_progress,
            )?;
        Ok(json!({
            "refreshed_units": refreshed_units,
            "target_units": targets.len(),
            "decisions": decisions,
            "syntax_ok_units": syntax_ok_units,
            "cancelled": cancelled,
        }))
    }

    /// 全书并行重析：绕过 Layer B 缓存重新分析当前书籍的全部文本段。
    pub fn refresh_all_units<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }
        let targets: Vec<usize> = (0..plan.units.len()).collect();
        self.refresh_plan_targets(service, &plan, &targets, &RefreshScope::All, on_progress)
    }

    /// 定向局部刷新：按词条/层级或当前页涉及文本段并行重析；指定词条时仅对账该词条，零扰动其余词条。
    pub fn refresh_units_targeted<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        book: &str,
        layer: &str,
        category: &str,
        unit_indices: Option<&[usize]>,
        on_progress: F,
    ) -> Result<Value>
    where
        F: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let plan = self.plan(book)?;
        let cur_v = version(&plan);
        let display_v = self.display_version_for(book)?;
        if display_v != cur_v {
            return Err("书籍正文已更新，请先重锚坐标至新版正文再刷新".into());
        }

        let scope = RefreshScope::from_layer_and_category(layer, category);
        let targets: Vec<usize> = if let Some(explicit) = unit_indices {
            let mut set: Vec<usize> = explicit
                .iter()
                .copied()
                .filter(|&u| u < plan.units.len())
                .collect();
            set.sort_unstable();
            set.dedup();
            set
        } else {
            self.with_read_db(|db| {
                if !category.is_empty() || !layer.is_empty() {
                    let mut stmt = db.prepare(
                        "SELECT DISTINCT unit FROM samples
                         WHERE book=?1 AND version=?2 AND archived=0
                           AND (?3='' OR layer=?3) AND (?4='' OR category=?4)
                         ORDER BY unit",
                    )?;
                    let units = stmt
                        .query_map(params![book, cur_v, layer, category], |r| {
                            r.get::<_, usize>(0)
                        })?
                        .collect::<rusqlite::Result<Vec<usize>>>()?;
                    Ok(units)
                } else {
                    let mut stmt = db.prepare(
                        "SELECT DISTINCT unit FROM samples
                         WHERE book=?1 AND version=?2 AND archived=0 AND stale=2
                         ORDER BY unit",
                    )?;
                    let units = stmt
                        .query_map(params![book, cur_v], |r| r.get::<_, usize>(0))?
                        .collect::<rusqlite::Result<Vec<usize>>>()?;
                    Ok(units)
                }
            })?
        };

        self.refresh_plan_targets(service, &plan, &targets, &scope, on_progress)
    }

    /// 批量并行重析存在未命中样本（`stale = 2`）的文本段，显式绕过 Layer B 缓存以使用最新规则与分析代码。
    pub fn refresh_stale_units<F>(
        &self,
        service: &dyn AnnotationAnalyzer,
        book_filter: Option<&str>,
        load_text: F,
    ) -> Result<Value>
    where
        F: Fn(&str) -> Result<String>,
    {
        self.refresh_stale_units_with_progress(service, book_filter, load_text, |_, _, _| {})
    }

    /// 带进度回调的未命中段并行重析，支持按全库任务汇总进度与中途取消。
    pub fn refresh_stale_units_with_progress<F, P>(
        &self,
        service: &dyn AnnotationAnalyzer,
        book_filter: Option<&str>,
        load_text: F,
        mut on_progress: P,
    ) -> Result<Value>
    where
        F: Fn(&str) -> Result<String>,
        P: FnMut(usize, usize, usize),
    {
        self.batch_cancel.store(false, Ordering::SeqCst);
        let pairs: Vec<(String, usize)> = self.with_read_db(|db| {
            let rows = db
                .prepare(
                    "SELECT DISTINCT book, unit FROM samples
                     WHERE archived=0 AND stale=2 AND (?1 IS NULL OR book=?1)
                     ORDER BY book, unit",
                )?
                .query_map([book_filter], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;

        if pairs.is_empty() {
            return Ok(
                json!({ "refreshed_units": 0, "books": 0, "decisions": 0, "cancelled": false }),
            );
        }

        let total_units = pairs.len();
        let mut by_book: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (book, unit) in pairs {
            by_book.entry(book).or_default().push(unit);
        }

        let mut total_done = 0usize;
        let mut total_decisions = 0usize;
        let mut total_syntax_ok = 0usize;
        let mut cancelled_all = false;
        let book_count = by_book.len();
        let mut example_errors = Value::Null;
        for (book, units) in by_book {
            if book == "synthetic" {
                match self.refresh_examples(service, &units) {
                    Ok(result) => {
                        total_decisions += result["decisions"].as_u64().unwrap_or_default() as usize;
                        example_errors = result["errors"].clone();
                    }
                    Err(e) => example_errors = json!([e.to_string()]),
                }
                total_done += units.len();
                on_progress(total_done, total_units, total_decisions);
                continue;
            }
            let plan = self.resolve_plan_for_book(&book, &load_text)?;
            let done_base = total_done;
            let decisions_base = total_decisions;
            let (done, decisions, syntax_ok, cancelled) = self.run_parallel_book_units(
                service,
                &plan,
                &units,
                false,
                true,
                &RefreshScope::All,
                |book_done, _, book_decisions| {
                    on_progress(
                        done_base + book_done,
                        total_units,
                        decisions_base + book_decisions,
                    );
                },
            )?;
            total_done += done;
            total_decisions += decisions;
            total_syntax_ok += syntax_ok;
            if cancelled {
                cancelled_all = true;
                break;
            }
        }

        Ok(json!({
            "refreshed_units": total_done,
            "example_errors": example_errors,
            "target_units": total_units,
            "books": book_count,
            "decisions": total_decisions,
            "syntax_ok_units": total_syntax_ok,
            "cancelled": cancelled_all,
        }))
    }

    pub fn extract(&self, service: &dyn AnnotationAnalyzer, book: &str, index: usize) -> Result<Value> {
        let plan = self.plan(book)?;
        self.extract_unit_with_mode(service, &plan, index, false)
    }

    pub(super) fn extract_unit_with_mode(
        &self,
        service: &dyn AnnotationAnalyzer,
        plan: &DocumentPlan,
        index: usize,
        bypass_layer_b: bool,
    ) -> Result<Value> {
        let book = &plan.id;
        let v = version(plan);
        let unit = plan.units.get(index).ok_or("分析范围超出正文")?;
        let start = unit.context_range[0];
        let range = unit.anchor.char_range.map(|x| x - start);
        let (prepared, routing) = plan.unit_input(index);
        let generation = service.cancellation_generation();
        let out = service.analyze_l9_for_annotation(
            &prepared,
            &routing,
            generation,
            bypass_layer_b,
        )?;
        let rows = self.with_write_db(|db| {
            let tx = db.transaction()?;
            let suppressed_map = Self::build_suppressed_anchor_map(&out);
            Self::persist_unit_decisions_with_scope(
                &tx,
                book,
                &v,
                index,
                start,
                range,
                &out.text,
                &out.disambiguation,
                &out.sentence_starts,
                &RefreshScope::All,
                (!suppressed_map.is_empty()).then_some(&suppressed_map),
            )?;
            record_workspace_meta(&tx)?;
            tx.commit()?;
            Self::rows(db, book, &v, Some(index))
        })?;
        Ok(
            json!({"rows": rows, "syntax": out.has_external_sources, "hit_layer_b1": out.hit_layer_b1}),
        )
    }

    /// 审计和刷新按相同的句内坐标识别已分流的锚点。
    pub(super) fn build_suppressed_anchor_map(
        out: &AnnotationL9Output,
    ) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for sup in &out.construction.suppressed_relations {
            let sent = out
                .disambiguation
                .sentences
                .iter()
                .enumerate()
                .find(|(idx, s)| {
                    let s_start = out
                        .sentence_starts
                        .get(*idx)
                        .copied()
                        .unwrap_or(s.sentence_char_start);
                    let s_end = s_start + s.sentence_text.chars().count();
                    sup.representative_range[0] >= s_start && sup.representative_range[0] < s_end
                });
            if let Some((idx, s)) = sent {
                let s_start = out
                    .sentence_starts
                    .get(idx)
                    .copied()
                    .unwrap_or(s.sentence_char_start);
                let anchor = readux_nlp::disambiguation::compute_anchor_id(
                    &s.sentence_text,
                    s_start,
                    sup.representative_range,
                    "relation",
                    &sup.entry_id,
                );
                map.insert(anchor, sup.suppressed_by.clone());
            }
        }
        map
    }

    /// 全量持久化单个分析单元的裁决点（向下兼容包装，供单测调用）。
    #[cfg(test)]
    pub(super) fn persist_unit_decisions(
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
        Self::persist_unit_decisions_with_scope(
            tx,
            book,
            v,
            index,
            start,
            range,
            text,
            disambiguation,
            sentence_starts,
            &RefreshScope::All,
            None,
        )
    }

    /// 按稳定 `anchor_id` 执行确定性四路对账：
    /// - 命中且 `analysis_sig` 未变且 `stale == 0`：零写盘跳过；
    /// - 命中且快照变化或曾未命中：保留人工字段并刷新元数据与冷负载；
    /// - 未命中且未人工触碰：物理清理待标注槽位；
    /// - 已编辑样本按锚点记录分流原因，无法定位时标记为 `stale = 2`。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn persist_unit_decisions_with_scope(
        tx: &Connection,
        book: &str,
        v: &str,
        index: usize,
        start: usize,
        range: [usize; 2],
        text: &str,
        disambiguation: &readux_nlp::disambiguation::DisambiguationArtifact,
        sentence_starts: &[usize],
        scope: &RefreshScope,
        suppressed_by_anchor: Option<&HashMap<String, String>>,
    ) -> Result<()> {
        use rusqlite::OptionalExtension;
        use std::collections::HashSet;

        struct ExistingRow {
            id: i64,
            anchor_id: String,
            analysis_sig: Option<String>,
            stale: i64,
            edited: bool,
            context_version: Option<String>,
        }

        let chars: Vec<_> = text.chars().collect();
        let slice = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let now = now_epoch_secs();

        // 1. 加载本单元当前作用域内的全部活跃记录，以及人工显式归档的 anchor_id 集合。
        let mut existing_by_anchor: HashMap<String, ExistingRow> = HashMap::new();
        let mut existing_fallback_keys: HashMap<(usize, String, String, String), String> =
            HashMap::new();
        let mut has_edited_existing = false;
        {
            let mut stmt = tx.prepare_cached(
                "SELECT id, anchor_id, CASE WHEN suppressed_by IS NULL THEN analysis_sig END,
                        stale, offset, layer, category, surface, context_version,
                        (status!='pending' OR selected IS NOT NULL OR suggestion IS NOT NULL
                         OR scores IS NOT NULL OR coalesce(note,'')!='' OR reason IS NOT NULL) AS edited
                 FROM samples
                 WHERE book=?1 AND version=?2 AND unit=?3
                   AND (archived=0 OR archive_reason='suppressed')",
            )?;
            let rows = stmt.query_map(params![book, v, index], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, usize>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, bool>(9)?,
                ))
            })?;
            for row in rows {
                let (
                    id,
                    anchor_id,
                    analysis_sig,
                    stale,
                    offset,
                    layer,
                    category,
                    surface,
                    ctx_ver,
                    edited,
                ) = row?;
                if edited {
                    has_edited_existing = true;
                }
                if !scope.matches(&layer, &category) {
                    continue;
                }
                existing_fallback_keys
                    .insert((offset, layer, category, surface), anchor_id.clone());
                existing_by_anchor.insert(
                    anchor_id.clone(),
                    ExistingRow {
                        id,
                        anchor_id,
                        analysis_sig,
                        stale,
                        edited,
                        context_version: ctx_ver,
                    },
                );
            }
        }

        let manually_archived_anchors: HashSet<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT anchor_id FROM samples
                 WHERE book=?1 AND version=?2 AND unit=?3 AND archived=1
                   AND coalesce(anchor_id,'')!='' AND archive_reason='manual'",
            )?;
            let set = stmt
                .query_map(params![book, v, index], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<_>>()?;
            set
        };

        // 2. 准备作用域内新命中的裁决点与对应句子载体，仅当内容变化时分配独立 context_version 并写盘。
        let mut context_ver = v.to_owned();
        let mut allocated_fresh = false;
        let mut prepared_sentences: HashMap<usize, (Vec<u8>, i64, bool)> = HashMap::new();
        let mut in_scope_indices: Vec<usize> = Vec::new();

        for (rec_idx, record) in disambiguation.decisions.iter().enumerate() {
            let point = &record.point;
            let [a, _b] = point.target_char_range;
            if !(range[0]..range[1]).contains(&a) {
                continue;
            }
            let (layer, category) =
                readux_nlp::disambiguation::target_layer_and_category(&point.target);
            if !scope.matches(layer, category) {
                continue;
            }
            in_scope_indices.push(rec_idx);

            let i = point.logical_sentence_idx;
            if !prepared_sentences.contains_key(&i) {
                let sentence = &disambiguation.sentences[i];
                let payload = rmp_serde::to_vec_named(sentence)?;
                let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(
                    &sentence.sentence_text,
                ));
                let sent_origin = sentence_starts
                    .get(i)
                    .copied()
                    .unwrap_or(sentence.sentence_char_start);
                let existing: Option<(Vec<u8>, usize)> = tx
                    .query_row(
                        "SELECT payload, origin FROM contexts
                         WHERE book=?1 AND version=?2 AND unit=?3 AND sentence=?4",
                        params![book, v, index, i],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let changed = match existing {
                    Some((ref old_payload, old_origin)) => {
                        old_payload != &payload || old_origin != sent_origin
                    }
                    None => true,
                };
                if changed && has_edited_existing && !allocated_fresh && existing.is_some() {
                    let next_seq: i64 =
                        tx.query_row("SELECT coalesce(max(rowid),0)+1 FROM contexts", [], |r| {
                            r.get(0)
                        })?;
                    context_ver = format!("{v}/{next_seq}");
                    allocated_fresh = true;
                }
                prepared_sentences.insert(i, (payload, sent_hash, changed));
            }
        }

        let mut inserted_contexts: HashMap<usize, i64> = HashMap::new();
        for (&i, (payload, sent_hash, changed)) in &prepared_sentences {
            if *changed || allocated_fresh {
                let sent_origin = sentence_starts
                    .get(i)
                    .copied()
                    .unwrap_or(disambiguation.sentences[i].sentence_char_start);
                tx.execute(
                    "INSERT OR REPLACE INTO contexts(book, version, unit, sentence, payload, origin, sentence_hash)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![book, &context_ver, index, i, payload, sent_origin, *sent_hash],
                )?;
            }
            inserted_contexts.insert(i, *sent_hash);
        }

        // 3. 四路确定性对账：命中零写盘跳过 / 命中元数据更新 / 新增插入 / 未命中清理或标记 stale=2。
        let mut update_sample_stmt = tx.prepare_cached(
            "UPDATE samples SET unit=?1, sentence=?2, offset=?3, excerpt=?4, rule_id=?5,
             stale=0, options=?6, fallback_option=?7, decision_id=?8, anchor_id=?9, analysis_sig=?10, branch_id=?11,
             archived=0, archive_reason=NULL, suppressed_by=NULL,
             context_version=?12, sentence_hash=?13, updated_at=?14
             WHERE id=?15",
        )?;
        let mut insert_sample_stmt = tx.prepare_cached(
            "INSERT INTO samples(
                book, version, unit, sentence, offset, decision_id, anchor_id, analysis_sig,
                branch_id, layer, category, surface, excerpt, rule_id, options, fallback_option,
                context_version, sentence_hash, updated_at
             )
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        )?;
        let mut upsert_payload_stmt = tx.prepare_cached(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?1, ?2)",
        )?;

        let mut seen_new_anchors: HashSet<String> = HashSet::new();
        let previously_analyzed = book != "synthetic" && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM units WHERE book=? AND version=? AND unit=?)",
            params![book, v, index],
            |r| r.get::<_, bool>(0),
        )?;
        for rec_idx in in_scope_indices {
            let point = &disambiguation.decisions[rec_idx].point;
            let [a, b] = point.target_char_range;
            let i = point.logical_sentence_idx;
            let sentence = &disambiguation.sentences[i];
            let sent_hash = inserted_contexts[&i];
            let (layer, category) =
                readux_nlp::disambiguation::target_layer_and_category(&point.target);
            let sent_origin = sentence_starts
                .get(i)
                .copied()
                .unwrap_or(sentence.sentence_char_start);
            let anchor_id = if !point.anchor_id.is_empty() {
                point.anchor_id.clone()
            } else {
                readux_nlp::disambiguation::compute_anchor_id(
                    &sentence.sentence_text,
                    sent_origin,
                    point.target_char_range,
                    layer,
                    category,
                )
            };
            if !seen_new_anchors.insert(anchor_id.clone()) {
                continue;
            }
            let analysis_sig = if !point.analysis_sig.is_empty() {
                point.analysis_sig.clone()
            } else {
                readux_nlp::disambiguation::compute_analysis_sig(
                    &readux_construction::construction::entry_revision(category),
                    point,
                )
            };
            let surface = slice(a, b);
            let excerpt = slice(a.saturating_sub(20), (b + 26).min(chars.len()));
            let global_offset = start + a;

            // 先按 anchor_id 精确匹配；兼容极少数尚未对齐的旧行按 (offset, layer, category, surface) 兜底收敛。
            let existing = existing_by_anchor.remove(&anchor_id).or_else(|| {
                let fallback_key = (
                    global_offset,
                    layer.to_owned(),
                    category.to_owned(),
                    surface.clone(),
                );
                existing_fallback_keys
                    .get(&fallback_key)
                    .and_then(|old_anchor| existing_by_anchor.remove(old_anchor))
            });

            if let Some(old) = existing {
                let unchanged = old.anchor_id == anchor_id
                    && old.stale == 0
                    && old.analysis_sig.as_deref() == Some(analysis_sig.as_str())
                    && old.context_version.as_deref().unwrap_or(v) == context_ver.as_str();
                if unchanged {
                    continue;
                }
                let point_blob = rmp_serde::to_vec_named(point)?;
                let fb_opt = fallback_option_of(point);
                update_sample_stmt.execute(params![
                    index,
                    i,
                    global_offset,
                    excerpt,
                    rule_id(point),
                    options(point),
                    fb_opt.as_deref(),
                    point.decision_id,
                    &anchor_id,
                    &analysis_sig,
                    point.branch_id.as_deref(),
                    &context_ver,
                    sent_hash,
                    now,
                    old.id,
                ])?;
                upsert_payload_stmt.execute(params![old.id, point_blob])?;
            } else {
                // 人工显式归档过的同 anchor_id 样本不自动复活。
                if manually_archived_anchors.contains(&anchor_id) {
                    continue;
                }
                let point_blob = rmp_serde::to_vec_named(point)?;
                let fb_opt = fallback_option_of(point);
                insert_sample_stmt.execute(params![
                    book,
                    v,
                    index,
                    i,
                    global_offset,
                    point.decision_id,
                    &anchor_id,
                    &analysis_sig,
                    point.branch_id.as_deref(),
                    layer,
                    category,
                    surface,
                    excerpt,
                    rule_id(point),
                    options(point),
                    fb_opt.as_deref(),
                    &context_ver,
                    sent_hash,
                    now,
                ])?;
                let sid = tx.last_insert_rowid();
                if previously_analyzed {
                    tx.prepare_cached("INSERT OR IGNORE INTO rule_additions(sample_id) VALUES(?)")?
                        .execute([sid])?;
                }
                upsert_payload_stmt.execute(params![sid, point_blob])?;
            }
        }

        // 分流诊断精确命中时保留原标注和上下文，只有失去锚点才需要重新定位。
        if !existing_by_anchor.is_empty() {
            let mut del_payload =
                tx.prepare_cached("DELETE FROM sample_payloads WHERE sample_id=?1")?;
            let mut del_sample = tx.prepare_cached("DELETE FROM samples WHERE id=?1")?;
            // 已分流的疑问退出复核队列。规则重新命中时沿用原记录，恢复疑问状态。
            let mut mark_unmatched = tx.prepare_cached(
                "UPDATE samples SET stale=CASE WHEN ?1 IS NULL THEN 2 ELSE stale END,
                 archived=(status='doubt' AND ?1 IS NOT NULL),
                 archive_reason=CASE WHEN status='doubt' AND ?1 IS NOT NULL THEN 'suppressed' END,
                 suppressed_by=?1, updated_at=?2 WHERE id=?3
                 AND (suppressed_by IS NOT ?1 OR (?1 IS NULL AND stale!=2)
                      OR (status='doubt' AND ?1 IS NOT NULL AND archived=0))",
            )?;
            for (anchor, old) in existing_by_anchor {
                if !old.edited {
                    del_payload.execute([old.id])?;
                    del_sample.execute([old.id])?;
                } else {
                    let suppressed = suppressed_by_anchor
                        .and_then(|m| m.get(&anchor))
                        .map(String::as_str);
                    mark_unmatched.execute(params![suppressed, now, old.id])?;
                }
            }
        }

        if scope.is_all() {
            tx.execute(
                "INSERT OR IGNORE INTO units VALUES(?,?,?)",
                params![book, v, index],
            )?;
        }

        tx.execute(
            "DELETE FROM contexts AS c
             WHERE c.book=?1 AND c.unit=?2
               AND NOT EXISTS(
                   SELECT 1 FROM samples s
                   WHERE s.book=c.book
                     AND coalesce(s.context_version, s.version)=c.version
                     AND s.unit=c.unit
                     AND s.sentence=c.sentence
               )",
            params![book, index],
        )?;
        Ok(())
    }
}
