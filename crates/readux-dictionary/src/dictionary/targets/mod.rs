//! 词典查询目标（`LookupTargetGroup`）构建与多形式矩阵聚合。
//!
//! 按三阶段解耦拆分：
//! - Stage 1 闭包骨架：`skeleton`（`build_lookup_skeleton`、`UnitLookupSkeleton`）与 `candidates`
//! - Stage 2 词典合并：`grouping`（`resolve_skeleton` 与诊断路径 `finish_prepared_candidates`）
//! - Stage 3 无状态查词：`query`（`query_spec`、`query` 与 `report`）

mod candidates;
mod grouping;
mod query;
pub mod skeleton;

pub use candidates::prepare_candidates;
pub use grouping::resolve_skeleton;
pub use query::{query, query_spec, report};
pub use skeleton::{
    build_lookup_skeleton, candidate_flags, SkeletonCandidate, UnitLookupSkeleton,
    LOOKUP_SKELETON_SCHEMA,
};

use super::{
    lookup_state,
    model::{DictEntry, PosTag},
    target_source::DictionaryTargetSource,
};
use readux_nlp::{
    model::{MorphemeToken, PreL9DocumentView, QueryForm},
    morphology::MorphologyRole,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScopeConstraint {
    pub preceding: Option<String>,
    pub following: Option<String>,
    pub surface: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ComponentRole {
    pub surface: String,
    pub relative_range: [usize; 2],
    pub role: String,
    pub lookup_forms: Vec<QueryForm>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DictionaryMetadataHint {
    pub entry_id: String,
    pub headword: String,
    pub matched_forms: Vec<String>,
    pub readings: Vec<String>,
    pub pos_tags: Vec<String>,
    pub entry_kind: String,
    pub lexical_role: String,
    pub grammar_functions: Vec<String>,
    pub component_roles: Vec<ComponentRole>,
    pub scope_constraints: Vec<ScopeConstraint>,
    pub usage_tags: Vec<String>,
    pub compatibility: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatrixRequest {
    pub target_id: String,
    pub observed_form: String,
    pub lookup_forms: Vec<QueryForm>,
    pub reading_constraints: Vec<String>,
    pub pos_constraints: Option<PosTag>,
    pub metadata_entry_ids: Vec<String>,
    pub source_evidence: Vec<String>,
    pub dictionary_order: Vec<String>,
}

/// Stage 3 无状态查词请求规格：脱离 `DocumentSession` 与滑窗生命周期。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupQuerySpec {
    pub observed_form: String,
    pub lookup_forms: Vec<QueryForm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<PosTag>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupTarget {
    pub id: String,
    pub parent_outer_id: Option<String>,
    pub char_range: [usize; 2],
    pub surface: String,
    pub morpheme_ids: Vec<String>,
    pub lexical_core_ids: Vec<String>,
    pub source_formation_ids: Vec<String>,
    pub lookup_forms: Vec<QueryForm>,
    pub reading_evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<PosTag>,
    #[serde(default)]
    pub queryable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pos_evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metadata_hints: Vec<DictionaryMetadataHint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_request: Option<MatrixRequest>,
    pub decision: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrammarTarget {
    pub char_range: [usize; 2],
    pub context_range: [usize; 2],
    pub normalized_form: String,
    pub concept_id: Option<String>,
    pub chain_id: Option<String>,
    pub display_form: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupTargetGroup {
    pub schema: String,
    pub source_revision: String,
    pub anchor_range: [usize; 2],
    pub outer_targets: Vec<LookupTarget>,
    pub inner_targets: Vec<LookupTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidate_targets: Vec<LookupTarget>,
    pub grammar_targets: Vec<GrammarTarget>,
    pub excluded_ranges: Vec<[usize; 2]>,
    pub coverage_status: String,
    pub default_target_id: Option<String>,
}

/// 强类型且支持按 `target_id` O(1) 定位的查词目标组，用于消除查词时的全量 JSON 反序列化。
#[derive(Debug, Clone)]
pub struct IndexedLookupTargetGroup {
    pub group: LookupTargetGroup,
    index: HashMap<String, (u8, usize)>,
}

impl IndexedLookupTargetGroup {
    pub fn new(group: LookupTargetGroup) -> Self {
        let total =
            group.outer_targets.len() + group.inner_targets.len() + group.candidate_targets.len();
        let mut index = HashMap::with_capacity(total);
        for (i, t) in group.outer_targets.iter().enumerate() {
            index.entry(t.id.clone()).or_insert((0, i));
        }
        for (i, t) in group.inner_targets.iter().enumerate() {
            index.entry(t.id.clone()).or_insert((1, i));
        }
        for (i, t) in group.candidate_targets.iter().enumerate() {
            index.entry(t.id.clone()).or_insert((2, i));
        }
        Self { group, index }
    }

    pub fn find_target(&self, target_id: &str) -> Option<&LookupTarget> {
        let &(bucket, idx) = self.index.get(target_id)?;
        match bucket {
            0 => self.group.outer_targets.get(idx),
            1 => self.group.inner_targets.get(idx),
            2 => self.group.candidate_targets.get(idx),
            _ => None,
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        let targets = self.group.outer_targets.len()
            + self.group.inner_targets.len()
            + self.group.candidate_targets.len();
        targets * 640 + self.group.grammar_targets.len() * 128 + 1024
    }
}

#[derive(Clone)]
pub(super) struct Candidate {
    pub range: [usize; 2],
    pub forms: Vec<QueryForm>,
    pub members: Vec<usize>,
    pub cores: Vec<String>,
    pub formations: Vec<String>,
    pub pos: Option<PosTag>,
    pub minimal: bool,
    pub structural_unit: bool,
    pub hints: Vec<DictionaryMetadataHint>,
    pub has_lexical: bool,
    pub has_any_hint: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LookupTargetTiming {
    pub database_ms: f64,
}

/// 单遍预构建的查词目标候选集：用于将“词形候选生成”与“词典元数据批量判定”解耦，
/// 使分析 Worker 可在一次候选提取后按需向词典 Worker 拉取缺失词元数据，零重复计算。
pub struct PreparedTargetCandidates {
    pub(super) chars: Vec<char>,
    pub(super) anchor_range: [usize; 2],
    pub(super) excluded: Vec<[usize; 2]>,
    pub(super) excluded_prefix: Vec<u32>,
    pub(super) grammar: Vec<GrammarTarget>,
    pub(super) candidates: BTreeMap<[usize; 2], Candidate>,
    pub(super) words: HashSet<String>,
    pub(super) timing: LookupTargetTiming,
}

impl PreparedTargetCandidates {
    pub fn words(&self) -> &HashSet<String> {
        &self.words
    }

    pub fn finish(
        self,
        dictionary: &impl DictionaryTargetSource,
        document: &PreL9DocumentView<'_>,
        supplied_metadata: &[DictionaryMetadataHint],
        include_diagnostics: bool,
    ) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
        grouping::finish_prepared_candidates(
            self,
            dictionary,
            document,
            supplied_metadata,
            include_diagnostics,
        )
    }
}

pub fn build(
    dictionary: &impl DictionaryTargetSource,
    document: &PreL9DocumentView<'_>,
    anchor_range: [usize; 2],
    supplied_metadata: &[DictionaryMetadataHint],
) -> Result<LookupTargetGroup, String> {
    build_profiled(dictionary, document, anchor_range, supplied_metadata).map(|(group, _)| group)
}

pub fn build_profiled(
    dictionary: &impl DictionaryTargetSource,
    document: &PreL9DocumentView<'_>,
    anchor_range: [usize; 2],
    supplied_metadata: &[DictionaryMetadataHint],
) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
    build_profiled_with_options(
        dictionary,
        document,
        anchor_range,
        supplied_metadata,
        !supplied_metadata.is_empty(),
    )
}

pub fn build_profiled_with_options(
    dictionary: &impl DictionaryTargetSource,
    document: &PreL9DocumentView<'_>,
    anchor_range: [usize; 2],
    supplied_metadata: &[DictionaryMetadataHint],
    include_diagnostics: bool,
) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
    let prepared = prepare_candidates(document, anchor_range)?;
    grouping::finish_prepared_candidates(
        prepared,
        dictionary,
        document,
        supplied_metadata,
        include_diagnostics,
    )
}

pub(super) fn pos_from_identity(identity: &readux_nlp::phrase::GrammaticalIdentity) -> PosTag {
    let major = identity
        .ud_pos
        .to_unidic_pos_major(identity.subkind.as_deref())
        .to_owned();
    let sub1 = match identity.subkind.as_deref() {
        Some("common") => "普通名詞",
        Some("adverbial") => "副詞可能",
        Some("formal") => "普通名詞",
        Some("na_adjective") => "一般",
        Some("case") => "格助詞",
        Some("topic_focus") => "係助詞",
        Some("appositive_tte") => "副助詞",
        Some("parallel") => "並立助詞",
        Some("compound_case_head") => "格助詞",
        Some("discourse") | Some("coordinating") => "",
        _ => "",
    }
    .to_owned();
    PosTag {
        major,
        sub1,
        sub2: String::new(),
        sub3: String::new(),
    }
}

pub(super) fn same_phrase_bunsetsu(
    document: &PreL9DocumentView<'_>,
    left: [usize; 2],
    right: [usize; 2],
) -> bool {
    if document.phrase.bunsetsu.is_empty() {
        return true;
    }
    document
        .phrase
        .bunsetsu
        .iter()
        .any(|nb| nb.char_range[0] <= left[0] && right[1] <= nb.char_range[1])
}

pub(super) fn has_lexical_ancestor(
    chain: &readux_nlp::morphology::MorphologyChain,
    chains: &[readux_nlp::morphology::MorphologyChain],
) -> bool {
    let mut current = Some(chain);
    let mut visited = 0usize;
    while let Some(node) = current {
        if node.role == MorphologyRole::Lexical {
            return true;
        }
        visited += 1;
        if visited > chains.len() {
            break;
        }
        current = node
            .parent_chain_id
            .as_ref()
            .and_then(|parent_id| chains.iter().find(|c| &c.chain_id == parent_id));
    }
    false
}

#[inline]
pub(super) fn overlaps(left: [usize; 2], right: [usize; 2]) -> bool {
    left[0] < right[1] && right[0] < left[1]
}

#[inline]
pub(super) fn contains(outer: [usize; 2], inner: [usize; 2]) -> bool {
    outer[0] <= inner[0] && inner[1] <= outer[1]
}

#[inline]
pub(super) fn surface(chars: &[char], range: [usize; 2]) -> String {
    chars[range[0]..range[1]].iter().collect()
}

pub(super) fn pos(token: &MorphemeToken) -> PosTag {
    PosTag {
        major: token.pos[0].clone().unwrap_or_default(),
        sub1: token.pos[1].clone().unwrap_or_default(),
        sub2: token.pos[2].clone().unwrap_or_default(),
        sub3: token.pos[3].clone().unwrap_or_default(),
    }
}

pub(super) fn unique_forms(forms: impl IntoIterator<Item = QueryForm>) -> Vec<QueryForm> {
    let mut result = Vec::new();
    for form in forms {
        if !form.form.is_empty()
            && !result
                .iter()
                .any(|item: &QueryForm| item.form == form.form && item.reading == form.reading)
        {
            result.push(form);
        }
    }
    result
}

pub(super) fn form(value: String, reading: Option<String>, kind: &str) -> QueryForm {
    QueryForm {
        kind: kind.into(),
        form: value,
        reading_field: reading.as_ref().map(|_| {
            if kind == "author_ruby" {
                "author_ruby"
            } else {
                "lookup_evidence"
            }
            .into()
        }),
        reading,
    }
}

pub(super) fn lexical(hint: &DictionaryMetadataHint) -> bool {
    hint.lexical_role == "independent"
        && hint.compatibility != "incompatible"
        && hint.grammar_functions.is_empty()
}

pub(super) fn projected_core_indices(
    chain: &readux_nlp::morphology::MorphologyChain,
    tokens: &[MorphemeToken],
) -> Vec<usize> {
    let mut members = chain.core_morpheme_indices.clone();
    if chain.lookup_form.ends_with("する")
        && members.len() > 1
        && chain.operators.iter().any(|operator| {
            operator.kind == "causative"
                && tokens
                    .get(operator.source_morpheme_range[0])
                    .is_some_and(|token| token.lemma.as_deref() == Some("しめる"))
        })
    {
        if members
            .last()
            .and_then(|index| tokens.get(*index))
            .is_some_and(|token| token.surface == "せ")
        {
            members.pop();
        }
    }
    members
}

pub(super) fn token_forms(token: &MorphemeToken) -> Vec<QueryForm> {
    let inflected = token.query_forms.iter().any(|query| {
        matches!(query.kind.as_str(), "base" | "potential_lemma") && query.form != token.surface
    });
    let mut forms = token
        .query_forms
        .iter()
        .filter(|query| !inflected || query.kind != "observed")
        .filter(|query| {
            inflected
                || query
                    .reading
                    .as_ref()
                    .zip(token.reading.as_ref())
                    .is_none_or(|(reading, observed)| {
                        lookup_state::normalize_reading_identity(reading)
                            == lookup_state::normalize_reading_identity(observed)
                    })
        })
        .cloned()
        .map(|mut query| {
            if query.kind == "lemma" {
                if let Some(cleaned) = strip_unidic_foreign_lemma_suffix(&query.form) {
                    query.form = cleaned.to_string();
                }
            }
            query
        })
        .collect::<Vec<_>>();
    forms.sort_by_key(|query| {
        if query.kind == "potential_lemma" || (!inflected && query.kind == "observed") {
            0
        } else {
            match query.kind.as_str() {
                "base" => 1,
                "lemma" => 2,
                _ => 3,
            }
        }
    });
    if forms.is_empty() {
        forms.push(form(
            token.surface.clone(),
            token.reading.clone(),
            "observed",
        ));
    }
    unique_forms(forms)
}

/// 剥离 UniDic 外来语词元附加的 `-<ASCII原词>` 后缀（如 `コーヒー-coffee` → `コーヒー`），避免进入查询形列表。
fn strip_unidic_foreign_lemma_suffix(form: &str) -> Option<&str> {
    let (head, tail) = form.split_once('-')?;
    if head.is_empty() || tail.is_empty() || head.is_ascii() {
        return None;
    }
    if tail.is_ascii() && tail.bytes().any(|b| b.is_ascii_alphabetic()) {
        Some(head)
    } else {
        None
    }
}

#[cfg(test)]
mod foreign_lemma_tests {
    use super::strip_unidic_foreign_lemma_suffix;

    #[test]
    fn strips_unidic_foreign_lemma_suffix_without_touching_native_hyphens() {
        assert_eq!(
            strip_unidic_foreign_lemma_suffix("コーヒー-coffee"),
            Some("コーヒー")
        );
        assert_eq!(
            strip_unidic_foreign_lemma_suffix("ティーシャツ-T-shirt"),
            Some("ティーシャツ")
        );
        assert_eq!(strip_unidic_foreign_lemma_suffix("ゼロ-スピンドル"), None);
        assert_eq!(strip_unidic_foreign_lemma_suffix("Wi-Fi"), None);
        assert_eq!(strip_unidic_foreign_lemma_suffix("本-"), None);
    }
}

// 作者注音覆盖完整范围，间隙沿用假名正文或完整 token 的读音。
pub(super) fn annotated_reading(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    range: [usize; 2],
) -> Option<String> {
    let annotations = document
        .ruby_validations
        .iter()
        .filter(|ruby| overlaps(range, ruby.char_range))
        .collect::<Vec<_>>();
    if annotations.is_empty()
        || annotations
            .iter()
            .any(|ruby| !contains(range, ruby.char_range))
    {
        return None;
    }
    let gap_reading = |gap: [usize; 2]| -> Option<String> {
        if chars[gap[0]..gap[1]]
            .iter()
            .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー'))
        {
            return Some(surface(chars, gap));
        }
        let mut cursor = gap[0];
        let mut reading = String::new();
        for token in document
            .morphemes
            .iter()
            .filter(|token| overlaps(gap, token.char_range))
        {
            if token.char_range[0] != cursor || token.char_range[1] > gap[1] {
                return None;
            }
            reading.push_str(token.reading.as_deref()?);
            cursor = token.char_range[1];
        }
        (cursor == gap[1]).then_some(reading)
    };
    let mut cursor = range[0];
    let mut reading = String::new();
    for ruby in annotations {
        reading.push_str(&gap_reading([cursor, ruby.char_range[0]])?);
        reading.push_str(&ruby.ruby_reading);
        cursor = ruby.char_range[1];
    }
    reading.push_str(&gap_reading([cursor, range[1]])?);
    Some(readux_nlp::prepare::normalize_reading(&reading))
}

pub fn metadata(entry: &DictEntry) -> DictionaryMetadataHint {
    let tags = entry
        .header
        .pos_tags
        .iter()
        .chain(entry.metadata_pos_tags.iter())
        .map(|tag| tag.label.clone())
        .chain(entry.senses.iter().flat_map(|sense| {
            sense
                .tags
                .iter()
                .filter(|tag| tag.kind == "pos")
                .map(|tag| tag.label.clone())
        }))
        .collect::<Vec<_>>();
    let functional = tags
        .iter()
        .any(|tag| tag.contains("助動") || tag.contains("助詞"));
    let component = tags
        .iter()
        .any(|tag| tag.contains("接尾") || tag.contains("接頭"))
        || matches!(
            entry.entry_kind.as_str(),
            "prefix" | "suffix" | "bound_morpheme" | "kanji"
        );
    let substantive = !matches!(entry.entry_kind.as_str(), "navigation" | "redirect")
        && (entry.has_definition
            || !entry.senses.is_empty()
            || !entry.sections.is_empty()
            || !entry.content_blocks.is_empty());
    DictionaryMetadataHint {
        entry_id: entry.occurrence_id.clone(),
        headword: entry.headword.clone(),
        matched_forms: std::iter::once(entry.header.display_form.clone())
            .chain(entry.header.canonical_form.clone())
            .chain(
                entry
                    .header
                    .scoped_forms
                    .iter()
                    .map(|item| item.form.clone()),
            )
            .filter(|value| !value.is_empty())
            .collect(),
        readings: entry.reading.clone().into_iter().collect(),
        pos_tags: tags,
        entry_kind: entry.entry_kind.clone(),
        lexical_role: if functional {
            "functional"
        } else if component {
            "component"
        } else if substantive {
            "independent"
        } else {
            "unknown"
        }
        .into(),
        grammar_functions: Vec::new(),
        component_roles: Vec::new(),
        scope_constraints: Vec::new(),
        usage_tags: entry
            .header
            .usage_tags
            .iter()
            .map(|tag| tag.label.clone())
            .collect(),
        compatibility: if entry
            .match_evidence
            .as_ref()
            .is_some_and(|evidence| evidence.reading_match == "conflict")
        {
            "incompatible"
        } else {
            "compatible"
        }
        .into(),
    }
}

pub(super) fn scope_matches(
    hint: &DictionaryMetadataHint,
    chars: &[char],
    range: [usize; 2],
) -> bool {
    hint.scope_constraints.iter().all(|constraint| {
        constraint
            .surface
            .as_ref()
            .is_none_or(|value| *value == surface(chars, range))
            && constraint
                .preceding
                .as_ref()
                .is_none_or(|value| surface(chars, [0, range[0]]).ends_with(value))
            && constraint
                .following
                .as_ref()
                .is_none_or(|value| surface(chars, [range[1], chars.len()]).starts_with(value))
    })
}
