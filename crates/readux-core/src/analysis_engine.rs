//! 来源分析、查询和快照分别加锁，模型推理期间允许前台查词。
use crate::{
    analysis::ResourcePaths,
    analysis_cache::AnalysisCache,
    cache_v2::{CacheV2Store, LAYER_B1_SCHEMA_VERSION, LAYER_B_SCHEMA_VERSION},
    dictionary::{
        lookup::DictionaryEngine,
        meta_index::DictMetaIndex,
        targets::{
            build_lookup_skeleton, resolve_skeleton, IndexedLookupTargetGroup, LookupQuerySpec,
            LookupTargetGroup, UnitLookupSkeleton,
        },
    },
    document_plan::DocumentPlan,
    frozen_sources::{routing_digest, FrozenSourceStore, SourcePolicy},
    output,
    performance::{PerformanceEvent, PerformanceRecorder, PerformanceSnapshot},
    providers::ProviderManager,
    rule_store::{RuleSnapshot, RuleStore},
};
use readux_construction::{
    construction::{self, ConstructionArtifact},
    disambiguation::DisambiguationArtifact,
    model::UnifiedDocument,
    unify::{run_l9_disambiguation_only, unify_from_b1, unify_with_engine, unify_with_engine_and_b1},
};
use readux_nlp::{
    external::{fast_digest, FastHasher128, SourceArtifact},
    model::{
        MorphemeToken, QueryForm, Register, RegisterRouting, SourceAnalysis, SourceRun, StageTiming,
    },
    prepare::PreparedText,
    sources::UniDicProvider,
    syntax::SyntaxArtifact,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{atomic::AtomicU64, Arc, Condvar, Mutex, OnceLock, RwLock},
    time::{Instant, UNIX_EPOCH},
};

const DICTIONARY_FOREGROUND_POOL_SIZE: usize = 3;
const COMPLETE_UNIT_CACHE_VERSION: &str = "readux.complete-unit.v17-skeleton";

fn dictionary_background_pool_size() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(4, 8))
        .unwrap_or(4)
}

fn morphology_config_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| fast_digest(readux_nlp::morphology_config::source().as_bytes()))
}

fn estimate_document_bytes(doc: &UnifiedDocument) -> usize {
    doc.text.len() * 4
        + doc.morphemes.len() * 256
        + doc.source.tokens.len() * 512
        + doc.external_sources.len() * 128 * 1024
        + 4096
}

struct DictionaryPoolState {
    initialized: bool,
    foreground: Vec<DictionaryEngine>,
    background: Vec<DictionaryEngine>,
}

struct DictionaryPool {
    source_dir: PathBuf,
    database_dir: PathBuf,
    state: Mutex<DictionaryPoolState>,
    foreground_available: Condvar,
    background_available: Condvar,
}

impl DictionaryPool {
    fn new(source_dir: PathBuf, database_dir: PathBuf) -> Self {
        Self {
            source_dir,
            database_dir,
            state: Mutex::new(DictionaryPoolState {
                initialized: false,
                foreground: Vec::new(),
                background: Vec::new(),
            }),
            foreground_available: Condvar::new(),
            background_available: Condvar::new(),
        }
    }

    fn checkout(&self, actor: &str) -> Result<(DictionaryEngine, f64, f64), String> {
        let started = Instant::now();
        let mut state = self.state.lock().unwrap();
        let mut prepare_ms = 0.0;
        if !state.initialized {
            let prepare_started = Instant::now();
            let first = DictionaryEngine::prepare(&self.source_dir, &self.database_dir)
                .map_err(|error| error.to_string())?;
            let mut forks = Vec::new();
            let bg_size = dictionary_background_pool_size();
            for _ in 1..DICTIONARY_FOREGROUND_POOL_SIZE + bg_size {
                forks.push(first.fork().map_err(|error| error.to_string())?);
            }
            state.foreground.push(first);
            state
                .foreground
                .extend(forks.drain(..DICTIONARY_FOREGROUND_POOL_SIZE - 1));
            state.background.extend(forks);
            state.initialized = true;
            prepare_ms = prepare_started.elapsed().as_secs_f64() * 1000.0;
        }
        let foreground = actor == "foreground";
        while if foreground {
            state.foreground.is_empty()
        } else {
            state.background.is_empty()
        } {
            state = if foreground {
                self.foreground_available.wait(state).unwrap()
            } else {
                self.background_available.wait(state).unwrap()
            };
        }
        let wait_ms = (started.elapsed().as_secs_f64() * 1000.0 - prepare_ms).max(0.0);
        let dictionary = if foreground {
            state.foreground.pop().unwrap()
        } else {
            state.background.pop().unwrap()
        };
        Ok((dictionary, wait_ms, prepare_ms))
    }

    fn release(&self, dictionary: DictionaryEngine, actor: &str) {
        let mut state = self.state.lock().unwrap();
        if actor == "foreground" {
            state.foreground.push(dictionary);
            self.foreground_available.notify_one();
        } else {
            state.background.push(dictionary);
            self.background_available.notify_one();
        }
    }

    fn reset(&self) {
        let mut state = self.state.lock().unwrap();
        state.initialized = false;
        state.foreground.clear();
        state.background.clear();
    }
}

struct DictMetaSnapshot {
    metas: Vec<Arc<DictMetaIndex>>,
    overlay_epoch: u64,
}

struct CachedLayerBUnit {
    document: Arc<UnifiedDocument>,
    skeleton: Arc<UnitLookupSkeleton>,
}

/// 标注提取、刷新与只读审计使用的轻量 L9+L10 输出（复用 Layer B1 缓存，跳过 formation 与 Layer C）。
pub struct AnnotationL9Output {
    pub text: String,
    pub sentence_starts: Vec<usize>,
    pub construction: ConstructionArtifact,
    pub disambiguation: DisambiguationArtifact,
    pub has_external_sources: bool,
    pub hit_layer_b1: bool,
}

pub struct AnalysisEngine {
    pub paths: ResourcePaths,
    cwj_provider: OnceLock<Arc<UniDicProvider>>,
    csj_provider: OnceLock<Arc<UniDicProvider>>,
    cwj_init_lock: Mutex<()>,
    csj_init_lock: Mutex<()>,
    cwj_identity: OnceLock<String>,
    csj_identity: OnceLock<String>,
    live_ginza_cache: Mutex<Option<(String, String)>>,
    settings_cache: Arc<RwLock<Option<crate::providers::CachedSettingsSnapshot>>>,
    dictionary: DictionaryPool,
    dict_meta: RwLock<DictMetaSnapshot>,
    documents: Mutex<AnalysisCache<UnifiedDocument>>,
    linguistic_units_mem: Mutex<AnalysisCache<CachedLayerBUnit>>,
    query_cache: Mutex<AnalysisCache<Value>>,
    cache_v2: CacheV2Store,
    pub frozen: FrozenSourceStore,
    system1: crate::disambiguation::System1,
    pub external: ProviderManager,
    pub active_live_external: std::sync::atomic::AtomicUsize,
    pub rules: RuleStore,
    pub cancellation: Arc<AtomicU64>,
    pub performance: PerformanceRecorder,
}

impl AnalysisEngine {
    pub fn new(paths: ResourcePaths) -> Self {
        let external = ProviderManager::new(
            paths.provider_config.clone(),
            paths.provider_script.clone(),
            paths.provider_defaults.clone(),
        );
        let cancellation = external.cancellation.clone();
        let settings_cache = external.settings_handle();
        let rules = RuleStore::open(paths.provider_config.with_file_name("language-rules.json"));
        let dictionary =
            DictionaryPool::new(paths.dictionary_sources.clone(), paths.dictionaries.clone());
        let frozen = FrozenSourceStore::open_with_readonly(
            &paths.frozen_store,
            paths.extra_frozen_stores.clone(),
        );
        let cache_v2 = CacheV2Store::open(&paths.provider_config.with_file_name("cache-v2.sqlite"));
        Self {
            paths,
            cwj_provider: OnceLock::new(),
            csj_provider: OnceLock::new(),
            cwj_init_lock: Mutex::new(()),
            csj_init_lock: Mutex::new(()),
            cwj_identity: OnceLock::new(),
            csj_identity: OnceLock::new(),
            live_ginza_cache: Mutex::new(None),
            settings_cache,
            dictionary,
            dict_meta: RwLock::new(DictMetaSnapshot {
                metas: Vec::new(),
                overlay_epoch: 0,
            }),
            documents: Mutex::new(AnalysisCache::new(64 * 1024 * 1024)),
            linguistic_units_mem: Mutex::new(AnalysisCache::new(128 * 1024 * 1024)),
            query_cache: Mutex::new(AnalysisCache::new(16 * 1024 * 1024)),
            cache_v2,
            frozen,
            system1: crate::disambiguation::System1::load(),
            external,
            active_live_external: std::sync::atomic::AtomicUsize::new(0),
            rules,
            cancellation,
            performance: PerformanceRecorder::default(),
        }
    }

    /// 无阻塞获取当前已就绪的词典元数据快照；尚未初始化时返回 `None`，绝不触发同步加载词典池。
    pub fn dict_meta_snapshot_if_ready(&self) -> Option<(Vec<Arc<DictMetaIndex>>, u64)> {
        let guard = self.dict_meta.read().unwrap();
        (guard.overlay_epoch > 0).then(|| (guard.metas.clone(), guard.overlay_epoch))
    }

    /// 无锁获取当前只读词典元数据快照 `(metas, overlay_epoch)`；首次若尚未加载则按需初始化词典池。
    pub fn dict_meta_snapshot(&self) -> (Vec<Arc<DictMetaIndex>>, u64) {
        {
            let guard = self.dict_meta.read().unwrap();
            if guard.overlay_epoch > 0 {
                return (guard.metas.clone(), guard.overlay_epoch);
            }
        }
        if let Ok((dict, _, _)) = self.dictionary.checkout("background") {
            let metas = dict.meta_snapshot();
            self.dictionary.release(dict, "background");
            let mut guard = self.dict_meta.write().unwrap();
            guard.metas = metas.clone();
            guard.overlay_epoch = guard.overlay_epoch.saturating_add(1).max(1);
            return (metas, guard.overlay_epoch);
        }
        let guard = self.dict_meta.read().unwrap();
        (guard.metas.clone(), guard.overlay_epoch)
    }

    /// 增删或切换词典后热更新只读元数据快照，不清空任何 Layer B 内存或磁盘缓存。
    pub fn reload_dictionaries(&self) -> Result<u64, String> {
        self.dictionary.reset();
        let (dict, _, _) = self.dictionary.checkout("foreground")?;
        let metas = dict.meta_snapshot();
        self.dictionary.release(dict, "foreground");
        self.query_cache.lock().unwrap().clear();
        let mut guard = self.dict_meta.write().unwrap();
        guard.metas = metas;
        guard.overlay_epoch = guard.overlay_epoch.saturating_add(1).max(1);
        Ok(guard.overlay_epoch)
    }

    /// 进程/应用启动后在低优先级后台并行预热词典池（加载单本 `.kmeta.bin`）与主 UniDic CWJ。
    pub fn warmup_background(self: &Arc<Self>) {
        let engine_dict = self.clone();
        let _ = std::thread::Builder::new()
            .name("readux-warmup-dict".into())
            .spawn(move || {
                let _ = engine_dict.dict_meta_snapshot();
            });
        let engine_cwj = self.clone();
        let _ = std::thread::Builder::new()
            .name("readux-warmup-cwj".into())
            .spawn(move || {
                let _ = engine_cwj.get_or_init_provider(Register::Cwj);
            });
    }

    /// 无阻塞读取当前配置快照，避免在外部 GiNZA 推理持锁期间卡死会话与缓存计算。
    pub fn settings_snapshot(&self) -> Result<crate::providers::ProviderSettings, String> {
        crate::providers::load_settings_cached(
            &self.paths.provider_config,
            &self.paths.provider_defaults,
            &self.settings_cache,
        )
    }

    fn get_or_init_provider(&self, register: Register) -> Result<Arc<UniDicProvider>, String> {
        let (slot, init_lock) = match register {
            Register::Cwj => (&self.cwj_provider, &self.cwj_init_lock),
            Register::Csj => (&self.csj_provider, &self.csj_init_lock),
        };
        if let Some(provider) = slot.get() {
            return Ok(provider.clone());
        }
        let _guard = init_lock.lock().unwrap();
        if let Some(provider) = slot.get() {
            return Ok(provider.clone());
        }
        let path = if register == Register::Cwj {
            &self.paths.cwj
        } else {
            &self.paths.csj
        };
        let loaded = Arc::new(UniDicProvider::open(register, path)?);
        let _ = slot.set(loaded.clone());
        Ok(loaded)
    }

    pub fn status(&self) -> Value {
        let frozen = self.frozen.stats().ok();
        json!({
            "schema": readux_nlp::model::SCHEMA,
            "phrase_schema": readux_nlp::phrase::SCHEMA,
            "phrase_revision": readux_nlp::phrase::ALGORITHM_REVISION,
            "construction_schema": construction::SCHEMA,
            "construction_revision": construction::ALGORITHM_REVISION,
            "construction_catalog_revision": construction::catalog_revision(),
            "complete_cache_version": COMPLETE_UNIT_CACHE_VERSION,
            "providers": [
                {"register":"cwj", "available": self.paths.cwj.is_file(), "loaded": self.cwj_provider.get().is_some()},
                {"register":"csj", "available": self.paths.csj.is_file(), "loaded": self.csj_provider.get().is_some()}
            ],
            "frozen": frozen,
            "system1": self.system1.status(),
        })
    }

    pub fn remember(&self, document: Arc<UnifiedDocument>) {
        let size = estimate_document_bytes(&document);
        self.documents
            .lock()
            .unwrap()
            .insert_sized(format!("document:{}", document.id), document, size);
    }

    pub fn document(&self, id: &str) -> Result<Arc<UnifiedDocument>, String> {
        self.documents
            .lock()
            .unwrap()
            .get(&format!("document:{id}"))
            .ok_or_else(|| "分析结果已释放，请重新请求正文范围".into())
    }

    pub fn analyze(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        artifacts: &[SyntaxArtifact],
        grammar: Option<readux_nlp::grammar::GrammarArtifact>,
        expression: Option<readux_nlp::expression::ExpressionArtifact>,
        stage_timings: Vec<StageTiming>,
    ) -> Result<Arc<UnifiedDocument>, String> {
        let mut stage_timings = stage_timings;
        let started = Instant::now();
        let unidic_started = Instant::now();
        let settings = self
            .settings_snapshot()
            .unwrap_or_else(|_| self.paths.provider_defaults.clone());
        let (source, _unidic_frozen) = self.resolve_unidic_source(
            prepared,
            &routing,
            settings.source_policy,
            settings.auto_freeze_sources,
        )?;
        let resources: Vec<_> = source.runs.iter().map(|run| &run.provider).collect();
        let mut key_hasher = FastHasher128::new();
        key_hasher.update_str(readux_nlp::model::SCHEMA);
        key_hasher.update_str(readux_nlp::phrase::SCHEMA);
        key_hasher.update_u64(readux_nlp::phrase::ALGORITHM_REVISION as u64);
        key_hasher.update_str(construction::SCHEMA);
        key_hasher.update_u64(construction::ALGORITHM_REVISION as u64);
        key_hasher.update_str(&construction::catalog_revision());
        key_hasher.update_str(morphology_config_digest());
        #[cfg(debug_assertions)]
        {
            let (mtime, len) = debug_exe_fingerprint();
            key_hasher.update_u64(mtime);
            key_hasher.update_u64(len);
        }
        let live = settings.source_policy == SourcePolicy::LiveOnly;
        self.system1.update_key(&mut key_hasher, &self.frozen, &prepared.mapping.text_sha256, live);
        key_hasher.update_str(&prepared.mapping.source_sha256);
        let _ = serde_json::to_writer(&mut key_hasher, &routing);
        let _ = serde_json::to_writer(&mut key_hasher, &resources);
        let _ = serde_json::to_writer(&mut key_hasher, artifacts);
        let _ = serde_json::to_writer(&mut key_hasher, &grammar);
        let _ = serde_json::to_writer(&mut key_hasher, &expression);
        let key = format!("base:{}", key_hasher.finish_hex());
        // 先释放 documents 互斥锁再调用 remember，避免同线程二次加锁导致自死锁。
        let cached = self.documents.lock().unwrap().get(&key);
        if let Some(document) = cached {
            self.remember(document.clone());
            return Ok(document);
        }
        stage_timings.push(StageTiming::new("unidic", unidic_started));
        let unify_started = Instant::now();
        let sources = artifacts.iter().map(|a| SourceArtifact::from_syntax(a, &prepared.text))
            .collect::<Result<Vec<_>, _>>()?;
        let mut execution = self.system1.start(&self.frozen, &prepared.mapping.text_sha256, live, settings.auto_freeze_sources);
        let mut document = unify_with_engine(prepared, source, routing, &sources, &mut execution)?;
        execution.finish();
        if let Some(value) = grammar {
            readux_nlp::grammar::validate(&value, &document.text, &document.morphemes)?;
            document.grammar = readux_nlp::grammar::merge(document.grammar, value);
        }
        if let Some(value) = expression {
            readux_nlp::expression::validate(&value, &document.text, &document.morphemes)?;
            document.expression = readux_nlp::expression::merge(document.expression, value);
        }
        stage_timings.push(StageTiming::new("unify", unify_started));
        // P4 分析只生成来源级证据；规则扫描和词典绑定由后置交互显式触发。
        document.stage_timings = stage_timings;
        document.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let doc_bytes = estimate_document_bytes(&document);
        let document = Arc::new(document);
        self.documents
            .lock()
            .unwrap()
            .insert_sized(key, document.clone(), doc_bytes);
        self.remember(document.clone());
        Ok(document)
    }

    fn analyze_source(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
    ) -> Result<SourceAnalysis, String> {
        let need_cwj = routing.runs.iter().any(|r| r.selected == Register::Cwj);
        let need_csj = routing.runs.iter().any(|r| r.selected == Register::Csj);
        // 同时需要 CWJ 与 CSJ 且均未加载时，在双线程并行初始化，将冷加载延迟减半。
        let (loaded_cwj, loaded_csj) = if need_cwj
            && need_csj
            && (self.cwj_provider.get().is_none() || self.csj_provider.get().is_none())
        {
            std::thread::scope(|s| {
                let h_cwj = s.spawn(|| self.get_or_init_provider(Register::Cwj));
                let h_csj = s.spawn(|| self.get_or_init_provider(Register::Csj));
                let cwj = h_cwj.join().map_err(|_| "CWJ 初始化线程异常".to_string())??;
                let csj = h_csj.join().map_err(|_| "CSJ 初始化线程异常".to_string())??;
                Ok::<_, String>((Some(cwj), Some(csj)))
            })?
        } else {
            let cwj = if need_cwj {
                Some(self.get_or_init_provider(Register::Cwj)?)
            } else {
                None
            };
            let csj = if need_csj {
                Some(self.get_or_init_provider(Register::Csj)?)
            } else {
                None
            };
            (cwj, csj)
        };
        let offsets: Vec<_> = prepared
            .text
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(prepared.text.len()))
            .collect();
        let mut source = SourceAnalysis {
            runs: Vec::new(),
            tokens: Vec::new(),
        };
        for run in &routing.runs {
            let [start, end] = run.char_range;
            let byte_start = offsets[start];
            let provider = match run.selected {
                Register::Cwj => loaded_cwj.as_ref().unwrap(),
                Register::Csj => loaded_csj.as_ref().unwrap(),
            };
            let part = provider.analyze(&prepared.text[byte_start..offsets[end]])?;
            let token_start = source.tokens.len();
            source.runs.push(SourceRun {
                provider: part.runs[0].provider.clone(),
                char_range: run.char_range,
                token_range: [token_start, token_start + part.tokens.len()],
            });
            for mut token in part.tokens {
                token.index = source.tokens.len();
                token.char_range = [start + token.char_range[0], start + token.char_range[1]];
                token.byte_range = [
                    byte_start + token.byte_range[0],
                    byte_start + token.byte_range[1],
                ];
                source.tokens.push(token);
            }
        }
        Ok(source)
    }

    pub fn analyze_unidic_raw(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
    ) -> Result<SourceAnalysis, String> {
        self.analyze_source(prepared, routing)
    }

    pub fn resolve_unidic_source(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        policy: SourcePolicy,
        auto_freeze: bool,
    ) -> Result<(SourceAnalysis, bool), String> {
        if policy != SourcePolicy::LiveOnly {
            if let Some(source) = self.frozen.get_unidic(prepared, routing)? {
                return Ok((source, true));
            }
            if policy == SourcePolicy::FrozenOnly {
                return Err(format!(
                    "冻结 UniDic 词法产物缺失（frozen_only 模式，text_sha256={}）",
                    prepared.mapping.text_sha256
                ));
            }
        }
        let source = self.analyze_source(prepared, routing)?;
        if auto_freeze {
            if let Err(error) = self.frozen.put_unidic(prepared, routing, &source, None) {
                log::warn!("自动冻结 UniDic 来源失败：{error}");
            }
        }
        Ok((source, false))
    }

    fn resolve_external_sources(
        &self,
        text: &str,
        text_sha256: &str,
        text_chars: usize,
        generation: u64,
        policy: SourcePolicy,
        auto_freeze: bool,
        preferred_models: &[String],
    ) -> Result<(Vec<SourceArtifact>, Vec<Value>, bool), String> {
        if policy != SourcePolicy::LiveOnly {
            if let Some(artifact) = self.frozen.get_external_by_digest(
                text_sha256,
                text_chars,
                "ginza",
                preferred_models,
            )? {
                let diagnostic = json!({
                    "id": artifact.provider.id,
                    "status": "ready",
                    "frozen": true,
                    "model": artifact.provider.model,
                    "resource_digest": artifact.provider.resource_digest,
                    "cache_hit": true,
                });
                return Ok((vec![artifact], vec![diagnostic], true));
            }
            if policy == SourcePolicy::FrozenOnly {
                return Err(format!(
                    "冻结 GiNZA 来源产物缺失（frozen_only 模式，text_sha256={text_sha256}）"
                ));
            }
        }
        struct LiveExternalGuard<'a>(&'a std::sync::atomic::AtomicUsize);
        impl<'a> Drop for LiveExternalGuard<'a> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.active_live_external
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _live_guard = LiveExternalGuard(&self.active_live_external);
        let (sources, diagnostics) = self
            .external
            .analyze_with_digest(text, Some(text_sha256), generation);
        drop(_live_guard);
        if diagnostics.iter().any(|item| item["status"] != "ready") || sources.is_empty() {
            let errors = diagnostics
                .iter()
                .filter(|item| item["status"] != "ready")
                .map(|item| {
                    item["error"].as_str().unwrap_or_else(|| {
                        if item["status"] == "disabled" {
                            "GiNZA 未启用"
                        } else {
                            "来源分析已取消"
                        }
                    })
                })
                .collect::<Vec<_>>();
            return Err(format!(
                "GiNZA 来源分析未完成：{}",
                if errors.is_empty() {
                    "来源未返回结果".into()
                } else {
                    errors.join("；")
                }
            ));
        }
        if auto_freeze {
            for artifact in &sources {
                if let Err(error) = self.frozen.put_external(artifact, None) {
                    log::warn!("自动冻结外部来源失败：{error}");
                }
            }
        }
        Ok((sources, diagnostics, false))
    }

    fn live_ginza_digest(&self, settings: &crate::providers::ProviderSettings) -> Result<String, String> {
        let identity = crate::providers::cache_identity_from_settings(settings)?;
        if let Ok(guard) = self.live_ginza_cache.lock() {
            if let Some((cached_id, cached_digest)) = guard.as_ref() {
                if cached_id == &identity {
                    return Ok(cached_digest.clone());
                }
            }
        }
        let mut h = FastHasher128::new();
        h.update_str(&identity);
        for path in [
            &self.paths.provider_script,
            &settings.ginza.python,
            &settings.ginza.dictionary,
        ] {
            append_resource_identity(&mut h, path);
        }
        let digest = h.finish_hex();
        if let Ok(mut guard) = self.live_ginza_cache.lock() {
            *guard = Some((identity, digest.clone()));
        }
        Ok(digest)
    }

    fn compute_layer_b_digest(
        &self,
        source_sha256: &str,
        text_sha256: &str,
        policy: SourcePolicy,
        routing: &RegisterRouting,
        frozen_unidic: Option<&(String, String)>,
        frozen_ginza: Option<&(String, String, String)>,
        live_ginza_digest: &str,
    ) -> String {
        let cwj_id = self
            .cwj_identity
            .get_or_init(|| stable_resource_identity(&self.paths.cwj, Some(UniDicProvider::expected_sha256(Register::Cwj))));
        let csj_id = self
            .csj_identity
            .get_or_init(|| stable_resource_identity(&self.paths.csj, Some(UniDicProvider::expected_sha256(Register::Csj))));
        let mut b_hasher = FastHasher128::new();
        b_hasher.update_str(LAYER_B_SCHEMA_VERSION);
        b_hasher.update_str(readux_nlp::model::SCHEMA);
        b_hasher.update_str(readux_nlp::phrase::SCHEMA);
        b_hasher.update_u64(readux_nlp::phrase::ALGORITHM_REVISION as u64);
        b_hasher.update_str(construction::SCHEMA);
        b_hasher.update_u64(construction::ALGORITHM_REVISION as u64);
        b_hasher.update_str(&construction::catalog_revision());
        b_hasher.update_str(&readux_nlp::lexicon::l7_lexicon_digest());
        b_hasher.update_str(&readux_nlp::lexicon::l9_lexicon_digest());
        b_hasher.update_str(morphology_config_digest());
        #[cfg(debug_assertions)]
        {
            let (mtime, len) = debug_exe_fingerprint();
            b_hasher.update_u64(mtime);
            b_hasher.update_u64(len);
        }
        self.system1.update_key(&mut b_hasher, &self.frozen, text_sha256, policy == SourcePolicy::LiveOnly);
        b_hasher.update_str(source_sha256);
        b_hasher.update_usize(routing.runs.len());
        for run in &routing.runs {
            b_hasher.update_usize(run.char_range[0]);
            b_hasher.update_usize(run.char_range[1]);
            b_hasher.update_str(run.selected.name());
        }
        if let Some((cwj, csj)) = frozen_unidic {
            b_hasher.update_u64(1);
            b_hasher.update_str(cwj);
            b_hasher.update_str(csj);
        } else {
            b_hasher.update_u64(0);
            b_hasher.update_str(cwj_id);
            b_hasher.update_str(csj_id);
        }
        if let Some((model, res_digest, _)) = frozen_ginza {
            b_hasher.update_u64(1);
            b_hasher.update_str(model);
            b_hasher.update_str(res_digest);
        } else {
            b_hasher.update_u64(0);
            b_hasher.update_str(live_ginza_digest);
        }
        let layer_b_digest = b_hasher.finish_hex();
        layer_b_digest
    }

    /// 计算词典无关的 Layer B 缓存键（包含正文、路由、语言分析来源与骨架版本）。
    fn layer_b_digest(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        policy: SourcePolicy,
    ) -> Result<String, String> {
        let settings = self.settings_snapshot()?;
        let live_ginza = self.live_ginza_digest(&settings)?;
        let r_digest = routing_digest(routing)?;
        let frozen_unidic = if policy != SourcePolicy::LiveOnly {
            let hit = self
                .frozen
                .unidic_identity(&prepared.mapping.text_sha256, &r_digest)?;
            if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                return Err("冻结 UniDic 产物缺失".into());
            }
            hit
        } else {
            None
        };
        let frozen_ginza = if policy != SourcePolicy::LiveOnly {
            let hit = self.frozen.external_identity(
                &prepared.mapping.text_sha256,
                "ginza",
                &settings.preferred_models,
            )?;
            if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                return Err("冻结 GiNZA 产物缺失".into());
            }
            hit
        } else {
            None
        };
        Ok(self.compute_layer_b_digest(
            &prepared.mapping.source_sha256,
            &prepared.mapping.text_sha256,
            policy,
            routing,
            frozen_unidic.as_ref(),
            frozen_ginza.as_ref(),
            &live_ginza,
        ))
    }

    pub(crate) fn cached_units(&self, plan: &DocumentPlan) -> Vec<bool> {
        let indices: Vec<usize> = (0..plan.units.len()).collect();
        self.cached_units_for_indices(plan, &indices)
    }

    pub(crate) fn cached_units_for_indices(
        &self,
        plan: &DocumentPlan,
        indices: &[usize],
    ) -> Vec<bool> {
        if indices.is_empty() {
            return Vec::new();
        }
        let settings = self
            .settings_snapshot()
            .unwrap_or_else(|_| self.paths.provider_defaults.clone());
        let policy = settings.source_policy;
        let Ok(live_ginza) = self.live_ginza_digest(&settings) else {
            return vec![false; indices.len()];
        };
        let mut prepared_items = Vec::with_capacity(indices.len());
        let mut query_pairs = Vec::with_capacity(indices.len());
        for (pos, &index) in indices.iter().enumerate() {
            let Some(unit) = plan.units.get(index) else {
                continue;
            };
            let (prepared, routing) = plan.unit_input(index);
            let Ok(r_digest) = routing_digest(&routing) else {
                continue;
            };
            let range = [
                unit.anchor.char_range[0] - unit.context_range[0],
                unit.anchor.char_range[1] - unit.context_range[0],
            ];
            query_pairs.push((prepared.mapping.text_sha256.clone(), r_digest.clone()));
            prepared_items.push((pos, prepared, routing, r_digest, range));
        }
        let (ext_map, uni_map) = if policy != SourcePolicy::LiveOnly && !query_pairs.is_empty() {
            let refs: Vec<(&str, &str)> = query_pairs
                .iter()
                .map(|(sha, rd)| (sha.as_str(), rd.as_str()))
                .collect();
            self.frozen
                .batch_identities(&refs, "ginza", &settings.preferred_models)
                .unwrap_or_default()
        } else {
            Default::default()
        };

        let mut prepared_digests: Vec<(usize, String)> =
            Vec::with_capacity(prepared_items.len());
        for (pos, prepared, routing, r_digest, _range) in prepared_items {
            let frozen_unidic = if policy != SourcePolicy::LiveOnly {
                let hit = uni_map.get(&(prepared.mapping.text_sha256.clone(), r_digest));
                if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                    continue;
                }
                hit
            } else {
                None
            };
            let frozen_ginza = if policy != SourcePolicy::LiveOnly {
                let hit = ext_map.get(&prepared.mapping.text_sha256);
                if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                    continue;
                }
                hit
            } else {
                None
            };
            let b_key = self.compute_layer_b_digest(
                &prepared.mapping.source_sha256,
                &prepared.mapping.text_sha256,
                policy,
                &routing,
                frozen_unidic,
                frozen_ginza,
                &live_ginza,
            );
            prepared_digests.push((pos, b_key));
        }

        let mut disk_query_positions: Vec<usize> = Vec::new();
        let mut disk_query_keys: Vec<String> = Vec::new();
        let mut result = vec![false; indices.len()];

        {
            let mem_guard = self.linguistic_units_mem.lock().unwrap();
            for (pos, b_key) in prepared_digests {
                if mem_guard.contains(&b_key) {
                    result[pos] = true;
                } else {
                    disk_query_positions.push(pos);
                    disk_query_keys.push(b_key);
                }
            }
        }

        if !disk_query_keys.is_empty() {
            let hits = self.cache_v2.contains_layer_b_keys(&disk_query_keys);
            for (pos, hit) in disk_query_positions.into_iter().zip(hits) {
                if hit {
                    result[pos] = true;
                }
            }
        }
        result
    }

    /// 批量无推理回读缓存单元（单次冻结库探测 + 单条 `json_each` 取 BLOB + 并行/归还连接后解压）。
    /// 当 `allow_empty_meta_fallback` 为 `true` 且词典尚未就绪时，使用空 `metas` 同构输出闭包视图，
    /// 避免首屏打开被词典冷加载阻塞。返回 `(results, used_empty_meta_fallback)`。
    pub(crate) fn load_cached_complete_units_batch(
        &self,
        plan: &DocumentPlan,
        indices: &[usize],
        allow_empty_meta_fallback: bool,
    ) -> (
        Vec<Option<(Arc<UnifiedDocument>, Arc<IndexedLookupTargetGroup>)>>,
        bool,
    ) {
        if indices.is_empty() {
            return (Vec::new(), false);
        }
        let Ok(settings) = self.settings_snapshot() else {
            return (vec![None; indices.len()], false);
        };
        let policy = settings.source_policy;
        let timing_enabled = settings.analysis_timing_enabled;
        let Ok(live_ginza) = self.live_ginza_digest(&settings) else {
            return (vec![None; indices.len()], false);
        };

        let mut prepared_items = Vec::with_capacity(indices.len());
        let mut query_pairs = Vec::with_capacity(indices.len());
        for (pos, &index) in indices.iter().enumerate() {
            let Some(unit) = plan.units.get(index) else {
                continue;
            };
            let (prepared, routing) = plan.unit_input(index);
            let Ok(r_digest) = routing_digest(&routing) else {
                continue;
            };
            let range = [
                unit.anchor.char_range[0] - unit.context_range[0],
                unit.anchor.char_range[1] - unit.context_range[0],
            ];
            query_pairs.push((prepared.mapping.text_sha256.clone(), r_digest.clone()));
            prepared_items.push((pos, prepared, routing, r_digest, range));
        }
        let (ext_map, uni_map) = if policy != SourcePolicy::LiveOnly && !query_pairs.is_empty() {
            let refs: Vec<(&str, &str)> = query_pairs
                .iter()
                .map(|(sha, rd)| (sha.as_str(), rd.as_str()))
                .collect();
            self.frozen
                .batch_identities(&refs, "ginza", &settings.preferred_models)
                .unwrap_or_default()
        } else {
            Default::default()
        };

        let mut mem_hits: Vec<(usize, [usize; 2], Arc<UnifiedDocument>, Arc<UnitLookupSkeleton>)> =
            Vec::new();
        let mut disk_items: Vec<(usize, String, PreparedText, [usize; 2])> = Vec::new();
        {
            let mut mem_guard = self.linguistic_units_mem.lock().unwrap();
            for (pos, prepared, routing, r_digest, range) in prepared_items {
                let frozen_unidic = if policy != SourcePolicy::LiveOnly {
                    let hit = uni_map.get(&(prepared.mapping.text_sha256.clone(), r_digest));
                    if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                        continue;
                    }
                    hit
                } else {
                    None
                };
                let frozen_ginza = if policy != SourcePolicy::LiveOnly {
                    let hit = ext_map.get(&prepared.mapping.text_sha256);
                    if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                        continue;
                    }
                    hit
                } else {
                    None
                };
                let b_key = self.compute_layer_b_digest(
                    &prepared.mapping.source_sha256,
                    &prepared.mapping.text_sha256,
                    policy,
                    &routing,
                    frozen_unidic,
                    frozen_ginza,
                    &live_ginza,
                );
                if let Some(unit) = mem_guard.get(&b_key) {
                    mem_hits.push((pos, range, unit.document.clone(), unit.skeleton.clone()));
                } else {
                    disk_items.push((pos, b_key, prepared, range));
                }
            }
        }

        let mut resolved_items = mem_hits;
        if !disk_items.is_empty() {
            let keys: Vec<String> = disk_items.iter().map(|(_, k, _, _)| k.clone()).collect();
            let fetched = self.cache_v2.get_layer_b_batch(&keys);
            let mut mem_guard = self.linguistic_units_mem.lock().unwrap();
            for ((pos, b_key, prepared, range), maybe_record) in
                disk_items.into_iter().zip(fetched)
            {
                let Some((doc, skel)) = maybe_record else {
                    continue;
                };
                if doc.schema != readux_nlp::model::SCHEMA
                    || doc.phrase.schema != readux_nlp::phrase::SCHEMA
                    || doc.construction.schema != construction::SCHEMA
                    || doc.text.len() != prepared.text.len()
                    || doc.external_sources.is_empty()
                    || skel.schema != crate::dictionary::targets::LOOKUP_SKELETON_SCHEMA
                {
                    continue;
                }
                let doc = Arc::new(doc);
                let skel = Arc::new(skel);
                let est = estimate_document_bytes(&doc) + skel.estimated_bytes();
                mem_guard.insert_sized(
                    b_key,
                    Arc::new(CachedLayerBUnit {
                        document: doc.clone(),
                        skeleton: skel.clone(),
                    }),
                    est,
                );
                resolved_items.push((pos, range, doc, skel));
            }
        }

        let (metas, used_empty_fallback) = if let Some((m, _)) = self.dict_meta_snapshot_if_ready() {
            (m, false)
        } else if allow_empty_meta_fallback {
            (Vec::new(), !resolved_items.is_empty())
        } else {
            (self.dict_meta_snapshot().0, false)
        };

        let mut out: Vec<Option<(Arc<UnifiedDocument>, Arc<IndexedLookupTargetGroup>)>> =
            vec![None; indices.len()];
        for (pos, range, doc, skel) in resolved_items {
            if let Ok(group) = resolve_skeleton(&skel, range, &metas) {
                let lookup = Arc::new(IndexedLookupTargetGroup::new(group));
                out[pos] = Some((self.document_for_timing(doc, timing_enabled), lookup));
            }
        }
        (out, used_empty_fallback)
    }

    /// 无推理缓存回读：仅读取 Layer B `(document, skeleton)`，随后纯内存执行 `resolve_skeleton`。
    pub fn load_cached_complete_unit(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        range: [usize; 2],
    ) -> Result<Option<(Arc<UnifiedDocument>, Arc<IndexedLookupTargetGroup>)>, String> {
        let settings = self.settings_snapshot()?;
        let policy = settings.source_policy;
        let timing_enabled = settings.analysis_timing_enabled;
        let b_key = self.layer_b_digest(prepared, routing, policy)?;
        let (document, skeleton) = if let Some(unit) = self.linguistic_units_mem.lock().unwrap().get(&b_key) {
            (unit.document.clone(), unit.skeleton.clone())
        } else if let Some((doc, skel)) = self.read_layer_b_cache(&b_key, prepared) {
            let doc = Arc::new(doc);
            let skel = Arc::new(skel);
            let est = estimate_document_bytes(&doc) + skel.estimated_bytes();
            self.linguistic_units_mem.lock().unwrap().insert_sized(
                b_key,
                Arc::new(CachedLayerBUnit {
                    document: doc.clone(),
                    skeleton: skel.clone(),
                }),
                est,
            );
            (doc, skel)
        } else {
            return Ok(None);
        };
        let (metas, _) = self.dict_meta_snapshot();
        let group = resolve_skeleton(&skeleton, range, &metas)?;
        let lookup = Arc::new(IndexedLookupTargetGroup::new(group));
        Ok(Some((
            self.document_for_timing(document, timing_enabled),
            lookup,
        )))
    }

    /// 供前台查词在会话滑窗已释放 `lookup` 时纯内存重建词典目标组，不阻塞于会话锁或 SQLite。
    pub fn load_cached_lookup_group(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        range: [usize; 2],
    ) -> Result<Option<Arc<IndexedLookupTargetGroup>>, String> {
        let settings = self.settings_snapshot()?;
        let policy = settings.source_policy;
        let b_key = self.layer_b_digest(prepared, routing, policy)?;
        let skeleton = if let Some(unit) = self.linguistic_units_mem.lock().unwrap().get(&b_key) {
            unit.skeleton.clone()
        } else if let Some((doc, skel)) = self.read_layer_b_cache(&b_key, prepared) {
            let doc = Arc::new(doc);
            let skel = Arc::new(skel);
            let est = estimate_document_bytes(&doc) + skel.estimated_bytes();
            self.linguistic_units_mem.lock().unwrap().insert_sized(
                b_key,
                Arc::new(CachedLayerBUnit {
                    document: doc,
                    skeleton: skel.clone(),
                }),
                est,
            );
            skel
        } else {
            return Ok(None);
        };
        let (metas, _) = self.dict_meta_snapshot();
        let group = resolve_skeleton(&skeleton, range, &metas)?;
        Ok(Some(Arc::new(IndexedLookupTargetGroup::new(group))))
    }

    pub fn analyze_complete(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        range: [usize; 2],
        generation: u64,
    ) -> Result<
        (
            Arc<UnifiedDocument>,
            Arc<IndexedLookupTargetGroup>,
            Vec<Value>,
            bool,
            bool,
        ),
        String,
    > {
        let policy = self.settings_snapshot()?.source_policy;
        self.analyze_complete_with_policy(prepared, routing, range, generation, policy)
    }

    pub fn analyze_complete_with_policy(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        range: [usize; 2],
        generation: u64,
        policy: SourcePolicy,
    ) -> Result<
        (
            Arc<UnifiedDocument>,
            Arc<IndexedLookupTargetGroup>,
            Vec<Value>,
            bool,
            bool,
        ),
        String,
    > {
        self.analyze_complete_inner(prepared, routing, range, generation, policy, false)
    }

    /// 显式绕过 Layer B 缓存重新执行 L4/L7/L9 并覆盖写回缓存（复用 Layer A 冻结分词与 GiNZA 来源）。
    pub fn analyze_complete_fresh(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        range: [usize; 2],
        generation: u64,
    ) -> Result<
        (
            Arc<UnifiedDocument>,
            Arc<IndexedLookupTargetGroup>,
            Vec<Value>,
            bool,
            bool,
        ),
        String,
    > {
        let policy = self.settings_snapshot()?.source_policy;
        self.analyze_complete_inner(prepared, routing, range, generation, policy, true)
    }

    fn compute_layer_b1_digest(
        &self,
        source_sha256: &str,
        routing: &RegisterRouting,
        frozen_unidic: Option<&(String, String)>,
        frozen_ginza: Option<&(String, String, String)>,
        live_ginza_digest: &str,
    ) -> String {
        let cwj_id = self.cwj_identity.get_or_init(|| {
            stable_resource_identity(
                &self.paths.cwj,
                Some(UniDicProvider::expected_sha256(Register::Cwj)),
            )
        });
        let csj_id = self.csj_identity.get_or_init(|| {
            stable_resource_identity(
                &self.paths.csj,
                Some(UniDicProvider::expected_sha256(Register::Csj)),
            )
        });
        let mut h = FastHasher128::new();
        h.update_str(LAYER_B1_SCHEMA_VERSION);
        h.update_str(readux_nlp::phrase::SCHEMA);
        h.update_u64(readux_nlp::phrase::ALGORITHM_REVISION as u64);
        h.update_str(&readux_nlp::lexicon::l7_lexicon_digest());
        h.update_str(morphology_config_digest());
        h.update_str(source_sha256);
        h.update_usize(routing.runs.len());
        for run in &routing.runs {
            h.update_usize(run.char_range[0]);
            h.update_usize(run.char_range[1]);
            h.update_str(run.selected.name());
        }
        if let Some((cwj, csj)) = frozen_unidic {
            h.update_u64(1);
            h.update_str(cwj);
            h.update_str(csj);
        } else {
            h.update_u64(0);
            h.update_str(cwj_id);
            h.update_str(csj_id);
        }
        if let Some((model, res_digest, _)) = frozen_ginza {
            h.update_u64(1);
            h.update_str(model);
            h.update_str(res_digest);
        } else {
            h.update_u64(0);
            h.update_str(live_ginza_digest);
        }
        h.finish_hex()
    }

    fn layer_b1_digest(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        policy: SourcePolicy,
        settings: &crate::providers::ProviderSettings,
    ) -> Result<String, String> {
        let live_ginza = self.live_ginza_digest(settings)?;
        let r_digest = routing_digest(routing)?;
        let frozen_unidic = if policy != SourcePolicy::LiveOnly {
            let hit = self
                .frozen
                .unidic_identity(&prepared.mapping.text_sha256, &r_digest)?;
            if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                return Err("冻结 UniDic 产物缺失".into());
            }
            hit
        } else {
            None
        };
        let frozen_ginza = if policy != SourcePolicy::LiveOnly {
            let hit = self.frozen.external_identity(
                &prepared.mapping.text_sha256,
                "ginza",
                &settings.preferred_models,
            )?;
            if hit.is_none() && policy == SourcePolicy::FrozenOnly {
                return Err("冻结 GiNZA 产物缺失".into());
            }
            hit
        } else {
            None
        };
        Ok(self.compute_layer_b1_digest(
            &prepared.mapping.source_sha256,
            routing,
            frozen_unidic.as_ref(),
            frozen_ginza.as_ref(),
            &live_ginza,
        ))
    }

    /// 标注与审计专用快速入口：优先复用 `layer_b1_units`（L1–L7 基座），仅重跑最新 L9 与消歧裁决。
    /// 当 L4/L7 未变化时，修改 L9 规则、词表或分支配置后可直接命中 B1，免除 L4/L7 与 `formation` 重算。
    pub fn analyze_l9_for_annotation(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        generation: u64,
        bypass_layer_b1: bool,
    ) -> Result<AnnotationL9Output, String> {
        let settings = self.settings_snapshot()?;
        let policy = settings.source_policy;
        let b1_key = self.layer_b1_digest(prepared, routing, policy, &settings)?;

        let (base, hit_layer_b1) = if !bypass_layer_b1 {
            if let Some(cached) = self.cache_v2.get_layer_b1(&b1_key) {
                (cached, true)
            } else {
                let built = self.compute_layer_b1_base(prepared, routing, generation, policy, &settings)?;
                self.cache_v2.put_layer_b1_async(b1_key, &built);
                (built, false)
            }
        } else {
            let built = self.compute_layer_b1_base(prepared, routing, generation, policy, &settings)?;
            self.cache_v2.put_layer_b1_async(b1_key, &built);
            (built, false)
        };

        let mut execution = self.system1.start(
            &self.frozen,
            &prepared.mapping.text_sha256,
            policy == SourcePolicy::LiveOnly,
            settings.auto_freeze_sources,
        );
        let (construction, disambiguation) =
            run_l9_disambiguation_only(&base, &mut execution);
        let _ = execution.finish();
        let sentence_starts = base
            .phrase
            .logical_sentences
            .iter()
            .map(|s| s.char_range[0])
            .collect();
        Ok(AnnotationL9Output {
            text: base.text,
            sentence_starts,
            construction,
            disambiguation,
            has_external_sources: base.has_external_sources,
            hit_layer_b1,
        })
    }

    fn compute_layer_b1_base(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        generation: u64,
        policy: SourcePolicy,
        settings: &crate::providers::ProviderSettings,
    ) -> Result<readux_nlp::unify::LayerB1Base, String> {
        let (source, _) = self.resolve_unidic_source(
            prepared,
            routing,
            policy,
            settings.auto_freeze_sources,
        )?;
        let (sources, _, ginza_frozen) = self.resolve_external_sources(
            &prepared.text,
            &prepared.mapping.text_sha256,
            prepared.text.chars().count(),
            generation,
            policy,
            settings.auto_freeze_sources,
            &settings.preferred_models,
        )?;
        if !ginza_frozen {
            for artifact in &sources {
                artifact.validate_lightweight(prepared.text.chars().count())?;
            }
        }
        let mut execution = self.system1.start(
            &self.frozen,
            &prepared.mapping.text_sha256,
            policy == SourcePolicy::LiveOnly,
            settings.auto_freeze_sources,
        );
        let base = readux_nlp::unify::build_layer_b1(prepared, &source, &sources, &mut execution)?;
        let _ = execution.finish();
        Ok(base)
    }

    /// 仅执行语言分析与消歧点生成（跳过 Layer C 词典目标构建与缓存写盘），供标注提取与批量刷新使用。
    /// 当 `bypass_layer_b_cache` 为 `false` 时，优先复用内存或 `cache-v2` Layer B 缓存。
    pub fn analyze_language_for_annotation(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        _range: [usize; 2],
        generation: u64,
        bypass_layer_b_cache: bool,
    ) -> Result<Arc<UnifiedDocument>, String> {
        let started = Instant::now();
        let settings = self.settings_snapshot()?;
        let policy = settings.source_policy;
        if !bypass_layer_b_cache {
            let b_key = self.layer_b_digest(prepared, &routing, policy)?;
            if let Some(unit) = self.linguistic_units_mem.lock().unwrap().get(&b_key) {
                return Ok(unit.document.clone());
            }
            if let Some((layer_b_doc, _)) = self.read_layer_b_cache(&b_key, prepared) {
                return Ok(Arc::new(layer_b_doc));
            }
            if let Ok(b1_key) = self.layer_b1_digest(prepared, &routing, policy, &settings) {
                if let Some(b1) = self.cache_v2.get_layer_b1(&b1_key) {
                    let (mut value, _, _, _, _) = self.compute_language_document_from_b1(
                        prepared, routing.clone(), generation, policy, &settings, &b1,
                    )?;
                    value.stage_timings.push(StageTiming::new("language", started));
                    value.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    return Ok(Arc::new(value));
                }
            }
        }
        let (mut value, b1, _, _, _, _) =
            self.compute_language_document_with_b1(prepared, routing.clone(), generation, policy, &settings)?;
        if let Ok(b1_key) = self.layer_b1_digest(prepared, &routing, policy, &settings) {
            self.cache_v2.put_layer_b1_async(b1_key, &b1);
        }
        value.stage_timings.push(StageTiming::new("language", started));
        value.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(Arc::new(value))
    }

    fn resolve_sources_for_document(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        generation: u64,
        policy: SourcePolicy,
        settings: &crate::providers::ProviderSettings,
    ) -> Result<
        (
            SourceAnalysis,
            Vec<SourceArtifact>,
            Vec<Value>,
            bool,
            bool,
            StageTiming,
            StageTiming,
        ),
        String,
    > {
        let unidic_started = Instant::now();
        let (source, unidic_frozen) = self.resolve_unidic_source(
            prepared,
            routing,
            policy,
            settings.auto_freeze_sources,
        )?;
        let unidic_timing = StageTiming::new(
            if unidic_frozen {
                "unidic.frozen"
            } else {
                "unidic"
            },
            unidic_started,
        );
        let ginza_started = Instant::now();
        let (sources, diagnostics, ginza_frozen) = self.resolve_external_sources(
            &prepared.text,
            &prepared.mapping.text_sha256,
            prepared.text.chars().count(),
            generation,
            policy,
            settings.auto_freeze_sources,
            &settings.preferred_models,
        )?;
        let ginza_timing = StageTiming::new(
            if ginza_frozen {
                "ginza.frozen"
            } else {
                "ginza"
            },
            ginza_started,
        );
        if !ginza_frozen {
            for artifact in &sources {
                artifact.validate_lightweight(prepared.text.chars().count())?;
            }
        }
        Ok((
            source,
            sources,
            diagnostics,
            unidic_frozen,
            ginza_frozen,
            unidic_timing,
            ginza_timing,
        ))
    }

    fn compute_language_document_with_b1(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        generation: u64,
        policy: SourcePolicy,
        settings: &crate::providers::ProviderSettings,
    ) -> Result<
        (
            UnifiedDocument,
            readux_nlp::unify::LayerB1Base,
            Vec<Value>,
            bool,
            bool,
            bool,
        ),
        String,
    > {
        let (source, sources, diagnostics, unidic_frozen, ginza_frozen, unidic_timing, ginza_timing) =
            self.resolve_sources_for_document(prepared, &routing, generation, policy, settings)?;
        let unify_started = Instant::now();
        let mut execution = self.system1.start(
            &self.frozen,
            &prepared.mapping.text_sha256,
            policy == SourcePolicy::LiveOnly,
            settings.auto_freeze_sources,
        );
        let (mut value, b1) =
            unify_with_engine_and_b1(prepared, source, routing, &sources, &mut execution)?;
        let decisions_frozen = execution.finish();
        let unify_timing = StageTiming::new("unify", unify_started);
        value.stage_timings = vec![unidic_timing, ginza_timing, unify_timing];
        Ok((
            value,
            b1,
            diagnostics,
            unidic_frozen,
            ginza_frozen,
            decisions_frozen,
        ))
    }

    fn compute_language_document_from_b1(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        generation: u64,
        policy: SourcePolicy,
        settings: &crate::providers::ProviderSettings,
        b1: &readux_nlp::unify::LayerB1Base,
    ) -> Result<(UnifiedDocument, Vec<Value>, bool, bool, bool), String> {
        let (source, sources, diagnostics, unidic_frozen, ginza_frozen, unidic_timing, ginza_timing) =
            self.resolve_sources_for_document(prepared, &routing, generation, policy, settings)?;
        let b1_started = Instant::now();
        let mut execution = self.system1.start(
            &self.frozen,
            &prepared.mapping.text_sha256,
            policy == SourcePolicy::LiveOnly,
            settings.auto_freeze_sources,
        );
        let mut value =
            unify_from_b1(prepared, source, routing.clone(), &sources, b1, &mut execution)?;
        let decisions_frozen = execution.finish();
        let b1_timing = StageTiming::new("b1_reuse", b1_started);
        value.stage_timings = vec![unidic_timing, ginza_timing, b1_timing];
        Ok((
            value,
            diagnostics,
            unidic_frozen,
            ginza_frozen,
            decisions_frozen,
        ))
    }

    fn analyze_complete_inner(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        range: [usize; 2],
        generation: u64,
        policy: SourcePolicy,
        bypass_layer_b_cache: bool,
    ) -> Result<
        (
            Arc<UnifiedDocument>,
            Arc<IndexedLookupTargetGroup>,
            Vec<Value>,
            bool,
            bool,
        ),
        String,
    > {
        let started = Instant::now();
        let settings = self.settings_snapshot()?;
        let timing_enabled = settings.analysis_timing_enabled;
        let b_key = self.layer_b_digest(prepared, &routing, policy)?;
        if !bypass_layer_b_cache {
            if let Some(unit) = self.linguistic_units_mem.lock().unwrap().get(&b_key) {
                let (metas, _) = self.dict_meta_snapshot();
                let group = resolve_skeleton(&unit.skeleton, range, &metas)?;
                let lookup = Arc::new(IndexedLookupTargetGroup::new(group));
                let providers = cached_provider_diagnostics(&unit.document);
                return Ok((
                    self.document_for_timing(unit.document.clone(), timing_enabled),
                    lookup,
                    providers,
                    timing_enabled,
                    true,
                ));
            }
            if let Some((layer_b_doc, skeleton)) = self.read_layer_b_cache(&b_key, prepared) {
                let document = Arc::new(layer_b_doc);
                let skeleton = Arc::new(skeleton);
                let est_bytes = estimate_document_bytes(&document) + skeleton.estimated_bytes();
                self.linguistic_units_mem.lock().unwrap().insert_sized(
                    b_key,
                    Arc::new(CachedLayerBUnit {
                        document: document.clone(),
                        skeleton: skeleton.clone(),
                    }),
                    est_bytes,
                );
                let (metas, _) = self.dict_meta_snapshot();
                let group = resolve_skeleton(&skeleton, range, &metas)?;
                let lookup = Arc::new(IndexedLookupTargetGroup::new(group));
                let providers = cached_provider_diagnostics(&document);
                return Ok((
                    self.document_for_timing(document, timing_enabled),
                    lookup,
                    providers,
                    timing_enabled,
                    true,
                ));
            }
        }

        let cached_b1 = if !bypass_layer_b_cache {
            self.layer_b1_digest(prepared, &routing, policy, &settings)
                .ok()
                .and_then(|k| self.cache_v2.get_layer_b1(&k))
        } else {
            None
        };
        let (mut value, diagnostics, unidic_frozen, ginza_frozen, decisions_frozen) =
            if let Some(b1) = cached_b1 {
                self.compute_language_document_from_b1(
                    prepared, routing, generation, policy, &settings, &b1,
                )?
            } else {
                let (doc, b1, diagnostics, unidic_frozen, ginza_frozen, decisions_frozen) = self
                    .compute_language_document_with_b1(
                        prepared, routing, generation, policy, &settings,
                    )?;
                if let Ok(b1_key) = self.layer_b1_digest(prepared, &doc.routing, policy, &settings) {
                    self.cache_v2.put_layer_b1_async(b1_key, &b1);
                }
                (
                    doc,
                    diagnostics,
                    unidic_frozen,
                    ginza_frozen,
                    decisions_frozen,
                )
            };
        let lookup_started = Instant::now();
        let skeleton = Arc::new(build_lookup_skeleton(&value.pre_l9_view())?);
        let (metas, _) = self.dict_meta_snapshot();
        let lookup = Arc::new(IndexedLookupTargetGroup::new(resolve_skeleton(
            &skeleton, range, &metas,
        )?));
        let lookup_timing = StageTiming::new("lookup", lookup_started);
        value.stage_timings.push(lookup_timing);
        value.stage_timings.push(StageTiming::new("complete", started));
        value.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let est_bytes = estimate_document_bytes(&value) + skeleton.estimated_bytes();
        let document = Arc::new(value);
        // 若本轮实时来源在分析过程中自动冻结入库，则同步刷新 Layer B 缓存键。
        let store_b_key = if settings.auto_freeze_sources
            && policy != SourcePolicy::LiveOnly
            && (!unidic_frozen || !ginza_frozen || decisions_frozen)
        {
            self.layer_b_digest(prepared, &document.routing, policy)
                .unwrap_or(b_key)
        } else {
            b_key
        };
        self.linguistic_units_mem.lock().unwrap().insert_sized(
            store_b_key.clone(),
            Arc::new(CachedLayerBUnit {
                document: document.clone(),
                skeleton: skeleton.clone(),
            }),
            est_bytes,
        );
        self.cache_v2
            .put_layer_b_async(store_b_key, &document, &skeleton);
        Ok((
            self.document_for_timing(document, timing_enabled),
            lookup,
            diagnostics,
            timing_enabled,
            false,
        ))
    }

    /// 直接消费云端流式/在线缓存已验证的 `SourceArtifact` 执行本地多核后处理（UniDic + Unify + Lookup），
    /// 供 Phase 5 流式管线与 25,000 tok/s 端到端压测使用。
    pub fn analyze_with_streamed_artifact(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        range: [usize; 2],
        artifact: Arc<SourceArtifact>,
    ) -> Result<(Arc<UnifiedDocument>, Arc<IndexedLookupTargetGroup>), String> {
        let started = Instant::now();
        let unidic_started = Instant::now();
        let source = self.analyze_source(prepared, &routing)?;
        let unidic_timing = StageTiming::new("unidic", unidic_started);
        let unify_started = Instant::now();
        let sources = vec![(*artifact).clone()];
        let settings = self.settings_snapshot()?;
        let mut execution = self.system1.start(&self.frozen, &prepared.mapping.text_sha256,
            settings.source_policy == SourcePolicy::LiveOnly, settings.auto_freeze_sources);
        let mut value = unify_with_engine(prepared, source, routing, &sources, &mut execution)?;
        execution.finish();
        let unify_timing = StageTiming::new("unify", unify_started);
        let lookup_started = Instant::now();
        let lookup = self.lookup_targets_group_for(&value, range, "background")?;
        let lookup_timing = StageTiming::new("lookup", lookup_started);
        value.stage_timings = vec![
            unidic_timing,
            unify_timing,
            lookup_timing,
            StageTiming::new("complete", started),
        ];
        value.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Arc::new(value), lookup))
    }

    fn read_layer_b_cache(
        &self,
        b_key: &str,
        prepared: &PreparedText,
    ) -> Option<(UnifiedDocument, UnitLookupSkeleton)> {
        let (doc, skeleton) = self.cache_v2.get_layer_b(b_key)?;
        if doc.schema != readux_nlp::model::SCHEMA
            || doc.phrase.schema != readux_nlp::phrase::SCHEMA
            || doc.construction.schema != construction::SCHEMA
            || doc.text.len() != prepared.text.len()
            || doc.external_sources.is_empty()
            || skeleton.schema != crate::dictionary::targets::LOOKUP_SKELETON_SCHEMA
        {
            return None;
        }
        Some((doc, skeleton))
    }

    fn document_for_timing(
        &self,
        document: Arc<UnifiedDocument>,
        enabled: bool,
    ) -> Arc<UnifiedDocument> {
        if enabled {
            return document;
        }
        let mut value = (*document).clone();
        value.stage_timings.clear();
        value.elapsed_ms = 0.0;
        Arc::new(value)
    }

    pub fn enrich(
        &self,
        document: &UnifiedDocument,
        generation: u64,
    ) -> Result<(Arc<UnifiedDocument>, Vec<Value>), String> {
        let mut stage_timings = document.stage_timings.clone();
        let external_started = Instant::now();
        let settings = self
            .settings_snapshot()
            .unwrap_or_else(|_| self.paths.provider_defaults.clone());
        let (sources, diagnostics) = if settings.source_policy != SourcePolicy::LiveOnly {
            if let Some(artifact) = self.frozen.get_external_by_digest(
                &document.preparation.text_sha256,
                document.characters,
                "ginza",
                &settings.preferred_models,
            )? {
                let diagnostic = json!({
                    "id": artifact.provider.id,
                    "status": "ready",
                    "frozen": true,
                    "model": artifact.provider.model,
                    "resource_digest": artifact.provider.resource_digest,
                    "cache_hit": true,
                });
                (vec![artifact], vec![diagnostic])
            } else if settings.source_policy == SourcePolicy::FrozenOnly {
                (
                    Vec::new(),
                    vec![json!({"id": "ginza", "status": "failed", "error": "冻结 GiNZA 来源产物缺失（frozen_only 模式）"})],
                )
            } else {
                let (sources, diagnostics) = self.external.analyze_with_digest(
                    &document.text,
                    Some(&document.preparation.text_sha256),
                    generation,
                );
                if settings.auto_freeze_sources {
                    for artifact in &sources {
                        let _ = self.frozen.put_external(artifact, None);
                    }
                }
                (sources, diagnostics)
            }
        } else {
            let (sources, diagnostics) = self.external.analyze_with_digest(
                &document.text,
                Some(&document.preparation.text_sha256),
                generation,
            );
            if settings.auto_freeze_sources {
                for artifact in &sources {
                    let _ = self.frozen.put_external(artifact, None);
                }
            }
            (sources, diagnostics)
        };
        stage_timings.push(StageTiming::new("enrich.external", external_started));
        let unify_started = Instant::now();
        let prepared = PreparedText {
            text: document.text.clone(),
            annotations: document.author_ruby.clone(),
            mapping: document.preparation.clone(),
        };
        for artifact in &sources { artifact.validate_lightweight(prepared.text.chars().count())?; }
        let mut execution = self.system1.start(&self.frozen, &prepared.mapping.text_sha256,
            settings.source_policy == SourcePolicy::LiveOnly, settings.auto_freeze_sources);
        let mut updated = unify_with_engine(
            &prepared,
            document.source.clone(),
            document.routing.clone(),
            &sources,
            &mut execution,
        )?;
        execution.finish();
        updated.ruby_validations = document.ruby_validations.clone();
        let grammar_overlay = readux_nlp::grammar::GrammarArtifact {
            schema: readux_nlp::grammar::SCHEMA.into(),
            occurrences: document
                .grammar
                .occurrences
                .iter()
                .filter(|item| {
                    !matches!(
                        item.provider.as_str(),
                        "unidic" | "compiled-grammar-catalog" | "user-rule"
                    )
                })
                .cloned()
                .collect(),
        };
        let expression_overlay = readux_nlp::expression::ExpressionArtifact {
            schema: readux_nlp::expression::SCHEMA.into(),
            occurrences: document
                .expression
                .occurrences
                .iter()
                .filter(|item| {
                    !matches!(
                        item.provider.as_str(),
                        "builtin-expression-catalog" | "user-rule"
                    )
                })
                .cloned()
                .collect(),
        };
        updated.grammar = readux_nlp::grammar::merge(updated.grammar, grammar_overlay);
        updated.expression = readux_nlp::expression::merge(updated.expression, expression_overlay);
        stage_timings.push(StageTiming::new("enrich.unify", unify_started));
        updated.stage_timings = stage_timings;
        updated.elapsed_ms = document.elapsed_ms;
        let updated = Arc::new(updated);
        self.remember(updated.clone());
        Ok((updated, diagnostics))
    }

    pub fn refresh_language(
        &self,
        document: &UnifiedDocument,
    ) -> Result<Arc<UnifiedDocument>, String> {
        let updated = Arc::new(document.clone());
        self.remember(updated.clone());
        Ok(updated)
    }

    pub fn save_rule(&self, rule: readux_nlp::rules::Rule) -> Result<RuleSnapshot, String> {
        self.rules.save(rule)
    }
    pub fn set_rule_enabled(&self, id: &str, enabled: bool) -> Result<RuleSnapshot, String> {
        self.rules.set_enabled(id, enabled)
    }
    pub fn delete_rule(&self, id: &str) -> Result<RuleSnapshot, String> {
        self.rules.delete(id)
    }

    pub fn query(
        &self,
        analysis_id: Option<String>,
        token: Option<&MorphemeToken>,
        forms: &[QueryForm],
        selected_form: Option<&str>,
    ) -> Result<Value, String> {
        self.with_dictionary("query", "foreground", |dictionary, event| {
            let result = output::query(dictionary, analysis_id, token, forms, selected_form);
            if let Some(timing) = &result.timing {
                event.sqlite_ms = timing.sqlite_ms as f64;
                event.database_ms = timing.service_ms as f64;
            }
            serde_json::to_value(result).map_err(|error| error.to_string())
        })
    }

    pub fn lookup_targets(
        &self,
        document: &UnifiedDocument,
        range: [usize; 2],
    ) -> Result<Value, String> {
        let group = self.lookup_targets_group_for(document, range, "foreground")?;
        serde_json::to_value(&group.group).map_err(|error| error.to_string())
    }

    pub fn lookup_targets_for(
        &self,
        document: &UnifiedDocument,
        range: [usize; 2],
        actor: &str,
    ) -> Result<Value, String> {
        let group = self.lookup_targets_group_for(document, range, actor)?;
        serde_json::to_value(&group.group).map_err(|error| error.to_string())
    }

    pub fn lookup_targets_group_for(
        &self,
        document: &UnifiedDocument,
        range: [usize; 2],
        _actor: &str,
    ) -> Result<Arc<IndexedLookupTargetGroup>, String> {
        let skeleton = build_lookup_skeleton(&document.pre_l9_view())?;
        let (metas, _) = self.dict_meta_snapshot();
        let group = resolve_skeleton(&skeleton, range, &metas)?;
        Ok(Arc::new(IndexedLookupTargetGroup::new(group)))
    }

    pub fn lookup_report(&self, document: &UnifiedDocument) -> Result<Value, String> {
        self.with_dictionary("lookup_report", "diagnostic", |dictionary, event| {
            let build_started = Instant::now();
            let (group, timing) = crate::dictionary::targets::build_profiled_with_options(
                dictionary,
                &document.pre_l9_view(),
                [0, document.characters],
                &[],
                true,
            )?;
            event.target_build_ms = build_started.elapsed().as_secs_f64() * 1000.0;
            event.database_ms = timing.database_ms;
            crate::dictionary::targets::report(dictionary, &group)
        })
    }

    pub fn query_target(
        &self,
        document: &UnifiedDocument,
        target_id: &str,
        selected_form: Option<&str>,
    ) -> Result<Value, String> {
        let group =
            self.lookup_targets_group_for(document, [0, document.characters], "foreground")?;
        self.query_indexed_group(&group, target_id, selected_form)
    }

    /// Stage 3 无状态矩阵查词：不触碰 `DocumentSession` 锁或滑窗状态。
    pub fn query_target_spec(
        &self,
        spec: &LookupQuerySpec,
        selected_form: Option<&str>,
        dictionary_order: &[String],
    ) -> Result<Value, String> {
        let mut q_hasher = FastHasher128::new();
        let _ = serde_json::to_writer(&mut q_hasher, spec);
        q_hasher.update_str(selected_form.unwrap_or(""));
        q_hasher.update_usize(dictionary_order.len());
        for d in dictionary_order {
            q_hasher.update_str(d);
        }
        let cache_key = format!("query-spec:{}", q_hasher.finish_hex());
        if let Some(value) = self.query_cache.lock().unwrap().get(&cache_key) {
            return Ok(value.as_ref().clone());
        }
        let result = self.with_dictionary("query_target_spec", "foreground", |dictionary, event| {
            let result = crate::dictionary::targets::query_spec(
                dictionary,
                spec,
                selected_form,
                dictionary_order,
            );
            if let Some(timing) = &result.timing {
                event.sqlite_ms = timing.sqlite_ms as f64;
                event.database_ms = timing.service_ms as f64;
            }
            serde_json::to_value(result).map_err(|error| error.to_string())
        })?;
        self.query_cache
            .lock()
            .unwrap()
            .insert_sized(cache_key, Arc::new(result.clone()), 16 * 1024);
        Ok(result)
    }

    pub fn query_indexed_group(
        &self,
        group: &IndexedLookupTargetGroup,
        target_id: &str,
        selected_form: Option<&str>,
    ) -> Result<Value, String> {
        let target = group.find_target(target_id).ok_or("查词目标引用无效")?;
        if let Some(request) = target.matrix_request.as_ref() {
            let spec = LookupQuerySpec {
                observed_form: request.observed_form.clone(),
                lookup_forms: request.lookup_forms.clone(),
                pos: request.pos_constraints.clone(),
            };
            return self.query_target_spec(&spec, selected_form, &request.dictionary_order);
        }
        if !target.queryable {
            return Err("该目标没有词条矩阵".into());
        }
        let spec = LookupQuerySpec {
            observed_form: target.surface.clone(),
            lookup_forms: target.lookup_forms.clone(),
            pos: target.pos.clone(),
        };
        self.query_target_spec(&spec, selected_form, &[])
    }

    pub fn query_group(
        &self,
        group: Value,
        target_id: &str,
        selected_form: Option<&str>,
    ) -> Result<Value, String> {
        let group: LookupTargetGroup =
            serde_json::from_value(group).map_err(|error| error.to_string())?;
        let indexed = IndexedLookupTargetGroup::new(group);
        self.query_indexed_group(&indexed, target_id, selected_form)
    }

    pub fn query_entry(&self, entry_key: &str) -> Result<Value, String> {
        self.with_dictionary("query_entry", "foreground", |dictionary, _| {
            serde_json::to_value(dictionary.load_entry(entry_key)?)
                .map_err(|error| error.to_string())
        })
    }

    pub fn performance_snapshot(&self, clear: bool) -> PerformanceSnapshot {
        self.performance.snapshot(clear)
    }

    fn with_dictionary<T, F>(&self, operation: &str, actor: &str, action: F) -> Result<T, String>
    where
        F: FnOnce(&DictionaryEngine, &mut PerformanceEvent) -> Result<T, String>,
    {
        let started = Instant::now();
        let mut event = PerformanceEvent::new(operation, actor);
        let (dictionary, pool_wait_ms, prepare_ms) = self.dictionary.checkout(actor)?;
        event.dictionary_lock_wait_ms = pool_wait_ms;
        event.dictionary_pool_wait_ms = pool_wait_ms;
        event.dictionary_prepare_ms = prepare_ms;
        let resource_acquired = Instant::now();
        let result = action(&dictionary, &mut event);
        event.dictionary_lock_hold_ms = resource_acquired.elapsed().as_secs_f64() * 1000.0;
        self.dictionary.release(dictionary, actor);
        event.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        event.execution_ms = (event.elapsed_ms - event.dictionary_lock_wait_ms).max(0.0);
        if result.is_err() {
            event.status = "error".into();
        }
        self.performance.record(event);
        result
    }
}

fn cached_provider_diagnostics(document: &UnifiedDocument) -> Vec<Value> {
    document
        .external_sources
        .iter()
        .map(|source| {
            json!({
                "id": source.provider.id,
                "status": "ready",
                "cache_hit": true,
                "model": source.provider.model,
            })
        })
        .collect()
}

fn stable_resource_identity(path: &Path, expected_sha256: Option<&str>) -> String {
    let size = fs::metadata(path).ok().map(|m| m.len()).unwrap_or(0);
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    format!("{name}:{size}:{}", expected_sha256.unwrap_or(""))
}

#[cfg(debug_assertions)]
fn debug_exe_fingerprint() -> (u64, u64) {
    static FP: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
    *FP.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| fs::metadata(p).ok())
            .map(|meta| {
                let nanos = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                (nanos, meta.len())
            })
            .unwrap_or((0, 0))
    })
}

fn append_resource_identity(h: &mut FastHasher128, path: &Path) {
    h.update_str(&path.to_string_lossy());
    if let Ok(meta) = fs::metadata(path) {
        h.update_u64(meta.len());
        let nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|time| time.as_nanos() as u64)
            .unwrap_or(0);
        h.update_u64(nanos);
    } else {
        h.update_u64(0);
        h.update_u64(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use readux_nlp::{
        prepare::prepare_text,
        routing::{route_text, RegisterPolicy},
    };

    #[test]
    fn analyze_complete_reuses_layer_b1_when_layer_b_cache_misses() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let tmp = std::env::temp_dir().join(format!(
            "readux_b1_reuse_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut paths = ResourcePaths::development(&root);
        paths.provider_config = tmp.join("providers.local.json");
        paths.frozen_store = tmp.join("frozen-sources.sqlite");
        paths.extra_frozen_stores.clear();
        if !paths.provider_defaults.ginza.python.is_file() {
            return;
        }

        let engine = AnalysisEngine::new(paths);
        let text = "友達と相談した。瀟洒とした建物が並んでいる。";
        let prepared = prepare_text(text);
        let routing = route_text(&prepared.text, RegisterPolicy::Cwj);
        let range = [0, prepared.text.chars().count()];

        // 1. 首次运行写入完整 Layer B1 / Layer B2 / Layer C
        let (doc1, _, _, _, cached1) = engine
            .analyze_complete(&prepared, routing.clone(), range, 0)
            .unwrap();
        assert!(!cached1);
        assert!(
            doc1.stage_timings.iter().any(|s| s.stage == "unify"),
            "首次分析应走完整 unify：{:?}",
            doc1.stage_timings
        );

        // 等待异步 cache-v2 落盘 B1 后，清除内存单元与数据库 Layer B2（模拟 L9 规则升级导致 B2 失效但 B1 仍命中）
        let settings = engine.settings_snapshot().unwrap();
        let b1_key = engine
            .layer_b1_digest(&prepared, &doc1.routing, settings.source_policy, &settings)
            .unwrap();
        for _ in 0..50 {
            if engine.cache_v2.get_layer_b1(&b1_key).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(engine.cache_v2.get_layer_b1(&b1_key).is_some(), "Layer B1 应已落盘");

        engine.linguistic_units_mem.lock().unwrap().clear();
        let cache_db = rusqlite::Connection::open(tmp.join("cache-v2.sqlite")).unwrap();
        cache_db.execute("DELETE FROM linguistic_units", []).unwrap();
        drop(cache_db);

        // 2. 再次执行阅读器主入口 analyze_complete：应命中 Layer B1 并产出 b1_reuse 阶段与等价分析结果
        let (doc2, _, _, _, cached2) = engine
            .analyze_complete(&prepared, routing, range, 0)
            .unwrap();
        assert!(!cached2);
        assert!(
            doc2.stage_timings.iter().any(|s| s.stage == "b1_reuse"),
            "B2 失效且 B1 命中时应复用 Layer B1：{:?}",
            doc2.stage_timings
        );
        assert_eq!(
            doc1.construction.relation_explanations.len(),
            doc2.construction.relation_explanations.len(),
            "B1 复用装配出的 L9 关系解释数应与全量路径一致"
        );
        assert_eq!(
            doc1.construction.suppressed_relations,
            doc2.construction.suppressed_relations,
            "B1 复用装配出的 L9 suppressed_relations 应与全量路径一致"
        );
        assert_eq!(doc1.bunsetsu.nodes.len(), doc2.bunsetsu.nodes.len());

        drop(engine);
        let _ = fs::remove_dir_all(&tmp);
    }
}
