use super::{
    lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming, PosTag},
    target_source::{is_kana_query, normalize_reading, DictionaryTargetSource},
};
use readux_nlp::{
    model::{MorphemeToken, QueryForm, UnifiedDocument},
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
    pub pos_evidence: Vec<String>,
    pub metadata_hints: Vec<DictionaryMetadataHint>,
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
struct Candidate {
    range: [usize; 2],
    forms: Vec<QueryForm>,
    members: Vec<usize>,
    cores: Vec<String>,
    formations: Vec<String>,
    pos: Option<PosTag>,
    minimal: bool,
    structural_unit: bool,
    hints: Vec<DictionaryMetadataHint>,
    has_lexical: bool,
    has_any_hint: bool,
    reason: String,
}

fn pos_from_identity(identity: &readux_nlp::phrase::GrammaticalIdentity) -> PosTag {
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

fn same_phrase_bunsetsu(document: &UnifiedDocument, left: [usize; 2], right: [usize; 2]) -> bool {
    if document.phrase.bunsetsu.is_empty() {
        return true;
    }
    document
        .phrase
        .bunsetsu
        .iter()
        .any(|nb| nb.char_range[0] <= left[0] && right[1] <= nb.char_range[1])
}

fn has_lexical_ancestor(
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

fn overlaps(left: [usize; 2], right: [usize; 2]) -> bool {
    left[0] < right[1] && right[0] < left[1]
}
fn contains(outer: [usize; 2], inner: [usize; 2]) -> bool {
    outer[0] <= inner[0] && inner[1] <= outer[1]
}
fn surface(chars: &[char], range: [usize; 2]) -> String {
    chars[range[0]..range[1]].iter().collect()
}
fn pos(token: &MorphemeToken) -> PosTag {
    PosTag {
        major: token.pos[0].clone().unwrap_or_default(),
        sub1: token.pos[1].clone().unwrap_or_default(),
        sub2: token.pos[2].clone().unwrap_or_default(),
        sub3: token.pos[3].clone().unwrap_or_default(),
    }
}
fn unique_forms(forms: impl IntoIterator<Item = QueryForm>) -> Vec<QueryForm> {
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
fn form(value: String, reading: Option<String>, kind: &str) -> QueryForm {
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
fn lexical(hint: &DictionaryMetadataHint) -> bool {
    hint.lexical_role == "independent"
        && hint.compatibility != "incompatible"
        && hint.grammar_functions.is_empty()
}

fn projected_core_indices(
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

fn token_forms(token: &MorphemeToken) -> Vec<QueryForm> {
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

// 作者注音覆盖完整范围，间隙沿用假名正文或完整 token 的读音。
fn annotated_reading(
    document: &UnifiedDocument,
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

fn scope_matches(hint: &DictionaryMetadataHint, chars: &[char], range: [usize; 2]) -> bool {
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

#[derive(Debug, Clone, Copy, Default)]
pub struct LookupTargetTiming {
    pub database_ms: f64,
}

/// 单遍预构建的查词目标候选集：用于将“词形候选生成”与“词典元数据批量判定”解耦，
/// 使分析 Worker 可在一次候选提取后按需向词典 Worker 拉取缺失词元数据，零重复计算。
pub struct PreparedTargetCandidates {
    chars: Vec<char>,
    anchor_range: [usize; 2],
    excluded: Vec<[usize; 2]>,
    excluded_prefix: Vec<u32>,
    grammar: Vec<GrammarTarget>,
    candidates: BTreeMap<[usize; 2], Candidate>,
    words: HashSet<String>,
    timing: LookupTargetTiming,
}

impl PreparedTargetCandidates {
    pub fn words(&self) -> &HashSet<String> {
        &self.words
    }

    pub fn finish(
        self,
        dictionary: &impl DictionaryTargetSource,
        document: &UnifiedDocument,
        supplied_metadata: &[DictionaryMetadataHint],
        include_diagnostics: bool,
    ) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
        finish_prepared_candidates(self, dictionary, document, supplied_metadata, include_diagnostics)
    }
}

pub fn build(
    dictionary: &impl DictionaryTargetSource,
    document: &UnifiedDocument,
    anchor_range: [usize; 2],
    supplied_metadata: &[DictionaryMetadataHint],
) -> Result<LookupTargetGroup, String> {
    build_profiled(dictionary, document, anchor_range, supplied_metadata).map(|(group, _)| group)
}

pub fn build_profiled(
    dictionary: &impl DictionaryTargetSource,
    document: &UnifiedDocument,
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
    document: &UnifiedDocument,
    anchor_range: [usize; 2],
    supplied_metadata: &[DictionaryMetadataHint],
    include_diagnostics: bool,
) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
    let prepared = prepare_candidates(document, anchor_range)?;
    finish_prepared_candidates(
        prepared,
        dictionary,
        document,
        supplied_metadata,
        include_diagnostics,
    )
}

pub fn prepare_candidates(
    document: &UnifiedDocument,
    anchor_range: [usize; 2],
) -> Result<PreparedTargetCandidates, String> {
    let timing = LookupTargetTiming::default();
    let chars = document.text.chars().collect::<Vec<_>>();
    if anchor_range[0] >= anchor_range[1] || anchor_range[1] > chars.len() {
        return Err("查词范围超出正文".into());
    }
    let tokens = &document.morphemes;
    let lexical_chains = document
        .morphology
        .chains
        .iter()
        .filter(|chain| chain.role == MorphologyRole::Lexical)
        .collect::<Vec<_>>();
    let root_cores = lexical_chains
        .iter()
        .flat_map(|chain| projected_core_indices(chain, tokens))
        .collect::<HashSet<_>>();
    let interactive_function_members: HashSet<usize> = document
        .phrase
        .token_identities
        .iter()
        .filter(|ti| {
            ti.identity.ud_pos == readux_nlp::phrase::UdPos::Cconj
                || ti.identity.fixed_group.as_ref().is_some_and(|fg| {
                    matches!(
                        fg.group_kind.as_str(),
                        "discourse_conjunction"
                            | "coordinating_conjunction"
                            | "compound_case"
                            | "compound_connective"
                    )
                })
        })
        .map(|ti| ti.morpheme_index)
        .collect();
    let mut functional_members = document
        .morphology
        .chains
        .iter()
        .flat_map(|chain| {
            let owned_by_lexical = has_lexical_ancestor(chain, &document.morphology.chains);
            chain.morpheme_indices.iter().copied().filter(move |index| {
                if chain.role == MorphologyRole::Functional {
                    owned_by_lexical
                } else {
                    !chain.core_morpheme_indices.contains(index)
                }
            })
        })
        .filter(|index| !root_cores.contains(index) && !interactive_function_members.contains(index))
        .collect::<HashSet<_>>();
    for chain in &lexical_chains {
        let projected = projected_core_indices(chain, tokens)
            .into_iter()
            .collect::<HashSet<_>>();
        for index in &chain.core_morpheme_indices {
            if !projected.contains(index) {
                functional_members.insert(*index);
            }
        }
        for operator in &chain.operators {
            if operator.kind == "te_connection" {
                for index in &chain.morpheme_indices {
                    if tokens
                        .get(*index)
                        .is_some_and(|token| overlaps(token.char_range, operator.char_range))
                    {
                        functional_members.insert(*index);
                    }
                }
            }
        }
    }
    let te_ranges = document
        .morphology
        .chains
        .iter()
        .filter_map(|chain| {
            let parent = chain.parent_chain_id.as_ref().and_then(|id| {
                document
                    .morphology
                    .chains
                    .iter()
                    .find(|item| &item.chain_id == id)
            })?;
            let (operator, connector_kind) = chain.operators.iter().find_map(|operator| {
                readux_nlp::morphology_config::definition(&operator.kind)
                    .and_then(|entry| entry.connector.as_ref())
                    .map(|kind| (operator, kind))
            })?;
            let connector = parent
                .operators
                .iter()
                .find(|item| &item.kind == connector_kind)?;
            let absorb_connector = parent.core_morpheme_indices.len() <= 1
                && has_lexical_ancestor(parent, &document.morphology.chains);
            Some((
                [connector.char_range[0], operator.char_range[1]],
                chain.chain_id.clone(),
                absorb_connector,
            ))
        })
        .collect::<Vec<_>>();
    let mut excluded = Vec::new();
    let mut grammar = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if !overlaps(anchor_range, token.char_range) {
            continue;
        }
        if let Some((range, _, true)) = te_ranges
            .iter()
            .find(|(range, _, absorb)| *absorb && overlaps(*range, token.char_range))
        {
            excluded.push(token.char_range);
            if !contains(anchor_range, *range) {
                continue;
            }
            continue;
        }
        let functional = functional_members.contains(&index);
        if functional
            || matches!(token.pos[0].as_deref(), Some("記号" | "補助記号" | "空白"))
            || token.surface.chars().any(char::is_whitespace)
        {
            excluded.push(token.char_range);
            if functional {
                let chain = document
                    .morphology
                    .chains
                    .iter()
                    .find(|chain| chain.morpheme_indices.contains(&index));
                let explained = chain.is_some_and(|chain| {
                    chain.operators.iter().any(|operator| {
                        !readux_nlp::morphology_config::is_inflection(&operator.kind)
                            && contains(operator.char_range, token.char_range)
                    })
                });
                if !explained {
                    grammar.push(GrammarTarget {
                        char_range: token.char_range,
                        context_range: chain.map_or(token.char_range, |chain| chain.char_range),
                        normalized_form: token
                            .lemma
                            .clone()
                            .unwrap_or_else(|| token.surface.clone()),
                        concept_id: None,
                        chain_id: chain.map(|chain| chain.chain_id.clone()),
                        display_form: token.surface.clone(),
                    });
                }
            }
        }
    }
    for chain in &document.morphology.chains {
        for operator in &chain.operators {
            let construction_range = te_ranges
                .iter()
                .find(|(_, chain_id, absorb)| *absorb && chain_id == &chain.chain_id)
                .map(|(range, _, _)| *range);
            let target_range = construction_range.unwrap_or(operator.char_range);
            let sahen_body = chain.lookup_form.ends_with("する")
                && chain
                    .core_morpheme_indices
                    .first()
                    .and_then(|index| tokens.get(*index))
                    .is_some_and(|token| token.pos[0].as_deref() == Some("名詞"));
            if !overlaps(anchor_range, target_range)
                || matches!(
                    operator.kind.as_str(),
                    "initial_alternation" | "final_alternation"
                )
                || (operator.kind == "conjugation" && !sahen_body)
            {
                continue;
            }
            grammar.push(GrammarTarget {
                char_range: target_range,
                context_range: chain.char_range,
                normalized_form: operator
                    .normalized_form
                    .clone()
                    .unwrap_or_else(|| operator.kind.clone()),
                concept_id: Some(operator.concept_id.clone()),
                chain_id: Some(chain.chain_id.clone()),
                display_form: operator.label.clone(),
            });
        }
        if chain.role == MorphologyRole::Lexical && chain.lookup_form.ends_with("する") {
            for index in &chain.core_morpheme_indices {
                let Some(token) = tokens.get(*index) else {
                    continue;
                };
                if token.lemma.as_deref() != Some("為る") {
                    continue;
                }
                grammar.push(GrammarTarget {
                    char_range: token.char_range,
                    context_range: chain.char_range,
                    normalized_form: "する".into(),
                    concept_id: Some("morphology.chain".into()),
                    chain_id: Some(chain.chain_id.clone()),
                    display_form: token.surface.clone(),
                });
            }
        }
    }
    // 用前缀和数组将 valid / display_valid 从 O(N*E) 降至 O(1)。
    let mut excluded_prefix = vec![0u32; chars.len() + 1];
    for &[start, end] in &excluded {
        let s = start.min(chars.len());
        let e = end.min(chars.len());
        for slot in &mut excluded_prefix[s..e] {
            *slot = 1;
        }
    }
    let mut running = 0u32;
    for slot in &mut excluded_prefix {
        let cur = *slot;
        *slot = running;
        running += cur;
    }
    let mut display_invalid_prefix = vec![0u32; chars.len() + 1];
    for token in tokens {
        if matches!(token.pos[0].as_deref(), Some("記号" | "補助記号" | "空白"))
            || token.surface.chars().any(char::is_whitespace)
        {
            let s = token.char_range[0].min(chars.len());
            let e = token.char_range[1].min(chars.len());
            for slot in &mut display_invalid_prefix[s..e] {
                *slot = 1;
            }
        }
    }
    let mut d_running = 0u32;
    for slot in &mut display_invalid_prefix {
        let cur = *slot;
        *slot = d_running;
        d_running += cur;
    }
    let valid = |range: [usize; 2]| {
        contains(anchor_range, range)
            && range[0] <= range[1]
            && range[1] <= chars.len()
            && excluded_prefix[range[1]] == excluded_prefix[range[0]]
    };
    let display_valid = |range: [usize; 2]| {
        contains(anchor_range, range)
            && range[0] <= range[1]
            && range[1] <= chars.len()
            && display_invalid_prefix[range[1]] == display_invalid_prefix[range[0]]
    };
    let mut candidates: BTreeMap<[usize; 2], Candidate> = BTreeMap::new();
    for (index, token) in tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| valid(token.char_range))
    {
        let forms = token_forms(token);
        candidates.insert(
            token.char_range,
            Candidate {
                range: token.char_range,
                forms,
                members: vec![index],
                cores: Vec::new(),
                formations: Vec::new(),
                pos: Some(pos(token)),
                minimal: true,
                structural_unit: false,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            },
        );
    }
    for (index, token) in tokens.iter().enumerate().filter(|(index, token)| {
        functional_members.contains(index)
            && token.surface == "なら"
            && token.lemma.as_deref() == Some("だ")
            && contains(anchor_range, token.char_range)
    }) {
        candidates.insert(
            token.char_range,
            Candidate {
                range: token.char_range,
                forms: token_forms(token),
                members: vec![index],
                cores: Vec::new(),
                formations: Vec::new(),
                pos: Some(pos(token)),
                minimal: true,
                structural_unit: false,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            },
        );
    }
    // 无词汇父链的孤立功能链（如引号后独立「だった」、口语省略助动词及其后接续链）保留为可交互外层候选，避免沦为死区。
    for chain in document.morphology.chains.iter().filter(|chain| {
        chain.role == MorphologyRole::Functional
            && !has_lexical_ancestor(chain, &document.morphology.chains)
            && !chain
                .morpheme_indices
                .iter()
                .any(|idx| interactive_function_members.contains(idx))
    }) {
        if !valid(chain.char_range) || chain.morpheme_indices.is_empty() {
            continue;
        }
        let first = &tokens[chain.morpheme_indices[0]];
        let mut forms = token_forms(first);
        if chain.morpheme_indices.len() > 1 {
            let observed = surface(&chars, chain.char_range);
            forms.insert(0, form(observed, None, "orphan_functional"));
            forms = unique_forms(forms);
        }
        let candidate = candidates
            .entry(chain.char_range)
            .or_insert_with(|| Candidate {
                range: chain.char_range,
                forms,
                members: chain.morpheme_indices.clone(),
                cores: vec![chain.chain_id.clone()],
                formations: Vec::new(),
                pos: Some(pos(first)),
                minimal: true,
                structural_unit: false,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: "orphan_functional_chain".into(),
            });
        if !candidate.cores.contains(&chain.chain_id) {
            candidate.cores.push(chain.chain_id.clone());
        }
    }
    for chain in document
        .morphology
        .chains
        .iter()
        .filter(|chain| chain.role == MorphologyRole::Lexical)
    {
        let projected_members = projected_core_indices(chain, tokens);
        let members = &projected_members;
        let Some(first) = members.first().and_then(|index| tokens.get(*index)) else {
            continue;
        };
        let Some(last) = members.last().and_then(|index| tokens.get(*index)) else {
            continue;
        };
        let sahen_body = chain.lookup_form.ends_with("する")
            && first.pos[0].as_deref() == Some("名詞")
            && !chain
                .operators
                .iter()
                .any(|operator| operator.kind == "causative");
        let core_range = [first.char_range[0], last.char_range[1]];
        let chain_surface = surface(&chars, chain.char_range);
        let sahen_inflection = matches!(
            chain_surface.chars().last(),
            Some('る' | 'し' | 'た' | 'て')
        );
        let range = if sahen_body && sahen_inflection {
            chain.char_range
        } else {
            core_range
        };
        if !(if sahen_body {
            display_valid(range)
        } else {
            valid(range)
        }) || members
            .windows(2)
            .any(|pair| tokens[pair[0]].char_range[1] != tokens[pair[1]].char_range[0])
        {
            continue;
        }
        let canonical = chain
            .query_forms
            .iter()
            .find(|query| query.form == chain.lookup_form)
            .cloned()
            .unwrap_or_else(|| form(chain.lookup_form.clone(), None, "canonical"));
        let mut forms = if sahen_body {
            vec![canonical]
        } else if members.len() == 1 && chain.core_morpheme_indices.len() == 1 {
            token_forms(first)
        } else {
            vec![canonical]
        };
        if !sahen_body && (members.len() > 1 || chain.core_morpheme_indices.len() > 1) {
            forms.extend(
                chain
                    .query_forms
                    .iter()
                    .filter(|query| {
                        query.kind != "observed"
                            && !query.form.contains("為る")
                            && query.form != surface(&chars, range)
                    })
                    .cloned(),
            );
        }
        if sahen_body {
            forms.extend(token_forms(first));
        }
        let query_members = if sahen_body {
            tokens
                .iter()
                .enumerate()
                .filter(|(_, token)| overlaps(range, token.char_range))
                .map(|(index, _)| index)
                .collect()
        } else {
            members.clone()
        };
        let candidate = candidates.entry(range).or_insert_with(|| Candidate {
            range,
            forms: Vec::new(),
            members: query_members,
            cores: Vec::new(),
            formations: Vec::new(),
            pos: (!sahen_body).then(|| pos(first)),
            minimal: chain.status == "resolved" && chain.lookup_form != surface(&chars, range),
            structural_unit: false,
            hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
            reason: String::new(),
        });
        candidate.forms = unique_forms(forms);
        candidate.cores.push(chain.chain_id.clone());
        if !sahen_body
            && (chain.lookup_form.ends_with("する") || first.pos[0].as_deref() == Some("動詞"))
        {
            candidate.pos.as_mut().unwrap().major = "動詞".into();
        }
    }
    let mut atoms = candidates
        .values()
        .filter(|candidate| {
            candidate.members.len() == 1
                && !matches!(
                    candidate.pos.as_ref().map(|pos| pos.major.as_str()),
                    Some("助詞" | "助動詞" | "接続詞")
                )
        })
        .cloned()
        .collect::<Vec<_>>();
    atoms.sort_by_key(|candidate| candidate.range);
    // 仅在副词/拟态语紧邻「と」或命中 L7 AdverbialPhrase 时生成「〜と」整体候选，阻断「と」向右跨界误拼接（如「とご」）。
    for (index, token) in tokens.iter().enumerate().filter(|(_, token)| {
        token.surface == "と"
            && token.pos[0].as_deref() == Some("助詞")
            && contains(anchor_range, token.char_range)
    }) {
        if index == 0 {
            continue;
        }
        let prev = &tokens[index - 1];
        if prev.char_range[1] != token.char_range[0] || !valid(prev.char_range) {
            continue;
        }
        let prev_is_adverb = prev.pos[0].as_deref() == Some("副詞")
            || document.phrase.phrases.iter().any(|p| {
                p.kind == readux_nlp::phrase::PhraseKind::AdverbialPhrase
                    && p.char_range == [prev.char_range[0], token.char_range[1]]
            });
        if !prev_is_adverb {
            continue;
        }
        let range = [prev.char_range[0], token.char_range[1]];
        let observed = surface(&chars, range);
        let reading = prev
            .reading
            .as_ref()
            .zip(token.reading.as_ref())
            .map(|(a, b)| format!("{a}{b}"));
        candidates.entry(range).or_insert_with(|| Candidate {
            range,
            forms: unique_forms([
                form(observed.clone(), reading, "sequence"),
                form(observed, None, "sequence_exact"),
            ]),
            members: vec![index - 1, index],
            cores: Vec::new(),
            formations: Vec::new(),
            pos: Some(PosTag {
                major: "副詞".into(),
                sub1: String::new(),
                sub2: String::new(),
                sub3: String::new(),
            }),
            minimal: false,
            structural_unit: false,
            hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
            reason: String::new(),
        });
    }
    for start in 0..atoms.len() {
        for end in start + 1..atoms.len() {
            if atoms[end - 1].range[1] != atoms[end].range[0] {
                break;
            }
            let range = [atoms[start].range[0], atoms[end].range[1]];
            if !same_phrase_bunsetsu(document, atoms[start].range, atoms[end].range) {
                break;
            }
            let mut forms = Vec::new();
            if !tokens[atoms[end].members[0]]
                .query_forms
                .iter()
                .any(|query| {
                    query.kind == "base" && query.form != tokens[atoms[end].members[0]].surface
                })
            {
                forms.push(form(
                    surface(&chars, range),
                    atoms[start..=end]
                        .iter()
                        .map(|atom| tokens[atom.members[0]].reading.clone())
                        .collect::<Option<Vec<_>>>()
                        .map(|parts| parts.join("")),
                    "sequence",
                ));
                forms.push(form(surface(&chars, range), None, "sequence_exact"));
            }
            let observed = surface(&chars, range);
            if let Some(canonical) = match observed.as_str() {
                "ひとつ" => Some("一つ"),
                "ふたつ" => Some("二つ"),
                _ => None,
            } {
                forms.insert(0, form(canonical.into(), None, "canonical"));
            }
            let prefix = surface(&chars, [range[0], atoms[end].range[0]]);
            let prefix_reading = atoms[start..end]
                .iter()
                .map(|atom| tokens[atom.members[0]].reading.clone())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join(""));
            forms.extend(atoms[end].forms.iter().map(|query| {
                form(
                    format!("{prefix}{}", query.form),
                    prefix_reading
                        .as_ref()
                        .zip(query.reading.as_ref())
                        .map(|(prefix, reading)| format!("{prefix}{reading}")),
                    "sequence_base",
                )
            }));
            // 接头辞起始序列继承右侧主干词性，避免用首语素「接頭辞」覆写整体词性。
            let derived_pos = if atoms[start]
                .pos
                .as_ref()
                .is_some_and(|p| p.major == "接頭辞")
            {
                atoms[end].pos.clone()
            } else {
                atoms[start].pos.clone()
            };
            candidates.entry(range).or_insert_with(|| Candidate {
                range,
                forms: unique_forms(forms),
                members: atoms[start..=end]
                    .iter()
                    .flat_map(|atom| atom.members.clone())
                    .collect(),
                cores: Vec::new(),
                formations: Vec::new(),
                pos: derived_pos,
                minimal: false,
                structural_unit: false,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            });
        }
    }
    for ruby in &document.ruby_validations {
        let mut range = ruby.char_range;
        // 注音止于汉字时，保留同一名词 token 内的送假名，如本卦返《ほんけがえ》り。
        if let Some(last) = tokens.iter().find(|token| {
            token.char_range[0] < range[1]
                && range[1] < token.char_range[1]
                && matches!(token.pos[0].as_deref(), Some("名詞" | "接尾辞"))
                && chars[range[1]..token.char_range[1]]
                    .iter()
                    .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー'))
        }) {
            range[1] = last.char_range[1];
        }
        if !valid(range) {
            continue;
        }
        let members = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| overlaps(range, token.char_range))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if members.is_empty()
            || members.iter().any(|index| {
                matches!(
                    tokens[*index].pos[0].as_deref(),
                    Some("動詞" | "形容詞" | "助動詞" | "助詞")
                )
            })
        {
            continue;
        }
        let Some(reading) = annotated_reading(document, &chars, range) else {
            continue;
        };
        let candidate = candidates.entry(range).or_insert_with(|| Candidate {
            range,
            forms: Vec::new(),
            members,
            cores: Vec::new(),
            formations: Vec::new(),
            pos: None,
            minimal: true,
            structural_unit: false,
            hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
            reason: String::new(),
        });
        candidate.forms.insert(
            0,
            form(surface(&chars, range), Some(reading), "author_ruby"),
        );
        candidate.minimal = true;
        let boundary_members = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| token.char_range[0] >= range[0] && token.char_range[0] < range[1])
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for first_index in boundary_members.iter().copied().skip(1) {
            let boundary_range = [tokens[first_index].char_range[0], range[1]];
            let members = boundary_members
                .iter()
                .copied()
                .filter(|index| overlaps(boundary_range, tokens[*index].char_range))
                .collect::<Vec<_>>();
            if members.is_empty()
                || members.iter().any(|index| {
                    matches!(
                        tokens[*index].pos[0].as_deref(),
                        Some("動詞" | "形容詞" | "助動詞" | "助詞")
                    )
                })
            {
                continue;
            }
            let mut forms = vec![
                form(
                    surface(&chars, boundary_range),
                    None,
                    "ruby_dictionary_boundary",
                ),
                form(
                    surface(&chars, boundary_range),
                    Some(ruby.ruby_reading.clone()),
                    "author_ruby",
                ),
            ];
            if let Some(reading) = annotated_reading(document, &chars, boundary_range) {
                forms.insert(
                    0,
                    form(
                        surface(&chars, boundary_range),
                        Some(reading),
                        "author_ruby",
                    ),
                );
            }
            let candidate = candidates
                .entry(boundary_range)
                .or_insert_with(|| Candidate {
                    range: boundary_range,
                    forms: Vec::new(),
                    members,
                    cores: Vec::new(),
                    formations: Vec::new(),
                    pos: None,
                    minimal: true,
                    structural_unit: false,
                    hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                    reason: String::new(),
                });
            candidate.forms.extend(forms);
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
        }
    }
    if !document.ruby_validations.is_empty() {
        for candidate in candidates.values_mut() {
            let cand_surface = surface(&chars, candidate.range);
            if candidate.forms.iter().any(|query| query.form == cand_surface) {
                if let Some(reading) = annotated_reading(document, &chars, candidate.range) {
                    candidate.forms.insert(
                        0,
                        form(cand_surface, Some(reading), "author_ruby"),
                    );
                    candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
                }
            }
        }
    }
    for node in &document.formation.nodes {
        if contains(anchor_range, node.char_range) {
            let derived_pos = node.word.as_ref().and_then(|w| {
                w.output_pos
                    .first()
                    .and_then(|p| p.as_ref())
                    .map(|p| PosTag {
                        major: p.clone(),
                        sub1: w
                            .output_pos
                            .get(1)
                            .and_then(|s| s.clone())
                            .unwrap_or_default(),
                        sub2: String::new(),
                        sub3: String::new(),
                    })
            });
            let candidate = candidates
                .entry(node.char_range)
                .or_insert_with(|| Candidate {
                    range: node.char_range,
                    forms: Vec::new(),
                    members: node.morpheme_indices.clone(),
                    cores: Vec::new(),
                    formations: Vec::new(),
                    pos: derived_pos.clone(),
                    minimal: false,
                    structural_unit: false,
                    hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                    reason: String::new(),
                });
            if let Some(pos_tag) = derived_pos {
                if !matches!(pos_tag.major.as_str(), "接頭辞" | "接尾辞") {
                    candidate.pos = Some(pos_tag);
                }
            }
            candidate.formations.push(node.id.clone());
            if let Some(word) = &node.word {
                candidate.forms.extend(word.query_forms.clone());
                candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            }
        }
    }
    // 消费 L7.1 接辞构词与复合名词推导结果：保证无词典整词时仍保留整体范围与整体词类，并补充 B/A 级子词内部查词候选。
    for unit in &document.phrase.word_formations {
        if !valid(unit.char_range) {
            continue;
        }
        let unit_pos = pos_from_identity(&unit.overall_identity);
        let observed = surface(&chars, unit.char_range);
        let reading = unit
            .morpheme_indices
            .iter()
            .map(|&i| tokens[i].reading.clone())
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join(""));
        let candidate = candidates
            .entry(unit.char_range)
            .or_insert_with(|| Candidate {
                range: unit.char_range,
                forms: Vec::new(),
                members: unit.morpheme_indices.clone(),
                cores: Vec::new(),
                formations: Vec::new(),
                pos: Some(unit_pos.clone()),
                minimal: false,
                structural_unit: true,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            });
        // 以 L7 推导整体词类覆盖连续序列首语素 POS（修复「お墨付き」「可能性」「基本的」「対戦中」）。
        candidate.pos = Some(unit_pos);
        candidate.structural_unit = true;
        if !candidate.formations.contains(&unit.id) {
            candidate.formations.push(unit.id.clone());
        }
        if let Some(canonical) = match observed.as_str() {
            "ひとつ" => Some("一つ"),
            "ふたつ" => Some("二つ"),
            _ => None,
        } {
            candidate.forms.insert(0, form(canonical.into(), None, "canonical"));
        }
        candidate.forms.push(form(observed.clone(), reading, "word_formation"));
        candidate.forms.push(form(observed, None, "word_formation_exact"));
        candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));

        // 注入 Sudachi B/A 级子词作为内部可查候选（如「線状降水帯」中的「降水帯」）。
        for level in &unit.sub_token_levels {
            for &sub_range in level {
                if sub_range == unit.char_range
                    || sub_range[0] >= sub_range[1]
                    || !contains(unit.char_range, sub_range)
                    || !valid(sub_range)
                {
                    continue;
                }
                let sub_members: Vec<usize> = tokens
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| overlaps(sub_range, t.char_range))
                    .map(|(i, _)| i)
                    .collect();
                if sub_members.is_empty() {
                    continue;
                }
                let sub_surface = surface(&chars, sub_range);
                let sub_reading = sub_members
                    .iter()
                    .map(|&i| tokens[i].reading.clone())
                    .collect::<Option<Vec<_>>>()
                    .map(|parts| parts.join(""));
                let sub_candidate = candidates.entry(sub_range).or_insert_with(|| Candidate {
                    range: sub_range,
                    forms: Vec::new(),
                    members: sub_members,
                    cores: Vec::new(),
                    formations: Vec::new(),
                    pos: Some(PosTag {
                        major: "名詞".into(),
                        sub1: String::new(),
                        sub2: String::new(),
                        sub3: String::new(),
                    }),
                    minimal: true,
                    structural_unit: false,
                    hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                    reason: String::new(),
                });
                sub_candidate.minimal = true;
                sub_candidate.forms.push(form(sub_surface.clone(), sub_reading, "sub_token"));
                sub_candidate.forms.push(form(sub_surface, None, "sub_token_exact"));
                sub_candidate.forms = unique_forms(std::mem::take(&mut sub_candidate.forms));
                if !sub_candidate.formations.iter().any(|id| id == "l7_sub_token") {
                    sub_candidate.formations.push("l7_sub_token".into());
                }
            }
        }
    }
    // 消费 L7.1 独立话语接续词（如「だから」「それでも」「しかしながら」）及复合功能表达（如「について」「を通じて」），
    // 为其建立整体外层候选与语法说明入口，消除不可点击断层。
    let mut seen_fixed_heads: HashSet<usize> = HashSet::new();
    for ti in &document.phrase.token_identities {
        if let Some(fg) = &ti.identity.fixed_group {
            if !seen_fixed_heads.insert(fg.head_morpheme_index) {
                continue;
            }
            if !matches!(
                fg.group_kind.as_str(),
                "discourse_conjunction"
                    | "coordinating_conjunction"
                    | "compound_case"
                    | "compound_connective"
            ) {
                continue;
            }
            let Some(&first_m) = fg.member_morpheme_indices.first() else {
                continue;
            };
            let Some(&last_m) = fg.member_morpheme_indices.last() else {
                continue;
            };
            let group_range = [tokens[first_m].char_range[0], tokens[last_m].char_range[1]];
            if !valid(group_range) {
                continue;
            }
            let head_ident = &document.phrase.token_identities[fg.head_morpheme_index].identity;
            let group_pos = pos_from_identity(head_ident);
            let reading = fg
                .member_morpheme_indices
                .iter()
                .map(|&i| tokens[i].reading.clone())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join(""));
            let candidate = candidates.entry(group_range).or_insert_with(|| Candidate {
                range: group_range,
                forms: Vec::new(),
                members: fg.member_morpheme_indices.clone(),
                cores: Vec::new(),
                formations: Vec::new(),
                pos: Some(group_pos.clone()),
                minimal: true,
                structural_unit: true,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            });
            candidate.pos = Some(group_pos);
            candidate.minimal = true;
            candidate.structural_unit = true;
            candidate.forms.push(form(fg.surface.clone(), reading, "fixed_group"));
            candidate.forms.push(form(fg.surface.clone(), None, "fixed_group_exact"));
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            grammar.push(GrammarTarget {
                char_range: group_range,
                context_range: group_range,
                normalized_form: fg.surface.clone(),
                concept_id: Some(format!("grammar.{}.{}", fg.group_kind, fg.surface)),
                chain_id: None,
                display_form: fg.surface.clone(),
            });
        } else if ti.identity.ud_pos == readux_nlp::phrase::UdPos::Cconj && valid(ti.char_range) {
            let group_pos = pos_from_identity(&ti.identity);
            let token = &tokens[ti.morpheme_index];
            let candidate = candidates.entry(ti.char_range).or_insert_with(|| Candidate {
                range: ti.char_range,
                forms: token_forms(token),
                members: vec![ti.morpheme_index],
                cores: Vec::new(),
                formations: Vec::new(),
                pos: Some(group_pos.clone()),
                minimal: true,
                structural_unit: true,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            });
            candidate.pos = Some(group_pos);
            candidate.minimal = true;
            candidate.structural_unit = true;
        }
    }
    for chain in document
        .morphology
        .chains
        .iter()
        .filter(|chain| chain.role == MorphologyRole::Functional)
    {
        let is_renyo = chain.operators.iter().any(|op| {
            readux_nlp::morphology_config::definition(&op.kind)
                .is_some_and(|entry| entry.compound_candidate)
        });
        if !is_renyo {
            continue;
        }
        let Some(parent_id) = &chain.parent_chain_id else {
            continue;
        };
        let root_lexical = {
            let mut cur = chain.parent_chain_id.as_ref();
            let mut root = None;
            while let Some(id) = cur {
                if let Some(c) = document
                    .morphology
                    .chains
                    .iter()
                    .find(|item| &item.chain_id == id)
                {
                    if c.role == MorphologyRole::Lexical {
                        root = Some(c);
                        break;
                    }
                    cur = c.parent_chain_id.as_ref();
                } else {
                    break;
                }
            }
            root
        };
        let Some(parent) = root_lexical.or_else(|| {
            document
                .morphology
                .chains
                .iter()
                .find(|c| &c.chain_id == parent_id)
        }) else {
            continue;
        };
        let compound_core_end = chain
            .core_morpheme_indices
            .last()
            .and_then(|&i| tokens.get(i))
            .map(|t| t.char_range[1])
            .unwrap_or(chain.char_range[1]);
        let compound_core_range = [parent.char_range[0], compound_core_end];
        let has_subsequent_inflection = chain.char_range[1] > compound_core_end;
        let compound_full_range = [parent.char_range[0], chain.char_range[1]];
        for (range, with_inflection) in [(compound_core_range, false), (compound_full_range, true)]
        {
            if !contains(anchor_range, range) {
                continue;
            }
            if with_inflection && !has_subsequent_inflection {
                continue;
            }
            let compound_canonical = format!("{}{}", parent.surface_form, chain.dictionary_form);
            let compound_surface = surface(&chars, range);
            let forms = vec![
                form(compound_canonical.clone(), None, "compound_canonical"),
                form(compound_surface.clone(), None, "compound_surface"),
            ];
            let members: Vec<usize> = tokens
                .iter()
                .enumerate()
                .filter(|(_, t)| overlaps(range, t.char_range))
                .map(|(i, _)| i)
                .collect();
            let candidate = candidates.entry(range).or_insert_with(|| Candidate {
                range,
                forms: Vec::new(),
                members: members.clone(),
                cores: vec![parent.chain_id.clone(), chain.chain_id.clone()],
                formations: Vec::new(),
                pos: Some(PosTag {
                    major: "動詞".into(),
                    sub1: String::new(),
                    sub2: String::new(),
                    sub3: String::new(),
                }),
                minimal: false,
                structural_unit: false,
                hints: Vec::new(),
has_lexical: false,
has_any_hint: false,
                reason: String::new(),
            });
            candidate.forms.extend(forms);
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            if !candidate.cores.contains(&parent.chain_id) {
                candidate.cores.push(parent.chain_id.clone());
            }
        }
    }
    let words = candidates
        .values()
        .flat_map(|candidate| candidate.forms.iter().map(|query| query.form.clone()))
        .collect::<HashSet<_>>();

    Ok(PreparedTargetCandidates {
        chars,
        anchor_range,
        excluded,
        excluded_prefix,
        grammar,
        candidates,
        words,
        timing,
    })
}

fn finish_prepared_candidates(
    prepared: PreparedTargetCandidates,
    dictionary: &impl DictionaryTargetSource,
    document: &UnifiedDocument,
    supplied_metadata: &[DictionaryMetadataHint],
    include_diagnostics: bool,
) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
    let PreparedTargetCandidates {
        chars,
        anchor_range,
        excluded,
        excluded_prefix,
        grammar,
        mut candidates,
        words,
        #[allow(unused_mut)]
        mut timing,
    } = prepared;
    let tokens = &document.morphemes;
    let valid = |range: [usize; 2]| {
        contains(anchor_range, range)
            && range[0] <= range[1]
            && range[1] <= chars.len()
            && excluded_prefix[range[1]] == excluded_prefix[range[0]]
    };

    #[cfg(not(target_arch = "wasm32"))]
    let database_started = std::time::Instant::now();

    if supplied_metadata.is_empty() && !include_diagnostics {
        let meta_by_word = dictionary.lookup_target_metadata_batch(&words);
        for candidate in candidates.values_mut() {
            for query in &candidate.forms {
                let Some(entries) = meta_by_word.get(&query.form) else {
                    continue;
                };
                if entries.is_empty() {
                    continue;
                }
                let target_form_key = lookup_state::normalize_form_identity(&query.form);
                let alias_reading_key = query
                    .reading
                    .as_deref()
                    .filter(|v| !v.is_empty() && *v != "*")
                    .or_else(|| {
                        is_kana_query(&query.form).then_some(query.form.as_str())
                    })
                    .map(lookup_state::normalize_reading_identity);
                let requested_reading_lookup = query
                    .reading
                    .as_deref()
                    .filter(|v| !v.is_empty() && *v != "*")
                    .map(normalize_reading);

                for meta in entries.iter() {
                    if meta.is_explicit_alias {
                        if let (Some(req), Some(actual)) = (
                            alias_reading_key.as_deref(),
                            meta.normalized_reading_identity.as_deref(),
                        ) {
                            if req != actual {
                                continue;
                            }
                        }
                    } else if !meta
                        .normalized_match_forms
                        .iter()
                        .any(|f| f == &target_form_key)
                    {
                        continue;
                    }
                    if let (Some(req), Some(actual)) = (
                        requested_reading_lookup.as_deref(),
                        meta.normalized_reading_lookup.as_deref(),
                    ) {
                        if req != actual {
                            continue;
                        }
                    }
                    candidate.has_any_hint = true;
                    if meta.lexical {
                        candidate.has_lexical = true;
                        break;
                    }
                }
                if candidate.has_lexical {
                    break;
                }
            }
            candidate.reason = if candidate
                .forms
                .first()
                .is_some_and(|query| query.kind == "author_ruby")
            {
                "author_ruby"
            } else if candidate.has_lexical {
                "dictionary_lexical_entry"
            } else if candidate.has_any_hint {
                "nonlexical_entry"
            } else {
                "no_entry"
            }
            .into();
        }
    } else {
        let exact = dictionary.contains_exact_batch(&words);
        let mut lookup_cache: HashMap<(String, Option<String>), Vec<DictEntry>> = HashMap::new();
        for candidate in candidates.values_mut() {
            let mut seen = HashSet::new();
            for query in &candidate.forms {
                if !exact.contains(&query.form) {
                    continue;
                }
                let key = (query.form.clone(), query.reading.clone());
                let entries = lookup_cache.entry(key).or_insert_with(|| {
                    dictionary
                        .lookup_exact_form_profiled_with_pos(
                            &query.form,
                            query.reading.as_deref(),
                            None,
                        )
                        .0
                });
                for entry in entries {
                    let hint = supplied_metadata
                        .iter()
                        .find(|hint| hint.entry_id == entry.occurrence_id)
                        .cloned()
                        .unwrap_or_else(|| metadata(entry));
                    if !lookup_state::entry_matches_form(entry, &query.form) {
                        continue;
                    }
                    if hint.compatibility == "incompatible" {
                        continue;
                    }
                    if !seen.insert(entry.occurrence_id.clone()) {
                        continue;
                    }
                    if scope_matches(&hint, &chars, candidate.range) {
                        if lexical(&hint) {
                            candidate.has_lexical = true;
                        }
                        candidate.has_any_hint = true;
                        candidate.hints.push(hint);
                    }
                }
            }
            candidate.hints.sort_by_key(|hint| {
                (
                    !lexical(hint),
                    hint.compatibility != "compatible",
                    hint.entry_kind != "proper_name",
                    !hint.usage_tags.is_empty(),
                )
            });
            candidate.reason = if candidate
                .forms
                .first()
                .is_some_and(|query| query.kind == "author_ruby")
            {
                "author_ruby"
            } else if candidate.has_lexical {
                "dictionary_lexical_entry"
            } else if candidate
                .hints
                .iter()
                .any(|hint| hint.compatibility == "incompatible")
            {
                "incompatible"
            } else if candidate.has_any_hint {
                "nonlexical_entry"
            } else {
                "no_entry"
            }
            .into();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        timing.database_ms = database_started.elapsed().as_secs_f64() * 1000.0;
    }
    let candidates = candidates.into_values().collect::<Vec<_>>();
    // 按起始字符偏移分桶，将外层与内层目标选择从 O(L*C) 降至 O(C)。
    let mut by_start: Vec<Vec<usize>> = vec![Vec::new(); chars.len() + 1];
    for (idx, candidate) in candidates.iter().enumerate() {
        if candidate.range[0] <= chars.len() {
            by_start[candidate.range[0]].push(idx);
        }
    }
    let mut outer = Vec::new();
    let mut cursor = anchor_range[0];
    while cursor < anchor_range[1] {
        let bucket = &by_start[cursor];
        let best_lexical = bucket
            .iter()
            .map(|&i| &candidates[i])
            .filter(|candidate| candidate.has_lexical)
            .max_by_key(|candidate| {
                (
                    candidate.range[1],
                    !candidate.cores.is_empty(),
                    !candidate.formations.is_empty(),
                )
            });
        let best_structural = bucket
            .iter()
            .map(|&i| &candidates[i])
            .filter(|candidate| candidate.structural_unit)
            .max_by_key(|candidate| candidate.range[1]);
        let next = match (best_lexical, best_structural) {
            (Some(lex), Some(stru)) if stru.range[1] > lex.range[1] => Some(stru),
            (Some(lex), _) => Some(lex),
            (None, Some(stru)) => Some(stru),
            (None, None) => bucket
                .iter()
                .map(|&i| &candidates[i])
                .filter(|candidate| {
                    candidate.minimal
                        && candidate.reason == "author_ruby"
                        && !(candidate.range[0]..candidate.range[1]).any(|pos| {
                            by_start[pos].iter().any(|&j| {
                                let other = &candidates[j];
                                other.range != candidate.range
                                    && contains(candidate.range, other.range)
                                    && other.has_lexical
                            })
                        })
                })
                .max_by_key(|candidate| candidate.range[1])
                .or_else(|| {
                    bucket
                        .iter()
                        .map(|&i| &candidates[i])
                        .filter(|candidate| candidate.minimal)
                        .max_by_key(|candidate| (!candidate.cores.is_empty(), candidate.range[1]))
                }),
        };
        if let Some(candidate) = next {
            outer.push(target(
                candidate,
                &chars,
                tokens,
                None,
                if candidate.has_lexical {
                    "accepted"
                } else {
                    "fallback"
                },
                include_diagnostics,
            ));
            cursor = candidate.range[1];
        } else {
            cursor += 1;
        }
    }
    let sahen_chain_ids: HashSet<&str> = document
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
        .map(|chain| chain.chain_id.as_str())
        .collect();
    let mut inner = Vec::new();
    for parent in &outer {
        if parent
            .lexical_core_ids
            .iter()
            .any(|id| sahen_chain_ids.contains(id.as_str()))
        {
            continue;
        }
        for pos in parent.char_range[0]..parent.char_range[1] {
            for &idx in &by_start[pos] {
                let candidate = &candidates[idx];
                if candidate.range == parent.char_range
                    || !contains(parent.char_range, candidate.range)
                {
                    continue;
                }
                if candidate.members.len() > 1
                    && !candidate.has_lexical
                    && !candidate.formations.iter().any(|id| id == "l7_sub_token")
                {
                    continue;
                }
                let component = !candidate.minimal && !candidate.has_lexical;
                inner.push(target(
                    candidate,
                    &chars,
                    tokens,
                    Some(&parent.id),
                    if component { "component" } else { "queryable" },
                    include_diagnostics,
                ));
            }
        }
        if include_diagnostics {
            for hint in &parent.metadata_hints {
                for component in &hint.component_roles {
                    let range = [
                        parent.char_range[0] + component.relative_range[0],
                        parent.char_range[0] + component.relative_range[1],
                    ];
                    if range[0] >= range[1]
                        || !contains(parent.char_range, range)
                        || !valid(range)
                        || surface(&chars, range) != component.surface
                    {
                        continue;
                    }
                    if inner.iter().any(|target| {
                        target.parent_outer_id.as_ref() == Some(&parent.id)
                            && target.char_range == range
                    }) {
                        continue;
                    }
                    let candidate = Candidate {
                        range,
                        forms: component.lookup_forms.clone(),
                        members: tokens
                            .iter()
                            .enumerate()
                            .filter(|(_, token)| overlaps(range, token.char_range))
                            .map(|(index, _)| index)
                            .collect(),
                        cores: Vec::new(),
                        formations: Vec::new(),
                        pos: None,
                        minimal: false,
                        structural_unit: false,
                        hints: vec![hint.clone()],
                        has_lexical: lexical(hint),
                        has_any_hint: true,
                        reason: "dictionary_component".into(),
                    };
                    inner.push(target(
                        &candidate,
                        &chars,
                        tokens,
                        Some(&parent.id),
                        if component.role == "independent" {
                            "queryable"
                        } else {
                            "component"
                        },
                        include_diagnostics,
                    ));
                }
            }
        }
    }
    let pending = if include_diagnostics {
        candidates
            .iter()
            .filter(|candidate| {
                (!candidate.formations.is_empty() || !candidate.cores.is_empty())
                    && !candidate.has_lexical
            })
            .map(|candidate| {
                target(
                    candidate,
                    &chars,
                    tokens,
                    None,
                    if candidate.reason == "no_entry" {
                        "pending"
                    } else {
                        "rejected"
                    },
                    include_diagnostics,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let default_target_id = outer
        .iter()
        .max_by_key(|target| {
            (
                target.decision == "accepted",
                target.char_range[1] - target.char_range[0],
                std::cmp::Reverse(target.char_range[0]),
            )
        })
        .map(|target| target.id.clone());
    let mut rev_hasher = readux_nlp::external::FastHasher128::new();
    rev_hasher.update_str(&document.id);
    rev_hasher.update_usize(document.morphology.chains.len());
    rev_hasher.update_usize(document.formation.nodes.len());
    rev_hasher.update_str(&document.phrase.schema);
    rev_hasher.update_usize(document.phrase.word_formations.len());
    rev_hasher.update_usize(document.ruby_validations.len());
    Ok((
        LookupTargetGroup {
            schema: "readux.lookup-targets.v1".into(),
            source_revision: rev_hasher.finish_hex(),
            anchor_range,
            outer_targets: outer,
            inner_targets: inner,
            candidate_targets: pending,
            grammar_targets: grammar,
            excluded_ranges: excluded,
            coverage_status: "complete".into(),
            default_target_id,
        },
        timing,
    ))
}

fn target(
    candidate: &Candidate,
    chars: &[char],
    tokens: &[MorphemeToken],
    parent: Option<&String>,
    decision: &str,
    include_diagnostics: bool,
) -> LookupTarget {
    let id = format!(
        "lookup:{}:{}:{}",
        candidate.range[0],
        candidate.range[1],
        if parent.is_some() { "inner" } else { "outer" }
    );
    let observed = surface(chars, candidate.range);
    let mut readings = Vec::new();
    for query in &candidate.forms {
        if let Some(reading) = &query.reading {
            if !readings.contains(reading) {
                readings.push(reading.clone());
            }
        }
    }
    readings.sort();
    let sources = if include_diagnostics {
        candidate
            .cores
            .iter()
            .chain(&candidate.formations)
            .cloned()
            .chain(
                candidate
                    .members
                    .iter()
                    .map(|index| tokens[*index].id.clone()),
            )
            .collect()
    } else {
        Vec::new()
    };
    LookupTarget {
        id: id.clone(),
        parent_outer_id: parent.cloned(),
        char_range: candidate.range,
        surface: observed.clone(),
        morpheme_ids: candidate
            .members
            .iter()
            .map(|index| tokens[*index].id.clone())
            .collect(),
        lexical_core_ids: candidate.cores.clone(),
        source_formation_ids: candidate.formations.clone(),
        lookup_forms: candidate.forms.clone(),
        reading_evidence: readings.clone(),
        pos_evidence: candidate
            .pos
            .as_ref()
            .map(|pos| vec![pos.major.clone(), pos.sub1.clone()])
            .unwrap_or_default(),
        metadata_hints: if include_diagnostics {
            candidate.hints.clone()
        } else {
            Vec::new()
        },
        matrix_request: (!matches!(decision, "component" | "pending" | "rejected")).then(|| {
            MatrixRequest {
                target_id: id,
                observed_form: observed,
                lookup_forms: candidate.forms.clone(),
                reading_constraints: if include_diagnostics {
                    readings
                } else {
                    Vec::new()
                },
                pos_constraints: candidate.pos.clone(),
                metadata_entry_ids: if include_diagnostics {
                    candidate
                        .hints
                        .iter()
                        .filter(|hint| lexical(hint))
                        .map(|hint| hint.entry_id.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                source_evidence: sources,
                dictionary_order: Vec::new(),
            }
        }),
        decision: decision.into(),
        reason: candidate.reason.clone(),
    }
}

pub fn query(
    dictionary: &impl DictionaryTargetSource,
    request: &MatrixRequest,
    selected_form: Option<&str>,
) -> DictionaryLookup {
    let mut merged = DictionaryLookup {
        query: request
            .lookup_forms
            .first()
            .map(|form| form.form.clone())
            .unwrap_or_default(),
        observed_form: Some(request.observed_form.clone()),
        reading: request
            .lookup_forms
            .first()
            .and_then(|form| form.reading.clone()),
        pos: request.pos_constraints.clone(),
        selected_form_id: None,
        mode: "lookup_target".into(),
        forms: Vec::new(),
        dictionary_names: dictionary.names(),
        entries: Vec::new(),
        timing: Some(DictionaryLookupTiming::default()),
    };
    let mut entries = Vec::new();
    let mut selected_by_reading = false;
    let mut seen_forms = HashSet::new();
    for form in request
        .lookup_forms
        .iter()
        .filter(|form| seen_forms.insert((form.form.clone(), form.reading.clone())))
    {
        let preferred_form = selected_form.or_else(|| {
            if !selected_by_reading {
                merged.selected_form_id.as_deref()
            } else {
                None
            }
        });
        let matrix = dictionary.lookup_matrix_profiled(
            &form.form,
            Some(&request.observed_form),
            form.reading.as_deref(),
            request.pos_constraints.as_ref(),
            preferred_form,
            &request.dictionary_order,
        );
        if let (Some(total), Some(current)) = (merged.timing.as_mut(), matrix.timing.as_ref()) {
            merge_timing(total, current);
        }
        let explicit_match = matrix.forms.iter().find(|group| {
            group.normalized_form == lookup_state::normalize_form_identity(&form.form)
                && group
                    .dictionaries
                    .iter()
                    .any(|dictionary| dictionary.available)
                && form.reading.as_ref().is_none_or(|reading| {
                    group.readings.iter().any(|actual| {
                        lookup_state::normalize_reading_identity(actual)
                            == lookup_state::normalize_reading_identity(reading)
                    })
                })
        });
        if merged.selected_form_id.is_none() {
            merged.selected_form_id = matrix.selected_form_id.clone();
            merged.reading = form.reading.clone();
            selected_by_reading =
                is_kana_query(&form.form) && explicit_match.is_none();
        }
        // 同音发现之后仍须考虑来源明确提供的词元，如ある → 有る。
        if selected_by_reading {
            if let Some(group) = explicit_match {
                if selected_form.is_none() {
                    merged.selected_form_id = Some(group.form_id.clone());
                }
                merged.query = form.form.clone();
                merged.reading = form.reading.clone();
                selected_by_reading = false;
            }
        }
        for group in matrix.forms {
            if let Some(existing) = merged
                .forms
                .iter_mut()
                .find(|existing| existing.form_id == group.form_id)
            {
                for reading in group.readings {
                    if !existing.readings.contains(&reading) {
                        existing.readings.push(reading);
                    }
                }
                for evidence in group.evidence {
                    if !existing.evidence.contains(&evidence) {
                        existing.evidence.push(evidence);
                    }
                }
                for variant in group.variants {
                    if !existing.variants.contains(&variant) {
                        existing.variants.push(variant);
                    }
                }
                for availability in group.dictionaries {
                    if let Some(current) = existing
                        .dictionaries
                        .iter_mut()
                        .find(|current| current.dictionary_name == availability.dictionary_name)
                    {
                        current.available |= availability.available;
                    }
                }
            } else {
                merged.forms.push(group);
            }
        }
        for entry in matrix.entries {
            if !entries
                .iter()
                .any(|existing: &DictEntry| existing.occurrence_id == entry.occurrence_id)
            {
                entries.push(entry);
            }
        }
    }
    if let Some(selected) = selected_form {
        merged.selected_form_id = merged
            .forms
            .iter()
            .find(|form| form.form_id == selected || form.display_form == selected)
            .map(|form| form.form_id.clone());
    }
    if let Some(active) = merged
        .forms
        .iter()
        .find(|form| Some(&form.form_id) == merged.selected_form_id.as_ref())
    {
        merged.entries = entries
            .into_iter()
            .filter(|entry| lookup_state::entry_matches_form(entry, &active.display_form))
            .collect();
        let normalized_reading = merged
            .reading
            .as_deref()
            .map(normalize_reading);
        super::target_source::rank_entries(
            &mut merged.entries,
            &merged.query,
            normalized_reading.as_deref(),
            request.pos_constraints.as_ref(),
        );
        merged.entries =
            super::aggregate::sort_definitions(merged.entries, &request.dictionary_order);
    }
    merged
}

fn merge_timing(target: &mut DictionaryLookupTiming, source: &DictionaryLookupTiming) {
    target.resource_wait_ms += source.resource_wait_ms;
    target.service_ms += source.service_ms;
    target.redirect_ms += source.redirect_ms;
    target.sqlite_ms += source.sqlite_ms;
    target.definition_ms += source.definition_ms;
    target.presentation_ms += source.presentation_ms;
    target.definition_cache_hits += source.definition_cache_hits;
    target.definition_cache_misses += source.definition_cache_misses;
    target.entries += source.entries;
}

pub fn report(
    dictionary: &impl DictionaryTargetSource,
    group: &LookupTargetGroup,
) -> Result<serde_json::Value, String> {
    let mut result = serde_json::to_value(group).map_err(|error| error.to_string())?;
    for (row, target) in result["outer_targets"]
        .as_array_mut()
        .ok_or("查询目标序列化失败")?
        .iter_mut()
        .zip(&group.outer_targets)
    {
        let request = target
            .matrix_request
            .as_ref()
            .ok_or("外层目标缺少矩阵请求")?;
        let matrix = query(dictionary, request, None);
        let mut entries = matrix.entries.clone();
        for form in &request.lookup_forms {
            for entry in dictionary
                .lookup_profiled_with_pos(
                    &form.form,
                    form.reading.as_deref(),
                    request.pos_constraints.as_ref(),
                )
                .0
            {
                if lookup_state::entry_matches_reading(&entry, form.reading.as_deref())
                    && request.metadata_entry_ids.contains(&entry.occurrence_id)
                    && !entries
                        .iter()
                        .any(|existing| existing.occurrence_id == entry.occurrence_id)
                {
                    entries.push(entry);
                }
            }
        }
        row["entries"] = serde_json::to_value(entries).map_err(|error| error.to_string())?;
        row["selected_form_id"] = serde_json::json!(matrix.selected_form_id);
    }
    Ok(result)
}
