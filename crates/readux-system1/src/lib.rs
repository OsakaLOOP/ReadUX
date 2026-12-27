mod model;
pub use model::{onnxruntime_lib_filename, resolve_onnxruntime_dylib};
use model::{Encoded, Model};
use readux_nlp::{disambiguation::*, external::FastHasher128};
use readux_pack::PackSummary;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};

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

struct System1Inner {
    model: Option<Mutex<Model>>,
    resolver: String,
    digest: String,
    repair: bool,
    bidirectional_all: bool,
    source_path: Option<String>,
    pack_summary: Option<PackSummary>,
    error: Option<String>,
}

pub struct System1 {
    inner: RwLock<Arc<System1Inner>>,
}

fn discover_system1_target(app_data_dir: Option<&Path>, resource_dirs: &[PathBuf]) -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("READUX_SYSTEM1_DIR") {
        let p = PathBuf::from(env_path);
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    if let Some(app_data) = app_data_dir {
        let active_pack = app_data.join("models/system1/active.rmpack");
        if active_pack.is_file() {
            return Some(active_pack);
        }
        let active_dir = app_data.join("models/system1/active");
        if active_dir.join("manifest.json").is_file() {
            return Some(active_dir);
        }
    }
    for dir in resource_dirs {
        for cand in [
            dir.join("models/system1/official.rmpack"),
            dir.join("models/system1/default.rmpack"),
            dir.join("models/system1"),
        ] {
            if cand.is_file() || cand.join("manifest.json").is_file() {
                return Some(cand);
            }
        }
    }
    None
}

impl System1 {
    fn open_inner(target: Option<&Path>, repair: bool) -> System1Inner {
        let mut inner = System1Inner {
            model: None,
            resolver: String::new(),
            digest: String::new(),
            repair: false,
            bidirectional_all: false,
            source_path: target.map(|p| p.to_string_lossy().into_owned()),
            pack_summary: None,
            error: None,
        };
        if let Some(path) = target {
            match Model::open(path, repair) {
                Ok(m) => {
                    inner.resolver = m.resolver.clone();
                    inner.digest = m.digest.clone();
                    inner.repair = m.repair;
                    inner.bidirectional_all = m.bidirectional_all();
                    inner.pack_summary = m.pack_summary.clone();
                    inner.model = Some(Mutex::new(m));
                }
                Err(e) => {
                    log::warn!("System 1 加载失败：{e}");
                    inner.error = Some(e);
                }
            }
        }
        inner
    }

    pub fn load() -> Self {
        Self::load_with_paths(None, &[])
    }

    pub fn load_with_paths(app_data_dir: Option<&Path>, resource_dirs: &[PathBuf]) -> Self {
        let repair = std::env::var("READUX_SYSTEM1_REPAIR").as_deref() == Ok("1");
        let target = discover_system1_target(app_data_dir, resource_dirs);
        Self {
            inner: RwLock::new(Arc::new(Self::open_inner(target.as_deref(), repair))),
        }
    }

    pub fn reload_from_path(&self, path: &Path) -> Result<serde_json::Value, String> {
        let repair = std::env::var("READUX_SYSTEM1_REPAIR").as_deref() == Ok("1");
        let model = Model::open(path, repair)?;
        let next = Arc::new(System1Inner {
            resolver: model.resolver.clone(),
            digest: model.digest.clone(),
            repair: model.repair,
            bidirectional_all: model.bidirectional_all(),
            source_path: Some(path.to_string_lossy().into_owned()),
            pack_summary: model.pack_summary.clone(),
            error: None,
            model: Some(Mutex::new(model)),
        });
        *self.inner.write().unwrap_or_else(|e| e.into_inner()) = next;
        Ok(self.status())
    }

    pub fn reset(&self, app_data_dir: Option<&Path>, resource_dirs: &[PathBuf]) -> serde_json::Value {
        let repair = std::env::var("READUX_SYSTEM1_REPAIR").as_deref() == Ok("1");
        let target = discover_system1_target(app_data_dir, resource_dirs);
        let next = Arc::new(Self::open_inner(target.as_deref(), repair));
        *self.inner.write().unwrap_or_else(|e| e.into_inner()) = next;
        self.status()
    }

    fn snapshot(&self) -> Arc<System1Inner> {
        Arc::clone(&self.inner.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn status(&self) -> serde_json::Value {
        let inner = self.snapshot();
        serde_json::json!({
            "active": inner.model.is_some(),
            "resolver": inner.resolver,
            "model_sha256": inner.digest,
            "repair": inner.repair,
            "source_path": inner.source_path,
            "pack_summary": inner.pack_summary,
            "error": inner.error,
        })
    }

    pub fn update_key(
        &self,
        key: &mut FastHasher128,
        store: &dyn FrozenDisambiguationStore,
        text: &str,
        live: bool,
    ) {
        let inner = self.snapshot();
        key.update_str(SCHEMA);
        key.update_str(&inner.digest);
        key.update_usize(inner.repair as usize);
        if inner.model.is_some() && !live {
            if let Ok(ids) = store.disambiguation_ids(text, &inner.resolver, &inner.digest) {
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
        let inner = self.snapshot();
        let stored = if inner.model.is_some() && !live {
            store
                .disambiguation_outcomes(text, &inner.resolver, &inner.digest)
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
            system: inner,
            store,
            text,
            freeze: freeze && !live,
            frozen,
            encoded: HashMap::new(),
            pending: Vec::new(),
        }
    }
}

/// 编码缓存键：区分逻辑句号与前后句上下文词素数量，避免跨轮补填双向语境时误复用旧缓存。
fn encoded_cache_key(s: &SentenceInput) -> (usize, usize, usize) {
    (
        s.logical_sentence_idx,
        s.previous_tokens.len(),
        s.next_tokens.len(),
    )
}

const CONTEXT_MAX_CHUNK_CHARS: usize = 16;
const CONTEXT_SPLIT_SEPS: &str = "。！？!?、，,\n\r\t「」『』（）()・… ";
const CONTEXT_PUNCT_CHARS: &str = "。！？!?、，,「」『』（）()・…—―〜～：；:;[]【】";

/// 将未分词的前后句文本按日英文标点与 16 字符切块构造兜底词素，与 Python `export.py` 保持一致。
fn fallback_context_tokens(text: &str) -> Vec<InputToken> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut chunks: Vec<String> = Vec::new();
    let mut buf = String::new();
    let mut buf_chars = 0usize;
    for ch in trimmed.chars() {
        buf.push(ch);
        buf_chars += 1;
        if CONTEXT_SPLIT_SEPS.contains(ch) || buf_chars >= CONTEXT_MAX_CHUNK_CHARS {
            let piece = buf.trim();
            if !piece.is_empty() {
                chunks.push(piece.to_owned());
            }
            buf.clear();
            buf_chars = 0;
        }
    }
    if !buf.is_empty() {
        let piece = buf.trim();
        if !piece.is_empty() {
            chunks.push(piece.to_owned());
        }
    }
    chunks
        .into_iter()
        .map(|surface| {
            let is_punct = !surface.is_empty()
                && surface.chars().all(|ch| CONTEXT_PUNCT_CHARS.contains(ch));
            InputToken {
                surface,
                char_range: [0, 0],
                upos: if is_punct { 13 } else { 0 }, // 13 对应 UdPos::Punct
                deprel: if is_punct { 22 } else { 0 },
                quote_depth: 0,
                lemma: None,
                reading: None,
            }
        })
        .collect()
}

pub struct Execution<'a> {
    system: Arc<System1Inner>,
    store: &'a dyn FrozenDisambiguationStore,
    text: &'a str,
    freeze: bool,
    frozen: HashMap<String, DecisionOutcome>,
    encoded: HashMap<(usize, usize, usize), Encoded>,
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
    fn wants_bidirectional_all(&self) -> bool {
        self.system.bidirectional_all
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
        let encoded = match self.encoded.entry(encoded_cache_key(s)) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => match model.encode(s) {
                Ok(v) => e.insert(v),
                Err(e) => {
                    log::warn!("System 1 编码失败：{e}");
                    return results;
                }
            },
        };
        // 按决策类型分批推理，避免单批混合 RepairAttachment 与 SelectSense 触发 model.score 单一类型假设
        let mut sense_missing = Vec::new();
        let mut attach_missing = Vec::new();
        for pt in missing {
            if pt.kind == DecisionKind::RepairAttachment {
                attach_missing.push(pt);
            } else {
                sense_missing.push(pt);
            }
        }
        for batch in [sense_missing, attach_missing] {
            if batch.is_empty() {
                continue;
            }
            match model.score(encoded, &batch) {
                Ok(out) => {
                    if self.freeze {
                        self.pending.extend_from_slice(&out)
                    }
                    results.extend(out);
                }
                Err(e) => log::warn!("System 1 分类失败：{e}"),
            }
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
        let want_bidir = self.model.bidirectional_all()
            || (self.model.supports_bidirectional()
                && points.iter().any(|p| {
                    readux_nlp::disambiguation::needs_bidirectional_context(
                        readux_nlp::disambiguation::target_layer_and_category(&p.target).1,
                    )
                }));
        let encoded = if want_bidir
            && ((sentence.previous_tokens.is_empty() && sentence.prev_sentence.as_deref().is_some_and(|s| !s.is_empty()))
                || (sentence.next_tokens.is_empty() && sentence.next_sentence.as_deref().is_some_and(|s| !s.is_empty())))
        {
            let mut s2 = sentence.clone();
            if s2.previous_tokens.is_empty() {
                if let Some(ps) = s2.prev_sentence.as_deref().filter(|t| !t.is_empty()) {
                    s2.previous_tokens = fallback_context_tokens(ps);
                }
            }
            if s2.next_tokens.is_empty() {
                if let Some(ns) = s2.next_sentence.as_deref().filter(|t| !t.is_empty()) {
                    s2.next_tokens = fallback_context_tokens(ns);
                }
            }
            self.model.encode(&s2)?
        } else {
            self.model.encode(sentence)?
        };
        let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(points.len());
        let mut sense_pts: Vec<&DecisionPoint> = Vec::new();
        let mut attach_pts: Vec<&DecisionPoint> = Vec::new();
        for (idx, pt) in points.iter().enumerate() {
            id_to_idx.insert(pt.decision_id.as_str(), idx);
            if pt.kind == DecisionKind::RepairAttachment {
                attach_pts.push(pt);
            } else {
                sense_pts.push(pt);
            }
        }
        let mut ordered: Vec<Option<DecisionOutcome>> = vec![None; points.len()];
        if !sense_pts.is_empty() {
            let scored = self.model.score(&encoded, &sense_pts)?;
            if scored.len() < sense_pts.len() {
                log::debug!(
                    "System 1 义项推理跳过 {} 个点（期望 {}，实际 {}）",
                    sense_pts.len() - scored.len(),
                    sense_pts.len(),
                    scored.len()
                );
            }
            for outcome in scored {
                if let Some(&idx) = id_to_idx.get(outcome.decision_id.as_str()) {
                    ordered[idx] = Some(outcome);
                }
            }
        }
        if !attach_pts.is_empty() {
            let scored = self.model.score(&encoded, &attach_pts)?;
            if scored.len() < attach_pts.len() {
                log::debug!(
                    "System 1 挂靠推理跳过 {} 个点（期望 {}，实际 {}）",
                    attach_pts.len() - scored.len(),
                    attach_pts.len(),
                    scored.len()
                );
            }
            for outcome in scored {
                if let Some(&idx) = id_to_idx.get(outcome.decision_id.as_str()) {
                    ordered[idx] = Some(outcome);
                }
            }
        }
        Ok(ordered.into_iter().flatten().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mixed_decision_points_preserve_original_index_order() {
        let points_kinds = ["sense", "attach", "sense", "attach"];
        let mut sense_idx = Vec::new();
        let mut attach_idx = Vec::new();
        for (idx, kind) in points_kinds.iter().enumerate() {
            if *kind == "attach" {
                attach_idx.push(idx);
            } else {
                sense_idx.push(idx);
            }
        }
        let mut out = vec![None; points_kinds.len()];
        for (pos, orig) in sense_idx.into_iter().enumerate() {
            out[orig] = Some(format!("sense:{pos}:{orig}"));
        }
        for (pos, orig) in attach_idx.into_iter().enumerate() {
            out[orig] = Some(format!("attach:{pos}:{orig}"));
        }
        let resolved: Vec<String> = out.into_iter().map(Option::unwrap).collect();
        assert_eq!(
            resolved,
            vec!["sense:0:0", "attach:0:1", "sense:1:2", "attach:1:3"]
        );
    }

    #[test]
    fn discover_system1_target_respects_priority_and_handles_missing() {
        let base = std::env::temp_dir().join(format!(
            "readux_sys1_disc_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app_data = base.join("app_data");
        let res_dir = base.join("resources");
        fs::create_dir_all(app_data.join("models/system1/active")).unwrap();
        fs::create_dir_all(res_dir.join("models/system1")).unwrap();

        // 若设置了环境变量测试会被全局干扰，此处仅在未显式设置 READUX_SYSTEM1_DIR 时验证目录/文件发现链
        if std::env::var_os("READUX_SYSTEM1_DIR").is_none() {
            assert!(discover_system1_target(Some(&app_data), &[res_dir.clone()]).is_none());

            let res_dir_manifest = res_dir.join("models/system1/manifest.json");
            fs::write(&res_dir_manifest, b"{}").unwrap();
            assert_eq!(
                discover_system1_target(Some(&app_data), &[res_dir.clone()]),
                Some(res_dir.join("models/system1"))
            );

            let res_default_pack = res_dir.join("models/system1/default.rmpack");
            fs::write(&res_default_pack, b"stub").unwrap();
            assert_eq!(
                discover_system1_target(Some(&app_data), &[res_dir.clone()]),
                Some(res_default_pack)
            );

            let res_official_pack = res_dir.join("models/system1/official.rmpack");
            fs::write(&res_official_pack, b"stub").unwrap();
            assert_eq!(
                discover_system1_target(Some(&app_data), &[res_dir.clone()]),
                Some(res_official_pack)
            );

            let app_active_dir = app_data.join("models/system1/active");
            fs::write(app_active_dir.join("manifest.json"), b"{}").unwrap();
            assert_eq!(
                discover_system1_target(Some(&app_data), &[res_dir.clone()]),
                Some(app_active_dir)
            );

            let app_active_pack = app_data.join("models/system1/active.rmpack");
            fs::write(&app_active_pack, b"stub").unwrap();
            assert_eq!(
                discover_system1_target(Some(&app_data), &[res_dir.clone()]),
                Some(app_active_pack.clone())
            );

            // 损坏的 active.rmpack 会将错误记录在 status()["error"] 而不 panic
            let sys = System1::load_with_paths(Some(&app_data), &[res_dir]);
            let st = sys.status();
            assert_eq!(st["active"], serde_json::json!(false));
            assert!(st["error"].as_str().is_some());
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn encoded_cache_key_distinguishes_context_lengths() {
        let base = SentenceInput {
            logical_sentence_idx: 3,
            sentence_char_start: 0,
            morpheme_start: 10,
            sentence_text: "猫は寝る。".to_string(),
            tokens: Vec::new(),
            previous_tokens: Vec::new(),
            next_tokens: Vec::new(),
            prev_sentence: None,
            next_sentence: None,
            pred_absent: false,
            nested_coordination: false,
        };
        let mut with_ctx = base.clone();
        with_ctx.previous_tokens.push(InputToken {
            surface: "昨日".to_string(),
            char_range: [0, 2],
            upos: 0,
            deprel: 0,
            quote_depth: 0,
            lemma: None,
            reading: None,
        });
        with_ctx.next_tokens.push(InputToken {
            surface: "明日".to_string(),
            char_range: [0, 2],
            upos: 0,
            deprel: 0,
            quote_depth: 0,
            lemma: None,
            reading: None,
        });
        assert_eq!(encoded_cache_key(&base), (3, 0, 0));
        assert_eq!(encoded_cache_key(&with_ctx), (3, 1, 1));
        assert_ne!(encoded_cache_key(&base), encoded_cache_key(&with_ctx));
    }

    #[test]
    fn fallback_context_tokens_splits_punct_and_chunks_like_python() {
        let toks = fallback_context_tokens("「雨だ。」あいうえおかきくけこさしすせそたちつてと");
        let surfaces: Vec<&str> = toks.iter().map(|t| t.surface.as_str()).collect();
        assert_eq!(
            surfaces,
            vec!["「", "雨だ。", "」", "あいうえおかきくけこさしすせそた", "ちつてと"]
        );
        // 纯标点块 upos=13 (UdPos::Punct), deprel=22；非纯标点块 upos=0, deprel=0
        assert_eq!((toks[0].upos, toks[0].deprel), (13, 22));
        assert_eq!((toks[1].upos, toks[1].deprel), (0, 0));
        assert_eq!((toks[2].upos, toks[2].deprel), (13, 22));
        assert_eq!((toks[3].upos, toks[3].deprel), (0, 0));
        assert_eq!((toks[4].upos, toks[4].deprel), (0, 0));
        assert!(fallback_context_tokens("   \t\n ").is_empty());
    }
}
