//! 文档会话与单工作线程调度。控制操作立即更新代次，迟到产物在提交前失效。
use crate::{
    analysis_engine::AnalysisEngine,
    dictionary::targets::IndexedLookupTargetGroup,
    document_plan::DocumentPlan,
    performance::PerformanceEvent,
};
use readux_nlp::{model::UnifiedDocument, routing::RegisterPolicy};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::Ordering,
        Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
};

const BACKGROUND_WORKER_COUNT: usize = 3;

pub const SCHEMA: &str = "readux.document-update.v1";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnitStage {
    Pending,
    Processing,
    Complete,
    Failed,
}

fn serialize_optional_lookup<S>(
    value: &Option<Arc<IndexedLookupTargetGroup>>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let Some(indexed) = value else {
        return serializer.serialize_none();
    };
    let mut slim = indexed.group.clone();
    slim.candidate_targets.clear();
    for target in slim
        .outer_targets
        .iter_mut()
        .chain(slim.inner_targets.iter_mut())
    {
        target.pos_evidence.clear();
        target.metadata_hints.clear();
        if let Some(mr) = target.matrix_request.as_mut() {
            mr.lookup_forms.clear();
            mr.reading_constraints.clear();
            mr.pos_constraints = None;
            mr.metadata_entry_ids.clear();
            mr.source_evidence.clear();
            mr.dictionary_order.clear();
        }
    }
    slim.serialize(serializer)
}

/// 会话推送专用文档投影：裁剪主阅读器未消费的 27 列中文 `fields`、冗余 `structure_graph` /
/// `dictionary_candidates` / `projection` / 旧 `bunsetsu` / 旧 `clause` / `preparation` 原文副本与外部全量节点，
/// 保留前端所需的 `cType`/`cForm`、`formation.word`、`morphology`、`phrase` 及 `external_sources` 摘要。
fn serialize_optional_session_document<S>(
    value: &Option<Arc<UnifiedDocument>>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let Some(doc) = value else {
        return serializer.serialize_none();
    };
    let mut slim = (**doc).clone();
    for token in &mut slim.source.tokens {
        token.raw_feature.clear();
        token.fields.retain(|f| f.index == 4 || f.index == 5);
        for f in &mut token.fields {
            f.label.clear();
        }
    }
    slim.preparation.source_text.clear();
    slim.preparation.origins.clear();
    slim.preparation.removed.clear();
    slim.structure_diagnostics.clear();
    slim.dictionary_candidates.candidates.clear();
    slim.projection.targets.clear();
    slim.bunsetsu.nodes.clear();
    slim.bunsetsu.conflict_groups.clear();
    slim.clause.sentences.clear();
    slim.clause.clauses.clear();
    slim.clause.conflicts.clear();
    slim.formation.conflicts.clear();
    slim.formation.nodes.retain(|n| n.word.is_some());
    for node in &mut slim.formation.nodes {
        node.evidence.clear();
    }
    slim.grammar.occurrences.clear();
    for chain in &mut slim.morphology.chains {
        chain.source_evidence.clear();
        chain.query_forms.clear();
        chain.evidence.clear();
    }
    slim.structure_graph.entities.clear();
    slim.structure_graph.relations.clear();
    slim.structure_graph.candidates.clear();
    slim.provider_token_alignments.clear();
    slim.structure.compounds.clear();
    slim.structure.bunsetsu.clear();
    slim.structure.sentences.clear();
    slim.structure.clauses.clear();
    for ext in &mut slim.external_sources {
        ext.normalized_text.clear();
        ext.normalization_map.clear();
        ext.deleted_ranges.clear();
        ext.nodes.clear();
        ext.relations.clear();
    }
    slim.serialize(serializer)
}

#[derive(Debug, Clone, Serialize)]
pub struct UnitUpdate {
    pub unit_id: String,
    pub stage: UnitStage,
    pub analysis_complete: bool,
    pub analysis_runs: usize,
    pub cache_reads: usize,
    pub artifact_revision: u64,
    #[serde(serialize_with = "serialize_optional_session_document")]
    pub document: Option<Arc<UnifiedDocument>>,
    #[serde(serialize_with = "serialize_optional_lookup")]
    pub lookup: Option<Arc<IndexedLookupTargetGroup>>,
    pub providers: Vec<Value>,
    pub cache_hit: bool,
    pub timing: Option<UnitTiming>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnitTiming {
    pub elapsed_ms: f64,
    pub generated_ms: f64,
    pub stages: Vec<readux_nlp::model::StageTiming>,
    pub cache_hit: bool,
}

pub type SessionPushCallback = Arc<dyn Fn(Value) -> bool + Send + Sync>;

struct Session {
    id: String,
    plan: Arc<DocumentPlan>,
    generation: u64,
    revision: u64,
    paused: bool,
    order: Vec<usize>,
    priority_count: usize,
    units: Vec<UnitUpdate>,
    history: VecDeque<(u64, Vec<UnitUpdate>)>,
    retained: VecDeque<usize>,
    load_analysis: Vec<usize>,
    load_cache: Vec<usize>,
    subscribers: Vec<(u64, SessionPushCallback)>,
}

impl Session {
    fn validate(&self, text_version: &str, generation: u64) -> Result<(), String> {
        if self.plan.text_version != text_version {
            return Err("文档文本版本已改变，请重新打开".into());
        }
        if self.generation != generation {
            return Err("文档任务代次已改变，请同步会话".into());
        }
        Ok(())
    }

    fn publish(&mut self, indices: &[usize]) {
        self.revision += 1;
        self.history.push_back((
            self.revision,
            indices.iter().map(|&i| self.units[i].clone()).collect(),
        ));
        while self.history.len() > 32 {
            self.history.pop_front();
        }
    }

    fn progress(&self) -> Value {
        let analyzed = self
            .load_analysis
            .iter()
            .filter(|&&index| self.units[index].stage == UnitStage::Complete)
            .count();
        let cached = self
            .load_cache
            .iter()
            .filter(|&&index| self.units[index].stage == UnitStage::Complete)
            .count();
        json!({"total": self.units.len(), "basic": self.units.iter().filter(|u| u.document.is_some()).count(),
            "complete": self.units.iter().filter(|u| u.analysis_complete).count(), "failed": self.units.iter().filter(|u| u.stage == UnitStage::Failed).count(),
            "analysis": {"complete": analyzed, "total": self.load_analysis.len()},
            "cache": {"complete": cached, "total": self.load_cache.len()},
            "pending": if self.paused { 0 } else { self.order.iter().filter(|&&i| matches!(self.units[i].stage, UnitStage::Pending | UnitStage::Processing)).count() }})
    }

    fn update(&self, after: Option<u64>) -> Value {
        let incremental = after.filter(|&after| {
            after <= self.revision
                && self
                    .history
                    .front()
                    .is_some_and(|(first, _)| after + 1 >= *first)
        });
        let changes: Vec<_> = if let Some(after) = incremental {
            let mut ordered: Vec<&UnitUpdate> = Vec::new();
            let mut index_by_id: HashMap<&str, usize> = HashMap::new();
            for (_, units) in self
                .history
                .iter()
                .filter(|(revision, _)| *revision > after)
            {
                for unit in units {
                    if let Some(&pos) = index_by_id.get(unit.unit_id.as_str()) {
                        ordered[pos] = unit;
                    } else {
                        index_by_id.insert(unit.unit_id.as_str(), ordered.len());
                        ordered.push(unit);
                    }
                }
            }
            ordered
        } else {
            self.units.iter().collect()
        };
        json!({"schema": SCHEMA, "session_id": self.id, "document_id": self.plan.id, "text_version": self.plan.text_version,
            "generation": self.generation, "base_revision": incremental, "revision": self.revision, "snapshot": incremental.is_none(),
            "paused": self.paused, "progress": self.progress(), "changes": changes})
    }

    fn advance_generation(&mut self) {
        self.generation += 1;
        self.history.clear();
        for unit in &mut self.units {
            if unit.stage == UnitStage::Processing {
                unit.stage = if unit.document.is_some() {
                    UnitStage::Complete
                } else {
                    UnitStage::Pending
                };
            }
        }
    }

    fn start_load(&mut self, cached: &[bool]) {
        // 批次开始时检查与实际读取相同的缓存键，分类在本批次内保持固定。
        (self.load_analysis, self.load_cache) = (0..self.units.len())
            .filter(|&index| self.units[index].stage != UnitStage::Complete)
            .partition(|&index| !cached[index]);
    }

    fn request_range(&mut self, range: [usize; 2]) -> Result<Vec<usize>, String> {
        if range[0] > range[1] || range[1] > self.plan.prepared.mapping.origins.len() {
            return Err("请求范围超出正文".into());
        }
        let first = self
            .plan
            .units
            .partition_point(|unit| unit.anchor.char_range[1] <= range[0])
            .min(self.units.len().saturating_sub(1));
        let last = self
            .plan
            .units
            .partition_point(|unit| unit.anchor.char_range[0] < range[1])
            .max(first + 1)
            .min(self.units.len());
        let mut priority: Vec<_> = (first..last).collect();
        if first > 0 {
            priority.push(first - 1);
        }
        if last < self.units.len() {
            priority.push(last);
        }
        self.priority_count = priority.len();
        self.order = priority;
        // 非优先区按距离当前阅读视口由近及远交替扩散排序（略偏向下文），提升翻页跟随体验。
        let mut ahead = (last + 1).min(self.units.len());
        let mut behind = first.saturating_sub(1);
        while ahead < self.units.len() || behind > 0 {
            if ahead < self.units.len() {
                self.order.push(ahead);
                ahead += 1;
            }
            if behind > 0 {
                behind -= 1;
                self.order.push(behind);
            }
        }
        let mut changed = Vec::new();
        for &index in &self.order[..self.priority_count] {
            let unit = &mut self.units[index];
            if unit.stage == UnitStage::Complete && unit.document.is_none() {
                unit.stage = UnitStage::Pending;
                changed.push(index);
            }
        }
        Ok(changed)
    }
}

struct Job {
    session_id: String,
    generation: u64,
    index: usize,
    plan: Arc<DocumentPlan>,
    cancellation: u64,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    recent: VecDeque<String>,
    sequence: u64,
    active_workers: usize,
    shutdown: bool,
}

impl State {
    fn next(&mut self, cancellation: u64) -> Option<Job> {
        for id in self.recent.iter().rev() {
            let session = self.sessions.get_mut(id).unwrap();
            if session.paused {
                continue;
            }
            let primary = &session.order[..session.priority_count];
            // 优先确保首屏主单元率先完成：当首位优先单元仍在处理中时，暂不向其他工作线程派发其余单元。
            let index = if let Some(&head) = primary.first() {
                match session.units[head].stage {
                    UnitStage::Pending => Some(head),
                    UnitStage::Processing => None,
                    UnitStage::Complete | UnitStage::Failed => primary[1..]
                        .iter()
                        .copied()
                        .find(|&i| session.units[i].stage == UnitStage::Pending)
                        .or_else(|| {
                            session.order[session.priority_count..]
                                .iter()
                                .copied()
                                .find(|&i| session.units[i].stage == UnitStage::Pending)
                        }),
                }
            } else {
                session
                    .order
                    .iter()
                    .copied()
                    .find(|&i| session.units[i].stage == UnitStage::Pending)
            };
            if let Some(index) = index {
                session.units[index].stage = UnitStage::Processing;
                session.publish(&[index]);
                self.active_workers += 1;
                return Some(Job {
                    session_id: id.clone(),
                    generation: session.generation,
                    index,
                    plan: session.plan.clone(),
                    cancellation,
                });
            }
        }
        None
    }
}

pub struct DocumentSessions {
    state: Arc<Mutex<State>>,
    wake: Arc<Condvar>,
    workers: Vec<JoinHandle<()>>,
    engine: Arc<AnalysisEngine>,
}

impl DocumentSessions {
    pub fn new(engine: Arc<AnalysisEngine>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let wake = Arc::new(Condvar::new());
        let mut workers = Vec::with_capacity(BACKGROUND_WORKER_COUNT);
        for _ in 0..BACKGROUND_WORKER_COUNT {
            let worker_state = state.clone();
            let worker_wake = wake.clone();
            let worker_engine = engine.clone();
            let handle = std::thread::spawn(move || loop {
                let job = {
                    let mut state = worker_state.lock().unwrap();
                    loop {
                        if state.shutdown {
                            return;
                        }
                        if let Some(job) =
                            state.next(worker_engine.cancellation.load(Ordering::Relaxed))
                        {
                            break job;
                        }
                        state = worker_wake.wait(state).unwrap();
                    }
                };
                let started = std::time::Instant::now();
                let (prepared, routing) = job.plan.unit_input(job.index);
                let unit = &job.plan.units[job.index];
                let range = [
                    unit.anchor.char_range[0] - unit.context_range[0],
                    unit.anchor.char_range[1] - unit.context_range[0],
                ];
                let result =
                    worker_engine.analyze_complete(&prepared, routing, range, job.cancellation);
                let mut event = PerformanceEvent::new("background.unit", "background");
                event.background_task_ms = started.elapsed().as_secs_f64() * 1000.0;
                event.elapsed_ms = event.background_task_ms;
                event.execution_ms = event.background_task_ms;
                event.status = if result.is_ok() {
                    "ok".into()
                } else {
                    "error".into()
                };
                event
                    .details
                    .insert("sessionId".into(), json!(job.session_id));
                event.details.insert("unitId".into(), json!(unit.id));
                event.details.insert("unitIndex".into(), json!(job.index));
                worker_engine.performance.record(event);
                let mut state = worker_state.lock().unwrap();
                state.active_workers = state.active_workers.saturating_sub(1);
                let Some(session) = state.sessions.get_mut(&job.session_id) else {
                    continue;
                };
                if session.generation != job.generation {
                    continue;
                }
                let unit = &mut session.units[job.index];
                match result {
                    Ok((document, lookup, providers, timing_enabled, cache_hit)) => {
                        let failed = providers
                            .iter()
                            .any(|p| p["status"] == "failed" || p["status"] == "cancelled");
                        unit.stage = if failed {
                            UnitStage::Failed
                        } else {
                            UnitStage::Complete
                        };
                        if !failed {
                            unit.analysis_complete = true;
                            if cache_hit {
                                unit.cache_reads += 1;
                            } else {
                                unit.analysis_runs += 1;
                            }
                        }
                        unit.artifact_revision += 1;
                        unit.timing = timing_enabled.then(|| UnitTiming {
                            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                            generated_ms: document.elapsed_ms,
                            stages: document.stage_timings.clone(),
                            cache_hit,
                        });
                        unit.document = (!failed).then_some(document);
                        unit.lookup = (!failed).then_some(lookup);
                        unit.providers = providers;
                        unit.cache_hit = cache_hit;
                        unit.error = failed.then(|| "部分来源分析未完成，可重试该单元".into());
                    }
                    Err(error) => {
                        unit.stage = UnitStage::Failed;
                        unit.error = Some(error);
                    }
                }
                if session.units[job.index].document.is_some() {
                    session.retained.retain(|&index| index != job.index);
                    session.retained.push_back(job.index);
                }
                let mut changed = vec![job.index];
                while session.retained.len() > 24 {
                    let Some(position) = session
                        .retained
                        .iter()
                        .position(|index| !session.order[..session.priority_count].contains(index))
                    else {
                        break;
                    };
                    let index = session.retained.remove(position).unwrap();
                    session.units[index].document = None;
                    session.units[index].lookup = None;
                    changed.push(index);
                }
                session.publish(&changed);
                // 若存在实时推送订阅者（Tauri Channel），先在锁内提取增量更新与回调引用，锁外推送。
                let push_task = if !session.subscribers.is_empty() {
                    let prev_rev = session.revision.saturating_sub(1);
                    let payload = session.update(Some(prev_rev));
                    let cbs: Vec<(u64, SessionPushCallback)> = session.subscribers.clone();
                    Some((job.session_id.clone(), payload, cbs))
                } else {
                    None
                };
                drop(state);
                if let Some((sid, payload, cbs)) = push_task {
                    let mut dead = Vec::new();
                    for (token, cb) in cbs {
                        if !cb(payload.clone()) {
                            dead.push(token);
                        }
                    }
                    if !dead.is_empty() {
                        let mut st = worker_state.lock().unwrap();
                        if let Some(sess) = st.sessions.get_mut(&sid) {
                            sess.subscribers.retain(|(t, _)| !dead.contains(t));
                        }
                    }
                }
                // 若首屏主单元刚完成，唤醒其余空闲 worker 并发处理后台剩余单元。
                worker_wake.notify_all();
            });
            workers.push(handle);
        }
        Self {
            state,
            wake,
            workers,
            engine,
        }
    }

    fn wake(&self) {
        self.wake.notify_all();
    }

    pub fn open(
        &self,
        document_id: Option<String>,
        text: &str,
        policy: RegisterPolicy,
        initial_offset: usize,
    ) -> Result<Value, String> {
        if text.trim().is_empty() {
            return Err("请输入日文正文".into());
        }
        let plan = Arc::new(DocumentPlan::new(document_id, text, policy));
        if plan.units.is_empty() {
            return Err("输入内容没有可分析的正文".into());
        }
        // 在获取会话全局锁前完成缓存状态探测，避免在持锁期间阻塞并发轮询和查词。
        let cached = self.engine.cached_units(&plan);
        let mut state = self.state.lock().unwrap();
        if state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        for session in state.sessions.values_mut() {
            session.advance_generation();
            session.paused = true;
            session.publish(&[]);
        }
        state.sequence += 1;
        let id = format!("session:{}", state.sequence);
        let units = plan
            .units
            .iter()
            .map(|unit| UnitUpdate {
                unit_id: unit.id.clone(),
                stage: UnitStage::Pending,
                analysis_complete: false,
                analysis_runs: 0,
                cache_reads: 0,
                artifact_revision: 0,
                document: None,
                lookup: None,
                providers: Vec::new(),
                cache_hit: false,
                timing: None,
                error: None,
            })
            .collect();
        let mut session = Session {
            id: id.clone(),
            plan: plan.clone(),
            generation: 1,
            revision: 0,
            paused: false,
            order: Vec::new(),
            priority_count: 0,
            units,
            history: VecDeque::new(),
            retained: VecDeque::new(),
            load_analysis: Vec::new(),
            load_cache: Vec::new(),
            subscribers: Vec::new(),
        };
        let start = initial_offset.min(plan.prepared.mapping.origins.len().saturating_sub(1));
        session.request_range([
            start,
            (start + crate::document_plan::UNIT_CHARACTERS)
                .min(plan.prepared.mapping.origins.len()),
        ])?;
        session.start_load(&cached);
        let result = json!({"plan": plan.as_ref(), "update": session.update(None)});
        state.sessions.insert(id.clone(), session);
        state.recent.push_back(id);
        while state.recent.len() > 3 {
            let old = state.recent.pop_front().unwrap();
            state.sessions.remove(&old);
        }
        drop(state);
        self.wake();
        Ok(result)
    }

    pub fn poll(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        after: u64,
    ) -> Result<Value, String> {
        let state = self.state.lock().unwrap();
        let session = state.sessions.get(id).ok_or("文档会话已关闭")?;
        if session.plan.text_version == text_version && generation < session.generation {
            return Ok(session.update(None));
        }
        session.validate(text_version, generation)?;
        Ok(session.update(Some(after)))
    }

    pub fn snapshot(&self, id: &str) -> Result<Value, String> {
        let state = self.state.lock().unwrap();
        Ok(state.sessions.get(id).ok_or("文档会话已关闭")?.update(None))
    }

    pub fn invalidate_sources(&self) {
        let mut state = self.state.lock().unwrap();
        if state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        for session in state.sessions.values_mut() {
            session.advance_generation();
            session.paused = false;
            if session.order.is_empty() {
                session.order.extend(0..session.units.len());
                session.priority_count = session.order.len().min(8);
            }
            for unit in &mut session.units {
                unit.stage = UnitStage::Pending;
                unit.analysis_complete = false;
                unit.document = None;
                unit.lookup = None;
                unit.artifact_revision += 1;
                unit.providers.clear();
                unit.cache_hit = false;
                unit.error = None;
                unit.timing = None;
            }
            session.start_load(&self.engine.cached_units(&session.plan));
            session.publish(&[]);
        }
        drop(state);
        self.wake();
    }

    pub fn refresh_language(&self) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        for session in state.sessions.values_mut() {
            let mut changed = Vec::new();
            for (index, unit) in session.units.iter_mut().enumerate() {
                let Some(document) = &unit.document else {
                    continue;
                };
                unit.document = Some(self.engine.refresh_language(document)?);
                unit.artifact_revision += 1;
                changed.push(index);
            }
            if !changed.is_empty() {
                session.publish(&changed);
            }
        }
        Ok(())
    }

    pub fn control(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        action: &str,
        range: Option<[usize; 2]>,
        unit_id: Option<&str>,
        after_revision: Option<u64>,
    ) -> Result<Value, String> {
        let mut state = self.state.lock().unwrap();
        let current = state.sessions.get(id).ok_or("文档会话已关闭")?;
        current.validate(text_version, generation)?;
        if range.is_some_and(|r| r[0] > r[1] || r[1] > current.plan.prepared.mapping.origins.len())
        {
            return Err("请求范围超出正文".into());
        }
        if unit_id.is_some_and(|id| !current.units.iter().any(|unit| unit.unit_id == id)) {
            return Err("正文单元引用无效".into());
        }
        if !matches!(action, "range" | "continue" | "cancel" | "retry") {
            return Err("未知文档操作".into());
        }
        let interrupts = matches!(action, "cancel" | "retry");
        if interrupts && state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        let session = state.sessions.get_mut(id).unwrap();
        if interrupts {
            session.advance_generation();
        }
        let mut changed = Vec::new();
        match action {
            "range" => {
                changed = session.request_range(range.unwrap())?;
                if !changed.is_empty() {
                    session.start_load(&self.engine.cached_units(&session.plan));
                }
            }
            "continue" => {
                session.paused = false;
            }
            "cancel" => session.paused = true,
            "retry" => {
                for (index, unit) in session.units.iter_mut().enumerate() {
                    if unit_id.map_or(unit.stage == UnitStage::Failed, |id| id == unit.unit_id) {
                        unit.stage = UnitStage::Pending;
                        unit.analysis_complete = false;
                        unit.artifact_revision += 1;
                        unit.document = None;
                        unit.lookup = None;
                        unit.providers.clear();
                        unit.cache_hit = false;
                        unit.timing = None;
                        unit.error = None;
                        changed.push(index);
                        if !session.order.contains(&index) {
                            session.order.push(index);
                        }
                    }
                }
                session.paused = false;
                session.start_load(&self.engine.cached_units(&session.plan));
            }
            _ => return Err("未知文档操作".into()),
        }
        session.publish(&changed);
        let result = session.update(if interrupts { None } else { after_revision });
        state.recent.retain(|item| item != id);
        state.recent.push_back(id.into());
        drop(state);
        self.wake();
        Ok(result)
    }

    pub fn subscribe(
        &self,
        id: &str,
        callback: SessionPushCallback,
    ) -> Result<u64, String> {
        let mut state = self.state.lock().unwrap();
        state.sequence += 1;
        let token = state.sequence;
        let session = state.sessions.get_mut(id).ok_or("文档会话已关闭")?;
        session.subscribers.push((token, callback));
        Ok(token)
    }

    pub fn unsubscribe(&self, id: &str, token: u64) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(session) = state.sessions.get_mut(id) {
                session.subscribers.retain(|(t, _)| *t != token);
            }
        }
    }

    pub fn close(&self, id: &str) -> Result<Value, String> {
        let mut state = self.state.lock().unwrap();
        if state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        state.sessions.remove(id);
        state.recent.retain(|item| item != id);
        Ok(json!({"closed": true, "session_id": id}))
    }

    pub fn document(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        unit_id: &str,
        revision: u64,
    ) -> Result<Arc<UnifiedDocument>, String> {
        let state = self.state.lock().unwrap();
        let session = state.sessions.get(id).ok_or("文档会话已关闭")?;
        session.validate(text_version, generation)?;
        let unit = session
            .units
            .iter()
            .find(|unit| unit.unit_id == unit_id)
            .ok_or("正文单元引用无效")?;
        if unit.artifact_revision != revision {
            return Err("分析产物已更新，请重新选择词语".into());
        }
        if unit.stage != UnitStage::Complete {
            return Err("正文单元尚未完成分析".into());
        }
        unit.document
            .clone()
            .ok_or_else(|| "正文范围已释放，请重新请求该范围".into())
    }

    pub fn lookup(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        unit_id: &str,
        revision: u64,
    ) -> Result<Arc<IndexedLookupTargetGroup>, String> {
        let state = self.state.lock().unwrap();
        let session = state.sessions.get(id).ok_or("文档会话已关闭")?;
        session.validate(text_version, generation)?;
        let unit = session
            .units
            .iter()
            .find(|unit| unit.unit_id == unit_id)
            .ok_or("正文单元引用无效")?;
        if unit.artifact_revision != revision || unit.stage != UnitStage::Complete {
            return Err("查词目标已更新，请重新选择词语".into());
        }
        unit.lookup
            .clone()
            .ok_or_else(|| "正文范围已释放，请重新请求该范围".into())
    }
}

impl Drop for DocumentSessions {
    fn drop(&mut self) {
        self.state.lock().unwrap().shutdown = true;
        self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        self.wake.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_session() -> Session {
        let text = "七日は警察署へ向かった。\n".repeat(400);
        let plan = Arc::new(DocumentPlan::new(
            Some("book".into()),
            &text,
            RegisterPolicy::Auto,
        ));
        assert!(plan.units.len() > 4);
        let units = plan
            .units
            .iter()
            .map(|unit| UnitUpdate {
                unit_id: unit.id.clone(),
                stage: UnitStage::Pending,
                analysis_complete: false,
                analysis_runs: 0,
                cache_reads: 0,
                artifact_revision: 0,
                document: None,
                lookup: None,
                providers: Vec::new(),
                cache_hit: false,
                timing: None,
                error: None,
            })
            .collect();
        let mut session = Session {
            id: "session".into(),
            plan: plan.clone(),
            generation: 1,
            revision: 0,
            paused: false,
            order: Vec::new(),
            priority_count: 0,
            units,
            history: VecDeque::new(),
            retained: VecDeque::new(),
            load_analysis: Vec::new(),
            load_cache: Vec::new(),
            subscribers: Vec::new(),
        };
        session.request_range([0, 1]).unwrap();
        session.start_load(&vec![false; session.units.len()]);
        session
    }

    #[test]
    fn retry_resets_failed_artifacts_and_preserves_other_units() {
        let engine = Arc::new(AnalysisEngine::new(
            crate::analysis::ResourcePaths::development(
                &std::env::temp_dir().join("readux-retry-missing-resources"),
            ),
        ));
        let sessions = DocumentSessions::new(engine);
        let mut session = pending_session();
        session.paused = true;
        session.units[0].stage = UnitStage::Failed;
        session.units[0].analysis_complete = true;
        session.units[0].artifact_revision = 7;
        session.units[0].lookup = Some(Arc::new(IndexedLookupTargetGroup::new(
            crate::dictionary::targets::LookupTargetGroup {
                schema: "readux.lookup-targets.v1".into(),
                source_revision: "stale".into(),
                anchor_range: [0, 1],
                outer_targets: Vec::new(),
                inner_targets: Vec::new(),
                candidate_targets: Vec::new(),
                grammar_targets: Vec::new(),
                excluded_ranges: Vec::new(),
                coverage_status: "complete".into(),
                default_target_id: None,
            },
        )));
        session.units[0].providers = vec![json!({"status": "failed"})];
        session.units[0].error = Some("来源进程已退出".into());
        session.units[1].stage = UnitStage::Complete;
        session.units[1].analysis_complete = true;
        let text_version = session.plan.text_version.clone();
        sessions
            .state
            .lock()
            .unwrap()
            .sessions
            .insert("session".into(), session);
        let update = sessions
            .control("session", &text_version, 1, "retry", None, None, None)
            .unwrap();
        assert_eq!(update["generation"], 2);
        assert_eq!(update["snapshot"], true);
        assert_eq!(update["paused"], false);
        let retried = &update["changes"][0];
        assert_eq!(retried["stage"], "pending");
        assert_eq!(retried["analysis_complete"], false);
        assert_eq!(retried["artifact_revision"], 8);
        assert!(retried["lookup"].is_null());
        assert!(retried["error"].is_null());
        assert_eq!(retried["providers"], json!([]));
        assert_eq!(update["changes"][1]["stage"], "complete");
        assert_eq!(update["progress"]["failed"], 0);
        assert!(sessions
            .control("session", &text_version, 1, "retry", None, None, None)
            .is_err());
    }

    #[test]
    fn priority_unit_runs_as_one_job_without_publishing_intermediate_document() {
        let mut session = pending_session();
        let priority = session.plan.units[1].anchor.char_range[0];
        session.request_range([priority, priority + 1]).unwrap();
        let mut state = State::default();
        state.recent.push_back("session".into());
        state.sessions.insert("session".into(), session);
        let job = state.next(0).unwrap();
        assert_eq!(job.index, 1);
        let active = &state.sessions["session"].units[1];
        assert_eq!(active.stage, UnitStage::Processing);
        assert!(active.document.is_none());
        assert_eq!(state.sessions["session"].progress()["basic"], 0);
        assert_eq!(state.sessions["session"].progress()["complete"], 0);
    }

    #[test]
    fn visible_range_and_polling_preserve_full_document_batch() {
        let mut session = pending_session();
        let total = session.units.len();
        for unit in &mut session.units[..4] {
            unit.stage = UnitStage::Complete;
            unit.analysis_complete = true;
            unit.cache_hit = true;
            unit.cache_reads = 1;
        }
        let range = session.plan.units[total - 1].anchor.char_range;
        for _ in 0..3 {
            assert!(session.request_range(range).unwrap().is_empty());
            assert_eq!(
                session.update(None)["progress"]["analysis"],
                json!({"complete": 4, "total": total})
            );
            assert_eq!(
                session.progress()["cache"],
                json!({"complete": 0, "total": 0})
            );
        }
        session.paused = true;
        session.request_range(range).unwrap();
        assert!(session.paused);
        assert_eq!(session.progress()["pending"], 0);
        assert_eq!(session.progress()["analysis"]["total"], total);
    }

    #[test]
    fn released_units_start_a_fixed_mixed_batch_with_background_work() {
        let mut session = pending_session();
        let total = session.units.len();
        for unit in &mut session.units[..4] {
            unit.stage = UnitStage::Complete;
            unit.analysis_complete = true;
        }
        assert_eq!(session.request_range([0, 1]).unwrap(), vec![0, 1]);
        let mut cached = vec![false; total];
        cached[..4].fill(true);
        session.start_load(&cached);
        let analysis = json!({"complete": 0, "total": total - 4});
        let cache = json!({"complete": 0, "total": 2});
        assert_eq!(session.progress()["analysis"], analysis);
        assert_eq!(session.progress()["cache"], cache);
        session.units[0].stage = UnitStage::Processing;
        assert!(session.request_range([0, 1]).unwrap().is_empty());
        assert_eq!(session.progress()["analysis"], analysis);
        assert_eq!(session.progress()["cache"], cache);
        session.units[0].stage = UnitStage::Complete;
        session.units[0].cache_hit = false;
        session.units[0].analysis_runs += 1;
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 1, "total": 2})
        );
        assert_eq!(session.progress()["analysis"], analysis);
    }

    #[test]
    fn completed_document_can_start_another_cache_batch_and_retry_failure() {
        let mut session = pending_session();
        for unit in &mut session.units {
            unit.stage = UnitStage::Complete;
            unit.analysis_complete = true;
        }
        session.request_range([0, 1]).unwrap();
        let cached = vec![true; session.units.len()];
        session.start_load(&cached);
        assert_eq!(
            session.progress()["analysis"],
            json!({"complete": 0, "total": 0})
        );
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 0, "total": 2})
        );
        session.units[0].stage = UnitStage::Complete;
        session.units[1].stage = UnitStage::Failed;
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 1, "total": 2})
        );
        assert!(session.request_range([0, 0]).unwrap().contains(&0));
        assert_eq!(session.units[1].stage, UnitStage::Failed);
        session.units[1].stage = UnitStage::Pending;
        session.start_load(&cached);
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 0, "total": 2})
        );
        for unit in &mut session.units {
            unit.stage = UnitStage::Pending;
            unit.analysis_complete = false;
        }
        session.start_load(&vec![false; session.units.len()]);
        assert_eq!(
            session.progress()["analysis"],
            json!({"complete": 0, "total": session.units.len()})
        );
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 0, "total": 0})
        );
    }

    #[test]
    fn reopened_document_classifies_disk_cache_before_any_unit_completes() {
        let mut session = pending_session();
        let total = session.units.len();
        session.start_load(&vec![true; total]);
        assert_eq!(session.progress()["complete"], 0);
        assert_eq!(
            session.progress()["analysis"],
            json!({"complete": 0, "total": 0})
        );
        assert_eq!(
            session.progress()["cache"],
            json!({"complete": 0, "total": total})
        );
        for index in 0..total {
            session.units[index].stage = UnitStage::Complete;
            session.units[index].analysis_complete = true;
            assert_eq!(session.progress()["analysis"]["total"], 0);
            assert_eq!(
                session.progress()["cache"],
                json!({"complete": index + 1, "total": total})
            );
        }
    }
}
