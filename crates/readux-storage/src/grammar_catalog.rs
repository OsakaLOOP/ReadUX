//! 编译语法目录与讲解库的只读查询服务（默认从 `readux-pack` 知识包装载，支持运行期热重载）。
use readux_nlp::external::fast_digest;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GrammarConcept {
    pub concept_id: String,
    pub kind: String,
    pub canonical_label: String,
    pub aliases: Vec<String>,
    pub semantic_domains: Vec<String>,
    pub function_tags: Vec<String>,
    pub jlpt_level: Option<u8>,
    pub register: Vec<String>,
    pub related_concept_ids: Vec<String>,
    pub contrast_concept_ids: Vec<String>,
    pub default_explanation_id: String,
    pub source_refs: Vec<String>,
    pub audit_status: String,
    pub concept_version: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GrammarSense {
    pub sense_id: String,
    pub concept_id: String,
    pub label: String,
    pub function_summary: String,
    pub semantic_features: serde_json::Value,
    pub context_requirements: Vec<String>,
    pub exclusion_conditions: Vec<String>,
    pub related_sense_ids: Vec<String>,
    pub contrast_sense_ids: Vec<String>,
    pub explanation_id: String,
    pub sense_version: u32,
    pub audit_status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GrammarExplanationSourceBlock {
    pub kind: String,
    pub label: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GrammarProvenance {
    pub origin: String,
    pub author: String,
    pub date: String,
    pub version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GrammarExplanationDocument {
    pub explanation_id: String,
    pub concept_id: String,
    pub sense_id: Option<String>,
    pub language: String,
    pub title: String,
    pub compact_summary: String,
    pub function_summary: String,
    pub connection: String,
    pub formation: String,
    pub usage_notes: Vec<String>,
    pub semantic_constraints: Vec<String>,
    pub pragmatic_notes: Vec<String>,
    pub examples: Vec<String>,
    pub counter_examples: Vec<String>,
    pub source_refs: Vec<String>,
    pub authoring_status: String,
    pub content_version: u32,
    pub provenance: Option<GrammarProvenance>,
    pub review_status: String,
    pub body_blocks: Vec<GrammarExplanationSourceBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrammarConceptBundle {
    pub concept: GrammarConcept,
    pub senses: Vec<GrammarSense>,
    pub explanation: GrammarExplanationDocument,
    pub explanations: Vec<GrammarExplanationDocument>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CatalogFile {
    pub concepts: Vec<GrammarConcept>,
    pub senses: Vec<GrammarSense>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ExplanationFile {
    pub explanations: Vec<GrammarExplanationDocument>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PackedGrammarCatalog {
    pub catalog: CatalogFile,
    pub explanations: ExplanationFile,
}

struct CachedGrammarStore {
    digest: String,
    catalog: CatalogFile,
    explanations: ExplanationFile,
    concept_index: std::collections::HashMap<String, usize>,
}

static GRAMMAR_STORE: OnceLock<RwLock<Arc<CachedGrammarStore>>> = OnceLock::new();

fn build_store(
    catalog: CatalogFile,
    explanations: ExplanationFile,
    digest: String,
) -> CachedGrammarStore {
    let concept_index = catalog
        .concepts
        .iter()
        .enumerate()
        .map(|(i, c)| (c.concept_id.clone(), i))
        .collect();
    CachedGrammarStore {
        digest,
        catalog,
        explanations,
        concept_index,
    }
}

fn default_store() -> CachedGrammarStore {
    let pack = readux_pack::default_knowledge_pack()
        .expect("默认知识包装载失败（请检查 packs/free.rkpack 或 READUX_KNOWLEDGE_PACK）");
    let bytes = pack
        .read_grammar_catalog_bytes()
        .expect("默认知识包读取 grammar_catalog 段失败");
    let parsed: PackedGrammarCatalog = rmp_serde::from_slice(&bytes)
        .expect("默认知识包 grammar_catalog MessagePack 解析失败");
    let digest = pack.section_digests().grammar_catalog;
    let effective = if digest.is_empty() {
        fast_digest(&bytes)
    } else {
        digest
    };
    build_store(parsed.catalog, parsed.explanations, effective)
}

fn store() -> Result<Arc<CachedGrammarStore>, String> {
    let lock = GRAMMAR_STORE.get_or_init(|| RwLock::new(Arc::new(default_store())));
    Ok(Arc::clone(&lock.read().unwrap()))
}

/// 预编译但尚未写入全局槽位的语法目录与讲解库，供多段知识包原子热装载使用。
pub struct PreparedGrammarCatalog(Arc<CachedGrammarStore>);

/// 从 MessagePack 字节流预解析并编译语法目录与讲解库（不修改全局状态）。
pub fn prepare_grammar_catalog_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<PreparedGrammarCatalog, String> {
    let parsed: PackedGrammarCatalog = rmp_serde::from_slice(bytes)
        .map_err(|e| format!("语法目录 MessagePack 解析失败：{e}"))?;
    let effective = digest.unwrap_or_else(|| fast_digest(bytes));
    Ok(PreparedGrammarCatalog(Arc::new(build_store(
        parsed.catalog,
        parsed.explanations,
        effective,
    ))))
}

/// 原子提交预编译的语法目录与讲解库至全局槽位（不可失败）。
pub fn commit_prepared_grammar_catalog(prepared: PreparedGrammarCatalog) -> String {
    let compiled = prepared.0;
    let effective = compiled.digest.clone();
    let mut initialized = false;
    let lock = GRAMMAR_STORE.get_or_init(|| {
        initialized = true;
        RwLock::new(Arc::clone(&compiled))
    });
    if !initialized {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = compiled;
    }
    effective
}

/// 安装已反序列化的语法目录与讲解库（供 `readux-pack` 运行期装配使用）。
pub fn install_grammar_catalog(
    catalog: CatalogFile,
    explanations: ExplanationFile,
    digest: Option<String>,
) -> String {
    let effective = digest.unwrap_or_else(|| {
        let mut h = readux_nlp::external::FastHasher128::new();
        h.update_usize(catalog.concepts.len());
        h.update_usize(explanations.explanations.len());
        h.finish_hex()
    });
    commit_prepared_grammar_catalog(PreparedGrammarCatalog(Arc::new(build_store(
        catalog,
        explanations,
        effective,
    ))))
}

/// 从 MessagePack 字节流热装载语法目录与讲解库（`.rkpack` `grammar_catalog` 段入口）。
pub fn reload_grammar_catalog_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<String, String> {
    let prepared = prepare_grammar_catalog_from_msgpack(bytes, digest)?;
    Ok(commit_prepared_grammar_catalog(prepared))
}

/// 返回当前活跃语法目录与讲解库的内容摘要（变更不使语言分析缓存失效）。
pub fn grammar_catalog_digest() -> String {
    store().map(|s| s.digest.clone()).unwrap_or_default()
}

/// 导出当前活跃语法讲解文档列表（供 Tauri / WASM 宿主按需投影至前端）。
pub fn all_explanations() -> Vec<GrammarExplanationDocument> {
    store()
        .map(|s| s.explanations.explanations.clone())
        .unwrap_or_default()
}

pub fn search(
    query: Option<&str>,
    family: Option<&str>,
    jlpt_level: Option<u8>,
    audit_status: Option<&str>,
    source_ref: Option<&str>,
) -> Result<Vec<GrammarConcept>, String> {
    let data = store()?;
    let query = query.unwrap_or("").trim().to_lowercase();
    let result = data
        .catalog
        .concepts
        .iter()
        .filter(|concept| {
            if !concept.enabled {
                return false;
            }
            if let Some(family) = family.filter(|value| !value.trim().is_empty()) {
                let family = family.to_lowercase();
                if concept.kind.to_lowercase() != family
                    && !concept
                        .semantic_domains
                        .iter()
                        .any(|item| item.to_lowercase() == family)
                {
                    return false;
                }
            }
            if let Some(level) = jlpt_level {
                if concept.jlpt_level != Some(level) {
                    return false;
                }
            }
            if let Some(status) = audit_status.filter(|value| !value.trim().is_empty()) {
                if concept.audit_status != status {
                    return false;
                }
            }
            if let Some(source) = source_ref.filter(|value| !value.trim().is_empty()) {
                if !concept.source_refs.iter().any(|item| item == source) {
                    return false;
                }
            }
            if query.is_empty() {
                return true;
            }
            let mut fields = std::iter::once(&concept.concept_id)
                .chain(std::iter::once(&concept.canonical_label))
                .chain(concept.aliases.iter());
            fields.any(|field| field.to_lowercase().contains(&query))
        })
        .cloned()
        .collect();
    Ok(result)
}

pub fn get(concept_id: &str) -> Result<GrammarConceptBundle, String> {
    let data = store()?;
    let &idx = data
        .concept_index
        .get(concept_id)
        .ok_or_else(|| format!("语法 concept 不存在：{concept_id}"))?;
    let concept = data.catalog.concepts[idx].clone();
    let senses = data
        .catalog
        .senses
        .iter()
        .filter(|item| item.concept_id == concept_id)
        .cloned()
        .collect::<Vec<_>>();
    let related = data
        .explanations
        .explanations
        .iter()
        .filter(|item| item.concept_id == concept_id)
        .cloned()
        .collect::<Vec<_>>();
    let explanation = related
        .iter()
        .find(|item| item.explanation_id == concept.default_explanation_id)
        .cloned()
        .or_else(|| related.first().cloned())
        .ok_or_else(|| format!("语法 concept 缺少讲解：{concept_id}"))?;
    Ok(GrammarConceptBundle {
        concept,
        senses,
        explanation,
        explanations: related,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_compiled_catalog_and_resolves_explanation() {
        let concepts = search(Some("活用链"), None, None, None, None).unwrap();
        assert!(concepts
            .iter()
            .any(|item| item.concept_id == "morphology.chain"));
        let bundle = get("morphology.chain").unwrap();
        assert_eq!(bundle.concept.concept_id, "morphology.chain");
        assert!(!bundle.explanation.title.is_empty());
    }
}
