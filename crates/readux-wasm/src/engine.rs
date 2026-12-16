//! ReadUX WASM 核心运行时引擎（纯 Rust，供 `wasm32` 与原生一致性/性能基准测试共用）。

use flate2::read::MultiGzDecoder;
use readux_core::{
    dictionary::{
        exact_index::ExactExistenceIndex,
        kdict::{
            KdictBlockReader, KdictEngine, LightweightTargetSource, MemoryBlockReader,
            MountedKdict,
        },
        model::{DictEntry, DictionaryLookup},
        target_source::DictionaryTargetSource,
        targets::{
            self, IndexedLookupTargetGroup, LookupTarget, LookupTargetGroup, MatrixRequest,
            PreparedTargetCandidates,
        },
    },
    document_plan::DocumentPlan,
    fingerprint::{self, ParagraphFingerprint},
    import::{
        self,
        epub::{self, ImportedEpub},
    },
    output::{self, QueryOutput},
    reader_markdown,
    session_projection::{project_session_document, project_wasm_lookup_group},
};
use readux_construction::{model::UnifiedDocument, unify};
use readux_nlp::{
    external::{text_digest, SourceArtifact},
    model::{
        FeatureField, ProviderMetadata, ProviderToken, QueryForm, Register, RegisterRouting,
        SourceAnalysis, SourceRun,
    },
    prepare::{prepare_text, PreparedText},
    routing::{route_text, RegisterPolicy},
    sources::UniDicProvider,
    syntax::SyntaxArtifact,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    io::{Cursor, Read},
    sync::{Arc, Mutex},
};

/// WASM Worker 内存中保留的完整 `IndexedLookupTargetGroup` 上限，避免长篇全书驻留过多内存。
const RETAINED_UNIT_LOOKUP_LIMIT: usize = 256;
/// WASM Worker 查词结果缓存上限，加速重复点词与表记往返切换。
const QUERY_CACHE_LIMIT: usize = 256;

const UNIDIC_FIELD_NAMES: [&str; 29] = [
    "pos1", "pos2", "pos3", "pos4", "cType", "cForm", "lForm", "lemma", "orth", "pron", "orthBase",
    "pronBase", "goshu", "iType", "iForm", "fType", "fForm", "iConType", "fConType", "type",
    "kana", "kanaBase", "form", "formBase", "aType", "aConType", "aModType", "lid", "lemma_id",
];

#[derive(Debug, Clone, Serialize)]
pub struct KdictMountInfo {
    pub bundle_id: String,
    pub source_name: String,
    pub display_name: String,
    pub canonical_count: usize,
    pub alias_count: usize,
    pub block_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParagraphFingerprintExport {
    pub para_index: usize,
    pub char_range: [usize; 2],
    pub norm_char_len: usize,
    pub para_sha256: String,
    /// 使用 16 位定长十六进制字符串导出 64-bit SimHash，避免 JS 浮点精度丢失。
    pub para_simhash_hex: String,
}

impl From<ParagraphFingerprint> for ParagraphFingerprintExport {
    fn from(fp: ParagraphFingerprint) -> Self {
        Self {
            para_index: fp.para_index,
            char_range: fp.char_range,
            norm_char_len: fp.norm_char_len,
            para_sha256: fp.para_sha256,
            para_simhash_hex: format!("{:016x}", fp.para_simhash),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UnitIdentityExport {
    pub unit_id: String,
    pub unit_index: usize,
    pub text_sha256: String,
    pub routing_digest: String,
}

#[derive(Debug, Serialize)]
pub struct OpenPlanBundle {
    pub plan_handle: String,
    pub plan: DocumentPlan,
    /// 已编译正文的 Unicode 字符总数（`plan.prepared.mapping.origins` 在跨线程导出时已清空以瘦身）。
    pub total_prepared_chars: usize,
    pub unit_identities: Vec<UnitIdentityExport>,
}

#[derive(Debug, Serialize)]
pub struct AnalyzedUnitBundle {
    pub document: UnifiedDocument,
    pub lookup: LookupTargetGroup,
    pub used_frozen_unidic: bool,
    pub used_frozen_external: bool,
    pub used_lightweight_unidic: bool,
    pub external_model: Option<String>,
}

/// 两阶段单元分析输出：热态下零往返直接返回 `Ready`，冷态缺词时仅返回缺失词清单给直连 Dict Worker。
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UnitAnalysisStep {
    Ready {
        bundle: AnalyzedUnitBundle,
    },
    NeedMeta {
        token: u64,
        missing_words: Vec<String>,
    },
}

struct PendingUnitAnalysis {
    plan_handle: String,
    document: UnifiedDocument,
    prepared_targets: PreparedTargetCandidates,
    used_frozen_unidic: bool,
    used_frozen_external: bool,
    used_lightweight_unidic: bool,
    external_model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FrozenUniDicEnvelope {
    #[serde(default)]
    schema: Option<String>,
    #[serde(default)]
    text_sha256: Option<String>,
    #[serde(default)]
    routing_digest: Option<String>,
    source: SourceAnalysis,
}

struct CompositeBlockReader {
    readers: HashMap<String, Arc<dyn KdictBlockReader>>,
}

impl KdictBlockReader for CompositeBlockReader {
    fn read_compressed_block(
        &self,
        bundle_id: &str,
        file_offset: u64,
        compressed_size: u32,
    ) -> Result<Vec<u8>, String> {
        let reader = self
            .readers
            .get(bundle_id)
            .ok_or_else(|| format!("未找到词典块读取器：{bundle_id}"))?;
        reader.read_compressed_block(bundle_id, file_offset, compressed_size)
    }
}

struct QueryCache {
    items: HashMap<String, DictionaryLookup>,
    order: VecDeque<String>,
}

impl QueryCache {
    fn new() -> Self {
        Self {
            items: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
    }
}

pub struct WasmCoreEngine {
    cwj: Option<UniDicProvider>,
    csj: Option<UniDicProvider>,
    mounted_dicts: Vec<(Arc<MountedKdict>, Arc<dyn KdictBlockReader>)>,
    dict_engine: KdictEngine,
    light_target_source: LightweightTargetSource,
    plans: HashMap<String, DocumentPlan>,
    unit_lookups: HashMap<(String, usize), IndexedLookupTargetGroup>,
    unit_lookup_order: VecDeque<(String, usize)>,
    pending_analyses: HashMap<u64, PendingUnitAnalysis>,
    pending_seq: u64,
    query_cache: Mutex<QueryCache>,
    plan_seq: u64,
}

impl Default for WasmCoreEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmCoreEngine {
    pub fn new() -> Self {
        let empty_reader = Arc::new(MemoryBlockReader::new());
        Self {
            cwj: None,
            csj: None,
            mounted_dicts: Vec::new(),
            dict_engine: KdictEngine::new(Vec::new(), empty_reader),
            light_target_source: LightweightTargetSource::new(),
            plans: HashMap::new(),
            unit_lookups: HashMap::new(),
            unit_lookup_order: VecDeque::new(),
            pending_analyses: HashMap::new(),
            pending_seq: 0,
            query_cache: Mutex::new(QueryCache::new()),
            plan_seq: 0,
        }
    }

    pub fn load_unidic_bytes(
        &mut self,
        register: Register,
        bytes: &[u8],
        verify_digest: bool,
    ) -> Result<ProviderMetadata, String> {
        let is_gzip = bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b;
        let provider = if is_gzip {
            UniDicProvider::open_from_reader(
                register,
                MultiGzDecoder::new(Cursor::new(bytes)),
                verify_digest,
            )?
        } else {
            UniDicProvider::open_from_reader(register, Cursor::new(bytes), verify_digest)?
        };
        let meta = provider.metadata().clone();
        match register {
            Register::Cwj => self.cwj = Some(provider),
            Register::Csj => self.csj = Some(provider),
        }
        Ok(meta)
    }

    pub fn unload_unidic(&mut self, register: Option<Register>) {
        match register {
            Some(Register::Cwj) => self.cwj = None,
            Some(Register::Csj) => self.csj = None,
            None => {
                self.cwj = None;
                self.csj = None;
            }
        }
    }

    pub fn has_unidic(&self, register: Register) -> bool {
        match register {
            Register::Cwj => self.cwj.is_some(),
            Register::Csj => self.csj.is_some(),
        }
    }

    pub fn mount_kdict_bytes(
        &mut self,
        bytes: Vec<u8>,
        display_name_override: Option<&str>,
    ) -> Result<KdictMountInfo, String> {
        let mounted = MountedKdict::from_bytes(&bytes, display_name_override)?;
        let reader = Arc::new(MemoryBlockReader::new());
        reader.insert(mounted.header.bundle_id.clone(), Arc::new(bytes));
        self.mount_kdict_with_reader(mounted, reader)
    }

    pub fn mount_kdict_with_reader(
        &mut self,
        mounted: MountedKdict,
        reader: Arc<dyn KdictBlockReader>,
    ) -> Result<KdictMountInfo, String> {
        self.mount_kdict_with_reader_opts(mounted, reader, false)
    }

    pub fn mount_kdict_with_reader_opts(
        &mut self,
        mounted: MountedKdict,
        reader: Arc<dyn KdictBlockReader>,
        defer_rebuild: bool,
    ) -> Result<KdictMountInfo, String> {
        let mounted = Arc::new(mounted);
        let info = KdictMountInfo {
            bundle_id: mounted.header.bundle_id.clone(),
            source_name: mounted.header.source_name.clone(),
            display_name: mounted.display_name.clone(),
            canonical_count: mounted.header.canonical_count,
            alias_count: mounted.header.alias_count,
            block_count: mounted.block_count(),
        };
        self.mounted_dicts
            .retain(|(existing, _)| existing.header.bundle_id != info.bundle_id);
        self.mounted_dicts.push((mounted, reader));
        if !defer_rebuild {
            self.rebuild_dict_engine(None);
        }
        Ok(info)
    }

    pub fn export_mounted_kdict_cache_bytes(
        &self,
        bundle_id: &str,
        source_signature: &str,
    ) -> Result<Vec<u8>, String> {
        let (mounted, _) = self
            .mounted_dicts
            .iter()
            .find(|(m, _)| m.header.bundle_id == bundle_id)
            .ok_or_else(|| format!("未找到已挂载词典：{bundle_id}"))?;
        mounted.to_index_cache_bytes(source_signature)
    }

    pub fn finalize_dict_mounts(&mut self) {
        self.rebuild_dict_engine(None);
    }

    /// 优先复用已持久化的 `ExactExistenceIndex` 侧车字节流（`RDXEX001`）完成联合初始化；
    /// 若签名失配或未提供则回退即时构建。返回值表示是否命中了预加载索引。
    pub fn finalize_dict_mounts_with_exact_index(
        &mut self,
        exact_index_bytes: Option<&[u8]>,
        expected_signature: Option<&str>,
    ) -> bool {
        let preloaded = match (exact_index_bytes, expected_signature) {
            (Some(bytes), Some(sig)) => ExactExistenceIndex::from_bytes(bytes, sig),
            _ => None,
        };
        let hit = preloaded.is_some();
        self.rebuild_dict_engine(preloaded);
        hit
    }

    pub fn export_exact_index_bytes(&self, signature: &str) -> Option<Vec<u8>> {
        self.dict_engine.export_exact_index_bytes(signature)
    }

    pub fn load_target_meta_warm_bytes(
        &self,
        bytes: &[u8],
        expected_signature: &str,
    ) -> Result<usize, String> {
        self.dict_engine
            .load_target_meta_warm_bytes(bytes, expected_signature)
    }

    pub fn export_target_meta_warm_bytes(
        &self,
        signature: &str,
        max_entries: Option<usize>,
    ) -> Result<Vec<u8>, String> {
        self.dict_engine
            .export_target_meta_warm_bytes(signature, max_entries)
    }

    pub fn dirty_target_meta_inserts(&self) -> usize {
        self.dict_engine.dirty_target_meta_inserts()
    }

    pub fn trim_dict_caches(&self, max_blocks: usize) {
        self.dict_engine.trim_block_cache(max_blocks);
    }

    pub fn resolve_target_meta_batch_bytes(&self, words: &[String]) -> Result<Vec<u8>, String> {
        self.dict_engine.resolve_target_meta_batch_bytes(words)
    }

    /// 配置分析 Worker 专用的轻量目标元数据后端（不挂载 `.kdict`，仅常驻 `ExactExistenceIndex` + `TargetMetaCache`）。
    pub fn configure_light_target_source(
        &mut self,
        dict_names: Vec<String>,
        exact_index_bytes: Option<&[u8]>,
        expected_signature: Option<&str>,
    ) -> Result<usize, String> {
        let idx = match (exact_index_bytes, expected_signature) {
            (Some(bytes), Some(sig)) if !bytes.is_empty() => ExactExistenceIndex::from_bytes(bytes, sig)
                .ok_or_else(|| "轻量 ExactExistenceIndex 解码失败或签名不匹配".to_string())
                .map(Some)?,
            _ => None,
        };
        let count = idx.as_ref().map_or(0, ExactExistenceIndex::entry_count);
        self.light_target_source.configure(dict_names, idx);
        self.pending_analyses.clear();
        Ok(count)
    }

    pub fn load_light_target_meta_warm_bytes(
        &self,
        bytes: &[u8],
        expected_signature: &str,
    ) -> Result<usize, String> {
        self.light_target_source
            .load_warm_bytes(bytes, expected_signature)
    }

    pub fn import_light_target_meta_batch_bytes(&self, bytes: &[u8]) -> Result<usize, String> {
        self.light_target_source.import_batch_bytes(bytes)
    }

    pub fn unmount_dict(&mut self, bundle_id: &str) -> Result<(), String> {
        self.mounted_dicts
            .retain(|(existing, _)| existing.header.bundle_id != bundle_id);
        self.rebuild_dict_engine(None);
        Ok(())
    }

    pub fn unmount_all_dicts(&mut self) -> Result<(), String> {
        self.mounted_dicts.clear();
        self.rebuild_dict_engine(None);
        Ok(())
    }

    fn rebuild_dict_engine(&mut self, preloaded_exact_index: Option<ExactExistenceIndex>) {
        let mut readers = HashMap::with_capacity(self.mounted_dicts.len());
        let mut dicts = Vec::with_capacity(self.mounted_dicts.len());
        for (mounted, reader) in &self.mounted_dicts {
            readers.insert(mounted.header.bundle_id.clone(), reader.clone());
            dicts.push(mounted.clone());
        }
        self.dict_engine = KdictEngine::new_with_exact_index(
            dicts,
            Arc::new(CompositeBlockReader { readers }),
            preloaded_exact_index,
        );
        self.unit_lookups.clear();
        self.unit_lookup_order.clear();
        self.pending_analyses.clear();
        if let Ok(mut c) = self.query_cache.lock() {
            c.clear();
        }
    }

    pub fn mounted_dict_names(&self) -> Vec<String> {
        if !self.mounted_dicts.is_empty() {
            self.dict_engine.names()
        } else if self.light_target_source.is_configured() {
            self.light_target_source.names()
        } else {
            Vec::new()
        }
    }

    pub fn import_book_bytes(
        &self,
        source_name: &str,
        bytes: &[u8],
    ) -> Result<ImportedEpub, String> {
        let fallback_title = source_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(source_name);
        import::import_book_from_bytes(source_name, fallback_title, bytes)
            .map(|(_, imported)| imported)
            .map_err(|e| e.to_string())
    }

    pub fn import_epub_bytes(
        &self,
        source_name: &str,
        bytes: &[u8],
    ) -> Result<ImportedEpub, String> {
        let fallback_title = source_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(source_name);
        epub::import_epub_from_reader(source_name, fallback_title, Cursor::new(bytes))
            .map_err(|e| e.to_string())
    }

    pub fn compile_analysis_text(&self, markdown: &str) -> String {
        reader_markdown::compile_analysis_text(markdown)
    }

    pub fn plan_document(
        &self,
        document_id: Option<String>,
        analysis_text: &str,
        policy: RegisterPolicy,
    ) -> DocumentPlan {
        DocumentPlan::new(document_id, analysis_text, policy)
    }

    /// 创建并缓存完整 `DocumentPlan`；向外导出瘦身版本（移除 `mapping.source_text`、`mapping.origins` 与 `removed`），
    /// 显著降低长篇打开时的跨线程 JSON 序列化与结构化克隆开销。
    pub fn open_plan(
        &mut self,
        document_id: Option<String>,
        analysis_text: &str,
        policy: RegisterPolicy,
    ) -> Result<OpenPlanBundle, String> {
        let plan = DocumentPlan::new(document_id, analysis_text, policy);
        let total_prepared_chars = plan.prepared.mapping.origins.len();
        let mut unit_identities = Vec::with_capacity(plan.units.len());
        for (idx, unit) in plan.units.iter().enumerate() {
            let (prepared, routing) = plan.unit_input(idx);
            unit_identities.push(UnitIdentityExport {
                unit_id: unit.id.clone(),
                unit_index: idx,
                text_sha256: prepared.mapping.text_sha256,
                routing_digest: routing_digest(&routing)?,
            });
        }
        self.plan_seq += 1;
        let plan_handle = format!("plan:{}:{}", self.plan_seq, plan.text_version);
        let mut slim_plan = plan.clone();
        slim_plan.prepared.mapping.source_text.clear();
        slim_plan.prepared.mapping.origins.clear();
        slim_plan.prepared.mapping.removed.clear();
        self.plans.insert(plan_handle.clone(), plan);
        Ok(OpenPlanBundle {
            plan_handle,
            plan: slim_plan,
            total_prepared_chars,
            unit_identities,
        })
    }

    pub fn close_plan(&mut self, plan_handle: &str) {
        self.plans.remove(plan_handle);
        self.clear_plan_lookups(plan_handle);
        self.pending_analyses
            .retain(|_, pending| pending.plan_handle != plan_handle);
    }

    pub fn clear_plan_lookups(&mut self, plan_handle: &str) {
        self.unit_lookups
            .retain(|(handle, _), _| handle != plan_handle);
        self.unit_lookup_order
            .retain(|(handle, _)| handle != plan_handle);
    }

    fn cache_unit_lookup(
        &mut self,
        plan_handle: &str,
        unit_index: usize,
        lookup: LookupTargetGroup,
    ) {
        let key = (plan_handle.to_string(), unit_index);
        if self.unit_lookups.contains_key(&key) {
            self.unit_lookup_order.retain(|existing| existing != &key);
        }
        self.unit_lookups
            .insert(key.clone(), IndexedLookupTargetGroup::new(lookup));
        self.unit_lookup_order.push_back(key);
        while self.unit_lookup_order.len() > RETAINED_UNIT_LOOKUP_LIMIT {
            if let Some(evicted) = self.unit_lookup_order.pop_front() {
                self.unit_lookups.remove(&evicted);
            }
        }
    }

    pub fn compute_paragraph_fingerprints(&self, text: &str) -> Vec<ParagraphFingerprintExport> {
        fingerprint::compute_paragraph_fingerprints(text)
            .into_iter()
            .map(ParagraphFingerprintExport::from)
            .collect()
    }

    fn analyze_source_local(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
    ) -> Result<SourceAnalysis, String> {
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
                Register::Cwj => self
                    .cwj
                    .as_ref()
                    .or(self.csj.as_ref())
                    .ok_or("尚未加载浏览器 UniDic CWJ 词法词典")?,
                Register::Csj => self
                    .csj
                    .as_ref()
                    .or(self.cwj.as_ref())
                    .ok_or("尚未加载浏览器 UniDic 词法词典")?,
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

    fn resolve_unit_document(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        frozen_unidic_bytes: Option<&[u8]>,
        fallback_unidic_json: Option<&str>,
        frozen_external_bytes: Option<&[u8]>,
    ) -> Result<(UnifiedDocument, bool, bool, bool, Option<String>), String> {
        let (source, used_frozen_unidic, used_lightweight_unidic) =
            if let Some(raw_unidic) = frozen_unidic_bytes {
                (
                    decode_frozen_unidic(raw_unidic, &prepared.mapping.text_sha256, &routing)?,
                    true,
                    false,
                )
            } else if self.has_unidic_for_routing(&routing) {
                (self.analyze_source_local(prepared, &routing)?, false, false)
            } else if let Some(raw_json) = fallback_unidic_json {
                (
                    decode_frozen_unidic(
                        raw_json.as_bytes(),
                        &prepared.mapping.text_sha256,
                        &routing,
                    )?,
                    true,
                    false,
                )
            } else {
                // 无冻结 UniDic 且未加载浏览器 UniDic 时，在 Rust 原生侧直接执行零阻塞轻量切分。
                (analyze_source_lightweight(&prepared.text), false, true)
            };

        let (document, used_frozen_external, external_model) =
            if let Some(ext_bytes) = frozen_external_bytes {
                let artifact = decode_external_artifact(ext_bytes, &prepared.text)?;
                let model = Some(artifact.provider.model.clone());
                // `decode_external_artifact` 已执行完整 `artifact.validate(&prepared.text)`，
                // 此处直接调用 `unify_with_verified_sources` 消除每单元重复校验。
                let doc =
                    unify::unify_with_verified_sources(prepared, source, routing, &[artifact])?;
                (doc, true, model)
            } else {
                let doc = unify::unify(prepared, source, routing)?;
                (doc, false, None)
            };

        Ok((
            document,
            used_frozen_unidic,
            used_frozen_external,
            used_lightweight_unidic,
            external_model,
        ))
    }

    fn run_unit_pipeline(
        &self,
        prepared: &PreparedText,
        routing: RegisterRouting,
        frozen_unidic_bytes: Option<&[u8]>,
        fallback_unidic_json: Option<&str>,
        frozen_external_bytes: Option<&[u8]>,
        anchor_range: Option<[usize; 2]>,
    ) -> Result<AnalyzedUnitBundle, String> {
        let (
            document,
            used_frozen_unidic,
            used_frozen_external,
            used_lightweight_unidic,
            external_model,
        ) = self.resolve_unit_document(
            prepared,
            routing,
            frozen_unidic_bytes,
            fallback_unidic_json,
            frozen_external_bytes,
        )?;

        let anchor = anchor_range.unwrap_or([0, document.characters]);
        let view = document.pre_l9_view();
        let (lookup, _) = if !self.mounted_dicts.is_empty() {
            targets::build_profiled(&self.dict_engine, &view, anchor, &[])?
        } else if self.light_target_source.is_configured() {
            targets::build_profiled(&self.light_target_source, &view, anchor, &[])?
        } else {
            targets::build_profiled(&self.dict_engine, &view, anchor, &[])?
        };

        Ok(AnalyzedUnitBundle {
            document,
            lookup,
            used_frozen_unidic,
            used_frozen_external,
            used_lightweight_unidic,
            external_model,
        })
    }

    fn has_unidic_for_routing(&self, _routing: &RegisterRouting) -> bool {
        self.cwj.is_some() || self.csj.is_some()
    }

    /// 两阶段单元分析入口（供 Analysis Worker 池使用）：
    /// - 若运行在轻量目标源模式且存在未缓存词典词形，暂存候选集并仅返回 `NeedMeta { token, missing_words }`；
    /// - 否则（热态 100% 命中或单 Worker 全挂载模式）单次调用直接完成并返回裁剪后的 `Ready { bundle }`。
    pub fn begin_plan_unit_analysis(
        &mut self,
        plan_handle: &str,
        unit_index: usize,
        frozen_unidic_bytes: Option<&[u8]>,
        frozen_external_bytes: Option<&[u8]>,
        fallback_unidic_json: Option<&str>,
    ) -> Result<UnitAnalysisStep, String> {
        let (prepared, routing, anchor) = {
            let plan = self
                .plans
                .get(plan_handle)
                .ok_or_else(|| format!("未找到已缓存文档规划：{plan_handle}"))?;
            let unit = plan
                .units
                .get(unit_index)
                .ok_or_else(|| format!("单元序号越界：{unit_index}"))?;
            let (prepared, routing) = plan.unit_input(unit_index);
            let anchor = [
                unit.anchor.char_range[0] - unit.context_range[0],
                unit.anchor.char_range[1] - unit.context_range[0],
            ];
            (prepared, routing, anchor)
        };
        let (
            document,
            used_frozen_unidic,
            used_frozen_external,
            used_lightweight_unidic,
            external_model,
        ) = self.resolve_unit_document(
            &prepared,
            routing,
            frozen_unidic_bytes,
            fallback_unidic_json,
            frozen_external_bytes,
        )?;

        let prepared_targets = targets::prepare_candidates(&document.pre_l9_view(), anchor)?;
        if self.mounted_dicts.is_empty() && self.light_target_source.is_configured() {
            let missing = self
                .light_target_source
                .find_missing_words(prepared_targets.words());
            if !missing.is_empty() {
                self.pending_seq = self.pending_seq.wrapping_add(1).max(1);
                let token = self.pending_seq;
                self.pending_analyses.insert(
                    token,
                    PendingUnitAnalysis {
                        plan_handle: plan_handle.to_string(),
                        document,
                        prepared_targets,
                        used_frozen_unidic,
                        used_frozen_external,
                        used_lightweight_unidic,
                        external_model,
                    },
                );
                return Ok(UnitAnalysisStep::NeedMeta {
                    token,
                    missing_words: missing,
                });
            }
            let (lookup, _) = prepared_targets.finish(
                &self.light_target_source,
                &document.pre_l9_view(),
                &[],
                false,
            )?;
            return Ok(UnitAnalysisStep::Ready {
                bundle: AnalyzedUnitBundle {
                    document: project_session_document(&document),
                    lookup: project_wasm_lookup_group(&lookup),
                    used_frozen_unidic,
                    used_frozen_external,
                    used_lightweight_unidic,
                    external_model,
                },
            });
        }

        let (lookup, _) =
            prepared_targets.finish(&self.dict_engine, &document.pre_l9_view(), &[], false)?;
        self.cache_unit_lookup(plan_handle, unit_index, lookup.clone());
        Ok(UnitAnalysisStep::Ready {
            bundle: AnalyzedUnitBundle {
                document: project_session_document(&document),
                lookup: project_wasm_lookup_group(&lookup),
                used_frozen_unidic,
                used_frozen_external,
                used_lightweight_unidic,
                external_model,
            },
        })
    }

    /// 注入从 Dict Worker 批量取回的 `TargetMetaEntry` 二进制批次并完成单元目标构建与投影。
    pub fn finish_plan_unit_analysis(
        &mut self,
        token: u64,
        meta_batch_bytes: Option<&[u8]>,
    ) -> Result<AnalyzedUnitBundle, String> {
        if let Some(bytes) = meta_batch_bytes {
            if !bytes.is_empty() {
                self.light_target_source.import_batch_bytes(bytes)?;
            }
        }
        let pending = self
            .pending_analyses
            .remove(&token)
            .ok_or_else(|| format!("未找到挂起的单元分析令牌：{token}"))?;
        let (lookup, _) = pending.prepared_targets.finish(
            &self.light_target_source,
            &pending.document.pre_l9_view(),
            &[],
            false,
        )?;
        Ok(AnalyzedUnitBundle {
            document: project_session_document(&pending.document),
            lookup: project_wasm_lookup_group(&lookup),
            used_frozen_unidic: pending.used_frozen_unidic,
            used_frozen_external: pending.used_frozen_external,
            used_lightweight_unidic: pending.used_lightweight_unidic,
            external_model: pending.external_model,
        })
    }

    /// 分析已打开规划的指定单元，将完整 `IndexedLookupTargetGroup` 缓存在 Worker 内，
    /// 并返回与桌面端一致的裁剪投影载荷以降低跨线程 JSON 传输与主线程反序列化开销。
    pub fn analyze_plan_unit(
        &mut self,
        plan_handle: &str,
        unit_index: usize,
        frozen_unidic_bytes: Option<&[u8]>,
        frozen_external_bytes: Option<&[u8]>,
        fallback_unidic_json: Option<&str>,
    ) -> Result<AnalyzedUnitBundle, String> {
        let (prepared, routing, anchor) = {
            let plan = self
                .plans
                .get(plan_handle)
                .ok_or_else(|| format!("未找到已缓存文档规划：{plan_handle}"))?;
            let unit = plan
                .units
                .get(unit_index)
                .ok_or_else(|| format!("单元序号越界：{unit_index}"))?;
            let (prepared, routing) = plan.unit_input(unit_index);
            let anchor = [
                unit.anchor.char_range[0] - unit.context_range[0],
                unit.anchor.char_range[1] - unit.context_range[0],
            ];
            (prepared, routing, anchor)
        };
        let bundle = self.run_unit_pipeline(
            &prepared,
            routing,
            frozen_unidic_bytes,
            fallback_unidic_json,
            frozen_external_bytes,
            Some(anchor),
        )?;
        self.cache_unit_lookup(plan_handle, unit_index, bundle.lookup.clone());
        Ok(AnalyzedUnitBundle {
            document: project_session_document(&bundle.document),
            lookup: project_wasm_lookup_group(&bundle.lookup),
            used_frozen_unidic: bundle.used_frozen_unidic,
            used_frozen_external: bundle.used_frozen_external,
            used_lightweight_unidic: bundle.used_lightweight_unidic,
            external_model: bundle.external_model,
        })
    }

    pub fn analyze_unit(
        &self,
        text: &str,
        policy: RegisterPolicy,
        frozen_unidic_json: Option<&str>,
        frozen_external_bytes: Option<&[u8]>,
        anchor_range: Option<[usize; 2]>,
    ) -> Result<AnalyzedUnitBundle, String> {
        let prepared = prepare_text(text);
        let routing = route_text(&prepared.text, policy);
        self.run_unit_pipeline(
            &prepared,
            routing,
            frozen_unidic_json.map(|s| s.as_bytes()),
            None,
            frozen_external_bytes,
            anchor_range,
        )
    }

    pub fn analyze_selection(
        &self,
        text: &str,
        policy: RegisterPolicy,
    ) -> Result<UnifiedDocument, String> {
        let prepared = prepare_text(text);
        let routing = route_text(&prepared.text, policy);
        let source = if self.has_unidic_for_routing(&routing) {
            self.analyze_source_local(&prepared, &routing)?
        } else {
            analyze_source_lightweight(&prepared.text)
        };
        unify::unify(&prepared, source, routing)
    }

    fn query_matrix_cached(
        &self,
        request: &MatrixRequest,
        selected_form: Option<&str>,
        dictionary_order: &[String],
    ) -> DictionaryLookup {
        let mut effective;
        let req_ref = if !dictionary_order.is_empty() && request.dictionary_order != dictionary_order
        {
            effective = request.clone();
            effective.dictionary_order = dictionary_order.to_vec();
            &effective
        } else {
            request
        };
        let cache_key = serde_json::to_string(&(req_ref, selected_form)).ok();
        if let Some(ref key) = cache_key {
            if let Ok(c) = self.query_cache.lock() {
                if let Some(hit) = c.items.get(key) {
                    return hit.clone();
                }
            }
        }
        let result = targets::query(&self.dict_engine, req_ref, selected_form);
        if let Some(key) = cache_key {
            if let Ok(mut c) = self.query_cache.lock() {
                if !c.items.contains_key(&key) {
                    c.order.push_back(key.clone());
                    while c.order.len() > QUERY_CACHE_LIMIT {
                        if let Some(evicted) = c.order.pop_front() {
                            c.items.remove(&evicted);
                        }
                    }
                }
                c.items.insert(key, result.clone());
            }
        }
        result
    }

    /// 直接使用 Worker 内存缓存的完整 `IndexedLookupTargetGroup` 执行点词查询，
    /// 避免前端在每次查词时将整组目标序列化回传给 Worker。
    pub fn query_plan_unit_lookup(
        &self,
        plan_handle: &str,
        unit_index: usize,
        target_id: &str,
        selected_form: Option<&str>,
    ) -> Result<DictionaryLookup, String> {
        self.query_plan_unit_lookup_ordered(plan_handle, unit_index, target_id, selected_form, &[])
    }

    pub fn query_plan_unit_lookup_ordered(
        &self,
        plan_handle: &str,
        unit_index: usize,
        target_id: &str,
        selected_form: Option<&str>,
        dictionary_order: &[String],
    ) -> Result<DictionaryLookup, String> {
        let indexed = self
            .unit_lookups
            .get(&(plan_handle.to_string(), unit_index))
            .ok_or_else(|| "LOOKUP_TARGET_CACHE_MISS".to_string())?;
        let target = indexed
            .find_target(target_id)
            .ok_or("查词目标引用无效")?;
        let request = target.matrix_request.as_ref().ok_or("该目标没有词条矩阵")?;
        Ok(self.query_matrix_cached(request, selected_form, dictionary_order))
    }

    /// 供浏览器 IndexedDB 缓存水合或跨 Worker 查词按单个裁剪 `LookupTarget` 直接查词，
    /// 自动复用 `target.lookup_forms` 与 `matrix_request.pos_constraints` 重建请求，避免整单元重分析。
    pub fn query_target_lookup(
        &self,
        target: &LookupTarget,
        selected_form: Option<&str>,
        dictionary_order: &[String],
    ) -> Result<DictionaryLookup, String> {
        let mut request = target
            .matrix_request
            .clone()
            .ok_or("该目标没有词条矩阵")?;
        if request.lookup_forms.is_empty() {
            request.lookup_forms = target.lookup_forms.clone();
        }
        if request.observed_form.is_empty() {
            request.observed_form = target.surface.clone();
        }
        Ok(self.query_matrix_cached(&request, selected_form, dictionary_order))
    }

    pub fn query_lookup_group(
        &self,
        group: &LookupTargetGroup,
        target_id: &str,
        selected_form: Option<&str>,
    ) -> Result<DictionaryLookup, String> {
        let target = group
            .outer_targets
            .iter()
            .chain(group.inner_targets.iter())
            .chain(group.candidate_targets.iter())
            .find(|t| t.id == target_id)
            .ok_or("查词目标引用无效")?;
        let request = target.matrix_request.as_ref().ok_or("该目标没有词条矩阵")?;
        Ok(targets::query(&self.dict_engine, request, selected_form))
    }

    pub fn search(
        &self,
        word: &str,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> QueryOutput {
        let trimmed = word.trim();
        let form = QueryForm {
            kind: "search".into(),
            form: trimmed.to_string(),
            reading: None,
            reading_field: None,
        };
        let mut out = output::query(
            &self.dict_engine,
            None,
            None,
            std::slice::from_ref(&form),
            selected_form,
        );
        if !priority_list.is_empty() {
            for group in &mut out.groups {
                group.entries = readux_core::dictionary::aggregate::sort_definitions(
                    std::mem::take(&mut group.entries),
                    priority_list,
                );
            }
        }
        out
    }

    pub fn load_dict_entry(&self, entry_key: &str) -> Result<Vec<DictEntry>, String> {
        self.dict_engine.load_entry(entry_key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LightCharClass {
    Space,
    Punct,
    Kanji,
    Kata,
    Particle,
    Hira,
    Ascii,
}

#[inline]
fn classify_light_char(ch: char) -> LightCharClass {
    if ch.is_whitespace() {
        return LightCharClass::Space;
    }
    if matches!(
        ch,
        '。' | '、'
            | '．'
            | '，'
            | '！'
            | '？'
            | '!'
            | '?'
            | '「'
            | '」'
            | '『'
            | '』'
            | '（'
            | '）'
            | '('
            | ')'
            | '【'
            | '】'
            | '…'
            | '・'
            | '—'
            | '―'
            | '-'
    ) {
        return LightCharClass::Punct;
    }
    let code = ch as u32;
    if matches!(ch, '々' | '〆' | '〻')
        || (0x4E00..=0x9FFF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0x20000..=0x2EBEF).contains(&code)
    {
        return LightCharClass::Kanji;
    }
    if ch == 'ー' || (0x30A0..=0x30FF).contains(&code) || (0x31F0..=0x31FF).contains(&code) {
        return LightCharClass::Kata;
    }
    if matches!(
        ch,
        'は' | 'が'
            | 'を'
            | 'に'
            | 'へ'
            | 'で'
            | 'と'
            | 'か'
            | 'ら'
            | 'ま'
            | 'も'
            | 'や'
            | 'の'
            | 'よ'
            | 'な'
            | 'ね'
    ) {
        return LightCharClass::Particle;
    }
    if (0x3040..=0x309F).contains(&code) {
        return LightCharClass::Hira;
    }
    LightCharClass::Ascii
}

/// 纯 Rust 轻量日文字符类切分回退：仅在单元未命中冻结 UniDic 且浏览器未加载 UniDic 时使用，
/// 彻底替代主线程 JS `Array.from` + `TextEncoder` 拆字，保证亚毫秒级无阻塞即时开读。
pub fn analyze_source_lightweight(text: &str) -> SourceAnalysis {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let total_chars = chars.len();
    let mut tokens = Vec::with_capacity(total_chars / 2 + 1);
    let mut i = 0usize;

    while i < total_chars {
        let (byte_start, ch) = chars[i];
        let cls = classify_light_char(ch);
        if cls == LightCharClass::Space {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        match cls {
            LightCharClass::Kanji => {
                while j < total_chars && classify_light_char(chars[j].1) == LightCharClass::Kanji {
                    j += 1;
                }
                let mut kana_tail = 0usize;
                while j < total_chars
                    && kana_tail < 2
                    && classify_light_char(chars[j].1) == LightCharClass::Hira
                {
                    j += 1;
                    kana_tail += 1;
                }
            }
            LightCharClass::Kata | LightCharClass::Ascii => {
                while j < total_chars && classify_light_char(chars[j].1) == cls {
                    j += 1;
                }
            }
            LightCharClass::Hira => {
                while j < total_chars && classify_light_char(chars[j].1) == LightCharClass::Hira {
                    j += 1;
                }
            }
            LightCharClass::Punct | LightCharClass::Particle | LightCharClass::Space => {}
        }

        let byte_end = if j < total_chars {
            chars[j].0
        } else {
            text.len()
        };
        let surface = &text[byte_start..byte_end];
        let (pos1, pos2) = match cls {
            LightCharClass::Punct => ("補助記号", "一般"),
            LightCharClass::Particle => ("助詞", "格助詞"),
            _ => ("名詞", "普通名詞"),
        };

        let mut fields = Vec::with_capacity(UNIDIC_FIELD_NAMES.len());
        let mut raw_feature = String::with_capacity(surface.len() * 6 + 64);
        for (idx, &name) in UNIDIC_FIELD_NAMES.iter().enumerate() {
            if idx > 0 {
                raw_feature.push(',');
            }
            let val: Option<&str> = match idx {
                0 => Some(pos1),
                1 => Some(pos2),
                6..=11 => Some(surface),
                12 => Some("和"),
                _ => None,
            };
            let raw_str = val.unwrap_or("*");
            raw_feature.push_str(raw_str);
            fields.push(FeatureField {
                index: idx,
                name: name.to_string(),
                label: name.to_string(),
                raw: Some(raw_str.to_string()),
                value: val.map(str::to_string),
            });
        }

        tokens.push(ProviderToken {
            index: tokens.len(),
            surface: surface.to_string(),
            char_range: [i, j],
            byte_range: [byte_start, byte_end],
            lexicon_type: "User".to_string(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature,
            fields,
        });
        i = j;
    }

    let token_count = tokens.len();
    SourceAnalysis {
        runs: vec![SourceRun {
            provider: ProviderMetadata {
                id: "readux-wasm-lightweight".to_string(),
                version: "1.0".to_string(),
                dictionary_sha256: "lightweight".to_string(),
                field_schema: "unidic-node-29.v1".to_string(),
                max_grouping_length: 10,
                ignore_space: true,
            },
            char_range: [0, total_chars],
            token_range: [0, token_count],
        }],
        tokens,
    }
}

fn routing_digest(routing: &RegisterRouting) -> Result<String, String> {
    let encoded = serde_json::to_string(routing).map_err(|e| e.to_string())?;
    Ok(text_digest(&encoded))
}

fn maybe_gunzip(raw: &[u8], label: &str) -> Result<Vec<u8>, String> {
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = MultiGzDecoder::new(Cursor::new(raw));
        let mut buf = Vec::new();
        decoder
            .read_to_end(&mut buf)
            .map_err(|e| format!("解压{label}失败：{e}"))?;
        Ok(buf)
    } else {
        Ok(raw.to_vec())
    }
}

fn decode_frozen_unidic(
    raw: &[u8],
    expected_text_sha256: &str,
    expected_routing: &RegisterRouting,
) -> Result<SourceAnalysis, String> {
    let owned = maybe_gunzip(raw, "冻结 UniDic 产物")?;
    let payload = owned.as_slice();
    if payload.first().is_some_and(|&b| b == b'{') {
        if let Ok(env) = serde_json::from_slice::<FrozenUniDicEnvelope>(payload) {
            validate_frozen_unidic_envelope(&env, expected_text_sha256, expected_routing)?;
            return Ok(env.source);
        }
        let parsed: SourceAnalysis = serde_json::from_slice(payload)
            .map_err(|e| format!("解析 JSON 冻结 UniDic 产物失败：{e}"))?;
        return Ok(parsed);
    }
    let env: FrozenUniDicEnvelope = rmp_serde::from_slice(payload)
        .map_err(|e| format!("解析 msgpack 冻结 UniDic 产物失败：{e}"))?;
    validate_frozen_unidic_envelope(&env, expected_text_sha256, expected_routing)?;
    Ok(env.source)
}

fn validate_frozen_unidic_envelope(
    env: &FrozenUniDicEnvelope,
    expected_text_sha256: &str,
    expected_routing: &RegisterRouting,
) -> Result<(), String> {
    if let Some(schema) = env.schema.as_deref() {
        if schema != "readux.unidic-source.v1" {
            return Err("冻结 UniDic 产物协议版本不匹配".into());
        }
    }
    if let Some(expected) = env.text_sha256.as_deref() {
        if expected != expected_text_sha256 {
            return Err("冻结 UniDic 产物正文摘要不匹配".into());
        }
    }
    if let Some(actual_rd) = env.routing_digest.as_deref() {
        let expected_rd = routing_digest(expected_routing)?;
        if actual_rd != expected_rd {
            return Err("冻结 UniDic 产物语域路由不符".into());
        }
    }
    Ok(())
}

fn decode_external_artifact(raw: &[u8], prepared_text: &str) -> Result<SourceArtifact, String> {
    let owned = maybe_gunzip(raw, "外部结构产物")?;
    let payload = owned.as_slice();

    if payload.first().is_some_and(|&b| b == b'{') {
        if let Ok(artifact) = serde_json::from_slice::<SourceArtifact>(payload) {
            artifact.validate(prepared_text)?;
            return Ok(artifact);
        }
        let syntax: SyntaxArtifact = serde_json::from_slice(payload)
            .map_err(|e| format!("解析 JSON 结构产物失败：{e}"))?;
        return SourceArtifact::from_syntax(&syntax, prepared_text);
    }

    let artifact: SourceArtifact = rmp_serde::from_slice(payload)
        .map_err(|e| format!("解析 msgpack SourceArtifact 失败：{e}"))?;
    artifact.validate(prepared_text)?;
    Ok(artifact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_source_json() -> String {
        let make_token = |index: usize,
                          surface: &str,
                          char_range: [usize; 2],
                          byte_range: [usize; 2],
                          raw: &str| {
            let cols: Vec<&str> = raw.split(',').collect();
            ProviderToken {
                index,
                surface: surface.to_string(),
                char_range,
                byte_range,
                lexicon_type: "User".to_string(),
                left_id: 0,
                right_id: 0,
                word_cost: 0,
                total_cost: 0,
                raw_feature: raw.to_string(),
                fields: UNIDIC_FIELD_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, name)| FeatureField {
                        index: i,
                        name: (*name).to_string(),
                        label: (*name).to_string(),
                        raw: cols.get(i).map(|s| (*s).to_string()),
                        value: cols
                            .get(i)
                            .filter(|&&s| s != "*")
                            .map(|s| (*s).to_string()),
                    })
                    .collect(),
            }
        };
        let source = SourceAnalysis {
            runs: vec![SourceRun {
                provider: ProviderMetadata {
                    id: "unidic-cwj-202512".to_string(),
                    version: "2025.12".to_string(),
                    dictionary_sha256: "test".to_string(),
                    field_schema: "unidic-node-29.v1".to_string(),
                    max_grouping_length: 10,
                    ignore_space: true,
                },
                char_range: [0, 5],
                token_range: [0, 4],
            }],
            tokens: vec![
                make_token(0, "本", [0, 1], [0, 3], "名詞,普通名詞,一般,*,*,*,ホン,本,本,ホン,本,ホン,漢,*,*,*,*,*,*,体,ホン,ホン,ホン,ホン,1,*,*,*,*"),
                make_token(1, "を", [1, 2], [3, 6], "助詞,格助詞,*,*,*,*,ヲ,を,を,オ,を,オ,和,*,*,*,*,*,*,格,ヲ,ヲ,ヲ,ヲ,*,*,*,*,*"),
                make_token(2, "読む", [2, 4], [6, 12], "動詞,一般,*,*,五段-マ行,終止形-一般,ヨム,読む,読む,ヨム,読む,ヨム,和,*,*,*,*,*,*,用,ヨム,ヨム,ヨム,ヨム,1,*,*,*,*"),
                make_token(3, "。", [4, 5], [12, 15], "補助記号,句点,*,*,*,*,*,。,。,*,。,*,記号,*,*,*,*,*,*,補助,*,*,*,*,*,*,*,*,*"),
            ],
        };
        serde_json::to_string(&source).unwrap()
    }

    #[test]
    fn analyze_plan_unit_projects_payload_and_caches_full_lookup() {
        let mut engine = WasmCoreEngine::new();
        let opened = engine
            .open_plan(Some("doc-1".into()), "本を読む。", RegisterPolicy::default())
            .expect("open_plan 应成功");
        assert_eq!(opened.total_prepared_chars, 5);
        assert!(opened.plan.prepared.mapping.origins.is_empty());
        assert!(opened.plan.prepared.mapping.source_text.is_empty());

        let unidic_json = synthetic_source_json();
        let slim = engine
            .analyze_plan_unit(&opened.plan_handle, 0, None, None, Some(&unidic_json))
            .expect("analyze_plan_unit 应成功");

        assert!(slim.document.structure_graph.entities.is_empty());
        assert!(slim.document.provider_token_alignments.is_empty());
        assert!(slim.document.dictionary_candidates.candidates.is_empty());
        assert!(slim.document.source.tokens.iter().all(|t| t.raw_feature.is_empty()));
        assert!(slim
            .document
            .source
            .tokens
            .iter()
            .all(|t| t.fields.iter().all(|f| f.index == 4 || f.index == 5)));

        assert!(slim.lookup.candidate_targets.is_empty());
        let read_target = slim
            .lookup
            .outer_targets
            .iter()
            .find(|t| t.surface == "読む")
            .expect("应包含『読む』查词目标");
        assert!(read_target
            .matrix_request
            .as_ref()
            .is_some_and(|mr| mr.lookup_forms.is_empty()));

        let cached_query = engine
            .query_plan_unit_lookup(&opened.plan_handle, 0, &read_target.id, None)
            .expect("Worker 内缓存查词应成功");
        assert_eq!(cached_query.observed_form.as_deref(), Some("読む"));

        engine.close_plan(&opened.plan_handle);
        let err = engine
            .query_plan_unit_lookup(&opened.plan_handle, 0, &read_target.id, None)
            .expect_err("关闭规划后应清理查词目标缓存");
        assert_eq!(err, "LOOKUP_TARGET_CACHE_MISS");

        let fallback_query = engine
            .query_target_lookup(read_target, None, &[])
            .expect("裁剪投影后的单目标直接重建查词应成功");
        assert_eq!(fallback_query.observed_form.as_deref(), Some("読む"));
        assert_eq!(fallback_query.forms.len(), cached_query.forms.len());
    }

    #[test]
    fn lightweight_fallback_and_two_phase_analysis_work_end_to_end() {
        let mut engine = WasmCoreEngine::new();
        let opened = engine
            .open_plan(Some("doc-light".into()), "本を読む。", RegisterPolicy::default())
            .expect("open_plan 应成功");
        let slim = engine
            .analyze_plan_unit(&opened.plan_handle, 0, None, None, None)
            .expect("轻量切分回退应成功");
        assert!(slim.used_lightweight_unidic);
        assert!(!slim.document.morphemes.is_empty());
    }
}
