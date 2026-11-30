//! ReadUX WASM 核心运行时引擎（纯 Rust，供 `wasm32` 与原生一致性/性能基准测试共用）。

use flate2::read::MultiGzDecoder;
use readux_core::{
    dictionary::{
        kdict::{KdictBlockReader, KdictEngine, MemoryBlockReader, MountedKdict},
        model::{DictEntry, DictionaryLookup},
        target_source::DictionaryTargetSource,
        targets::{self, LookupTargetGroup},
    },
    document_plan::DocumentPlan,
    fingerprint::{self, ParagraphFingerprint},
    import::epub::{self, ImportedEpub},
    output::{self, QueryOutput},
    reader_markdown,
};
use readux_nlp::{
    external::SourceArtifact,
    model::{ProviderMetadata, QueryForm, Register, RegisterRouting, SourceAnalysis, SourceRun, UnifiedDocument},
    prepare::{prepare_text, PreparedText},
    routing::{route_text, RegisterPolicy},
    sources::UniDicProvider,
    syntax::SyntaxArtifact,
    unify,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::Arc,
};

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

#[derive(Debug, Serialize)]
pub struct AnalyzedUnitBundle {
    pub document: UnifiedDocument,
    pub lookup: LookupTargetGroup,
    pub used_frozen_unidic: bool,
    pub used_frozen_external: bool,
}

#[derive(Debug, Deserialize)]
struct FrozenUniDicEnvelope {
    #[serde(default)]
    text_sha256: Option<String>,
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

pub struct WasmCoreEngine {
    cwj: Option<UniDicProvider>,
    csj: Option<UniDicProvider>,
    mounted_dicts: Vec<(Arc<MountedKdict>, Arc<dyn KdictBlockReader>)>,
    dict_engine: KdictEngine,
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
            self.rebuild_dict_engine();
        }
        Ok(info)
    }

    pub fn finalize_dict_mounts(&mut self) {
        self.rebuild_dict_engine();
    }

    pub fn unmount_dict(&mut self, bundle_id: &str) -> Result<(), String> {
        self.mounted_dicts
            .retain(|(existing, _)| existing.header.bundle_id != bundle_id);
        self.rebuild_dict_engine();
        Ok(())
    }

    pub fn unmount_all_dicts(&mut self) -> Result<(), String> {
        self.mounted_dicts.clear();
        self.rebuild_dict_engine();
        Ok(())
    }

    fn rebuild_dict_engine(&mut self) {
        let mut readers = HashMap::with_capacity(self.mounted_dicts.len());
        let mut dicts = Vec::with_capacity(self.mounted_dicts.len());
        for (mounted, reader) in &self.mounted_dicts {
            readers.insert(mounted.header.bundle_id.clone(), reader.clone());
            dicts.push(mounted.clone());
        }
        self.dict_engine = KdictEngine::new(dicts, Arc::new(CompositeBlockReader { readers }));
    }

    pub fn mounted_dict_names(&self) -> Vec<String> {
        self.dict_engine.names()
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

        let (source, used_frozen_unidic) = if let Some(raw_json) = frozen_unidic_json {
            if let Ok(env) = serde_json::from_str::<FrozenUniDicEnvelope>(raw_json) {
                if let Some(expected) = env.text_sha256 {
                    if expected != prepared.mapping.text_sha256 {
                        return Err("冻结 UniDic 产物正文摘要不匹配".into());
                    }
                }
                (env.source, true)
            } else {
                let parsed: SourceAnalysis = serde_json::from_str(raw_json)
                    .map_err(|e| format!("解析冻结 UniDic 产物失败：{e}"))?;
                (parsed, true)
            }
        } else {
            (self.analyze_source_local(&prepared, &routing)?, false)
        };

        let (document, used_frozen_external) = if let Some(ext_bytes) = frozen_external_bytes {
            let artifact = decode_external_artifact(ext_bytes, &prepared.text)?;
            let doc = unify::unify_with_sources(&prepared, source, routing, &[artifact])?;
            (doc, true)
        } else {
            let doc = unify::unify(&prepared, source, routing)?;
            (doc, false)
        };

        let anchor = anchor_range.unwrap_or([0, document.characters]);
        let (lookup, _) = targets::build_profiled(&self.dict_engine, &document, anchor, &[])?;

        Ok(AnalyzedUnitBundle {
            document,
            lookup,
            used_frozen_unidic,
            used_frozen_external,
        })
    }

    pub fn analyze_selection(
        &self,
        text: &str,
        policy: RegisterPolicy,
    ) -> Result<UnifiedDocument, String> {
        let prepared = prepare_text(text);
        let routing = route_text(&prepared.text, policy);
        let source = self.analyze_source_local(&prepared, &routing)?;
        unify::unify(&prepared, source, routing)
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

fn decode_external_artifact(raw: &[u8], prepared_text: &str) -> Result<SourceArtifact, String> {
    let decompressed: Vec<u8>;
    let payload = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = MultiGzDecoder::new(Cursor::new(raw));
        let mut buf = Vec::new();
        decoder
            .read_to_end(&mut buf)
            .map_err(|e| format!("解压外部结构产物失败：{e}"))?;
        decompressed = buf;
        decompressed.as_slice()
    } else {
        raw
    };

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
