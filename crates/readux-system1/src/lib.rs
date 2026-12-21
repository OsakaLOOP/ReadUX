mod model;
pub use model::{onnxruntime_lib_filename, resolve_onnxruntime_dylib};
use model::{Encoded, Model};
use readux_nlp::{disambiguation::*, external::FastHasher128};
use std::{collections::HashMap, sync::Mutex};

/// System 1 冻结消歧缓存读取与回写接口，解耦底层 SQLite 存储实现。
pub trait FrozenDisambiguationStore {
    fn disambiguation_ids(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<String>, String>;
    fn disambiguation_outcomes(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<DecisionOutcome>, String>;
    fn put_disambiguation(
        &self,
        text: &str,
        model: &str,
        outcomes: &[DecisionOutcome],
    ) -> Result<(), String>;
}

pub struct System1 {
    model: Option<Mutex<Model>>,
    resolver: String,
    digest: String,
    repair: bool,
    error: Option<String>,
}

impl System1 {
    pub fn load() -> Self {
        let repair = std::env::var("READUX_SYSTEM1_REPAIR").as_deref() == Ok("1");
        let mut state = Self {
            model: None,
            resolver: String::new(),
            digest: String::new(),
            repair: false,
            error: None,
        };
        if let Some(path) = std::env::var_os("READUX_SYSTEM1_DIR") {
            match Model::open(std::path::Path::new(&path), repair) {
                Ok(m) => {
                    state.resolver = m.resolver.clone();
                    state.digest = m.digest.clone();
                    state.repair = m.repair;
                    state.model = Some(Mutex::new(m));
                }
                Err(e) => {
                    log::warn!("System 1 加载失败：{e}");
                    state.error = Some(e);
                }
            }
        }
        state
    }

    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({"active":self.model.is_some(),"resolver":self.resolver,"model_sha256":self.digest,
            "repair":self.repair,"error":self.error})
    }

    pub fn update_key(
        &self,
        key: &mut FastHasher128,
        store: &dyn FrozenDisambiguationStore,
        text: &str,
        live: bool,
    ) {
        key.update_str(SCHEMA);
        key.update_str(&self.digest);
        key.update_usize(self.repair as usize);
        if self.model.is_some() && !live {
            if let Ok(ids) = store.disambiguation_ids(text, &self.resolver, &self.digest) {
                for id in ids {
                    key.update_str(&id);
                }
            }
        }
    }

    pub fn start<'a>(
        &'a self,
        store: &'a dyn FrozenDisambiguationStore,
        text: &'a str,
        live: bool,
        freeze: bool,
    ) -> Execution<'a> {
        let stored = if self.model.is_some() && !live {
            store
                .disambiguation_outcomes(text, &self.resolver, &self.digest)
                .unwrap_or_else(|e| {
                    log::warn!("读取消歧结果失败：{e}");
                    Vec::new()
                })
        } else {
            Vec::new()
        };
        let mut frozen = HashMap::new();
        for o in stored {
            frozen.entry(o.decision_id.clone()).or_insert(o);
        }
        Execution {
            system: self,
            store,
            text,
            freeze: freeze && !live,
            frozen,
            encoded: HashMap::new(),
            pending: Vec::new(),
        }
    }
}

pub struct Execution<'a> {
    system: &'a System1,
    store: &'a dyn FrozenDisambiguationStore,
    text: &'a str,
    freeze: bool,
    frozen: HashMap<String, DecisionOutcome>,
    encoded: HashMap<usize, Encoded>,
    pending: Vec<DecisionOutcome>,
}

impl Execution<'_> {
    pub fn finish(self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        if let Err(e) = self
            .store
            .put_disambiguation(self.text, &self.system.digest, &self.pending)
        {
            log::warn!("冻结消歧结果失败：{e}");
            return false;
        }
        true
    }
}

impl DisambiguationEngine for Execution<'_> {
    fn repair_enabled(&self) -> bool {
        self.system.repair
    }
    fn resolve(&mut self, s: &SentenceInput, points: &[DecisionPoint]) -> Vec<DecisionOutcome> {
        let Some(session) = &self.system.model else {
            return Vec::new();
        };
        let mut results = Vec::new();
        let mut missing = Vec::new();
        for point in points {
            if point.initial_tier == DecisionTier::DeepReasoning {
                continue;
            }
            if let Some(o) = self.frozen.get(&point.decision_id) {
                results.push(o.clone())
            } else {
                missing.push(point)
            }
        }
        if missing.is_empty() {
            return results;
        }
        let mut model = session.lock().unwrap();
        let encoded = match self.encoded.entry(s.logical_sentence_idx) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => match model.encode(s) {
                Ok(v) => e.insert(v),
                Err(e) => {
                    log::warn!("System 1 编码失败：{e}");
                    return results;
                }
            },
        };
        match model.score(encoded, &missing) {
            Ok(out) => {
                if self.freeze {
                    self.pending.extend_from_slice(&out)
                }
                results.extend(out);
            }
            Err(e) => log::warn!("System 1 分类失败：{e}"),
        }
        results
    }
}


/// 无状态批量推理器：供标注工作台离线扫描样本池，不占用阅读器主链路锁，也不写入冻结缓存。
pub struct BatchScorer {
    model: Model,
}

impl BatchScorer {
    pub fn open(dir: &std::path::Path) -> Result<Self, String> {
        Self::open_with_dylib(dir, None, &[])
    }

    pub fn open_with_dylib(
        dir: &std::path::Path,
        explicit_dylib: Option<&std::path::Path>,
        extra_dirs: &[std::path::PathBuf],
    ) -> Result<Self, String> {
        let model = Model::open_with_dylib(dir, false, explicit_dylib, extra_dirs)?;
        Ok(Self { model })
    }

    pub fn model_sha256(&self) -> &str {
        &self.model.digest
    }

    pub fn resolver_id(&self) -> &str {
        &self.model.resolver
    }

    /// 对同一句子内的多个决策点共享一次编码，并分别完成义项/挂靠打分。
    pub fn score_sentence(
        &mut self,
        sentence: &SentenceInput,
        points: &[DecisionPoint],
    ) -> Result<Vec<DecisionOutcome>, String> {
        if points.is_empty() {
            return Ok(Vec::new());
        }
        let want_bidir = self.model.supports_bidirectional() && points.iter().any(|p| {
            readux_nlp::disambiguation::needs_bidirectional_context(
                readux_nlp::disambiguation::target_layer_and_category(&p.target).1,
            )
        });
        let encoded = if want_bidir
            && ((sentence.previous_tokens.is_empty() && sentence.prev_sentence.as_deref().is_some_and(|s| !s.is_empty()))
                || (sentence.next_tokens.is_empty() && sentence.next_sentence.as_deref().is_some_and(|s| !s.is_empty())))
        {
            let mut s2 = sentence.clone();
            if s2.previous_tokens.is_empty() {
                if let Some(ps) = s2.prev_sentence.as_deref().filter(|t| !t.is_empty()) {
                    s2.previous_tokens.push(InputToken {
                        surface: ps.to_owned(),
                        char_range: [0, 0],
                        upos: 0,
                        deprel: 0,
                        quote_depth: 0,
                        lemma: None,
                        reading: None,
                    });
                }
            }
            if s2.next_tokens.is_empty() {
                if let Some(ns) = s2.next_sentence.as_deref().filter(|t| !t.is_empty()) {
                    s2.next_tokens.push(InputToken {
                        surface: ns.to_owned(),
                        char_range: [0, 0],
                        upos: 0,
                        deprel: 0,
                        quote_depth: 0,
                        lemma: None,
                        reading: None,
                    });
                }
            }
            self.model.encode(&s2)?
        } else {
            self.model.encode(sentence)?
        };
        let mut sense_pts: Vec<&DecisionPoint> = Vec::new();
        let mut attach_pts: Vec<&DecisionPoint> = Vec::new();
        for pt in points {
            if pt.kind == DecisionKind::RepairAttachment {
                attach_pts.push(pt);
            } else {
                sense_pts.push(pt);
            }
        }
        let mut outcomes = Vec::with_capacity(points.len());
        if !sense_pts.is_empty() {
            outcomes.extend(self.model.score(&encoded, &sense_pts)?);
        }
        if !attach_pts.is_empty() {
            outcomes.extend(self.model.score(&encoded, &attach_pts)?);
        }
        Ok(outcomes)
    }
}
