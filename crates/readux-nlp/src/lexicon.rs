//! 共享词表、正字法异体、结构功能词表与 L6.5 词法掩码规则的统一只读注册表。
//! 默认从 `readux-pack` 知识包（`READUX_KNOWLEDGE_PACK` 或内嵌 `packs/free.rkpack`）装载，支持运行期热重载。
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock, RwLock},
};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MorphemeShieldPattern {
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub surface_in_orthography: Option<String>,
    #[serde(default)]
    pub surface_in_semantic: Option<String>,
    #[serde(default)]
    pub pos0: Option<String>,
    #[serde(default)]
    pub pos1: Option<String>,
    #[serde(default)]
    pub lemma_in: Vec<String>,
    #[serde(default)]
    pub lemma_not_in_orthography: Option<String>,
    #[serde(default)]
    pub cform_prefix: Option<String>,
    #[serde(default)]
    pub cform_not_contains: Option<String>,
    #[serde(default)]
    pub surface_not_eq_lemma: bool,
    #[serde(default)]
    pub surface_not_ends_with: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldRole {
    LexicalizedParticle,
    WordFormationOkurigana,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldWordFormationKind {
    CompoundNominal,
    Adverb,
    VerbalNoun,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MorphemeShieldRule {
    pub id: String,
    #[serde(default)]
    pub description: String,
    pub pattern: Vec<MorphemeShieldPattern>,
    pub shield_offsets: Vec<usize>,
    pub role: ShieldRole,
    /// 若为 `true`，则将命中的连续词素区间注册为构词单元并在文节阶段自动合并跨越边界的草稿文节。
    #[serde(default)]
    pub merge_bunsetsu: bool,
    #[serde(default)]
    pub word_formation_kind: Option<ShieldWordFormationKind>,
    #[serde(default)]
    pub word_formation_evidence: Option<String>,
    /// 当无法获取 `source_tokens` 的活用形字段时，若模式紧邻后继词元命中此列表则回退拦截匹配。
    #[serde(default)]
    pub fallback_not_followed_by_surfaces: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct CompiledLexiconFile {
    #[allow(dead_code)]
    pub schema: String,
    pub l7_lexicon_digest: String,
    pub l9_lexicon_digest: String,
    pub orthography_groups: HashMap<String, Vec<String>>,
    pub semantic_sets: HashMap<String, Vec<String>>,
    pub morpheme_shields: Vec<MorphemeShieldRule>,
    /// 供 Phase 2 承载从 phrase/identity.rs 抽离的功能词表（如 formal_nouns / discourse_conjunctions）。
    pub structural_lists: HashMap<String, Vec<String>>,
}

#[derive(Debug)]
pub struct SharedLexicon {
    pub l7_lexicon_digest: String,
    pub l9_lexicon_digest: String,
    orthography_sets: HashMap<String, HashSet<String>>,
    semantic_sets: HashMap<String, HashSet<String>>,
    semantic_lists: HashMap<String, Vec<String>>,
    structural_sets: HashMap<String, HashSet<String>>,
    structural_lists: HashMap<String, Vec<String>>,
    structural_sequences: HashMap<String, Vec<Vec<String>>>,
    pub morpheme_shields: Vec<MorphemeShieldRule>,
}

static LEXICON: OnceLock<RwLock<Arc<SharedLexicon>>> = OnceLock::new();

fn build_shared_lexicon(parsed: CompiledLexiconFile) -> SharedLexicon {
    let orthography_sets = parsed
        .orthography_groups
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();
    let mut semantic_sets = HashMap::with_capacity(parsed.semantic_sets.len());
    let mut semantic_lists = HashMap::with_capacity(parsed.semantic_sets.len());
    for (k, v) in parsed.semantic_sets {
        let set: HashSet<String> = v.iter().cloned().collect();
        semantic_sets.insert(k.clone(), set);
        semantic_lists.insert(k, v);
    }
    let mut structural_sets = HashMap::with_capacity(parsed.structural_lists.len());
    let mut structural_lists = HashMap::with_capacity(parsed.structural_lists.len());
    let mut structural_sequences = HashMap::with_capacity(parsed.structural_lists.len());
    for (k, v) in parsed.structural_lists {
        let set: HashSet<String> = v.iter().cloned().collect();
        let seqs: Vec<Vec<String>> = v
            .iter()
            .map(|entry| {
                entry
                    .split_whitespace()
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .filter(|parts| !parts.is_empty())
            .collect();
        structural_sets.insert(k.clone(), set);
        structural_sequences.insert(k.clone(), seqs);
        structural_lists.insert(k, v);
    }
    SharedLexicon {
        l7_lexicon_digest: parsed.l7_lexicon_digest,
        l9_lexicon_digest: parsed.l9_lexicon_digest,
        orthography_sets,
        semantic_sets,
        semantic_lists,
        structural_sets,
        structural_lists,
        structural_sequences,
        morpheme_shields: parsed.morpheme_shields,
    }
}

fn default_shared_lexicon() -> SharedLexicon {
    let pack = readux_pack::default_knowledge_pack()
        .expect("默认知识包装载失败（请检查 packs/free.rkpack 或 READUX_KNOWLEDGE_PACK）");
    let bytes = pack
        .read_l7_lexicon_bytes()
        .expect("默认知识包读取 l7_lexicon 段失败");
    let parsed: CompiledLexiconFile =
        rmp_serde::from_slice(&bytes).expect("默认知识包 l7_lexicon MessagePack 解析失败");
    build_shared_lexicon(parsed)
}

pub fn shared() -> Arc<SharedLexicon> {
    let lock = LEXICON.get_or_init(|| RwLock::new(Arc::new(default_shared_lexicon())));
    Arc::clone(&lock.read().unwrap())
}

/// 预编译但尚未写入全局槽位的共享词表，供多段知识包原子热装载使用。
pub struct PreparedLexicon(Arc<SharedLexicon>);

/// 从 MessagePack 字节流预解析并编译共享词表（不修改全局状态）。
pub fn prepare_lexicon_from_msgpack(bytes: &[u8]) -> Result<PreparedLexicon, String> {
    let parsed: CompiledLexiconFile =
        rmp_serde::from_slice(bytes).map_err(|e| format!("共享词表 MessagePack 解析失败：{e}"))?;
    Ok(PreparedLexicon(Arc::new(build_shared_lexicon(parsed))))
}

/// 原子提交预编译的共享词表至全局槽位（不可失败）。
pub fn commit_prepared_lexicon(prepared: PreparedLexicon) -> (String, String) {
    let compiled = prepared.0;
    let digests = (
        compiled.l7_lexicon_digest.clone(),
        compiled.l9_lexicon_digest.clone(),
    );
    let mut initialized = false;
    let lock = LEXICON.get_or_init(|| {
        initialized = true;
        RwLock::new(Arc::clone(&compiled))
    });
    if !initialized {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = compiled;
    }
    digests
}

/// 安装已反序列化的共享词表对象（供 `readux-pack` 运行期装配使用）。
pub fn install_lexicon(parsed: CompiledLexiconFile) -> (String, String) {
    commit_prepared_lexicon(PreparedLexicon(Arc::new(build_shared_lexicon(parsed))))
}

/// 从 MessagePack 字节流热装载共享词表与词法掩码配置（`.rkpack` `l7_lexicon` 段入口）。
pub fn reload_lexicon_from_msgpack(bytes: &[u8]) -> Result<(String, String), String> {
    let prepared = prepare_lexicon_from_msgpack(bytes)?;
    Ok(commit_prepared_lexicon(prepared))
}

/// 热重载共享词表与词法掩码配置（供开发态或单测使用）。
pub fn reload_lexicon_from_str(json_str: &str) -> Result<(String, String), String> {
    let parsed: CompiledLexiconFile =
        serde_json::from_str(json_str).map_err(|e| format!("共享词表解析失败：{e}"))?;
    Ok(install_lexicon(parsed))
}

/// 查询结构词表槽位（如 `formal_nouns` / `compound_cases`）是否包含指定值。
pub fn in_structural_list(list_name: &str, value: &str) -> bool {
    shared()
        .structural_sets
        .get(list_name)
        .is_some_and(|set| set.contains(value))
}

/// 读取结构词表槽位的有序副本。
pub fn structural_list(list_name: &str) -> Vec<String> {
    shared()
        .structural_lists
        .get(list_name)
        .cloned()
        .unwrap_or_default()
}

/// 在指定起始位置按字符紧邻规则匹配结构词表中的多词元序列（条目以空格切分词元表层）。
pub fn match_structural_sequence(
    list_name: &str,
    morphemes: &[crate::model::MorphemeToken],
    start: usize,
) -> Option<usize> {
    let lex = shared();
    let patterns = lex.structural_sequences.get(list_name)?;
    for pattern in patterns {
        let len = pattern.len();
        if len == 0 || start + len > morphemes.len() {
            continue;
        }
        let contiguous = (start..start + len - 1)
            .all(|i| morphemes[i].char_range[1] == morphemes[i + 1].char_range[0]);
        if !contiguous {
            continue;
        }
        if pattern
            .iter()
            .enumerate()
            .all(|(offset, expected)| morphemes[start + offset].surface == *expected)
        {
            return Some(len);
        }
    }
    None
}

/// 判断给定词元索引序列的前缀是否命中结构词表中的多词元序列。
pub fn matches_structural_sequence_prefix(
    list_name: &str,
    morphemes: &[crate::model::MorphemeToken],
    member_indices: &[usize],
) -> bool {
    let lex = shared();
    let Some(patterns) = lex.structural_sequences.get(list_name) else {
        return false;
    };
    patterns.iter().any(|pattern| {
        !pattern.is_empty()
            && pattern.len() <= member_indices.len()
            && pattern
                .iter()
                .enumerate()
                .all(|(i, expected)| morphemes[member_indices[i]].surface == *expected)
    })
}

/// 返回 L7 依赖的词表与词法掩码摘要（纳入 Layer B1 缓存键）。
pub fn l7_lexicon_digest() -> String {
    shared().l7_lexicon_digest.clone()
}

/// 返回 L9 依赖的全部语义与正字法词表摘要（仅纳入 Layer B2 缓存键，不使 Layer B1 失效）。
pub fn l9_lexicon_digest() -> String {
    shared().l9_lexicon_digest.clone()
}

pub fn in_orthography(group: &str, value: &str) -> bool {
    shared()
        .orthography_sets
        .get(group)
        .is_some_and(|set| set.contains(value))
}

pub fn in_semantic(set_name: &str, value: &str) -> bool {
    shared()
        .semantic_sets
        .get(set_name)
        .is_some_and(|set| set.contains(value))
}

/// 查询给定值是否命中任意命名词表（语义集或正字法组）。
pub fn in_any_set(name: &str, value: &str) -> bool {
    let lex = shared();
    lex.semantic_sets
        .get(name)
        .is_some_and(|set| set.contains(value))
        || lex
            .orthography_sets
            .get(name)
            .is_some_and(|set| set.contains(value))
}

pub fn ends_with_semantic(set_name: &str, value: &str) -> bool {
    shared()
        .semantic_lists
        .get(set_name)
        .is_some_and(|items| items.iter().any(|h| value.ends_with(h.as_str())))
}

pub fn contains_semantic(set_name: &str, value: &str) -> bool {
    shared()
        .semantic_lists
        .get(set_name)
        .is_some_and(|items| items.iter().any(|h| value.contains(h.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_lexicon_loads_and_resolves_orthography_and_semantic_sets() {
        assert!(!l7_lexicon_digest().is_empty());
        assert!(!l9_lexicon_digest().is_empty());
        assert!(in_orthography("toiu_appositive_surfaces", "と云った"));
        assert!(in_orthography("toiu_appositive_surfaces", "と謂う"));
        assert!(in_semantic("quote_predicate_to", "朗吟"));
        assert!(in_semantic("comparison_base_to", "択ぶ"));
        assert!(in_semantic("result_identity_to", "生まれる"));
        assert!(in_any_set("neg_aux_lemmas", "ない"));
        assert!(!shared().morpheme_shields.is_empty());
    }
}
