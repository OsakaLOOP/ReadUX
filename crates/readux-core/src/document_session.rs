//! 文档会话与单工作线程调度。控制操作立即更新代次，迟到产物在提交前失效。
use crate::{
    analysis_engine::AnalysisEngine,
    dictionary::targets::IndexedLookupTargetGroup,
    document_plan::DocumentPlan,
    performance::PerformanceEvent,
    session_projection::project_session_document,
};
use readux_construction::model::UnifiedDocument;
use readux_nlp::routing::RegisterPolicy;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::Ordering,
        Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

fn background_worker_count() -> usize {
    // 预留部分逻辑核心给 WebView2 UI 与前台查词交互，避免后台满核分析导致界面卡顿。
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(2).clamp(2, 6))
        .unwrap_or(3)
}
const RETAINED_UNIT_LIMIT: usize = 64;
const REMOTE_PUSH_COALESCE_MS: u64 = 120;
const REMOTE_PUSH_COALESCE_COUNT: usize = 16;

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
    indexed.group.serialize(serializer)
}

/// 会话推送专用文档投影：复用 `session_projection::project_session_document`。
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
    project_session_document(doc).serialize(serializer)
}

#[derive(Debug, Clone, Serialize)]
pub struct UnitUpdate {
    pub unit_id: String,
    pub stage: UnitStage,
    pub analysis_complete: bool,
    pub analysis_runs: usize,
    pub cache_reads: usize,
    pub artifact_revision: u64,
    pub lookup_revision: u64,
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

pub enum LookupAccess {
    Ready(Arc<IndexedLookupTargetGroup>),
    ReloadFromCache {
        plan: Arc<DocumentPlan>,
        index: usize,
    },
}

struct Subscriber {
    token: u64,
    last_pushed_revision: u64,
    needs_snapshot: bool,
    callback: SessionPushCallback,
}

struct PushDelivery {
    token: u64,
    callback: SessionPushCallback,
    base_revision: Option<u64>,
    snapshot: bool,
    changes: Vec<UnitUpdate>,
}

struct PushJob {
    session_id: String,
    document_id: String,
    text_version: String,
    generation: u64,
    revision: u64,
    paused: bool,
    progress: Value,
    priority_unit_ids: HashSet<String>,
    deliveries: Vec<PushDelivery>,
}

struct Session {
    id: String,
    plan: Arc<DocumentPlan>,
    generation: u64,
    revision: u64,
    paused: bool,
    order: Vec<usize>,
    core_priority_count: usize,
    priority_count: usize,
    units: Vec<UnitUpdate>,
    history: VecDeque<(u64, Vec<UnitUpdate>)>,
    retained: VecDeque<usize>,
    load_analysis: Vec<usize>,
    load_cache: Vec<usize>,
    subscribers: Vec<Subscriber>,
    urgent_push: bool,
    pending_remote_since: Option<Instant>,
    pending_remote_count: usize,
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
        while self.history.len() > 512 {
            self.history.pop_front();
        }
    }

    fn mark_push_activity(&mut self, changed_indices: &[usize], force_urgent: bool) {
        if self.subscribers.is_empty() {
            return;
        }
        let priority_slice = &self.order[..self.priority_count];
        let touches_priority = changed_indices
            .iter()
            .any(|idx| priority_slice.contains(idx));
        let all_finished = !self.paused
            && self
                .order
                .iter()
                .all(|&i| !matches!(self.units[i].stage, UnitStage::Pending | UnitStage::Processing));
        if force_urgent || touches_priority || all_finished {
            self.urgent_push = true;
            self.pending_remote_since = None;
        } else {
            self.pending_remote_count += 1;
            if self.pending_remote_since.is_none() {
                self.pending_remote_since = Some(Instant::now());
            }
        }
    }

    fn take_push_job(&mut self, force: bool) -> Option<PushJob> {
        if self.subscribers.is_empty() {
            self.urgent_push = false;
            self.pending_remote_since = None;
            self.pending_remote_count = 0;
            return None;
        }
        let has_behind = self
            .subscribers
            .iter()
            .any(|sub| sub.needs_snapshot || sub.last_pushed_revision < self.revision);
        if !has_behind {
            self.urgent_push = false;
            self.pending_remote_since = None;
            self.pending_remote_count = 0;
            return None;
        }
        let has_snapshot_needed = self.subscribers.iter().any(|sub| sub.needs_snapshot);
        let ready_to_flush = force
            || self.urgent_push
            || has_snapshot_needed
            || self.pending_remote_count >= REMOTE_PUSH_COALESCE_COUNT
            || self
                .pending_remote_since
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(REMOTE_PUSH_COALESCE_MS));
        if !ready_to_flush {
            return None;
        }

        let priority_unit_ids: HashSet<String> = self.order[..self.priority_count]
            .iter()
            .map(|&idx| self.units[idx].unit_id.clone())
            .collect();
        let mut deliveries = Vec::new();
        for sub in &mut self.subscribers {
            if !sub.needs_snapshot && sub.last_pushed_revision >= self.revision {
                continue;
            }
            let incremental = if sub.needs_snapshot {
                None
            } else {
                let after = sub.last_pushed_revision;
                (after <= self.revision
                    && self
                        .history
                        .front()
                        .is_some_and(|(first, _)| after + 1 >= *first))
                .then_some(after)
            };
            let changes = if let Some(after) = incremental {
                let mut ordered: Vec<UnitUpdate> = Vec::new();
                let mut index_by_id: HashMap<&str, usize> = HashMap::new();
                for (_, units) in self.history.iter().filter(|(rev, _)| *rev > after) {
                    for unit in units {
                        if let Some(&pos) = index_by_id.get(unit.unit_id.as_str()) {
                            ordered[pos] = unit.clone();
                        } else {
                            index_by_id.insert(unit.unit_id.as_str(), ordered.len());
                            ordered.push(unit.clone());
                        }
                    }
                }
                ordered
            } else {
                self.units.clone()
            };
            deliveries.push(PushDelivery {
                token: sub.token,
                callback: sub.callback.clone(),
                base_revision: incremental,
                snapshot: incremental.is_none(),
                changes,
            });
            sub.last_pushed_revision = self.revision;
            sub.needs_snapshot = false;
        }
        self.urgent_push = false;
        self.pending_remote_since = None;
        self.pending_remote_count = 0;

        if deliveries.is_empty() {
            return None;
        }
        Some(PushJob {
            session_id: self.id.clone(),
            document_id: self.plan.id.clone(),
            text_version: self.plan.text_version.clone(),
            generation: self.generation,
            revision: self.revision,
            paused: self.paused,
            progress: self.progress(),
            priority_unit_ids,
            deliveries,
        })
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
        for sub in &mut self.subscribers {
            sub.needs_snapshot = true;
        }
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

    fn mark_unit_load_classification(&mut self, index: usize, cached: bool) {
        self.load_analysis.retain(|&i| i != index);
        self.load_cache.retain(|&i| i != index);
        if cached {
            self.load_cache.push(index);
        } else {
            self.load_analysis.push(index);
        }
    }

    fn request_range_order(&mut self, range: [usize; 2]) -> Result<(), String> {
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
        let core_priority_count = priority.len();
        if last < self.units.len() {
            priority.push(last);
        }
        if first > 0 {
            priority.push(first - 1);
        }
        self.core_priority_count = core_priority_count;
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
        Ok(())
    }

    fn request_range(&mut self, range: [usize; 2]) -> Result<Vec<usize>, String> {
        self.request_range_order(range)?;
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

    fn evict_retained_overflow(&mut self) -> Vec<usize> {
        let mut evicted = Vec::new();
        while self.retained.len() > RETAINED_UNIT_LIMIT {
            let Some(position) = self
                .retained
                .iter()
                .position(|index| !self.order[..self.priority_count].contains(index))
            else {
                break;
            };
            let index = self.retained.remove(position).unwrap();
            self.units[index].document = None;
            self.units[index].lookup = None;
            evicted.push(index);
        }
        evicted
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
    #[cfg(test)]
    fn next(&mut self, cancellation: u64) -> Option<Job> {
        self.next_with_external_status(cancellation, false)
    }

    fn next_with_external_status(
        &mut self,
        cancellation: u64,
        live_external_busy: bool,
    ) -> Option<Job> {
        for id in self.recent.iter().rev() {
            let session = self.sessions.get_mut(id).unwrap();
            if session.paused {
                continue;
            }
            let core_count = session.core_priority_count.min(session.order.len());
            let priority_count = session.priority_count.min(session.order.len()).max(core_count);
            let core = &session.order[..core_count];
            let prefetch = &session.order[core_count..priority_count];
            let rest = &session.order[priority_count..];
            let can_take = |index: usize, session: &Session| -> bool {
                if session.units[index].stage != UnitStage::Pending {
                    return false;
                }
                if !live_external_busy {
                    return true;
                }
                // 实时外部 GiNZA 进程忙碌时，其余工作线程仅并发消费已缓存单元，
                // 避免抢占未缓存单元排队阻塞在 external 锁上导致优先级乱序或翻页响应延迟。
                session.load_cache.contains(&index)
            };
            let core_has_unfinished = core.iter().any(|&i| {
                matches!(
                    session.units[i].stage,
                    UnitStage::Pending | UnitStage::Processing
                )
            });
            // 核心可视区内首位单元优先；当核心可视区仍有未完成单元时，仅允许预热紧邻缓存单元，严禁扫荡全书远端缓存。
            let index = if let Some(&head) = core.first() {
                match session.units[head].stage {
                    UnitStage::Pending => {
                        if !live_external_busy || session.load_cache.contains(&head) {
                            Some(head)
                        } else {
                            core[1..]
                                .iter()
                                .copied()
                                .find(|&i| can_take(i, session))
                                .or_else(|| {
                                    prefetch.iter().copied().find(|&i| {
                                        session.units[i].stage == UnitStage::Pending
                                            && session.load_cache.contains(&i)
                                    })
                                })
                        }
                    }
                    UnitStage::Processing => core[1..]
                        .iter()
                        .copied()
                        .find(|&i| can_take(i, session))
                        .or_else(|| {
                            prefetch.iter().copied().find(|&i| {
                                session.units[i].stage == UnitStage::Pending
                                    && session.load_cache.contains(&i)
                            })
                        }),
                    UnitStage::Complete | UnitStage::Failed => core[1..]
                        .iter()
                        .copied()
                        .find(|&i| can_take(i, session))
                        .or_else(|| {
                            if core_has_unfinished {
                                return prefetch.iter().copied().find(|&i| {
                                    session.units[i].stage == UnitStage::Pending
                                        && session.load_cache.contains(&i)
                                });
                            }
                            prefetch
                                .iter()
                                .copied()
                                .find(|&i| can_take(i, session))
                                .or_else(|| {
                                    let prefetch_has_unfinished = prefetch.iter().any(|&i| {
                                        matches!(
                                            session.units[i].stage,
                                            UnitStage::Pending | UnitStage::Processing
                                        )
                                    });
                                    if prefetch_has_unfinished && !live_external_busy {
                                        return None;
                                    }
                                    rest.iter().copied().find(|&i| can_take(i, session))
                                })
                        }),
                }
            } else {
                session
                    .order
                    .iter()
                    .copied()
                    .find(|&i| can_take(i, session))
            };
            if let Some(index) = index {
                session.units[index].stage = UnitStage::Processing;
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

fn serialize_push_payload(job: &PushJob, delivery: &PushDelivery) -> Value {
    let changes: Vec<UnitUpdate> = delivery
        .changes
        .iter()
        .map(|unit| {
            if job.priority_unit_ids.contains(&unit.unit_id) {
                unit.clone()
            } else {
                // 远端非优先区增量推送仅发送状态与进度元数据，避免数百 KB 分析树拥塞 WebView2 IPC。
                let mut meta = unit.clone();
                meta.document = None;
                meta.lookup = None;
                meta
            }
        })
        .collect();
    json!({
        "schema": SCHEMA,
        "session_id": job.session_id,
        "document_id": job.document_id,
        "text_version": job.text_version,
        "generation": job.generation,
        "base_revision": delivery.base_revision,
        "revision": job.revision,
        "snapshot": delivery.snapshot,
        "paused": job.paused,
        "progress": job.progress,
        "changes": changes,
    })
}

fn push_worker_loop(push_state: Arc<Mutex<State>>, push_wake: Arc<Condvar>) {
    loop {
        let jobs = {
            let mut state = push_state.lock().unwrap();
            loop {
                if state.shutdown {
                    return;
                }
                let mut collected = Vec::new();
                for session in state.sessions.values_mut() {
                    if let Some(job) = session.take_push_job(false) {
                        collected.push(job);
                    }
                }
                if !collected.is_empty() {
                    break collected;
                }
                let next_deadline = state
                    .sessions
                    .values()
                    .filter(|s| !s.subscribers.is_empty())
                    .filter_map(|s| {
                        s.pending_remote_since
                            .map(|t| t + Duration::from_millis(REMOTE_PUSH_COALESCE_MS))
                    })
                    .min();
                if let Some(deadline) = next_deadline {
                    let wait_for = deadline.saturating_duration_since(Instant::now());
                    if wait_for.is_zero() {
                        for session in state.sessions.values_mut() {
                            if let Some(job) = session.take_push_job(true) {
                                collected.push(job);
                            }
                        }
                        if !collected.is_empty() {
                            break collected;
                        }
                    }
                    let (guard, _) = push_wake.wait_timeout(state, wait_for).unwrap();
                    state = guard;
                } else {
                    state = push_wake.wait(state).unwrap();
                }
            }
        };

        // 完全在 state 互斥锁之外序列化与派发，避免持锁期间阻塞前台查词与控制命令。
        let mut dead: Vec<(String, u64)> = Vec::new();
        for job in jobs {
            for delivery in &job.deliveries {
                let payload = serialize_push_payload(&job, delivery);
                if !(delivery.callback)(payload) {
                    dead.push((job.session_id.clone(), delivery.token));
                }
            }
        }
        if !dead.is_empty() {
            if let Ok(mut st) = push_state.lock() {
                for (sid, token) in dead {
                    if let Some(sess) = st.sessions.get_mut(&sid) {
                        sess.subscribers.retain(|sub| sub.token != token);
                    }
                }
            }
        }
    }
}

pub struct DocumentSessions {
    state: Arc<Mutex<State>>,
    wake: Arc<Condvar>,
    push_wake: Arc<Condvar>,
    workers: Vec<JoinHandle<()>>,
    push_worker: Option<JoinHandle<()>>,
    engine: Arc<AnalysisEngine>,
}

impl DocumentSessions {
    pub fn new(engine: Arc<AnalysisEngine>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let wake = Arc::new(Condvar::new());
        let push_wake = Arc::new(Condvar::new());
        let push_state = state.clone();
        let push_wake_ref = push_wake.clone();
        let push_worker = std::thread::Builder::new()
            .name("readux-session-push".into())
            .spawn(move || push_worker_loop(push_state, push_wake_ref))
            .expect("启动会话推送线程失败");
        let worker_count = background_worker_count();
        let mut workers = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let worker_state = state.clone();
            let worker_wake = wake.clone();
            let worker_push_wake = push_wake.clone();
            let worker_engine = engine.clone();
            let handle = std::thread::spawn(move || loop {
                let job = {
                    let mut state = worker_state.lock().unwrap();
                    loop {
                        if state.shutdown {
                            return;
                        }
                        if let Some(job) = state.next_with_external_status(
                            worker_engine.cancellation.load(Ordering::Relaxed),
                            worker_engine.active_live_external.load(Ordering::Relaxed) > 0,
                        ) {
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
                        unit.lookup_revision += 1;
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
                changed.extend(session.evict_retained_overflow());
                session.publish(&changed);
                session.mark_push_activity(&changed, false);
                drop(state);
                worker_push_wake.notify_one();
                // 若首屏主单元或外部推理刚完成，唤醒其余空闲 worker 并发处理剩余单元。
                worker_wake.notify_all();
            });
            workers.push(handle);
        }
        Self {
            state,
            wake,
            push_wake,
            workers,
            push_worker: Some(push_worker),
            engine,
        }
    }

    fn wake(&self) {
        self.wake.notify_all();
    }

    fn wake_push(&self) {
        self.push_wake.notify_one();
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
        // 锁外预先计算首屏优先级与缓存探测，并同步水合视口内已命中缓存的单元，避免首屏先返回空骨架再二次推送。
        let start = initial_offset.min(plan.prepared.mapping.origins.len().saturating_sub(1));
        let target_range = [
            start,
            (start + crate::document_plan::UNIT_CHARACTERS)
                .min(plan.prepared.mapping.origins.len()),
        ];
        let first_unit = plan
            .units
            .partition_point(|unit| unit.anchor.char_range[1] <= target_range[0])
            .min(plan.units.len().saturating_sub(1));
        let last_unit = plan
            .units
            .partition_point(|unit| unit.anchor.char_range[0] < target_range[1])
            .max(first_unit + 1)
            .min(plan.units.len());
        let core_indices: Vec<usize> = (first_unit..last_unit).collect();
        let (core_hydrated, used_empty_meta_fallback) = self
            .engine
            .load_cached_complete_units_batch(&plan, &core_indices, true);
        let cached = self.engine.cached_units(&plan);
        let mut state = self.state.lock().unwrap();
        if state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        for session in state.sessions.values_mut() {
            session.advance_generation();
            session.paused = true;
            session.publish(&[]);
            session.mark_push_activity(&[], true);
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
                lookup_revision: 0,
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
            core_priority_count: 0,
            priority_count: 0,
            units,
            history: VecDeque::new(),
            retained: VecDeque::new(),
            load_analysis: Vec::new(),
            load_cache: Vec::new(),
            subscribers: Vec::new(),
            urgent_push: false,
            pending_remote_since: None,
            pending_remote_count: 0,
        };
        session.request_range(target_range)?;
        // 先按全量缓存探测建立分类，再将同步直出的首屏缓存单元标记为 Complete（计入 cache.complete）。
        session.start_load(&cached);
        for (&idx, item) in core_indices.iter().zip(core_hydrated) {
            if let Some((doc, lookup)) = item {
                let unit = &mut session.units[idx];
                unit.stage = UnitStage::Complete;
                unit.analysis_complete = true;
                unit.cache_reads = 1;
                unit.cache_hit = true;
                unit.artifact_revision = 1;
                unit.lookup_revision = 0;
                unit.document = Some(doc);
                unit.lookup = Some(lookup);
                session.retained.retain(|&i| i != idx);
                session.retained.push_back(idx);
            }
        }
        let result = json!({"plan": plan.as_ref(), "update": session.update(None)});
        let session_id_for_overlay = id.clone();
        let session_gen_for_overlay = session.generation;
        state.sessions.insert(id.clone(), session);
        state.recent.push_back(id);
        while state.recent.len() > 3 {
            let old = state.recent.pop_front().unwrap();
            state.sessions.remove(&old);
        }
        drop(state);
        if used_empty_meta_fallback {
            let engine = self.engine.clone();
            let state_arc = self.state.clone();
            let push_wake = self.push_wake.clone();
            let _ = std::thread::Builder::new()
                .name("readux-overlay-refresh".into())
                .spawn(move || {
                    let _ = engine.dict_meta_snapshot();
                    let to_refresh: Vec<(usize, Arc<DocumentPlan>)> = {
                        let state = state_arc.lock().unwrap();
                        let Some(session) = state.sessions.get(&session_id_for_overlay) else {
                            return;
                        };
                        if session.generation != session_gen_for_overlay {
                            return;
                        }
                        core_indices
                            .iter()
                            .copied()
                            .filter(|&i| session.units[i].stage == UnitStage::Complete)
                            .map(|i| (i, session.plan.clone()))
                            .collect()
                    };
                    if to_refresh.is_empty() {
                        return;
                    }
                    let plan_ref = to_refresh[0].1.clone();
                    let idxs: Vec<usize> = to_refresh.iter().map(|(i, _)| *i).collect();
                    let (refreshed, _) =
                        engine.load_cached_complete_units_batch(&plan_ref, &idxs, false);
                    let mut state = state_arc.lock().unwrap();
                    let Some(session) = state.sessions.get_mut(&session_id_for_overlay) else {
                        return;
                    };
                    if session.generation != session_gen_for_overlay {
                        return;
                    }
                    let mut changed = Vec::new();
                    for (idx, item) in idxs.into_iter().zip(refreshed) {
                        if let Some((_doc, lookup)) = item {
                            let unit = &mut session.units[idx];
                            if unit.stage == UnitStage::Complete && unit.document.is_some() {
                                unit.lookup = Some(lookup);
                                unit.lookup_revision = unit.lookup_revision.saturating_add(1);
                                changed.push(idx);
                            }
                        }
                    }
                    if !changed.is_empty() {
                        session.publish(&changed);
                        session.mark_push_activity(&changed, true);
                        drop(state);
                        push_wake.notify_one();
                    }
                });
        }
        self.wake_push();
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
        let plans: Vec<(String, Arc<DocumentPlan>, u64)> = {
            let mut state = self.state.lock().unwrap();
            if state.active_workers > 0 {
                self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
            }
            let mut collected = Vec::new();
            for session in state.sessions.values_mut() {
                session.advance_generation();
                session.paused = false;
                if session.order.is_empty() {
                    session.order.extend(0..session.units.len());
                    session.core_priority_count = session.order.len().min(4);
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
                collected.push((session.id.clone(), session.plan.clone(), session.generation));
            }
            collected
        };

        // 锁外完成全书缓存探测，避免阻塞前台查词。
        let cached_per_session: Vec<(String, u64, Vec<bool>)> = plans
            .into_iter()
            .map(|(id, plan, gen)| (id, gen, self.engine.cached_units(&plan)))
            .collect();

        {
            let mut state = self.state.lock().unwrap();
            for (id, gen, cached) in cached_per_session {
                let Some(session) = state.sessions.get_mut(&id) else {
                    continue;
                };
                if session.generation != gen {
                    continue;
                }
                session.start_load(&cached);
                session.publish(&[]);
                session.mark_push_activity(&[], true);
            }
        }
        self.wake_push();
        self.wake();
    }

    pub fn refresh_language(&self) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let mut any_changed = false;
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
                session.mark_push_activity(&changed, true);
                any_changed = true;
            }
        }
        drop(state);
        if any_changed {
            self.wake_push();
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
        if !matches!(action, "range" | "continue" | "cancel" | "retry") {
            return Err("未知文档操作".into());
        }
        if action == "range" {
            let target_range = range.ok_or("缺少范围参数")?;
            let (plan, expected_gen, missing) = {
                let mut state = self.state.lock().unwrap();
                let current = state.sessions.get_mut(id).ok_or("文档会话已关闭")?;
                current.validate(text_version, generation)?;
                current.request_range_order(target_range)?;
                let missing: Vec<usize> = current.order[..current.priority_count]
                    .iter()
                    .copied()
                    .filter(|&idx| {
                        let unit = &current.units[idx];
                        unit.stage == UnitStage::Complete && unit.document.is_none()
                    })
                    .collect();
                if missing.is_empty() {
                    let result = current.update(after_revision);
                    state.recent.retain(|item| item != id);
                    state.recent.push_back(id.into());
                    drop(state);
                    self.wake();
                    return Ok(result);
                }
                (current.plan.clone(), current.generation, missing)
            };

            // 锁外单查询批量回填已释放单元（命中则直接回填且不改回 Pending）。
            let mut hydrated = Vec::new();
            let mut misses = Vec::new();
            let (batch, _) = self
                .engine
                .load_cached_complete_units_batch(&plan, &missing, false);
            for (idx, item) in missing.into_iter().zip(batch) {
                if let Some((doc, lookup)) = item {
                    hydrated.push((idx, doc, lookup));
                } else {
                    misses.push(idx);
                }
            }
            let miss_cached = if misses.is_empty() {
                Vec::new()
            } else {
                self.engine.cached_units_for_indices(&plan, &misses)
            };

            let mut state = self.state.lock().unwrap();
            let session = state.sessions.get_mut(id).ok_or("文档会话已关闭")?;
            session.validate(text_version, expected_gen)?;
            let mut changed = Vec::new();
            for (idx, doc, lookup) in hydrated {
                if session.units[idx].stage == UnitStage::Complete
                    && session.units[idx].document.is_none()
                {
                    session.units[idx].document = Some(doc);
                    session.units[idx].lookup = Some(lookup);
                    session.retained.retain(|&i| i != idx);
                    session.retained.push_back(idx);
                    changed.push(idx);
                }
            }
            for (idx, is_cached) in misses.into_iter().zip(miss_cached) {
                if session.units[idx].stage == UnitStage::Complete
                    && session.units[idx].document.is_none()
                {
                    session.units[idx].stage = UnitStage::Pending;
                    session.mark_unit_load_classification(idx, is_cached);
                    changed.push(idx);
                }
            }
            changed.extend(session.evict_retained_overflow());
            if !changed.is_empty() {
                session.publish(&changed);
                session.mark_push_activity(&changed, false);
            }
            let result = session.update(after_revision);
            state.recent.retain(|item| item != id);
            state.recent.push_back(id.into());
            drop(state);
            self.wake_push();
            self.wake();
            return Ok(result);
        }

        if action == "retry" {
            let (plan, expected_gen, retried_indices) = {
                let mut state = self.state.lock().unwrap();
                let current = state.sessions.get(id).ok_or("文档会话已关闭")?;
                current.validate(text_version, generation)?;
                if unit_id.is_some_and(|uid| !current.units.iter().any(|u| u.unit_id == uid)) {
                    return Err("正文单元引用无效".into());
                }
                if state.active_workers > 0 {
                    self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
                }
                let session = state.sessions.get_mut(id).unwrap();
                session.advance_generation();
                let mut changed = Vec::new();
                for (index, unit) in session.units.iter_mut().enumerate() {
                    if unit_id.map_or(unit.stage == UnitStage::Failed, |uid| uid == unit.unit_id) {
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
                (session.plan.clone(), session.generation, changed)
            };

            let cached_flags = self
                .engine
                .cached_units_for_indices(&plan, &retried_indices);

            let mut state = self.state.lock().unwrap();
            let session = state.sessions.get_mut(id).ok_or("文档会话已关闭")?;
            session.validate(text_version, expected_gen)?;
            for (&idx, is_cached) in retried_indices.iter().zip(cached_flags) {
                session.mark_unit_load_classification(idx, is_cached);
            }
            session.publish(&retried_indices);
            session.mark_push_activity(&retried_indices, true);
            let result = session.update(None);
            state.recent.retain(|item| item != id);
            state.recent.push_back(id.into());
            drop(state);
            self.wake_push();
            self.wake();
            return Ok(result);
        }

        let mut state = self.state.lock().unwrap();
        let current = state.sessions.get(id).ok_or("文档会话已关闭")?;
        current.validate(text_version, generation)?;
        let interrupts = action == "cancel";
        if interrupts && state.active_workers > 0 {
            self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        }
        let session = state.sessions.get_mut(id).unwrap();
        let was_paused = session.paused;
        if interrupts {
            session.advance_generation();
        }
        match action {
            "continue" => session.paused = false,
            "cancel" => session.paused = true,
            _ => unreachable!(),
        }
        let published = interrupts || was_paused != session.paused;
        if published {
            session.publish(&[]);
            session.mark_push_activity(&[], true);
        }
        let result = session.update(if interrupts { None } else { after_revision });
        state.recent.retain(|item| item != id);
        state.recent.push_back(id.into());
        drop(state);
        if published {
            self.wake_push();
        }
        self.wake();
        Ok(result)
    }

    pub fn subscribe(
        &self,
        id: &str,
        after_revision: Option<u64>,
        callback: SessionPushCallback,
    ) -> Result<u64, String> {
        let mut state = self.state.lock().unwrap();
        state.sequence += 1;
        let token = state.sequence;
        let session = state.sessions.get_mut(id).ok_or("文档会话已关闭")?;
        let start_rev = after_revision.unwrap_or(session.revision);
        let history_covers = start_rev <= session.revision
            && (start_rev == session.revision
                || session
                    .history
                    .front()
                    .is_some_and(|(first, _)| start_rev + 1 >= *first));
        let needs_snapshot = !history_covers;
        let has_backlog = needs_snapshot || start_rev < session.revision;
        session.subscribers.push(Subscriber {
            token,
            last_pushed_revision: start_rev,
            needs_snapshot,
            callback,
        });
        if has_backlog {
            session.urgent_push = true;
        }
        drop(state);
        if has_backlog {
            self.wake_push();
        }
        Ok(token)
    }

    pub fn unsubscribe(&self, id: &str, token: u64) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(session) = state.sessions.get_mut(id) {
                session.subscribers.retain(|sub| sub.token != token);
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

    pub fn lookup_access(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        unit_id: &str,
        revision: u64,
    ) -> Result<LookupAccess, String> {
        let state = self.state.lock().unwrap();
        let session = state.sessions.get(id).ok_or("文档会话已关闭")?;
        session.validate(text_version, generation)?;
        let (index, unit) = session
            .units
            .iter()
            .enumerate()
            .find(|(_, unit)| unit.unit_id == unit_id)
            .ok_or("正文单元引用无效")?;
        if unit.artifact_revision != revision || unit.stage != UnitStage::Complete {
            return Err("查词目标已更新，请重新选择词语".into());
        }
        if let Some(lookup) = &unit.lookup {
            Ok(LookupAccess::Ready(lookup.clone()))
        } else {
            Ok(LookupAccess::ReloadFromCache {
                plan: session.plan.clone(),
                index,
            })
        }
    }

    #[cfg(test)]
    pub fn lookup(
        &self,
        id: &str,
        text_version: &str,
        generation: u64,
        unit_id: &str,
        revision: u64,
    ) -> Result<Arc<IndexedLookupTargetGroup>, String> {
        match self.lookup_access(id, text_version, generation, unit_id, revision)? {
            LookupAccess::Ready(group) => Ok(group),
            LookupAccess::ReloadFromCache { plan, index } => {
                let (prepared, routing) = plan.unit_input(index);
                let unit = &plan.units[index];
                let range = [
                    unit.anchor.char_range[0] - unit.context_range[0],
                    unit.anchor.char_range[1] - unit.context_range[0],
                ];
                self.engine
                    .load_cached_lookup_group(&prepared, &routing, range)?
                    .ok_or_else(|| "正文范围已释放，请重新请求该范围".into())
            }
        }
    }
}

impl Drop for DocumentSessions {
    fn drop(&mut self) {
        self.state.lock().unwrap().shutdown = true;
        self.engine.cancellation.fetch_add(1, Ordering::Relaxed);
        self.wake.notify_all();
        self.push_wake.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
        if let Some(push_worker) = self.push_worker.take() {
            let _ = push_worker.join();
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
                lookup_revision: 0,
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
            core_priority_count: 0,
            priority_count: 0,
            units,
            history: VecDeque::new(),
            retained: VecDeque::new(),
            load_analysis: Vec::new(),
            load_cache: Vec::new(),
            subscribers: Vec::new(),
            urgent_push: false,
            pending_remote_since: None,
            pending_remote_count: 0,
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
        // 优先序列必须先排当前单元 1、再排紧邻下文单元 2，最后排上文单元 0
        assert_eq!(&session.order[..3], &[1, 2, 0]);
        let mut state = State::default();
        state.recent.push_back("session".into());
        state.sessions.insert("session".into(), session);
        let job = state.next(0).unwrap();
        assert_eq!(job.index, 1);
        // 进入 Processing 不虚增 revision，确保推送通道 base_revision 与前端严格连续
        assert_eq!(state.sessions["session"].revision, 0);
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

    #[test]
    fn external_busy_never_bypasses_core_priority_for_distant_units() {
        let mut session = pending_session();
        let priority = session.plan.units[1].anchor.char_range[0];
        session.request_range([priority, priority + 1]).unwrap();
        // core = [1], prefetch = [2, 0], rest = [3, ...]
        let mut cached = vec![false; session.units.len()];
        cached[3] = true; // 仅远端单元 3 命中缓存，core[1] 与 prefetch[2, 0] 均未缓存
        session.start_load(&cached);
        session.units[1].stage = UnitStage::Processing;

        let mut state = State::default();
        state.recent.push_back("session".into());
        state.sessions.insert("session".into(), session);

        // 核心可视区仍有未完成单元时，即使 live_external_busy == true，严禁绕过核心区去拉取远端缓存单元 3
        assert!(state.next_with_external_status(0, true).is_none());

        // 若核心可视区已完成，才允许并发消费远端已缓存单元
        state.sessions.get_mut("session").unwrap().units[1].stage = UnitStage::Complete;
        let job = state.next_with_external_status(0, true).unwrap();
        assert_eq!(job.index, 3);
    }

    #[test]
    fn push_worker_delivers_monotonic_revisions_and_strips_remote_payloads() {
        let engine = Arc::new(AnalysisEngine::new(
            crate::analysis::ResourcePaths::development(
                &std::env::temp_dir().join("readux-push-worker-test"),
            ),
        ));
        let sessions = DocumentSessions::new(engine);
        let mut session = pending_session();
        session.paused = true;
        session.request_range([0, 1]).unwrap();
        let (prepared, routing) = session.plan.unit_input(0);
        let dummy_doc = Arc::new(
            readux_construction::unify::unify_with_sources(
                &prepared,
                readux_nlp::model::SourceAnalysis {
                    runs: Vec::new(),
                    tokens: Vec::new(),
                },
                routing,
                &[],
            )
            .unwrap(),
        );
        let dummy_lookup = Arc::new(IndexedLookupTargetGroup::new(
            crate::dictionary::targets::LookupTargetGroup {
                schema: "readux.lookup-targets.v1".into(),
                source_revision: "test".into(),
                anchor_range: [0, 1],
                outer_targets: Vec::new(),
                inner_targets: Vec::new(),
                candidate_targets: Vec::new(),
                grammar_targets: Vec::new(),
                excluded_ranges: Vec::new(),
                coverage_status: "complete".into(),
                default_target_id: None,
            },
        ));
        // 先完成一个优先区单元 0，再完成一个远端非优先区单元 4
        let remote_idx = session.order[session.priority_count];
        session.units[0].stage = UnitStage::Complete;
        session.units[0].analysis_complete = true;
        session.units[0].document = Some(dummy_doc.clone());
        session.units[0].lookup = Some(dummy_lookup.clone());
        session.publish(&[0]);
        session.units[remote_idx].stage = UnitStage::Complete;
        session.units[remote_idx].analysis_complete = true;
        session.units[remote_idx].document = Some(dummy_doc);
        session.units[remote_idx].lookup = Some(dummy_lookup);
        session.publish(&[remote_idx]);

        sessions
            .state
            .lock()
            .unwrap()
            .sessions
            .insert("session".into(), session);

        let received = Arc::new(Mutex::new(Vec::<Value>::new()));
        let sink = received.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let cb: SessionPushCallback = Arc::new(move |payload| {
            sink.lock().unwrap().push(payload);
            let _ = tx.send(());
            true
        });
        let token = sessions.subscribe("session", Some(0), cb).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        sessions.unsubscribe("session", token);

        let payloads = received.lock().unwrap();
        assert_eq!(payloads.len(), 1);
        let msg = &payloads[0];
        assert_eq!(msg["snapshot"], false);
        assert_eq!(msg["base_revision"], 0);
        assert_eq!(msg["revision"], 2);
        let changes = msg["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 2);
        // 优先区单元保留完整 document/lookup，远端非优先区单元裁剪 document/lookup
        assert!(!changes[0]["document"].is_null());
        assert!(!changes[0]["lookup"].is_null());
        assert!(changes[1]["document"].is_null());
        assert!(changes[1]["lookup"].is_null());
    }

    #[test]
    fn lookup_access_returns_reload_when_evicted_from_retained() {
        let engine = Arc::new(AnalysisEngine::new(
            crate::analysis::ResourcePaths::development(
                &std::env::temp_dir().join("readux-lookup-access-test"),
            ),
        ));
        let sessions = DocumentSessions::new(engine);
        let mut session = pending_session();
        let text_version = session.plan.text_version.clone();
        let unit_id = session.units[0].unit_id.clone();
        session.units[0].stage = UnitStage::Complete;
        session.units[0].artifact_revision = 3;
        session.units[0].lookup = None;
        sessions
            .state
            .lock()
            .unwrap()
            .sessions
            .insert("session".into(), session);
        let access = sessions
            .lookup_access("session", &text_version, 1, &unit_id, 3)
            .unwrap();
        assert!(matches!(access, LookupAccess::ReloadFromCache { index: 0, .. }));
        assert!(sessions
            .lookup("session", &text_version, 1, &unit_id, 3)
            .is_err());
    }
}
