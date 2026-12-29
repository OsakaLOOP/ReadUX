//! Stage 1 闭包骨架：`UnitLookupSkeleton` 与全文本无词典构建逻辑。
//!
//! 本模块不依赖任何词典后端或 `DictMetaIndex`，仅消费 `PreL9DocumentView` 产出可持久化至
//! Layer B 缓存（桌面 `cache-v2.sqlite` 与 Web IndexedDB）的词典无关骨架。

use super::{candidates::prepare_candidates, surface, GrammarTarget};
use crate::dictionary::model::PosTag;
use readux_nlp::{
    model::{PreL9DocumentView, QueryForm},
    morphology::MorphologyRole,
};
use serde::{Deserialize, Serialize};

pub const LOOKUP_SKELETON_SCHEMA: &str = "readux.lookup-skeleton.v1";

pub mod candidate_flags {
    /// 可作为无词典命中时的最小回退目标。
    pub const MINIMAL: u8 = 1 << 0;
    /// L7 构词整体或固定功能组。
    pub const STRUCTURAL_UNIT: u8 = 1 << 1;
    /// 首查询形为 `author_ruby`。
    pub const AUTHOR_RUBY: u8 = 1 << 2;
    /// Sudachi B/A 级子词（内层免 `has_lexical` 过滤）。
    pub const L7_SUB_TOKEN: u8 = 1 << 3;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitLookupSkeleton {
    pub schema: String,
    pub source_revision: String,
    /// 单元内语素 ID 表，候选通过 `u16` 下标引用，避免重复序列化字符串。
    pub morpheme_ids: Vec<String>,
    /// 标点、空白及已归属词汇链的功能语素范围。
    pub excluded_ranges: Vec<[u32; 2]>,
    /// 助动词、活用算子、固定功能表达的语法目标（完全闭包）。
    pub grammar_targets: Vec<GrammarTarget>,
    /// 名词性サ变链 ID（用于跳过生成多余内层目标）。
    pub sahen_chain_ids: Vec<String>,
    /// 按 `(range[0], range[1])` 升序排列的候选集。
    pub candidates: Vec<SkeletonCandidate>,
}

impl UnitLookupSkeleton {
    pub fn empty(source_revision: String) -> Self {
        Self {
            schema: LOOKUP_SKELETON_SCHEMA.into(),
            source_revision,
            morpheme_ids: Vec::new(),
            excluded_ranges: Vec::new(),
            grammar_targets: Vec::new(),
            sahen_chain_ids: Vec::new(),
            candidates: Vec::new(),
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        self.morpheme_ids.len() * 24
            + self.excluded_ranges.len() * 8
            + self.grammar_targets.len() * 96
            + self.sahen_chain_ids.len() * 24
            + self.candidates.len() * 192
            + 128
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkeletonCandidate {
    pub range: [u32; 2],
    pub surface: String,
    pub member_indices: Vec<u16>,
    pub lexical_core_ids: Vec<String>,
    pub source_formation_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<PosTag>,
    pub forms: Vec<QueryForm>,
    pub flags: u8,
}

pub(super) fn compute_source_revision(document: &PreL9DocumentView<'_>) -> String {
    let mut rev_hasher = readux_nlp::external::FastHasher128::new();
    rev_hasher.update_str(&document.id);
    rev_hasher.update_usize(document.morphology.chains.len());
    rev_hasher.update_usize(document.formation.nodes.len());
    rev_hasher.update_str(&document.phrase.schema);
    rev_hasher.update_usize(document.phrase.word_formations.len());
    rev_hasher.update_usize(document.ruby_validations.len());
    rev_hasher.finish_hex()
}

/// 针对单元完整上下文构建词典无关的 `UnitLookupSkeleton`（不绑定 `anchor_range`）。
pub fn build_lookup_skeleton(
    document: &PreL9DocumentView<'_>,
) -> Result<UnitLookupSkeleton, String> {
    let char_len = document.text.chars().count();
    let source_revision = compute_source_revision(document);
    if char_len == 0 {
        return Ok(UnitLookupSkeleton::empty(source_revision));
    }

    let prepared = prepare_candidates(document, [0, char_len])?;
    let tokens = &document.morphemes;
    let morpheme_ids = tokens.iter().map(|t| t.id.clone()).collect();
    let excluded_ranges = prepared
        .excluded
        .into_iter()
        .map(|r| {
            Ok([
                u32::try_from(r[0]).map_err(|_| "排除范围起点超出 u32 上限")?,
                u32::try_from(r[1]).map_err(|_| "排除范围终点超出 u32 上限")?,
            ])
        })
        .collect::<Result<Vec<_>, String>>()?;

    let sahen_chain_ids = document
        .morphology
        .chains
        .iter()
        .filter(|chain| {
            chain.role == MorphologyRole::Lexical
                && chain.lookup_form.ends_with("する")
                && chain
                    .core_morpheme_indices
                    .first()
                    .and_then(|index| tokens.get(*index))
                    .is_some_and(|token| token.pos[0].as_deref() == Some("名詞"))
                && !chain
                    .operators
                    .iter()
                    .any(|operator| operator.kind == "causative")
        })
        .map(|chain| chain.chain_id.clone())
        .collect();

    let mut candidates = Vec::with_capacity(prepared.candidates.len());
    for candidate in prepared.candidates.into_values() {
        let mut flags = 0u8;
        if candidate.minimal {
            flags |= candidate_flags::MINIMAL;
        }
        if candidate.structural_unit {
            flags |= candidate_flags::STRUCTURAL_UNIT;
        }
        if candidate
            .forms
            .first()
            .is_some_and(|q| q.kind == "author_ruby")
        {
            flags |= candidate_flags::AUTHOR_RUBY;
        }
        if candidate.formations.iter().any(|id| id == "l7_sub_token") {
            flags |= candidate_flags::L7_SUB_TOKEN;
        }
        let member_indices = candidate
            .members
            .into_iter()
            .map(|i| u16::try_from(i).map_err(|_| "单元语素索引超出 u16 上限".to_string()))
            .collect::<Result<Vec<_>, String>>()?;
        let start = u32::try_from(candidate.range[0]).map_err(|_| "候选起点超出 u32 上限")?;
        let end = u32::try_from(candidate.range[1]).map_err(|_| "候选终点超出 u32 上限")?;
        let cand_surface = surface(&prepared.chars, candidate.range);
        candidates.push(SkeletonCandidate {
            range: [start, end],
            surface: cand_surface,
            member_indices,
            lexical_core_ids: candidate.cores,
            source_formation_ids: candidate.formations,
            pos: candidate.pos,
            forms: candidate.forms,
            flags,
        });
    }

    Ok(UnitLookupSkeleton {
        schema: LOOKUP_SKELETON_SCHEMA.into(),
        source_revision,
        morpheme_ids,
        excluded_ranges,
        grammar_targets: prepared.grammar,
        sahen_chain_ids,
        candidates,
    })
}
