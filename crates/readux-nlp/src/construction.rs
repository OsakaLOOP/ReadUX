//! L9 · 基于 UD 与 UniDic 的固定语法构式与搭配识别引擎（3-Pass 拓扑分层单向管线）。
//!
//! 设计原则：
//! - 有限局部片段提取：满足必要充分局部条件即命中，不要求整句完整接续，不设 Pending 状态。
//! - 容忍 UD 粗标签与骨架内部依存方向波动：骨架内部以词素邻接与局部连通为准，外部使用容错 DepClass。
//! - 内部扁平非递归：构式内部仅记录扁平组成元素（constituents），尾部 1 层复用 L4 活用链。
//! - 三层单向管线：Pass 1（局部紧邻核心） -> Pass 2（跨文节接续与格搭配） -> Pass 3（非连续呼应框架）。

use crate::{
    model::{MorphemeToken, ProviderToken},
    morphology::{ConnectionForm, MorphologyArtifact},
    phrase::{AnalysisStatus, PhraseArtifact, UdPos},
    source_alignment::SourceAlignmentIndex,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::OnceLock,
};

pub const SCHEMA: &str = "readux.construction-artifact.v1";

const DEFAULT_RULES_JSON: &str = include_str!("../../../configs/unidic-nlp/constructions/rules.json");

// ============================================================================
// 一、公开协议与内部对象模型
// ============================================================================

/// 构式教育语法七大类（G1–G7）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ConstructionCategory {
    /// G1：复合格助词 / 后置功能词
    CompoundPostposition,
    /// G2：复合接续与形式名词从句
    ClausalConnective,
    /// G3：功能谓语、句末情态与框式敬语
    FunctionalPredicate,
    /// G4：非连续呼应与对称框架
    CorrelativeFrame,
    /// G5：连体同位与例示引用
    AdnominalQuotation,
    /// G6：话语逻辑接续
    DiscourseConnective,
    /// G7：格框架惯用搭配
    IdiomaticCollocation,
}

impl ConstructionCategory {
    pub fn code(self) -> &'static str {
        match self {
            Self::CompoundPostposition => "G1",
            Self::ClausalConnective => "G2",
            Self::FunctionalPredicate => "G3",
            Self::CorrelativeFrame => "G4",
            Self::AdnominalQuotation => "G5",
            Self::DiscourseConnective => "G6",
            Self::IdiomaticCollocation => "G7",
        }
    }

    pub fn zh_label(self) -> &'static str {
        match self {
            Self::CompoundPostposition => "复合格助词",
            Self::ClausalConnective => "复合接续与形式名词从句",
            Self::FunctionalPredicate => "功能谓语与句末情态",
            Self::CorrelativeFrame => "非连续呼应框架",
            Self::AdnominalQuotation => "连体同位与引用",
            Self::DiscourseConnective => "话语逻辑接续",
            Self::IdiomaticCollocation => "格框架惯用搭配",
        }
    }
}

/// 三层拓扑单向执行分层。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionPass {
    Pass1LocalCore,
    Pass2CrossBunsetsu,
    Pass3CorrelativeFrame,
}

impl ExtractionPass {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Pass1LocalCore => "Pass 1 · 局部紧邻核心",
            Self::Pass2CrossBunsetsu => "Pass 2 · 跨文节接续与搭配",
            Self::Pass3CorrelativeFrame => "Pass 3 · 非连续呼应框架",
        }
    }
}

/// 词元命中构式时的角色（用于 UI 决定优先显示构式词条还是原词词典）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ConstructionHitRole {
    Skeleton,
    TailInflection,
    Argument,
}

/// 词元反查索引项。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MorphemeConstructionRef {
    pub occurrence_id: String,
    pub rule_id: String,
    pub category: ConstructionCategory,
    pub hit_role: ConstructionHitRole,
}

/// 构式骨架内部扁平组成元素（非递归，仅用于呈现构成方式）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstituentElement {
    pub slot_name: String,
    pub role: String,
    pub label: String,
    pub surface: String,
    pub lemma: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub variant_tag: Option<String>,
}

/// 具名槽位绑定结果（区分骨架槽与语境引数槽）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoundSlot {
    pub name: String,
    pub role: String,
    pub surface: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub grammatical_form: Option<String>,
}

/// 尾部 1 层 L4 外延活用摘要（平铺附加，不构成递归构式）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TailInflectionSummary {
    pub surface: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub steps: Vec<TailInflectionStep>,
    pub summary_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TailInflectionStep {
    pub operator_id: String,
    pub kind: String,
    pub label: String,
    pub surface: String,
    pub char_range: [usize; 2],
}

/// 学校语法接续分支视图项。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionBranchView {
    pub id: String,
    pub label: String,
    pub matched: bool,
}

/// 语义分支视图项。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SemanticBranchView {
    pub id: String,
    pub label: String,
    pub description: String,
}

/// 构式双语例句。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionExample {
    pub ja: String,
    pub zh: String,
}

/// 面向前端教育语法动态词条的语境实例化投影。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextualProjection {
    pub actual_surface: String,
    pub instantiated_formula: String,
    pub rendered_summary: String,
    #[serde(default)]
    pub matched_connection_branch_id: Option<String>,
    #[serde(default)]
    pub connection_branches: Vec<ConnectionBranchView>,
    #[serde(default)]
    pub resolved_semantic_branch: Option<SemanticBranchView>,
    #[serde(default)]
    pub candidate_semantic_branches: Vec<SemanticBranchView>,
    #[serde(default)]
    pub usage_notes: Vec<String>,
    #[serde(default)]
    pub contrast_notes: Vec<String>,
    #[serde(default)]
    pub examples: Vec<ConstructionExample>,
}

/// L7 范围托盘从句折叠提示（用于精简 G3 功能谓语产生的机械双层从句）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseFoldingHint {
    pub outer_clause_id: Option<String>,
    pub inner_clause_id: Option<String>,
    pub folded_range: [usize; 2],
    pub label: String,
}

/// 规则审计与反例拦截诊断项（供检查器观察匹配与排除轨迹）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionDiagnostic {
    pub rule_id: String,
    pub pass: ExtractionPass,
    pub outcome: String, // "matched" | "excluded" | "superseded"
    pub char_range: [usize; 2],
    pub surface: String,
    pub reason: String,
}

/// 单个已识别的固定构式或搭配实例。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionOccurrence {
    pub id: String,
    pub rule_id: String,
    pub concept_id: String,
    pub pass: ExtractionPass,
    pub category: ConstructionCategory,
    pub canonical_form: String,
    pub title: String,
    pub register: String,
    pub jlpt_level: String,
    pub status: AnalysisStatus,
    pub skeleton_ranges: Vec<[usize; 2]>,
    pub full_span_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub constituents: Vec<ConstituentElement>,
    pub slots: Vec<BoundSlot>,
    #[serde(default)]
    pub variant_tags: Vec<String>,
    #[serde(default)]
    pub tail_inflection: Option<TailInflectionSummary>,
    pub contextual: ContextualProjection,
    #[serde(default)]
    pub related_occurrence_ids: Vec<String>,
    #[serde(default)]
    pub supersedes_occurrence_ids: Vec<String>,
    #[serde(default)]
    pub superseded_by_occurrence_id: Option<String>,
    #[serde(default)]
    pub shadowed_l4_operator_ids: Vec<String>,
    #[serde(default)]
    pub clause_folding_hint: Option<ClauseFoldingHint>,
    #[serde(default)]
    pub refined_role_label: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// 构式识别层完整产物（挂载于 `UnifiedDocument.construction`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionArtifact {
    pub schema: String,
    #[serde(default)]
    pub occurrences: Vec<ConstructionOccurrence>,
    #[serde(default)]
    pub morpheme_index: BTreeMap<usize, Vec<MorphemeConstructionRef>>,
    #[serde(default)]
    pub category_index: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub shadowed_l4_operator_ids: Vec<String>,
    #[serde(default)]
    pub diagnostics: Vec<ConstructionDiagnostic>,
}

impl Default for ConstructionArtifact {
    fn default() -> Self {
        Self {
            schema: SCHEMA.into(),
            occurrences: Vec::new(),
            morpheme_index: BTreeMap::new(),
            category_index: BTreeMap::new(),
            shadowed_l4_operator_ids: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

// ============================================================================
// 二、声明式 JSON 规则配置 Schema
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
struct RulesCatalogFile {
    #[allow(dead_code)]
    schema: String,
    #[allow(dead_code)]
    version: String,
    rules: Vec<ConstructionRuleSpec>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConstructionRuleSpec {
    rule_id: String,
    concept_id: String,
    pass: ExtractionPass,
    category: ConstructionCategory,
    #[serde(default = "default_priority")]
    priority: i32,
    matcher: MatcherSpec,
    entry: EntryTemplateSpec,
}

fn default_priority() -> i32 {
    100
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum MatcherSpec {
    LocalSkeleton {
        #[serde(default)]
        anchors: AnchorSpec,
        skeleton: Vec<SkeletonSlotSpec>,
        #[serde(default)]
        antecedent: Option<ExternalSlotSpec>,
        #[serde(default)]
        consequent: Option<ExternalSlotSpec>,
        #[serde(default)]
        tail_inflection_slot: Option<String>,
        #[serde(default)]
        exclusions: Vec<String>,
        #[serde(default)]
        shadow_l4_inside: bool,
        #[serde(default)]
        clause_folding: bool,
        #[serde(default)]
        refined_role_label: Option<String>,
    },
    Collocation {
        arg_lemmas: Vec<String>,
        #[serde(default)]
        allowed_particles: Vec<String>,
        pred_lemmas: Vec<String>,
        #[serde(default)]
        predicate_polarity: Option<String>,
        #[serde(default)]
        dep_class: Option<String>,
    },
    Correlative {
        mode: String,
        #[serde(default)]
        head_lemmas: Vec<String>,
        #[serde(default)]
        head_particles: Vec<String>,
        #[serde(default)]
        head_rule_ids: Vec<String>,
        #[serde(default)]
        head_l4_operators: Vec<String>,
        #[serde(default)]
        head_following_sequences: Vec<Vec<String>>,
        #[serde(default)]
        focus_particles: Vec<String>,
        #[serde(default)]
        sibling_particles: Vec<String>,
        #[serde(default)]
        tail_particles: Vec<String>,
        #[serde(default)]
        tail_rule_ids: Vec<String>,
        #[serde(default)]
        tail_l4_operators: Vec<String>,
        #[serde(default)]
        tail_forms: Vec<String>,
        #[serde(default)]
        tail_following_surfaces: Vec<String>,
        #[serde(default)]
        require_same_lemma: bool,
        #[serde(default = "default_max_hops")]
        max_clause_hops: usize,
        #[serde(default)]
        supersedes_tail: bool,
        #[serde(default)]
        supersedes_head: bool,
        #[serde(default)]
        supersedes_both: bool,
        #[serde(default)]
        supersedes_tail_rule_ids: Vec<String>,
    },
}

fn default_max_hops() -> usize {
    2
}

#[derive(Debug, Clone, Default, Deserialize)]
struct AnchorSpec {
    #[serde(default)]
    fixed_surfaces: Vec<String>,
    #[serde(default)]
    lemmas: Vec<String>,
    #[serde(default)]
    surfaces: Vec<String>,
    #[serde(default)]
    l4_operators: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SkeletonSlotSpec {
    name: String,
    role: String,
    label: String,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    allow_gap_tokens: usize,
    alternatives: Vec<Vec<TokenMatcherSpec>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct TokenMatcherSpec {
    #[serde(default)]
    surfaces: Vec<String>,
    #[serde(default)]
    lemmas: Vec<String>,
    #[serde(default)]
    pos_major: Vec<String>,
    #[serde(default)]
    ud_pos: Vec<String>,
    #[serde(default)]
    not_surfaces: Vec<String>,
    #[serde(default)]
    variant_tag: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ExternalSlotSpec {
    #[serde(default)]
    accept: Vec<String>,
    #[serde(default)]
    dep_class: Option<String>,
    #[serde(default)]
    expand: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct EntryTemplateSpec {
    canonical_form: String,
    title: String,
    #[serde(default)]
    register: String,
    #[serde(default)]
    jlpt_level: String,
    formula_template: String,
    dynamic_summary_template: String,
    #[serde(default)]
    connection_branches: Vec<ConnectionBranchSpec>,
    #[serde(default)]
    semantic_branches: Vec<SemanticBranchSpec>,
    #[serde(default)]
    usage_notes: Vec<String>,
    #[serde(default)]
    contrast_notes: Vec<String>,
    #[serde(default)]
    examples: Vec<ConstructionExample>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectionBranchSpec {
    id: String,
    label: String,
    condition: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SemanticBranchSpec {
    id: String,
    label: String,
    condition: String,
    desc: String,
}

// ============================================================================
// 三、编译期锚点倒排索引
// ============================================================================

struct CompiledCatalog {
    rules: Vec<ConstructionRuleSpec>,
    by_fixed_surface: HashMap<String, Vec<usize>>,
    by_lemma: HashMap<String, Vec<usize>>,
    by_surface: HashMap<String, Vec<usize>>,
    by_l4_op: HashMap<String, Vec<usize>>,
    collocation_rules: Vec<usize>,
    correlative_rules: Vec<usize>,
}

static CATALOG: OnceLock<CompiledCatalog> = OnceLock::new();

fn catalog() -> &'static CompiledCatalog {
    CATALOG.get_or_init(|| compile_catalog(DEFAULT_RULES_JSON).expect("内置构式规则 JSON 解析失败"))
}

fn compile_catalog(json_str: &str) -> Result<CompiledCatalog, String> {
    let parsed: RulesCatalogFile =
        serde_json::from_str(json_str).map_err(|e| format!("构式规则解析错误：{e}"))?;
    let mut cat = CompiledCatalog {
        rules: parsed.rules,
        by_fixed_surface: HashMap::new(),
        by_lemma: HashMap::new(),
        by_surface: HashMap::new(),
        by_l4_op: HashMap::new(),
        collocation_rules: Vec::new(),
        correlative_rules: Vec::new(),
    };
    for (idx, rule) in cat.rules.iter().enumerate() {
        match &rule.matcher {
            MatcherSpec::LocalSkeleton { anchors, .. } => {
                for s in &anchors.fixed_surfaces {
                    cat.by_fixed_surface.entry(s.clone()).or_default().push(idx);
                }
                for l in &anchors.lemmas {
                    cat.by_lemma.entry(l.clone()).or_default().push(idx);
                }
                for s in &anchors.surfaces {
                    cat.by_surface.entry(s.clone()).or_default().push(idx);
                }
                for op in &anchors.l4_operators {
                    cat.by_l4_op.entry(op.clone()).or_default().push(idx);
                }
            }
            MatcherSpec::Collocation { .. } => {
                cat.collocation_rules.push(idx);
            }
            MatcherSpec::Correlative { .. } => {
                cat.correlative_rules.push(idx);
            }
        }
    }
    Ok(cat)
}

// ============================================================================
// 四、运行期上下文与工具函数
// ============================================================================

struct EvalContext<'a> {
    chars: Vec<char>,
    source_tokens: &'a [ProviderToken],
    morphemes: &'a [MorphemeToken],
    morphology: &'a MorphologyArtifact,
    phrase: &'a PhraseArtifact,
    alignment: &'a SourceAlignmentIndex,
    morpheme_to_bunsetsu: Vec<Option<usize>>,
    morpheme_to_clause: Vec<Option<usize>>,
    morpheme_to_quote_scope: Vec<Option<String>>,
    morpheme_to_chains: Vec<Vec<usize>>,
    morpheme_l4_ops: Vec<Vec<(String, String, String)>>, // (operator_id, kind, label)
    bunsetsu_by_id: HashMap<String, usize>,
    clause_by_id: HashMap<String, usize>,
}

impl<'a> EvalContext<'a> {
    fn build(
        text: &str,
        source_tokens: &'a [ProviderToken],
        morphemes: &'a [MorphemeToken],
        morphology: &'a MorphologyArtifact,
        phrase: &'a PhraseArtifact,
        alignment: &'a SourceAlignmentIndex,
    ) -> Self {
        let n = morphemes.len();
        let chars: Vec<char> = text.chars().collect();
        let mut morpheme_to_bunsetsu = vec![None; n];
        let mut bunsetsu_by_id = HashMap::new();
        for (b_idx, b) in phrase.bunsetsu.iter().enumerate() {
            bunsetsu_by_id.insert(b.id.clone(), b_idx);
            for &m in &b.morpheme_indices {
                if m < n {
                    morpheme_to_bunsetsu[m] = Some(b_idx);
                }
            }
        }
        let mut morpheme_to_clause = vec![None; n];
        let mut clause_by_id = HashMap::new();
        for (c_idx, cl) in phrase.clauses.iter().enumerate() {
            clause_by_id.insert(cl.id.clone(), c_idx);
            for bid in &cl.member_bunsetsu_ids {
                if let Some(&b_idx) = bunsetsu_by_id.get(bid) {
                    for &m in &phrase.bunsetsu[b_idx].morpheme_indices {
                        if m < n {
                            morpheme_to_clause[m] = Some(c_idx);
                        }
                    }
                }
            }
        }
        // 引号作用域：取覆盖该词元的最深 QuoteScope
        let mut morpheme_to_quote_scope = vec![None; n];
        for (m_idx, m) in morphemes.iter().enumerate() {
            let mut best: Option<(usize, String)> = None;
            for qs in &phrase.quote_scopes {
                if m.char_range[0] >= qs.inner_range[0] && m.char_range[1] <= qs.inner_range[1] {
                    if best.as_ref().is_none_or(|(d, _)| qs.depth >= *d) {
                        best = Some((qs.depth, qs.id.clone()));
                    }
                }
            }
            morpheme_to_quote_scope[m_idx] = best.map(|(_, id)| id);
        }

        let mut morpheme_to_chains = vec![Vec::new(); n];
        let mut morpheme_l4_ops = vec![Vec::new(); n];
        for (c_idx, chain) in morphology.chains.iter().enumerate() {
            for &m in &chain.morpheme_indices {
                if m < n {
                    morpheme_to_chains[m].push(c_idx);
                }
            }
            for op in &chain.operators {
                if op.kind == "conjugation"
                    || op.kind == "initial_alternation"
                    || op.kind == "final_alternation"
                {
                    continue;
                }
                let [s, e] = op.source_morpheme_range;
                for m in s..e.min(n) {
                    morpheme_l4_ops[m].push((
                        op.operator_id.clone(),
                        op.kind.clone(),
                        op.label.clone(),
                    ));
                }
            }
        }

        Self {
            chars,
            source_tokens,
            morphemes,
            morphology,
            phrase,
            alignment,
            morpheme_to_bunsetsu,
            morpheme_to_clause,
            morpheme_to_quote_scope,
            morpheme_to_chains,
            morpheme_l4_ops,
            bunsetsu_by_id,
            clause_by_id,
        }
    }

    fn slice(&self, range: [usize; 2]) -> String {
        let s = range[0].min(self.chars.len());
        let e = range[1].min(self.chars.len());
        if s >= e {
            return String::new();
        }
        self.chars[s..e].iter().collect()
    }

    fn lemma_candidates(&self, m_idx: usize) -> Vec<String> {
        let mut out = Vec::new();
        let m = &self.morphemes[m_idx];
        if let Some(l) = &m.lemma {
            out.push(l.clone());
            // UniDic 词元有时带读音后缀，如「為る-する」或「居る-オル」
            if let Some((head, _)) = l.split_once('-') {
                out.push(head.to_string());
            }
        }
        for qf in &m.query_forms {
            if !out.contains(&qf.form) {
                out.push(qf.form.clone());
            }
        }
        if let Some(gt) = self.alignment.primary_token_for_morpheme(m_idx) {
            if let Some(l) = &gt.lemma {
                if !out.contains(l) {
                    out.push(l.clone());
                }
            }
            if let Some(nm) = &gt.norm {
                if !out.contains(nm) {
                    out.push(nm.clone());
                }
            }
        }
        if !out.contains(&m.surface) {
            out.push(m.surface.clone());
        }
        out
    }

    fn primary_lemma(&self, m_idx: usize) -> String {
        if let Some(gt) = self.alignment.primary_token_for_morpheme(m_idx) {
            if let Some(l) = &gt.lemma {
                return l.clone();
            }
        }
        if let Some(l) = &self.morphemes[m_idx].lemma {
            return l.split_once('-').map(|(a, _)| a).unwrap_or(l).to_string();
        }
        self.morphemes[m_idx].surface.clone()
    }

    fn pos_major(&self, m_idx: usize) -> &str {
        self.morphemes[m_idx].pos[0].as_deref().unwrap_or("")
    }

    fn unidic_cform(&self, m_idx: usize) -> &str {
        self.source_tokens
            .get(m_idx)
            .and_then(|t| t.fields.get(5))
            .and_then(|f| f.value.as_deref())
            .unwrap_or("")
    }

    fn ud_pos(&self, m_idx: usize) -> Option<UdPos> {
        self.phrase
            .token_identities
            .get(m_idx)
            .map(|ti| ti.identity.ud_pos)
    }

    fn is_hard_punct(&self, m_idx: usize) -> bool {
        matches!(
            self.morphemes[m_idx].surface.as_str(),
            "。" | "！" | "？" | "!" | "?" | "「" | "」" | "『" | "』" | "（" | "）"
        )
    }

    fn is_punct_or_comma(&self, m_idx: usize) -> bool {
        self.is_hard_punct(m_idx) || matches!(self.morphemes[m_idx].surface.as_str(), "、" | "，" | ",")
    }

    fn has_l4_operator(&self, m_idx: usize, kind: &str) -> bool {
        if self.morpheme_l4_ops[m_idx].iter().any(|(_, k, _)| k == kind) {
            return true;
        }
        // 也检查所属链的 operators（如谓语主词干对应的否定/过去在同链尾）
        for &c_idx in &self.morpheme_to_chains[m_idx] {
            let chain = &self.morphology.chains[c_idx];
            if chain.operators.iter().any(|op| op.kind == kind) {
                return true;
            }
        }
        false
    }

    fn bunsetsu_has_l4_operator(&self, b_idx: usize, kind: &str) -> bool {
        let b = &self.phrase.bunsetsu[b_idx];
        for &m in &b.morpheme_indices {
            if self.morpheme_l4_ops[m].iter().any(|(_, k, _)| k == kind) {
                return true;
            }
        }
        // 否定词兜底（覆盖 L4 未成链时的单语素「ない／ません／ず」）
        if kind == "negative" {
            for &m in &b.morpheme_indices {
                if matches!(
                    self.morphemes[m].surface.as_str(),
                    "ない" | "なかっ" | "なく" | "ません" | "ず" | "ぬ" | "ん"
                ) && matches!(self.pos_major(m), "助動詞" | "形容詞")
                {
                    return true;
                }
            }
        }
        false
    }

    fn bunsetsu_has_past(&self, b_idx: usize) -> bool {
        if self.bunsetsu_has_l4_operator(b_idx, "past")
            || self.bunsetsu_has_l4_operator(b_idx, "copula_past")
        {
            return true;
        }
        let b = &self.phrase.bunsetsu[b_idx];
        b.morpheme_indices.iter().any(|&m| {
            matches!(self.morphemes[m].surface.as_str(), "た" | "だ")
                && self.pos_major(m) == "助動詞"
        })
    }

    fn same_quote_scope(&self, m_a: usize, m_b: usize) -> bool {
        self.morpheme_to_quote_scope[m_a] == self.morpheme_to_quote_scope[m_b]
    }

    fn same_logical_sentence(&self, m_a: usize, m_b: usize) -> bool {
        let ca = self.morpheme_to_clause[m_a];
        let cb = self.morpheme_to_clause[m_b];
        match (ca, cb) {
            (Some(a), Some(b)) => {
                self.phrase.clauses[a].logical_sentence_id
                    == self.phrase.clauses[b].logical_sentence_id
            }
            _ => {
                let lo = m_a.min(m_b);
                let hi = m_a.max(m_b);
                !(lo..hi).any(|i| self.is_hard_punct(i))
            }
        }
    }

    fn clause_hops(&self, m_a: usize, m_b: usize) -> Option<usize> {
        if !self.same_quote_scope(m_a, m_b) || !self.same_logical_sentence(m_a, m_b) {
            return None;
        }
        let (Some(ca), Some(cb)) = (self.morpheme_to_clause[m_a], self.morpheme_to_clause[m_b])
        else {
            return Some(1);
        };
        if ca == cb {
            return Some(0);
        }
        let a_parent = self.phrase.clauses[ca]
            .parent_clause_id
            .as_deref()
            .and_then(|id| self.clause_by_id.get(id).copied());
        let b_parent = self.phrase.clauses[cb]
            .parent_clause_id
            .as_deref()
            .and_then(|id| self.clause_by_id.get(id).copied());
        if a_parent == Some(cb) || b_parent == Some(ca) {
            return Some(1);
        }
        // 同父兄弟小句或相邻小句
        if a_parent.is_some() && a_parent == b_parent {
            return Some(1);
        }
        // 2 跳祖先
        let a_grand = a_parent.and_then(|p| {
            self.phrase.clauses[p]
                .parent_clause_id
                .as_deref()
                .and_then(|id| self.clause_by_id.get(id).copied())
        });
        let b_grand = b_parent.and_then(|p| {
            self.phrase.clauses[p]
                .parent_clause_id
                .as_deref()
                .and_then(|id| self.clause_by_id.get(id).copied())
        });
        if a_grand == Some(cb) || b_grand == Some(ca) || a_grand == b_parent || b_grand == a_parent
        {
            return Some(2);
        }
        if ca.abs_diff(cb) <= 2 {
            return Some(2);
        }
        None
    }

    /// 检查两组词元之间是否存在符合容错 DepClass 的 UD 依存连接（允许双向容错）。
    fn check_dep_class(
        &self,
        left_morphemes: &[usize],
        right_morphemes: &[usize],
        dep_class: &str,
    ) -> Option<String> {
        if !self.alignment.has_ginza {
            return Some(format!("local_adjacent:{dep_class}"));
        }
        let left_tokens: HashSet<usize> = left_morphemes
            .iter()
            .flat_map(|&m| self.alignment.morpheme_to_tokens[m].iter().copied())
            .collect();
        let right_tokens: HashSet<usize> = right_morphemes
            .iter()
            .flat_map(|&m| self.alignment.morpheme_to_tokens[m].iter().copied())
            .collect();

        let allowed = |label: &str| -> bool {
            match dep_class {
                "any_connected" => label != "punct",
                "adnominal_or_compound" => matches!(
                    label,
                    "acl" | "compound" | "nmod" | "advcl" | "ccomp" | "amod" | "csubj" | "mark" | "aux" | "case" | "obl"
                ),
                "case_or_fixed" => matches!(
                    label,
                    "case" | "mark" | "aux" | "fixed" | "obl" | "obj" | "advcl" | "nmod" | "compound"
                ),
                "nominal_modifier" => matches!(
                    label,
                    "nmod" | "acl" | "amod" | "det" | "obl" | "advcl" | "compound" | "case"
                ),
                "argument_to_predicate" => matches!(
                    label,
                    "obj" | "obl" | "nsubj" | "advcl" | "ccomp" | "iobj" | "nmod"
                ),
                _ => label != "punct",
            }
        };

        // 1. 直接双向 UD 边
        for &lt in &left_tokens {
            if let Some(edge) = &self.alignment.tokens[lt].outgoing_dep {
                if let Some(h) = edge.head_index {
                    if right_tokens.contains(&h) && allowed(&edge.label) {
                        return Some(format!(
                            "ud:{} --[{}]--> {}",
                            self.alignment.tokens[lt].surface,
                            edge.label,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        for &rt in &right_tokens {
            if let Some(edge) = &self.alignment.tokens[rt].outgoing_dep {
                if let Some(h) = edge.head_index {
                    if left_tokens.contains(&h) && allowed(&edge.label) {
                        return Some(format!(
                            "ud:{} --[{}]--> {}",
                            self.alignment.tokens[rt].surface,
                            edge.label,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        // 2. 共享同一直接主辞（如「経験 --[obj]--> 広がっ」与「を --[case]--> 経験」，或「成功する --[advcl]--> 限ら」与「と --[case]--> 成功する」）
        for &lt in &left_tokens {
            let lh = self.alignment.tokens[lt]
                .outgoing_dep
                .as_ref()
                .and_then(|e| e.head_index);
            if let Some(h) = lh {
                for &rt in &right_tokens {
                    let rh = self.alignment.tokens[rt]
                        .outgoing_dep
                        .as_ref()
                        .and_then(|e| e.head_index);
                    if rh == Some(h) && dep_class != "argument_to_predicate" {
                        return Some(format!(
                            "ud_shared_head:{}/{} -> {}",
                            self.alignment.tokens[lt].surface,
                            self.alignment.tokens[rt].surface,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        // 3. 同规范文节内紧邻（L7.2 已修正文节边界，如「移り変わるにつれて」）
        if dep_class != "argument_to_predicate" {
            if let (Some(&lm), Some(&rm)) = (left_morphemes.last(), right_morphemes.first()) {
                if self.morpheme_to_bunsetsu[lm].is_some()
                    && self.morpheme_to_bunsetsu[lm] == self.morpheme_to_bunsetsu[rm]
                {
                    return Some("same_normalized_bunsetsu".into());
                }
            }
        }
        None
    }

    /// 检查给定词元区间内是否存在被构式吸收屏蔽的 L4 伪活用算子。
    fn collect_shadowed_l4(&self, morpheme_indices: &[usize]) -> Vec<String> {
        let set: HashSet<usize> = morpheme_indices.iter().copied().collect();
        let mut ids = Vec::new();
        for chain in &self.morphology.chains {
            for op in &chain.operators {
                if matches!(
                    op.kind.as_str(),
                    "conjugation" | "initial_alternation" | "final_alternation"
                ) {
                    continue;
                }
                let [s, e] = op.source_morpheme_range;
                if s < e && (s..e).all(|m| set.contains(&m)) && !ids.contains(&op.operator_id) {
                    ids.push(op.operator_id.clone());
                }
            }
        }
        ids
    }

    /// 提取骨架尾部 1 层外延 L4 活用步骤（如过去、持续、变化、敬体、接续助词），不构建递归构式。
    fn extract_tail_inflection(
        &self,
        tail_morpheme_idx: usize,
        skeleton_end_morpheme: usize,
    ) -> Option<TailInflectionSummary> {
        let mut steps = Vec::new();
        let mut seen_ops = HashSet::new();
        let mut max_m = skeleton_end_morpheme;
        let mut min_m = usize::MAX;

        // 沿同一文节向右收集紧接在骨架之后的非标点功能活用（如 なかった -> た、ざるを得なくなった -> なっ+た、しようとしていた -> て+い+た）
        let tail_b = self.morpheme_to_bunsetsu[tail_morpheme_idx];
        let mut scan_end = (skeleton_end_morpheme + 1).min(self.morphemes.len());
        while scan_end < self.morphemes.len() {
            let m = scan_end;
            if self.is_punct_or_comma(m) {
                break;
            }
            let same_b = self.morpheme_to_bunsetsu[m] == tail_b;
            let is_connected_aux = self.morpheme_l4_ops[m].iter().any(|(_, k, _)| {
                matches!(
                    k.as_str(),
                    "past"
                        | "copula_past"
                        | "politeness_masu"
                        | "politeness_desu"
                        | "polite_negative"
                        | "negative"
                        | "te_connection"
                        | "te_iru"
                        | "te_shimau"
                        | "te_oku"
                        | "te_kuru"
                        | "te_iku"
                        | "adjectival_naru"
                        | "nominal_change_ni"
                        | "ni_naru"
                        | "ga_connection"
                        | "node_connection"
                        | "kara_connection"
                        | "kedo_connection"
                        | "ba_connection"
                        | "tara_condition"
                        | "volitional"
                        | "imperative"
                )
            });
            if same_b || is_connected_aux {
                scan_end += 1;
            } else {
                break;
            }
        }

        let mut min_char = usize::MAX;
        let mut max_char = 0usize;
        for m in (skeleton_end_morpheme + 1)..scan_end {
            for (op_id, kind, label) in &self.morpheme_l4_ops[m] {
                if seen_ops.insert(op_id.clone()) {
                    // 找到完整算子区间
                    let (op_range, op_surf) = self
                        .find_operator_span(op_id)
                        .unwrap_or((self.morphemes[m].char_range, self.morphemes[m].surface.clone()));
                    steps.push(TailInflectionStep {
                        operator_id: op_id.clone(),
                        kind: kind.clone(),
                        label: simplify_l4_label(kind, label),
                        surface: op_surf,
                        char_range: op_range,
                    });
                    min_m = min_m.min(m);
                    max_m = max_m.max(m);
                    min_char = min_char.min(op_range[0]);
                    max_char = max_char.max(op_range[1]);
                }
            }
        }
        if steps.is_empty() || min_m == usize::MAX {
            return None;
        }
        let char_range = [
            self.morphemes[min_m].char_range[0].min(min_char),
            self.morphemes[max_m].char_range[1].max(max_char),
        ];
        let surface = self.slice(char_range);
        let morpheme_indices: Vec<usize> = (0..self.morphemes.len())
            .filter(|&i| {
                self.morphemes[i].char_range[0] >= char_range[0]
                    && self.morphemes[i].char_range[1] <= char_range[1]
            })
            .collect();
        let summary_label = steps
            .iter()
            .map(|s| format!("{}({})", s.label, s.surface))
            .collect::<Vec<_>>()
            .join(" → ");
        Some(TailInflectionSummary {
            surface,
            char_range,
            morpheme_indices,
            steps,
            summary_label,
        })
    }

    fn find_operator_span(&self, op_id: &str) -> Option<([usize; 2], String)> {
        for chain in &self.morphology.chains {
            for op in &chain.operators {
                if op.operator_id == op_id {
                    return Some((op.char_range, self.slice(op.char_range)));
                }
            }
        }
        None
    }

    /// 展开前接引数槽（根据模式读取 L7 闭合 PhraseUnit 或 SyntacticClause，并剔除尾标点）。
    fn expand_antecedent_slot(
        &self,
        head_m: usize,
        skeleton_start_m: usize,
        expand_mode: &str,
    ) -> (String, [usize; 2], Vec<usize>, Option<String>) {
        let skel_char_start = self.morphemes[skeleton_start_m].char_range[0];
        let head_char = self.morphemes[head_m].char_range;
        let head_b = self.morpheme_to_bunsetsu[head_m];
        let form_summary = self.describe_morpheme_grammar_form(head_m);

        let mut char_range = head_char;

        if expand_mode == "head_chain" {
            // 仅展开当前词所属的 L4 活用链或规范文节主辞（截断在骨架之前）
            if let Some(b_idx) = head_b {
                let b = &self.phrase.bunsetsu[b_idx];
                let ms: Vec<usize> = b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m < skeleton_start_m && !self.is_punct_or_comma(m))
                    .collect();
                if !ms.is_empty() {
                    char_range = [
                        self.morphemes[*ms.first().unwrap()].char_range[0],
                        self.morphemes[*ms.last().unwrap()].char_range[1],
                    ];
                }
            }
        } else if expand_mode == "phrase" || expand_mode == "clause_or_phrase" {
            // 优先匹配包含 head_m 且不越过骨架起点的最大闭合词组
            if let Some(b_idx) = head_b {
                let b_id = &self.phrase.bunsetsu[b_idx].id;
                let mut best_phrase: Option<[usize; 2]> = None;
                for p in &self.phrase.phrases {
                    if p.head_bunsetsu_id == *b_id
                        && p.char_range[0] <= head_char[0]
                        && p.char_range[1] >= head_char[1]
                        && p.char_range[1] <= skel_char_start
                    {
                        if best_phrase
                            .is_none_or(|bp| (p.char_range[1] - p.char_range[0]) > (bp[1] - bp[0]))
                        {
                            best_phrase = Some(p.char_range);
                        }
                    }
                }
                if let Some(pr) = best_phrase {
                    char_range = pr;
                } else {
                    // 回退至规范文节主辞范围（不含骨架）
                    let ms: Vec<usize> = self.phrase.bunsetsu[b_idx]
                        .morpheme_indices
                        .iter()
                        .copied()
                        .filter(|&m| m < skeleton_start_m && !self.is_punct_or_comma(m))
                        .collect();
                    if !ms.is_empty() {
                        char_range = [
                            self.morphemes[*ms.first().unwrap()].char_range[0],
                            self.morphemes[*ms.last().unwrap()].char_range[1],
                        ];
                    }
                }
            }
        }

        if expand_mode == "clause"
            || (expand_mode == "clause_or_phrase"
                && self.ud_pos(head_m).is_some_and(|p| p.is_inflectable_predicate()))
        {
            if let Some(c_idx) = self.morpheme_to_clause[head_m] {
                let cl = &self.phrase.clauses[c_idx];
                // 收集小句内在骨架起点之前的片段，并在最后一个顿号/话语连词之后截断，避免吞入前分句尾巴
                let mut ms: Vec<usize> = cl
                    .member_bunsetsu_ids
                    .iter()
                    .filter_map(|bid| self.bunsetsu_by_id.get(bid).copied())
                    .flat_map(|bi| self.phrase.bunsetsu[bi].morpheme_indices.iter().copied())
                    .filter(|&m| m < skeleton_start_m)
                    .collect();
                ms.sort_unstable();
                ms.dedup();
                if let Some(last_comma_pos) = ms.iter().rposition(|&m| self.is_punct_or_comma(m)) {
                    if last_comma_pos + 1 < ms.len() {
                        ms = ms[last_comma_pos + 1..].to_vec();
                    }
                }
                while ms
                    .first()
                    .is_some_and(|&m| self.is_punct_or_comma(m) || self.ud_pos(m) == Some(UdPos::Cconj))
                {
                    ms.remove(0);
                }
                while ms.last().is_some_and(|&m| self.is_punct_or_comma(m)) {
                    ms.pop();
                }
                if !ms.is_empty() {
                    char_range = [
                        self.morphemes[*ms.first().unwrap()].char_range[0],
                        self.morphemes[*ms.last().unwrap()].char_range[1],
                    ];
                }
            }
        }

        // 重新对齐 indices 至 char_range
        let indices: Vec<usize> = (0..self.morphemes.len())
            .filter(|&i| {
                self.morphemes[i].char_range[0] >= char_range[0]
                    && self.morphemes[i].char_range[1] <= char_range[1]
            })
            .collect();
        // 剔除结尾冗余格助词「の」（若为 N+の+ため 等，保留完整短语）
        let surface = self.slice(char_range);
        (surface, char_range, indices, form_summary)
    }

    fn describe_morpheme_grammar_form(&self, m_idx: usize) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(pos) = self.ud_pos(m_idx) {
            let p_zh = match pos {
                UdPos::Noun | UdPos::Propn | UdPos::Pron => "体言",
                UdPos::Verb => "动词",
                UdPos::Adj => "形容词/形容动词",
                UdPos::Num => "数词",
                _ => "",
            };
            if !p_zh.is_empty() {
                parts.push(p_zh.to_string());
            }
        }
        let cf = self.unidic_cform(m_idx);
        if !cf.is_empty() && cf != "*" {
            if let Some((head, _)) = cf.split_once('-') {
                parts.push(head.to_string());
            } else {
                parts.push(cf.to_string());
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if self.bunsetsu_has_l4_operator(b_idx, "negative") {
                parts.push("否定".into());
            }
            if self.bunsetsu_has_past(b_idx) {
                parts.push("过去/完了".into());
            }
            if self.bunsetsu_has_l4_operator(b_idx, "volitional") {
                parts.push("意向形".into());
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }
}

fn simplify_l4_label(kind: &str, raw_label: &str) -> String {
    match kind {
        "past" | "copula_past" => "过去".into(),
        "negative" => "否定".into(),
        "polite_negative" => "敬体否定".into(),
        "politeness_masu" | "politeness_desu" => "敬体".into(),
        "te_connection" => "て形接续".into(),
        "te_iru" | "contracted_te_iru" => "进行/持续".into(),
        "te_shimau" => "完成/遗憾".into(),
        "te_oku" => "预先处置".into(),
        "te_kuru" => "趋近变化".into(),
        "te_iku" => "持续发展".into(),
        "adjectival_naru" | "ni_naru" => "状态变化(なる)".into(),
        "ga_connection" => "逆接/铺垫(が)".into(),
        "node_connection" => "客观原因(ので)".into(),
        "kara_connection" => "主观理由(から)".into(),
        "kedo_connection" => "口语转折(けど)".into(),
        "ba_connection" => "条件(ば)".into(),
        "volitional" => "意向形".into(),
        "imperative" => "命令形".into(),
        _ => raw_label.to_string(),
    }
}

// ============================================================================
// 五、主入口：3-Pass 拓扑分层提取管线
// ============================================================================

/// 对单个已对齐文档执行 3-Pass 构式提取，返回完整对象与多维索引。
pub fn analyze(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    alignment: &SourceAlignmentIndex,
) -> ConstructionArtifact {
    let cat = catalog();
    let ctx = EvalContext::build(text, source_tokens, morphemes, morphology, phrase, alignment);
    let mut diagnostics = Vec::new();

    // ---------------- Pass 1: 局部紧邻与核心谓语层 ----------------
    let p1_raw = run_local_pass(&ctx, cat, ExtractionPass::Pass1LocalCore, &HashSet::new(), &mut diagnostics);
    let mut occurrences = resolve_same_pass_conflicts(p1_raw, &mut diagnostics);

    // 收集 Pass 1 占用的骨架词元与已被 G1 吸收的文节
    let mut pass1_skeleton_morphemes: HashSet<usize> = HashSet::new();
    let mut pass1_g1_bunsetsu: HashSet<usize> = HashSet::new();
    for occ in &occurrences {
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                pass1_skeleton_morphemes.insert(m);
            }
        }
        if occ.category == ConstructionCategory::CompoundPostposition {
            for s in &occ.slots {
                if s.role == "argument" {
                    for &m in &s.morpheme_indices {
                        if let Some(bi) = ctx.morpheme_to_bunsetsu[m] {
                            pass1_g1_bunsetsu.insert(bi);
                        }
                    }
                }
            }
        }
    }

    // ---------------- Pass 2: 跨文节接续与格框架搭配层 ----------------
    let mut p2_raw = run_local_pass(
        &ctx,
        cat,
        ExtractionPass::Pass2CrossBunsetsu,
        &pass1_skeleton_morphemes,
        &mut diagnostics,
    );
    let p2_collocs = run_collocation_pass(
        &ctx,
        cat,
        &pass1_g1_bunsetsu,
        &pass1_skeleton_morphemes,
        &mut diagnostics,
    );
    p2_raw.extend(p2_collocs);
    let mut p2_resolved = resolve_same_pass_conflicts(p2_raw, &mut diagnostics);

    // 建立 Pass 2 与 Pass 1 的平级关联（如 導入しようとしていた [Pass 1] -> 矢先に [Pass 2]）
    for p2 in &mut p2_resolved {
        for s in &p2.slots {
            if s.role == "argument" {
                for p1 in &occurrences {
                    if p1.full_span_range[0] >= s.char_range[0]
                        && p1.full_span_range[1] <= s.char_range[1]
                        && !p2.related_occurrence_ids.contains(&p1.id)
                    {
                        p2.related_occurrence_ids.push(p1.id.clone());
                    }
                }
            }
        }
    }
    occurrences.extend(p2_resolved);

    // ---------------- Pass 3: 跨文节/跨小句非连续呼应框架层 ----------------
    let p3_raw = run_correlative_pass(&ctx, cat, &occurrences, &mut diagnostics);
    let p3_resolved = resolve_same_pass_conflicts(p3_raw, &mut diagnostics);

    // 反向标注被 Pass 3 升级覆盖的单端构式
    let mut superseded_map: HashMap<String, String> = HashMap::new();
    for p3 in &p3_resolved {
        for sid in &p3.supersedes_occurrence_ids {
            superseded_map.insert(sid.clone(), p3.id.clone());
        }
    }
    for occ in &mut occurrences {
        if let Some(by_id) = superseded_map.get(&occ.id) {
            occ.superseded_by_occurrence_id = Some(by_id.clone());
        }
    }
    occurrences.extend(p3_resolved);

    // 按全文起始坐标 + Pass 排序并赋予稳定 ID
    occurrences.sort_by_key(|o| (o.full_span_range[0], o.pass, o.skeleton_ranges[0][0]));

    // ---------------- 构建多维查询索引 ----------------
    let mut morpheme_index: BTreeMap<usize, Vec<MorphemeConstructionRef>> = BTreeMap::new();
    let mut category_index: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut shadowed_set: BTreeSet<String> = BTreeSet::new();

    for occ in &occurrences {
        category_index
            .entry(occ.category.code().to_string())
            .or_default()
            .push(occ.id.clone());

        for op_id in &occ.shadowed_l4_operator_ids {
            shadowed_set.insert(op_id.clone());
        }

        let mut skel_ms: HashSet<usize> = HashSet::new();
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                skel_ms.insert(m);
            }
        }
        let mut tail_ms: HashSet<usize> = HashSet::new();
        if let Some(ti) = &occ.tail_inflection {
            for &m in &ti.morpheme_indices {
                tail_ms.insert(m);
            }
        }
        let mut arg_ms: HashSet<usize> = HashSet::new();
        for s in &occ.slots {
            if s.role == "argument" || s.role == "consequent" {
                for &m in &s.morpheme_indices {
                    if !skel_ms.contains(&m) && !tail_ms.contains(&m) {
                        arg_ms.insert(m);
                    }
                }
            }
        }

        for m in skel_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::Skeleton,
            });
        }
        for m in tail_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::TailInflection,
            });
        }
        for m in arg_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::Argument,
            });
        }
    }

    ConstructionArtifact {
        schema: SCHEMA.into(),
        occurrences,
        morpheme_index,
        category_index,
        shadowed_l4_operator_ids: shadowed_set.into_iter().collect(),
        diagnostics,
    }
}

// ============================================================================
// 六、Pass 1 & Pass 2：局部紧邻骨架匹配器
// ============================================================================

struct RawCandidate {
    priority: i32,
    occurrence: ConstructionOccurrence,
}

fn run_local_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    target_pass: ExtractionPass,
    claimed_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    let mut tried: HashSet<(usize, usize)> = HashSet::new(); // (rule_idx, start_m)

    // O(N) 扫描词元，按编译期锚点索引唤醒候选规则
    for m_idx in 0..ctx.morphemes.len() {
        let mut wake_rules: Vec<usize> = Vec::new();
        if let Some(ti) = ctx.phrase.token_identities.get(m_idx) {
            if let Some(fg) = &ti.identity.fixed_group {
                if let Some(list) = cat.by_fixed_surface.get(&fg.surface) {
                    wake_rules.extend(list.iter().copied());
                }
            }
        }
        if let Some(list) = cat.by_surface.get(&ctx.morphemes[m_idx].surface) {
            wake_rules.extend(list.iter().copied());
        }
        for lemma in ctx.lemma_candidates(m_idx) {
            if let Some(list) = cat.by_lemma.get(&lemma) {
                wake_rules.extend(list.iter().copied());
            }
        }
        for (_, kind, _) in &ctx.morpheme_l4_ops[m_idx] {
            if let Some(list) = cat.by_l4_op.get(kind) {
                wake_rules.extend(list.iter().copied());
            }
        }
        if wake_rules.is_empty() {
            continue;
        }
        wake_rules.sort_unstable();
        wake_rules.dedup();

        for rule_idx in wake_rules {
            let rule = &cat.rules[rule_idx];
            if rule.pass != target_pass {
                continue;
            }
            // 在锚点左侧有限窗口（最多前溯 3 词元）尝试骨架起点
            let start_lo = m_idx.saturating_sub(3);
            let start_hi = (m_idx + 1).min(ctx.morphemes.len().saturating_sub(1));
            for start_m in start_lo..=start_hi {
                if !tried.insert((rule_idx, start_m)) {
                    continue;
                }
                if let Some(cand) =
                    try_match_local_rule(ctx, rule, start_m, claimed_morphemes, diagnostics)
                {
                    results.push(cand);
                }
            }
        }
    }
    results
}

fn token_spec_matches(ctx: &EvalContext, m_idx: usize, spec: &TokenMatcherSpec) -> bool {
    let m = &ctx.morphemes[m_idx];
    if !spec.not_surfaces.is_empty() && spec.not_surfaces.iter().any(|s| s == &m.surface) {
        return false;
    }
    if !spec.surfaces.is_empty() && !spec.surfaces.iter().any(|s| s == &m.surface) {
        return false;
    }
    if !spec.lemmas.is_empty() {
        let cands = ctx.lemma_candidates(m_idx);
        if !spec.lemmas.iter().any(|l| cands.iter().any(|c| c == l)) {
            return false;
        }
    }
    if !spec.pos_major.is_empty() {
        let pm = ctx.pos_major(m_idx);
        if !spec.pos_major.iter().any(|p| p == pm) {
            return false;
        }
    }
    if !spec.ud_pos.is_empty() {
        let up = ctx.ud_pos(m_idx);
        if !spec
            .ud_pos
            .iter()
            .any(|p| UdPos::from_str_tag(p).is_some() && UdPos::from_str_tag(p) == up)
        {
            return false;
        }
    }
    true
}

fn match_skeleton_slots(
    ctx: &EvalContext,
    slots: &[SkeletonSlotSpec],
    start_m: usize,
) -> Option<(Vec<ConstituentElement>, Vec<String>, usize)> {
    let mut cursor = start_m;
    let mut constituents = Vec::new();
    let mut variant_tags = Vec::new();

    for (slot_idx, slot) in slots.iter().enumerate() {
        let max_gap = if slot_idx == 0 { 0 } else { slot.allow_gap_tokens };
        let mut matched_here = None;

        'gap_loop: for gap in 0..=max_gap {
            let probe = cursor + gap;
            if probe >= ctx.morphemes.len() {
                break;
            }
            // 不允许跨越硬标点
            if gap > 0 && (cursor..probe).any(|k| ctx.is_hard_punct(k)) {
                break;
            }
            for alt in &slot.alternatives {
                if probe + alt.len() > ctx.morphemes.len() {
                    continue;
                }
                let mut ok = true;
                let mut vtag: Option<String> = None;
                for (offset, tspec) in alt.iter().enumerate() {
                    if !token_spec_matches(ctx, probe + offset, tspec) {
                        ok = false;
                        break;
                    }
                    if let Some(vt) = &tspec.variant_tag {
                        vtag = Some(vt.clone());
                    }
                }
                if ok {
                    matched_here = Some((probe, probe + alt.len(), vtag));
                    break 'gap_loop;
                }
            }
        }

        if let Some((s, e, vtag)) = matched_here {
            let char_range = [
                ctx.morphemes[s].char_range[0],
                ctx.morphemes[e - 1].char_range[1],
            ];
            let m_indices: Vec<usize> = (s..e).collect();
            let lemma = m_indices
                .iter()
                .map(|&i| ctx.primary_lemma(i))
                .collect::<Vec<_>>()
                .join("");
            if let Some(vt) = &vtag {
                if !variant_tags.contains(vt) {
                    variant_tags.push(vt.clone());
                }
            }
            constituents.push(ConstituentElement {
                slot_name: slot.name.clone(),
                role: slot.role.clone(),
                label: slot.label.clone(),
                surface: ctx.slice(char_range),
                lemma,
                char_range,
                morpheme_indices: m_indices,
                variant_tag: vtag,
            });
            cursor = e;
        } else if !slot.optional {
            return None;
        }
    }

    if constituents.is_empty() {
        return None;
    }
    let end_m = *constituents.last()?.morpheme_indices.last()?;
    Some((constituents, variant_tags, end_m))
}

fn try_match_local_rule(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    start_m: usize,
    claimed_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Option<RawCandidate> {
    let MatcherSpec::LocalSkeleton {
        skeleton,
        antecedent,
        consequent,
        tail_inflection_slot,
        exclusions,
        shadow_l4_inside,
        clause_folding,
        refined_role_label,
        ..
    } = &rule.matcher
    else {
        return None;
    };

    let (constituents, variant_tags, end_m) = match_skeleton_slots(ctx, skeleton, start_m)?;
    let skel_morphemes: Vec<usize> = constituents
        .iter()
        .flat_map(|c| c.morpheme_indices.iter().copied())
        .collect();
    if skel_morphemes.iter().any(|m| claimed_morphemes.contains(m)) {
        return None;
    }

    let skel_char_range = [
        ctx.morphemes[start_m].char_range[0],
        ctx.morphemes[end_m].char_range[1],
    ];
    let skel_surface = ctx.slice(skel_char_range);
    let mut evidence = Vec::new();
    evidence.push(format!("pass:{}", rule.pass.short_label()));

    // 检查是否命中 fixed_group 快速路径
    if let Some(ti) = ctx.phrase.token_identities.get(start_m) {
        if let Some(fg) = &ti.identity.fixed_group {
            evidence.push(format!("fixed_group:{}", fg.surface));
        }
    }

    // ---------- 负向排除检查（前置） ----------
    for ex in exclusions {
        if ex == "require_clause_initial" {
            let is_init = start_m == 0
                || ctx.is_punct_or_comma(start_m - 1)
                || ctx.ud_pos(start_m - 1) == Some(UdPos::Cconj);
            if !is_init {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.rule_id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "非句首或分句首位置（require_clause_initial 拦截）".into(),
                });
                return None;
            }
            evidence.push("position:clause_initial".into());
        } else if ex == "exclude_preceded_by_case_ni" {
            if start_m > 0 && ctx.morphemes[start_m - 1].surface == "に" {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.rule_id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "前接格助词「に」（应属 G1 复合格助词而非 G6 句首接续词）".into(),
                });
                return None;
            }
        } else if ex == "exclude_skeleton_verb_with_obj" {
            // 区分「本を手に取る」vs「彼にとっては」：骨架内部动词若存在指向它的独立 obj 宾语则排除
            if ctx.alignment.has_ginza {
                let skel_tokens: HashSet<usize> = skel_morphemes
                    .iter()
                    .flat_map(|&m| ctx.alignment.morpheme_to_tokens[m].iter().copied())
                    .collect();
                for &st in &skel_tokens {
                    if ctx.alignment.tokens[st].pos.as_deref() == Some("VERB") {
                        let has_obj = ctx.alignment.tokens[st].incoming_deps.iter().any(|e| {
                            e.label == "obj" && !skel_tokens.contains(&e.dependent_index)
                        });
                        if has_obj {
                            diagnostics.push(ConstructionDiagnostic {
                                rule_id: rule.rule_id.clone(),
                                pass: rule.pass,
                                outcome: "excluded".into(),
                                char_range: skel_char_range,
                                surface: skel_surface,
                                reason: "骨架内动词带有独立 obj 直接宾语，属字面动宾而非复合格助词".into(),
                            });
                            return None;
                        }
                    }
                }
            }
        } else if let Some(list_str) = ex.strip_prefix("exclude_trailing_surfaces:") {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len() {
                let next_s = ctx.morphemes[next_m].surface.as_str();
                if list_str.split(',').any(|x| x == next_s) {
                    diagnostics.push(ConstructionDiagnostic {
                        rule_id: rule.rule_id.clone(),
                        pass: rule.pass,
                        outcome: "excluded".into(),
                        char_range: skel_char_range,
                        surface: skel_surface,
                        reason: format!("后接「{next_s}」，排除本接续形（归属其他谓语构式）"),
                    });
                    return None;
                }
            }
        } else if ex == "exclude_if_followed_by_noun" {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len()
                && ctx.ud_pos(next_m).is_some_and(|p| p.is_nominal())
            {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.rule_id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "后紧接体言名词，属连体修饰而非逆接接续".into(),
                });
                return None;
            }
        } else if ex == "exclude_followed_by_case_wo_ga" {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len()
                && matches!(ctx.morphemes[next_m].surface.as_str(), "を" | "が")
            {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.rule_id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "后接格助词「を/が」，属实词名词而非从句接续".into(),
                });
                return None;
            }
        }
    }

    // ---------- 绑定前接引数槽（antecedent） ----------
    let mut slots: Vec<BoundSlot> = Vec::new();
    let mut matched_antecedent_kind: Option<String> = None;
    let mut antecedent_head_m: Option<usize> = None;
    let mut antecedent_is_negative = false;
    let mut antecedent_is_past = false;
    let mut antecedent_is_non_volitional = false;
    let mut full_start = skel_char_range[0];
    let mut full_end = skel_char_range[1];

    if let Some(ant_spec) = antecedent {
        if start_m == 0 {
            return None;
        }
        // 回退跳过紧邻的格助词「の」（用于「予算不足のため」「準備期間のわりに」等）
        let mut head_m = start_m - 1;
        let mut had_linking_no = false;
        if ctx.morphemes[head_m].surface == "の"
            && ctx.pos_major(head_m) == "助詞"
            && head_m > 0
            && ant_spec
                .accept
                .iter()
                .any(|a| a == "nominal" || a == "sahen_nominal_no")
        {
            had_linking_no = true;
            head_m -= 1;
        }
        if ctx.is_punct_or_comma(head_m) {
            return None;
        }
        if !ctx.same_quote_scope(head_m, start_m) {
            return None;
        }

        // 检查排除前接词性（如 5人以上 -> NUM）
        for ex in exclusions {
            if let Some(pos_list) = ex.strip_prefix("exclude_antecedent_pos:") {
                let ant_b = ctx.morpheme_to_bunsetsu[head_m];
                let has_excluded = pos_list.split(',').any(|tag| {
                    let target_pos = UdPos::from_str_tag(tag);
                    if target_pos.is_some() && ctx.ud_pos(head_m) == target_pos {
                        return true;
                    }
                    // 检查同文节左侧数词（如「5人」的 5 是 NUM、人 是接尾辞/NOUN）
                    if tag == "NUM" {
                        if let Some(bi) = ant_b {
                            let b = &ctx.phrase.bunsetsu[bi];
                            let has_num = b
                                .morpheme_indices
                                .iter()
                                .any(|&m| m <= head_m && ctx.ud_pos(m) == Some(UdPos::Num));
                            let is_pred = b.is_predicate;
                            if has_num && !is_pred {
                                return true;
                            }
                        }
                    }
                    false
                });
                if has_excluded {
                    diagnostics.push(ConstructionDiagnostic {
                        rule_id: rule.rule_id.clone(),
                        pass: rule.pass,
                        outcome: "excluded".into(),
                        char_range: skel_char_range,
                        surface: skel_surface,
                        reason: format!("前接成分命中排除词性（{ex}），如数量基准非接续构式"),
                    });
                    return None;
                }
            } else if ex == "exclude_antecedent_volitional" {
                if ctx.has_l4_operator(head_m, "volitional")
                    || ctx.unidic_cform(head_m).starts_with("意志推量形")
                {
                    return None;
                }
            }
        }

        // 检查前接语法类型资格（学校语法条件）
        let kind_hit = classify_antecedent_kind(ctx, head_m, had_linking_no, &ant_spec.accept);
        let Some(matched_kind) = kind_hit else {
            diagnostics.push(ConstructionDiagnostic {
                rule_id: rule.rule_id.clone(),
                pass: rule.pass,
                outcome: "excluded".into(),
                char_range: skel_char_range,
                surface: skel_surface,
                reason: format!(
                    "前接「{}」不满足学校语法接续条件（允许：{:?}）",
                    ctx.morphemes[head_m].surface, ant_spec.accept
                ),
            });
            return None;
        };

        // 检查容错 UD 依存关系类
        let dep_class = ant_spec.dep_class.as_deref().unwrap_or("any_connected");
        let ant_check_ms: Vec<usize> = if let Some(bi) = ctx.morpheme_to_bunsetsu[head_m] {
            ctx.phrase.bunsetsu[bi]
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| m < start_m)
                .collect()
        } else {
            vec![head_m]
        };
        let Some(dep_ev) = ctx.check_dep_class(&ant_check_ms, &skel_morphemes, dep_class) else {
            diagnostics.push(ConstructionDiagnostic {
                rule_id: rule.rule_id.clone(),
                pass: rule.pass,
                outcome: "excluded".into(),
                char_range: skel_char_range,
                surface: skel_surface,
                reason: format!("前接与骨架之间缺少容错 UD 关系类 {dep_class}"),
            });
            return None;
        };
        evidence.push(dep_ev);
        evidence.push(format!("antecedent_kind:{matched_kind}"));

        let expand = ant_spec.expand.as_deref().unwrap_or("phrase");
        let (ant_surface, ant_range, ant_indices, ant_form) =
            ctx.expand_antecedent_slot(head_m, start_m, expand);
        if let Some(bi) = ctx.morpheme_to_bunsetsu[head_m] {
            antecedent_is_negative = ctx.bunsetsu_has_l4_operator(bi, "negative");
            antecedent_is_past = ctx.bunsetsu_has_past(bi);
        }
        // 非意志/自然变化动词简易词表（用于「〜(よ)うとする」即将发生分支判定）
        let ant_lemma = ctx.primary_lemma(head_m);
        antecedent_is_non_volitional = matches!(
            ant_lemma.as_str(),
            "沈む" | "降る" | "終わる" | "始まる" | "消える" | "落ちる" | "枯れる" | "崩れる" | "明ける" | "暮れる" | "死ぬ" | "倒れる" | "咲く" | "生まれる" | "変わる"
        );

        full_start = full_start.min(ant_range[0]);
        matched_antecedent_kind = Some(matched_kind);
        antecedent_head_m = Some(head_m);
        slots.push(BoundSlot {
            name: "antecedent".into(),
            role: "argument".into(),
            surface: ant_surface,
            char_range: ant_range,
            morpheme_indices: ant_indices,
            grammatical_form: ant_form,
        });
    }

    // ---------- 绑定后项被修饰槽（consequent，主要用于 G5 という/といった） ----------
    if let Some(cons_spec) = consequent {
        let next_m = end_m + 1;
        if next_m >= ctx.morphemes.len() || ctx.is_punct_or_comma(next_m) {
            return None;
        }
        // 允许中间跳过 1 个定语修饰词（如「開発という新しい試み」中「新しい」修饰「試み」）
        let mut target_m = next_m;
        if ctx.ud_pos(target_m).is_some_and(|p| matches!(p, UdPos::Adj | UdPos::Det))
            && target_m + 1 < ctx.morphemes.len()
            && ctx.ud_pos(target_m + 1).is_some_and(|p| p.is_nominal())
        {
            target_m += 1;
        }
        // 若直接命中非体言但属于名词化形容词（如「後ろめた + さ」），检查同文节名词化
        let is_nom = ctx.ud_pos(target_m).is_some_and(|p| p.is_nominal())
            || ctx.morpheme_to_bunsetsu[target_m].is_some_and(|bi| {
                ctx.phrase.bunsetsu[bi].head_identity.ud_pos.is_nominal()
                    || ctx.bunsetsu_has_l4_operator(bi, "nominalization")
            });
        if !is_nom {
            return None;
        }
        let cons_range = if let Some(bi) = ctx.morpheme_to_bunsetsu[target_m] {
            let b = &ctx.phrase.bunsetsu[bi];
            let ms: Vec<usize> = b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| m >= next_m && !ctx.is_punct_or_comma(m) && ctx.pos_major(m) != "助詞")
                .collect();
            if !ms.is_empty() {
                [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ]
            } else {
                ctx.morphemes[target_m].char_range
            }
        } else {
            ctx.morphemes[target_m].char_range
        };
        let cons_indices: Vec<usize> = (0..ctx.morphemes.len())
            .filter(|&i| {
                ctx.morphemes[i].char_range[0] >= cons_range[0]
                    && ctx.morphemes[i].char_range[1] <= cons_range[1]
            })
            .collect();
        let dep_class = cons_spec.dep_class.as_deref().unwrap_or("nominal_modifier");
        if let Some(ev) = ctx.check_dep_class(&skel_morphemes, &cons_indices, dep_class) {
            evidence.push(ev);
        }
        full_end = full_end.max(cons_range[1]);
        slots.push(BoundSlot {
            name: "consequent".into(),
            role: "consequent".into(),
            surface: ctx.slice(cons_range),
            char_range: cons_range,
            morpheme_indices: cons_indices,
            grammatical_form: Some("被修饰体言".into()),
        });
    }

    // 骨架主槽
    slots.push(BoundSlot {
        name: "skeleton".into(),
        role: "skeleton".into(),
        surface: skel_surface.clone(),
        char_range: skel_char_range,
        morpheme_indices: skel_morphemes.clone(),
        grammatical_form: Some(rule.category.zh_label().into()),
    });
    // 同时导出具名骨架子槽（如框式敬语的 verb_stem / core_act）供模板替换
    for c in &constituents {
        if matches!(c.role.as_str(), "core" | "prefix") && c.slot_name != "skeleton" {
            slots.push(BoundSlot {
                name: c.slot_name.clone(),
                role: "skeleton_part".into(),
                surface: c.surface.clone(),
                char_range: c.char_range,
                morpheme_indices: c.morpheme_indices.clone(),
                grammatical_form: Some(c.label.clone()),
            });
        }
    }

    // ---------- 提取尾部 1 层 L4 外延活用 ----------
    let tail_inflection = tail_inflection_slot.as_ref().and_then(|slot_name| {
        let tail_m = constituents
            .iter()
            .find(|c| &c.slot_name == slot_name)
            .and_then(|c| c.morpheme_indices.last().copied())
            .unwrap_or(end_m);
        ctx.extract_tail_inflection(tail_m, end_m)
    });
    if let Some(ti) = &tail_inflection {
        full_end = full_end.max(ti.char_range[1]);
        evidence.push(format!("tail_l4:{}", ti.summary_label));
    }

    // ---------- 阴影屏蔽 L4 伪活用与 L7 从句折叠提示 ----------
    let shadowed_l4_operator_ids = if *shadow_l4_inside {
        ctx.collect_shadowed_l4(&skel_morphemes)
    } else {
        Vec::new()
    };

    let clause_folding_hint = if *clause_folding {
        let outer_c = ctx.morpheme_to_clause[end_m].map(|i| ctx.phrase.clauses[i].id.clone());
        let inner_c = antecedent_head_m
            .and_then(|m| ctx.morpheme_to_clause[m])
            .map(|i| ctx.phrase.clauses[i].id.clone());
        if outer_c != inner_c && inner_c.is_some() {
            Some(ClauseFoldingHint {
                outer_clause_id: outer_c,
                inner_clause_id: inner_c,
                folded_range: [full_start, full_end],
                label: format!("功能谓语合并({})", rule.entry.canonical_form),
            })
        } else {
            None
        }
    } else {
        None
    };

    // ---------- 渲染动态教育语法词条 ----------
    let actual_surface = if let Some(ti) = &tail_inflection {
        ctx.slice([skel_char_range[0], ti.char_range[1]])
    } else {
        skel_surface.clone()
    };

    let (contextual, status) = render_contextual_entry(
        &rule.entry,
        &actual_surface,
        &slots,
        &variant_tags,
        tail_inflection.as_ref(),
        matched_antecedent_kind.as_deref(),
        antecedent_is_negative,
        antecedent_is_past,
        antecedent_is_non_volitional,
    );

    let occ_id = format!("const:{}:{}:{}", rule.rule_id, skel_char_range[0], skel_char_range[1]);
    let mut all_ms: BTreeSet<usize> = skel_morphemes.iter().copied().collect();
    if let Some(ti) = &tail_inflection {
        all_ms.extend(ti.morpheme_indices.iter().copied());
    }
    diagnostics.push(ConstructionDiagnostic {
        rule_id: rule.rule_id.clone(),
        pass: rule.pass,
        outcome: "matched".into(),
        char_range: skel_char_range,
        surface: actual_surface.clone(),
        reason: evidence.join(" | "),
    });

    Some(RawCandidate {
        priority: rule.priority,
        occurrence: ConstructionOccurrence {
            id: occ_id,
            rule_id: rule.rule_id.clone(),
            concept_id: rule.concept_id.clone(),
            pass: rule.pass,
            category: rule.category,
            canonical_form: rule.entry.canonical_form.clone(),
            title: rule.entry.title.clone(),
            register: rule.entry.register.clone(),
            jlpt_level: rule.entry.jlpt_level.clone(),
            status,
            skeleton_ranges: vec![skel_char_range],
            full_span_range: [full_start, full_end],
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_tags,
            tail_inflection,
            contextual,
            related_occurrence_ids: Vec::new(),
            supersedes_occurrence_ids: Vec::new(),
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids,
            clause_folding_hint,
            refined_role_label: refined_role_label.clone(),
            evidence,
        },
    })
}

fn classify_antecedent_kind(
    ctx: &EvalContext,
    head_m: usize,
    had_linking_no: bool,
    accept: &[String],
) -> Option<String> {
    let ud_pos = ctx.ud_pos(head_m);
    let b_idx = ctx.morpheme_to_bunsetsu[head_m];
    let cform = ctx.unidic_cform(head_m);

    let is_nominal_head = ud_pos.is_some_and(|p| p.is_nominal())
        || b_idx.is_some_and(|bi| ctx.phrase.bunsetsu[bi].head_identity.ud_pos.is_nominal())
        || ctx
            .alignment
            .primary_token_for_morpheme(head_m)
            .and_then(|gt| gt.pos.as_deref())
            .is_some_and(|p| matches!(p, "NOUN" | "PROPN" | "PRON"))
        || ctx.pos_major(head_m) == "名詞"
        || ctx.pos_major(head_m) == "代名詞";
    let is_sahen_noun = ctx.morphemes[head_m].pos[2].as_deref() == Some("サ変可能")
        || ctx.morphemes[head_m].pos[1].as_deref() == Some("サ変可能");
    let is_pred_head = b_idx.is_some_and(|bi| ctx.phrase.bunsetsu[bi].is_predicate)
        || ud_pos.is_some_and(|p| p.is_inflectable_predicate())
        || matches!(ctx.pos_major(head_m), "動詞" | "形容詞" | "助動詞" | "形状詞");
    let is_past = b_idx.is_some_and(|bi| ctx.bunsetsu_has_past(bi))
        || (matches!(ctx.morphemes[head_m].surface.as_str(), "た" | "だ")
            && ctx.pos_major(head_m) == "助動詞");
    let is_negative = b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
    let is_volitional = ctx.has_l4_operator(head_m, "volitional")
        || cform.starts_with("意志推量形")
        || b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "volitional"));
    let is_irrealis = cform.starts_with("未然形")
        || ctx.morpheme_to_chains[head_m].iter().any(|&ci| {
            ctx.morphology.chains[ci].final_state.form == ConnectionForm::Irrealis
        });
    let is_continuative = cform.starts_with("連用形")
        || ctx.morpheme_to_chains[head_m].iter().any(|&ci| {
            ctx.morphology.chains[ci].final_state.form == ConnectionForm::Continuative
        });

    for acc in accept {
        match acc.as_str() {
            "verb_volitional" if is_volitional => return Some("verb_volitional".into()),
            "verb_irrealis" if is_irrealis => return Some("verb_irrealis".into()),
            "verb_continuative" if is_continuative && is_pred_head => {
                return Some("verb_continuative".into());
            }
            "verb_past" if is_past && is_pred_head => return Some("verb_past".into()),
            "sahen_nominal_no" if had_linking_no && is_sahen_noun => {
                return Some("sahen_nominal_no".into());
            }
            "clause_negative" if is_pred_head && is_negative => {
                return Some("clause_negative".into());
            }
            "clause" if is_pred_head && !had_linking_no => return Some("clause".into()),
            "nominal" if is_nominal_head => return Some("nominal".into()),
            _ => {}
        }
    }
    None
}

// ============================================================================
// 七、Pass 2：G7 格框架惯用搭配匹配器
// ============================================================================

fn run_collocation_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    pass1_g1_bunsetsu: &HashSet<usize>,
    pass1_skeleton_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    for &rule_idx in &cat.collocation_rules {
        let rule = &cat.rules[rule_idx];
        let MatcherSpec::Collocation {
            arg_lemmas,
            allowed_particles,
            pred_lemmas,
            predicate_polarity,
            dep_class,
        } = &rule.matcher
        else {
            continue;
        };

        for (arg_b_idx, arg_b) in ctx.phrase.bunsetsu.iter().enumerate() {
            if pass1_g1_bunsetsu.contains(&arg_b_idx) {
                continue;
            }
            let arg_match_m = arg_b.morpheme_indices.iter().copied().find(|&m| {
                let cands = ctx.lemma_candidates(m);
                arg_lemmas.iter().any(|al| cands.iter().any(|c| c == al))
            });
            let Some(arg_m) = arg_match_m else {
                continue;
            };

            // 检查格助词或允许的焦点助词替换（如 耳だけは）
            if !allowed_particles.is_empty() {
                let attach_surface: String = arg_b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m > arg_m && !ctx.is_punct_or_comma(m))
                    .map(|m| ctx.morphemes[m].surface.as_str())
                    .collect();
                let ok_pt = allowed_particles
                    .iter()
                    .any(|p| attach_surface == *p || attach_surface.starts_with(p));
                if !ok_pt {
                    continue;
                }
            }

            // 沿 L7 文节依存或 GiNZA UD 边定位目标谓语文节
            let target_b_idx = arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| ctx.bunsetsu_by_id.get(id).copied());
            let Some(pred_b_idx) = target_b_idx else {
                continue;
            };
            let pred_b = &ctx.phrase.bunsetsu[pred_b_idx];
            let pred_match_m = pred_b.morpheme_indices.iter().copied().find(|&m| {
                let cands = ctx.lemma_candidates(m);
                pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
            });
            let Some(pred_m) = pred_match_m else {
                continue;
            };

            if !ctx.same_quote_scope(arg_m, pred_m) {
                continue;
            }

            // 极性检查
            let is_neg = ctx.bunsetsu_has_l4_operator(pred_b_idx, "negative");
            match predicate_polarity.as_deref() {
                Some("negative") if !is_neg => continue,
                Some("positive") if is_neg => continue,
                _ => {}
            }

            let dep_ev = ctx
                .check_dep_class(
                    &arg_b.morpheme_indices,
                    &pred_b.morpheme_indices,
                    dep_class.as_deref().unwrap_or("argument_to_predicate"),
                )
                .unwrap_or_else(|| {
                    format!(
                        "l7_dep:{} -> {}",
                        ctx.slice(arg_b.char_range),
                        ctx.slice(pred_b.char_range)
                    )
                });

            let arg_ms: Vec<usize> = arg_b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| m >= arg_m && !ctx.is_punct_or_comma(m))
                .collect();
            let arg_range = [
                ctx.morphemes[*arg_ms.first().unwrap()].char_range[0],
                ctx.morphemes[*arg_ms.last().unwrap()].char_range[1],
            ];
            let mut pred_ms: Vec<usize> = pred_b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| {
                    m >= pred_m
                        && !ctx.is_punct_or_comma(m)
                        && !pass1_skeleton_morphemes.contains(&m)
                })
                .collect();
            // 剔除谓语文节末尾的副助词/接续助词（如「比べ物にならないほど」中的「ほど」，留给 G2 独立提取）
            while pred_ms.len() > 1
                && pred_ms.last().is_some_and(|&m| {
                    ctx.pos_major(m) == "助詞"
                        || matches!(ctx.morphemes[m].surface.as_str(), "ほど" | "程" | "よう" | "様")
                })
            {
                pred_ms.pop();
            }
            let pred_end_m = *pred_ms.last().unwrap();
            let pred_range = [ctx.morphemes[pred_m].char_range[0], ctx.morphemes[pred_end_m].char_range[1]];

            let tail_inflection = if pred_end_m > pred_m {
                ctx.extract_tail_inflection(pred_m, pred_m)
                    .map(|mut ti| {
                        ti.steps.retain(|s| s.char_range[1] <= pred_range[1]);
                        ti.morpheme_indices.retain(|&m| m <= pred_end_m);
                        ti.summary_label = ti
                            .steps
                            .iter()
                            .map(|s| format!("{}({})", s.label, s.surface))
                            .collect::<Vec<_>>()
                            .join(" → ");
                        ti
                    })
                    .filter(|ti| !ti.steps.is_empty())
            } else {
                None
            };
            let arg_surf = ctx.slice(arg_range);
            let pred_surf = ctx.slice(pred_range);
            let actual_surface = if arg_range[1] == pred_range[0] {
                format!("{arg_surf}{pred_surf}")
            } else {
                format!("{arg_surf} … {pred_surf}")
            };

            let constituents = vec![
                ConstituentElement {
                    slot_name: "arg".into(),
                    role: "core".into(),
                    label: "固定论元".into(),
                    surface: arg_surf.clone(),
                    lemma: ctx.primary_lemma(arg_m),
                    char_range: arg_range,
                    morpheme_indices: arg_ms.clone(),
                    variant_tag: None,
                },
                ConstituentElement {
                    slot_name: "pred".into(),
                    role: "core".into(),
                    label: "搭配谓语".into(),
                    surface: pred_surf.clone(),
                    lemma: ctx.primary_lemma(pred_m),
                    char_range: pred_range,
                    morpheme_indices: pred_ms.clone(),
                    variant_tag: None,
                },
            ];
            let slots = vec![
                BoundSlot {
                    name: "arg".into(),
                    role: "skeleton".into(),
                    surface: arg_surf,
                    char_range: arg_range,
                    morpheme_indices: arg_ms.clone(),
                    grammatical_form: Some("固定论元".into()),
                },
                BoundSlot {
                    name: "pred".into(),
                    role: "skeleton".into(),
                    surface: pred_surf,
                    char_range: pred_range,
                    morpheme_indices: pred_ms.clone(),
                    grammatical_form: ctx.describe_morpheme_grammar_form(pred_m),
                },
            ];

            let (contextual, status) = render_contextual_entry(
                &rule.entry,
                &actual_surface,
                &slots,
                &[],
                tail_inflection.as_ref(),
                None,
                is_neg,
                ctx.bunsetsu_has_past(pred_b_idx),
                false,
            );

            let skeleton_ranges = if arg_range[1] == pred_range[0] {
                vec![[arg_range[0], pred_range[1]]]
            } else {
                vec![arg_range, pred_range]
            };
            let full_span_range = [arg_range[0], pred_range[1]];
            let mut all_ms: BTreeSet<usize> = arg_ms.into_iter().chain(pred_ms).collect();
            if let Some(ti) = &tail_inflection {
                all_ms.extend(ti.morpheme_indices.iter().copied());
            }

            let evidence = vec![format!("pass:{}", rule.pass.short_label()), dep_ev];
            diagnostics.push(ConstructionDiagnostic {
                rule_id: rule.rule_id.clone(),
                pass: rule.pass,
                outcome: "matched".into(),
                char_range: full_span_range,
                surface: actual_surface,
                reason: evidence.join(" | "),
            });

            results.push(RawCandidate {
                priority: rule.priority,
                occurrence: ConstructionOccurrence {
                    id: format!("const:{}:{}:{}", rule.rule_id, arg_range[0], pred_range[1]),
                    rule_id: rule.rule_id.clone(),
                    concept_id: rule.concept_id.clone(),
                    pass: rule.pass,
                    category: rule.category,
                    canonical_form: rule.entry.canonical_form.clone(),
                    title: rule.entry.title.clone(),
                    register: rule.entry.register.clone(),
                    jlpt_level: rule.entry.jlpt_level.clone(),
                    status,
                    skeleton_ranges,
                    full_span_range,
                    morpheme_indices: all_ms.into_iter().collect(),
                    constituents,
                    slots,
                    variant_tags: Vec::new(),
                    tail_inflection,
                    contextual,
                    related_occurrence_ids: Vec::new(),
                    supersedes_occurrence_ids: Vec::new(),
                    superseded_by_occurrence_id: None,
                    shadowed_l4_operator_ids: Vec::new(),
                    clause_folding_hint: None,
                    refined_role_label: Some(format!("惯用搭配({})", rule.entry.canonical_form)),
                    evidence,
                },
            });
        }
    }
    results
}

// ============================================================================
// 八、Pass 3：G4 非连续呼应与对称框架匹配器
// ============================================================================

fn run_correlative_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    prior_occurrences: &[ConstructionOccurrence],
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    for &rule_idx in &cat.correlative_rules {
        let rule = &cat.rules[rule_idx];
        let MatcherSpec::Correlative {
            mode,
            head_lemmas,
            head_particles,
            head_rule_ids,
            head_l4_operators,
            head_following_sequences,
            focus_particles,
            sibling_particles,
            tail_particles,
            tail_rule_ids,
            tail_l4_operators,
            tail_forms,
            tail_following_surfaces,
            require_same_lemma,
            max_clause_hops,
            supersedes_tail,
            supersedes_head,
            supersedes_both,
            supersedes_tail_rule_ids,
        } = &rule.matcher
        else {
            continue;
        };

        match mode.as_str() {
            "advmod_to_tail" => {
                // 扫描副词头槽（如 必ずしも / 必ず / 決して / 一向）
                for m_idx in 0..ctx.morphemes.len() {
                    let cands = ctx.lemma_candidates(m_idx);
                    if !head_lemmas.iter().any(|hl| cands.iter().any(|c| c == hl)) {
                        continue;
                    }
                    // 扩展可选「しも」「に」（如 必ず + しも、一向 + に）
                    let mut head_end = m_idx;
                    if head_end + 1 < ctx.morphemes.len()
                        && matches!(ctx.morphemes[head_end + 1].surface.as_str(), "しも" | "に")
                    {
                        head_end += 1;
                    }
                    let head_range = [
                        ctx.morphemes[m_idx].char_range[0],
                        ctx.morphemes[head_end].char_range[1],
                    ];
                    let head_ms: Vec<usize> = (m_idx..=head_end).collect();

                    // 优先 1：匹配同引号域、max_clause_hops 内且位于右侧的 Pass 1/2 尾构式
                    let mut matched_tail = false;
                    if !tail_rule_ids.is_empty() {
                        let tail_occ = prior_occurrences.iter().find(|occ| {
                            tail_rule_ids.contains(&occ.rule_id)
                                && occ.skeleton_ranges[0][0] > head_range[1]
                                && occ
                                    .morpheme_indices
                                    .first()
                                    .and_then(|&tm| ctx.clause_hops(m_idx, tm))
                                    .is_some_and(|h| h <= *max_clause_hops)
                        });
                        if let Some(tocc) = tail_occ {
                            let tail_range = tocc.skeleton_ranges[0];
                            let mid_range = [head_range[1], tail_range[0]];
                            let mut supersedes = Vec::new();
                            if *supersedes_tail {
                                supersedes.push(tocc.id.clone());
                            }
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tocc.morpheme_indices,
                                Some(mid_range),
                                vec![tocc.id.clone()],
                                supersedes,
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("advmod_head:{}", ctx.slice(head_range)),
                                    format!("pass1_tail:{}", tocc.rule_id),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            matched_tail = true;
                        }
                    }

                    // 优先 2：沿 UD advmod 目标及其 1 跳父谓语链定位带指定 L4 算子的谓语
                    if !matched_tail && !tail_l4_operators.is_empty() {
                        if let Some(pred_b_idx) =
                            find_advmod_target_predicate(ctx, m_idx, tail_l4_operators, *max_clause_hops)
                        {
                            let pb = &ctx.phrase.bunsetsu[pred_b_idx];
                            let tail_ms: Vec<usize> = pb
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect();
                            if !tail_ms.is_empty() {
                                let tail_range = [
                                    ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                                    ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                                ];
                                let mid_range = [head_range[1], tail_range[0]];
                                let cand = build_correlative_candidate(
                                    ctx,
                                    rule,
                                    head_range,
                                    &head_ms,
                                    tail_range,
                                    &tail_ms,
                                    Some(mid_range),
                                    Vec::new(),
                                    Vec::new(),
                                    vec![
                                        format!("pass:{}", rule.pass.short_label()),
                                        format!("advmod_ud_target:{}", ctx.slice(tail_range)),
                                    ],
                                    diagnostics,
                                );
                                results.push(cand);
                            }
                        }
                    }
                }
            }
            "focus_particle_to_predicate" => {
                // 如 Nしか〜ない
                for m_idx in 0..ctx.morphemes.len() {
                    if !focus_particles
                        .iter()
                        .any(|fp| fp == &ctx.morphemes[m_idx].surface)
                    {
                        continue;
                    }
                    let Some(arg_b_idx) = ctx.morpheme_to_bunsetsu[m_idx] else {
                        continue;
                    };
                    let arg_b = &ctx.phrase.bunsetsu[arg_b_idx];
                    // 排除 L4 动词「しかない」（前接动词终结形且紧接「ない」）
                    if m_idx + 1 < ctx.morphemes.len()
                        && ctx.morphemes[m_idx + 1].surface == "ない"
                        && m_idx > 0
                        && ctx.ud_pos(m_idx - 1) == Some(UdPos::Verb)
                    {
                        continue;
                    }
                    let Some(pred_b_idx) = arg_b
                        .dep_target_bunsetsu_id
                        .as_deref()
                        .and_then(|id| ctx.bunsetsu_by_id.get(id).copied())
                    else {
                        continue;
                    };
                    if !tail_l4_operators
                        .iter()
                        .any(|op| ctx.bunsetsu_has_l4_operator(pred_b_idx, op))
                    {
                        continue;
                    }
                    let pb = &ctx.phrase.bunsetsu[pred_b_idx];
                    let head_ms: Vec<usize> = arg_b
                        .morpheme_indices
                        .iter()
                        .copied()
                        .filter(|&m| !ctx.is_punct_or_comma(m))
                        .collect();
                    let tail_ms: Vec<usize> = pb
                        .morpheme_indices
                        .iter()
                        .copied()
                        .filter(|&m| !ctx.is_punct_or_comma(m))
                        .collect();
                    if head_ms.is_empty() || tail_ms.is_empty() {
                        continue;
                    }
                    let head_range = [
                        ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                        ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                    ];
                    let tail_range = [
                        ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                        ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                    ];
                    let cand = build_correlative_candidate(
                        ctx,
                        rule,
                        head_range,
                        &head_ms,
                        tail_range,
                        &tail_ms,
                        None,
                        Vec::new(),
                        Vec::new(),
                        vec![
                            format!("pass:{}", rule.pass.short_label()),
                            format!("focus_particle:{} -> pred:{}", ctx.slice(head_range), ctx.slice(tail_range)),
                        ],
                        diagnostics,
                    );
                    results.push(cand);
                }
            }
            "wh_to_concessive_tail" => {
                // 如 どんな(に)〜(よ)うと / いくら〜ても
                for m_idx in 0..ctx.morphemes.len() {
                    let cands = ctx.lemma_candidates(m_idx);
                    if !head_lemmas.iter().any(|hl| cands.iter().any(|c| c == hl)) {
                        continue;
                    }
                    let mut head_end = m_idx;
                    if head_end + 1 < ctx.morphemes.len()
                        && ctx.morphemes[head_end + 1].surface == "に"
                        && ctx.morphemes[m_idx].surface == "どんな"
                    {
                        head_end += 1;
                    }
                    let head_range = [
                        ctx.morphemes[m_idx].char_range[0],
                        ctx.morphemes[head_end].char_range[1],
                    ];
                    let head_ms: Vec<usize> = (m_idx..=head_end).collect();

                    // 在同一 QuoteScope 且 max_clause_hops 内向右侧寻找 volitional+と 或谓语+ても
                    for t_idx in (head_end + 2)..ctx.morphemes.len() {
                        if ctx.is_hard_punct(t_idx) {
                            break;
                        }
                        if !ctx.clause_hops(m_idx, t_idx).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        let is_vol_to = tail_forms.iter().any(|f| f == "volitional_to")
                            && (ctx.has_l4_operator(t_idx, "volitional")
                                || ctx.unidic_cform(t_idx).starts_with("意志推量形"))
                            && t_idx + 1 < ctx.morphemes.len()
                            && ctx.morphemes[t_idx + 1].surface == "と";
                        let is_temo = tail_forms.iter().any(|f| f == "temo")
                            && matches!(ctx.morphemes[t_idx].surface.as_str(), "て" | "で")
                            && t_idx + 1 < ctx.morphemes.len()
                            && ctx.morphemes[t_idx + 1].surface == "も"
                            && ctx.morpheme_to_bunsetsu[t_idx]
                                .is_some_and(|bi| ctx.phrase.bunsetsu[bi].is_predicate);
                        if is_vol_to || is_temo {
                            let tail_range = [
                                ctx.morphemes[t_idx].char_range[0],
                                ctx.morphemes[t_idx + 1].char_range[1],
                            ];
                            let tail_ms = vec![t_idx, t_idx + 1];
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tail_ms,
                                None,
                                Vec::new(),
                                Vec::new(),
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("wh_correlative:{} ... {}", ctx.slice(head_range), ctx.slice(tail_range)),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            break;
                        }
                    }
                }
            }
            "construction_to_sibling_particle" => {
                // 如 だけでなく〜も
                for h_occ in prior_occurrences {
                    if !head_rule_ids.contains(&h_occ.rule_id) {
                        continue;
                    }
                    let Some(&hm) = h_occ.morpheme_indices.last() else {
                        continue;
                    };
                    // 向后寻找兄弟小句中的「も」
                    for m_idx in (hm + 1)..ctx.morphemes.len() {
                        if ctx.is_hard_punct(m_idx) {
                            break;
                        }
                        if !sibling_particles
                            .iter()
                            .any(|sp| sp == &ctx.morphemes[m_idx].surface)
                        {
                            continue;
                        }
                        if ctx.pos_major(m_idx) != "助詞" {
                            continue;
                        }
                        if !ctx.clause_hops(hm, m_idx).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        let tail_ms = if let Some(bi) = ctx.morpheme_to_bunsetsu[m_idx] {
                            ctx.phrase.bunsetsu[bi]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect()
                        } else {
                            vec![m_idx]
                        };
                        let tail_range = [
                            ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                        ];
                        let mut supersedes = Vec::new();
                        if *supersedes_head {
                            supersedes.push(h_occ.id.clone());
                        }
                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            h_occ.full_span_range,
                            &h_occ.morpheme_indices,
                            tail_range,
                            &tail_ms,
                            None,
                            vec![h_occ.id.clone()],
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("pass1_head:{} + sibling_particle:{}", h_occ.rule_id, ctx.slice(tail_range)),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                        break;
                    }
                }
            }
            "paired_constructions" => {
                // 如 にせよ〜にせよ
                let matched_occs: Vec<&ConstructionOccurrence> = prior_occurrences
                    .iter()
                    .filter(|o| head_rule_ids.contains(&o.rule_id))
                    .collect();
                let mut used: HashSet<usize> = HashSet::new();
                for i in 0..matched_occs.len() {
                    if used.contains(&i) {
                        continue;
                    }
                    for j in (i + 1)..matched_occs.len() {
                        if used.contains(&j) {
                            continue;
                        }
                        let a = matched_occs[i];
                        let b = matched_occs[j];
                        let (Some(&am), Some(&bm)) =
                            (a.morpheme_indices.first(), b.morpheme_indices.first())
                        else {
                            continue;
                        };
                        if ctx.clause_hops(am, bm).is_some_and(|h| h <= *max_clause_hops) {
                            let mut supersedes = Vec::new();
                            if *supersedes_both {
                                supersedes.push(a.id.clone());
                                supersedes.push(b.id.clone());
                            }
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                a.full_span_range,
                                &a.morpheme_indices,
                                b.full_span_range,
                                &b.morpheme_indices,
                                None,
                                vec![a.id.clone(), b.id.clone()],
                                supersedes,
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("paired:{}+{}", a.rule_id, b.rule_id),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            used.insert(i);
                            used.insert(j);
                            break;
                        }
                    }
                }
            }
            "particle_to_construction" => {
                // 如 AからBにかけて
                for t_occ in prior_occurrences {
                    if !tail_rule_ids.contains(&t_occ.rule_id) {
                        continue;
                    }
                    let Some(&tm) = t_occ.morpheme_indices.first() else {
                        continue;
                    };
                    // 向左查找最近的「から」文节
                    let mut best_head: Option<(usize, usize)> = None;
                    for m_idx in (0..tm).rev() {
                        if ctx.is_hard_punct(m_idx) {
                            break;
                        }
                        if head_particles
                            .iter()
                            .any(|hp| hp == &ctx.morphemes[m_idx].surface)
                            && ctx.pos_major(m_idx) == "助詞"
                            && ctx.clause_hops(m_idx, tm).is_some_and(|h| h <= *max_clause_hops)
                        {
                            best_head = Some((m_idx, ctx.morpheme_to_bunsetsu[m_idx].unwrap_or(0)));
                            break;
                        }
                    }
                    if let Some((hm, bi)) = best_head {
                        let head_ms: Vec<usize> = ctx.phrase.bunsetsu[bi]
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        let head_range = if !head_ms.is_empty() {
                            [
                                ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                            ]
                        } else {
                            ctx.morphemes[hm].char_range
                        };
                        let mut supersedes = Vec::new();
                        if *supersedes_tail {
                            supersedes.push(t_occ.id.clone());
                        }
                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            head_range,
                            &head_ms,
                            t_occ.full_span_range,
                            &t_occ.morpheme_indices,
                            None,
                            vec![t_occ.id.clone()],
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("range:{} -> {}", ctx.slice(head_range), t_occ.rule_id),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                    }
                }
            }
            "particle_pair_in_clause" => {
                // 如 秋から冬へと
                for m_idx in 0..ctx.morphemes.len() {
                    if !head_particles
                        .iter()
                        .any(|hp| hp == &ctx.morphemes[m_idx].surface)
                        || ctx.pos_major(m_idx) != "助詞"
                    {
                        continue;
                    }
                    let Some(hb) = ctx.morpheme_to_bunsetsu[m_idx] else {
                        continue;
                    };
                    for t_idx in (m_idx + 1)..ctx.morphemes.len() {
                        if ctx.is_punct_or_comma(t_idx) {
                            break;
                        }
                        let matched_tail_pt = tail_particles.iter().any(|tp| {
                            if tp == "へと" {
                                ctx.morphemes[t_idx].surface == "へ"
                                    && t_idx + 1 < ctx.morphemes.len()
                                    && ctx.morphemes[t_idx + 1].surface == "と"
                            } else {
                                ctx.morphemes[t_idx].surface == *tp
                            }
                        });
                        if matched_tail_pt
                            && ctx.clause_hops(m_idx, t_idx).is_some_and(|h| h <= *max_clause_hops)
                        {
                            let tb = ctx.morpheme_to_bunsetsu[t_idx].unwrap_or(hb);
                            let head_ms: Vec<usize> = ctx.phrase.bunsetsu[hb]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect();
                            let tail_ms: Vec<usize> = ctx.phrase.bunsetsu[tb]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect();
                            if head_ms.is_empty() || tail_ms.is_empty() {
                                continue;
                            }
                            let head_range = [
                                ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                            ];
                            let tail_range = [
                                ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                            ];
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tail_ms,
                                None,
                                Vec::new(),
                                Vec::new(),
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("particle_pair:{} -> {}", ctx.slice(head_range), ctx.slice(tail_range)),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            break;
                        }
                    }
                }
            }
            "reduplicative_same_lemma" => {
                // 同词元重复框架：如 読めば読むほど、行くには行ったが
                for (hb_idx, hb) in ctx.phrase.bunsetsu.iter().enumerate() {
                    if !hb.is_predicate {
                        continue;
                    }
                    let Some(&hm) = hb.head_morpheme_indices.first() else {
                        continue;
                    };
                    let head_ok = (!head_l4_operators.is_empty()
                        && head_l4_operators
                            .iter()
                            .any(|op| ctx.bunsetsu_has_l4_operator(hb_idx, op)))
                        || (!head_following_sequences.is_empty()
                            && bunsetsu_ends_with_sequence(ctx, hb_idx, head_following_sequences));
                    if !head_ok {
                        continue;
                    }
                    let head_lemma = ctx.primary_lemma(hm);

                    for tb_idx in (hb_idx + 1)..ctx.phrase.bunsetsu.len() {
                        let tb = &ctx.phrase.bunsetsu[tb_idx];
                        if !tb.is_predicate {
                            continue;
                        }
                        let Some(&tm) = tb.head_morpheme_indices.first() else {
                            continue;
                        };
                        if !ctx.clause_hops(hm, tm).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        if *require_same_lemma && ctx.primary_lemma(tm) != head_lemma {
                            continue;
                        }
                        let tail_ok = (!tail_following_surfaces.is_empty()
                            && tb.morpheme_indices.iter().any(|&m| {
                                tail_following_surfaces
                                    .iter()
                                    .any(|s| s == &ctx.morphemes[m].surface)
                            }))
                            || (!tail_l4_operators.is_empty()
                                && tail_l4_operators
                                    .iter()
                                    .any(|op| ctx.bunsetsu_has_l4_operator(tb_idx, op)));
                        if !tail_ok {
                            continue;
                        }

                        let head_ms: Vec<usize> = hb
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        let tail_ms: Vec<usize> = tb
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        if head_ms.is_empty() || tail_ms.is_empty() {
                            continue;
                        }
                        let head_range = [
                            ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                        ];
                        let tail_range = [
                            ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                        ];

                        let mut supersedes = Vec::new();
                        if !supersedes_tail_rule_ids.is_empty() {
                            for p_occ in prior_occurrences {
                                if supersedes_tail_rule_ids.contains(&p_occ.rule_id)
                                    && p_occ.skeleton_ranges[0][0] >= tail_range[0]
                                    && p_occ.skeleton_ranges[0][1] <= tail_range[1]
                                {
                                    supersedes.push(p_occ.id.clone());
                                }
                            }
                        }

                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            head_range,
                            &head_ms,
                            tail_range,
                            &tail_ms,
                            None,
                            supersedes.clone(),
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("same_lemma:{} ({} + {})", head_lemma, ctx.slice(head_range), ctx.slice(tail_range)),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    results
}

fn bunsetsu_ends_with_sequence(
    ctx: &EvalContext,
    b_idx: usize,
    sequences: &[Vec<String>],
) -> bool {
    let ms: Vec<usize> = ctx.phrase.bunsetsu[b_idx]
        .morpheme_indices
        .iter()
        .copied()
        .filter(|&m| !ctx.is_punct_or_comma(m))
        .collect();
    for seq in sequences {
        if ms.len() >= seq.len() {
            let tail = &ms[ms.len() - seq.len()..];
            if tail
                .iter()
                .zip(seq.iter())
                .all(|(&m, s)| &ctx.morphemes[m].surface == s)
            {
                return true;
            }
        }
    }
    false
}

fn find_advmod_target_predicate(
    ctx: &EvalContext,
    adv_m: usize,
    tail_l4_operators: &[String],
    max_clause_hops: usize,
) -> Option<usize> {
    // 优先沿 L7 文节依存目标向上查找最多 2 跳
    if let Some(ab) = ctx.morpheme_to_bunsetsu[adv_m] {
        let mut curr = ctx.phrase.bunsetsu[ab]
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| ctx.bunsetsu_by_id.get(id).copied());
        for _ in 0..=2 {
            let Some(bi) = curr else { break };
            if tail_l4_operators
                .iter()
                .any(|op| ctx.bunsetsu_has_l4_operator(bi, op))
            {
                return Some(bi);
            }
            curr = ctx.phrase.bunsetsu[bi]
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| ctx.bunsetsu_by_id.get(id).copied());
        }
    }
    // 回退：在同引号域 max_clause_hops 内查找右侧首个满足条件的谓语文节
    for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
        if !b.is_predicate || b.char_range[0] <= ctx.morphemes[adv_m].char_range[1] {
            continue;
        }
        let Some(&bm) = b.head_morpheme_indices.first() else {
            continue;
        };
        if ctx.clause_hops(adv_m, bm).is_some_and(|h| h <= max_clause_hops)
            && tail_l4_operators
                .iter()
                .any(|op| ctx.bunsetsu_has_l4_operator(bi, op))
        {
            return Some(bi);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn build_correlative_candidate(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    head_range: [usize; 2],
    head_ms: &[usize],
    tail_range: [usize; 2],
    tail_ms: &[usize],
    mid_range: Option<[usize; 2]>,
    related_ids: Vec<String>,
    supersedes_ids: Vec<String>,
    evidence: Vec<String>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> RawCandidate {
    let head_surf = ctx.slice(head_range);
    let tail_surf = ctx.slice(tail_range);
    let mid_surf = mid_range
        .map(|r| ctx.slice(r).trim_matches('、').to_string())
        .unwrap_or_else(|| "…".into());
    let actual_surface = format!("{head_surf} … {tail_surf}");

    let constituents = vec![
        ConstituentElement {
            slot_name: "head".into(),
            role: "core".into(),
            label: "呼应前项".into(),
            surface: head_surf.clone(),
            lemma: head_ms.first().map(|&m| ctx.primary_lemma(m)).unwrap_or_default(),
            char_range: head_range,
            morpheme_indices: head_ms.to_vec(),
            variant_tag: None,
        },
        ConstituentElement {
            slot_name: "tail".into(),
            role: "core".into(),
            label: "呼应后项".into(),
            surface: tail_surf.clone(),
            lemma: tail_ms.first().map(|&m| ctx.primary_lemma(m)).unwrap_or_default(),
            char_range: tail_range,
            morpheme_indices: tail_ms.to_vec(),
            variant_tag: None,
        },
    ];
    let mut slots = vec![
        BoundSlot {
            name: "head".into(),
            role: "skeleton".into(),
            surface: head_surf,
            char_range: head_range,
            morpheme_indices: head_ms.to_vec(),
            grammatical_form: Some("呼应首槽".into()),
        },
        BoundSlot {
            name: "tail".into(),
            role: "skeleton".into(),
            surface: tail_surf,
            char_range: tail_range,
            morpheme_indices: tail_ms.to_vec(),
            grammatical_form: Some("呼应尾槽".into()),
        },
    ];
    if let Some(mr) = mid_range {
        let mid_ms: Vec<usize> = (0..ctx.morphemes.len())
            .filter(|&i| {
                ctx.morphemes[i].char_range[0] >= mr[0] && ctx.morphemes[i].char_range[1] <= mr[1]
            })
            .collect();
        slots.push(BoundSlot {
            name: "mid".into(),
            role: "argument".into(),
            surface: mid_surf,
            char_range: mr,
            morpheme_indices: mid_ms,
            grammatical_form: Some("包裹命题".into()),
        });
    }

    let (contextual, status) = render_contextual_entry(
        &rule.entry,
        &actual_surface,
        &slots,
        &[],
        None,
        None,
        false,
        false,
        false,
    );

    let full_span_range = [
        head_range[0].min(tail_range[0]),
        head_range[1].max(tail_range[1]),
    ];
    let all_ms: BTreeSet<usize> = head_ms.iter().chain(tail_ms.iter()).copied().collect();

    diagnostics.push(ConstructionDiagnostic {
        rule_id: rule.rule_id.clone(),
        pass: rule.pass,
        outcome: "matched".into(),
        char_range: full_span_range,
        surface: actual_surface,
        reason: evidence.join(" | "),
    });

    RawCandidate {
        priority: rule.priority,
        occurrence: ConstructionOccurrence {
            id: format!("const:{}:{}:{}", rule.rule_id, head_range[0], tail_range[1]),
            rule_id: rule.rule_id.clone(),
            concept_id: rule.concept_id.clone(),
            pass: rule.pass,
            category: rule.category,
            canonical_form: rule.entry.canonical_form.clone(),
            title: rule.entry.title.clone(),
            register: rule.entry.register.clone(),
            jlpt_level: rule.entry.jlpt_level.clone(),
            status,
            skeleton_ranges: vec![head_range, tail_range],
            full_span_range,
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_tags: Vec::new(),
            tail_inflection: None,
            contextual,
            related_occurrence_ids: related_ids,
            supersedes_occurrence_ids: supersedes_ids,
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: Vec::new(),
            clause_folding_hint: None,
            refined_role_label: Some(format!("呼应框架({})", rule.entry.canonical_form)),
            evidence,
        },
    }
}

// ============================================================================
// 九、冲突消解与动态教育语法词条渲染
// ============================================================================

fn resolve_same_pass_conflicts(
    mut candidates: Vec<RawCandidate>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<ConstructionOccurrence> {
    // 按优先级降序 -> 骨架总跨度降序 -> 起始位置升序
    candidates.sort_by(|a, b| {
        let span_a: usize = a
            .occurrence
            .skeleton_ranges
            .iter()
            .map(|r| r[1].saturating_sub(r[0]))
            .sum();
        let span_b: usize = b
            .occurrence
            .skeleton_ranges
            .iter()
            .map(|r| r[1].saturating_sub(r[0]))
            .sum();
        b.priority
            .cmp(&a.priority)
            .then_with(|| span_b.cmp(&span_a))
            .then_with(|| {
                a.occurrence.skeleton_ranges[0][0].cmp(&b.occurrence.skeleton_ranges[0][0])
            })
    });

    let mut accepted: Vec<ConstructionOccurrence> = Vec::new();
    for cand in candidates {
        let overlaps = accepted.iter().any(|acc| {
            cand.occurrence.skeleton_ranges.iter().any(|cr| {
                acc.skeleton_ranges
                    .iter()
                    .any(|ar| cr[0] < ar[1] && ar[0] < cr[1])
            })
        });
        if overlaps {
            diagnostics.push(ConstructionDiagnostic {
                rule_id: cand.occurrence.rule_id.clone(),
                pass: cand.occurrence.pass,
                outcome: "superseded".into(),
                char_range: cand.occurrence.skeleton_ranges[0],
                surface: cand.occurrence.contextual.actual_surface.clone(),
                reason: "同层骨架区间存在更高优先级构式，已消解".into(),
            });
            continue;
        }
        accepted.push(cand.occurrence);
    }
    accepted
}

#[allow(clippy::too_many_arguments)]
fn render_contextual_entry(
    entry: &EntryTemplateSpec,
    actual_surface: &str,
    slots: &[BoundSlot],
    variant_tags: &[String],
    tail_inflection: Option<&TailInflectionSummary>,
    matched_antecedent_kind: Option<&str>,
    antecedent_is_negative: bool,
    antecedent_is_past: bool,
    antecedent_is_non_volitional: bool,
) -> (ContextualProjection, AnalysisStatus) {
    // 1. 计算命中的学校语法接续分支
    let mut matched_conn_id: Option<String> = None;
    let mut conn_views = Vec::new();
    for cb in &entry.connection_branches {
        let hit = if let Some(vreq) = cb.condition.strip_prefix("variant:") {
            variant_tags.iter().any(|v| v == vreq)
        } else {
            match cb.condition.as_str() {
                "default" => matched_conn_id.is_none(),
                "antecedent_negative" => antecedent_is_negative,
                other => matched_antecedent_kind == Some(other),
            }
        };
        if hit && matched_conn_id.is_none() {
            matched_conn_id = Some(cb.id.clone());
        }
        conn_views.push(ConnectionBranchView {
            id: cb.id.clone(),
            label: cb.label.clone(),
            matched: false,
        });
    }
    if matched_conn_id.is_none() {
        if let Some(first) = conn_views.first() {
            matched_conn_id = Some(first.id.clone());
        }
    }
    for cv in &mut conn_views {
        cv.matched = matched_conn_id.as_deref() == Some(cv.id.as_str());
    }

    // 2. 计算语义分支（Observed vs Candidate）
    let mut resolved_sem: Option<SemanticBranchView> = None;
    let mut cand_sems: Vec<SemanticBranchView> = Vec::new();
    let mut status = AnalysisStatus::Observed;
    if !entry.semantic_branches.is_empty() {
        for sb in &entry.semantic_branches {
            let cond_hit = match sb.condition.as_str() {
                "antecedent_is_clause" => matched_antecedent_kind == Some("clause"),
                "antecedent_past_or_nominal" => {
                    antecedent_is_past || matched_antecedent_kind == Some("nominal")
                }
                "antecedent_non_volitional" => antecedent_is_non_volitional,
                "default" => resolved_sem.is_none(),
                _ => false,
            };
            let view = SemanticBranchView {
                id: sb.id.clone(),
                label: sb.label.clone(),
                description: sb.desc.clone(),
            };
            if cond_hit && resolved_sem.is_none() {
                resolved_sem = Some(view);
            } else {
                cand_sems.push(view);
            }
        }
        if resolved_sem.is_none() && !cand_sems.is_empty() {
            resolved_sem = Some(cand_sems.remove(0));
            status = AnalysisStatus::Candidate;
        }
    }

    // 3. 占位符动态渲染（actual_surface 覆盖 skeleton 槽位，使公式反映完整尾活用形）
    let mut vars: HashMap<String, String> = HashMap::new();
    for s in slots {
        vars.insert(s.name.clone(), s.surface.clone());
    }
    vars.insert("skeleton".into(), actual_surface.to_string());
    let variant_note = if variant_tags.is_empty() {
        String::new()
    } else {
        format!("当前变体：{}。", variant_tags.join("、"))
    };
    let tail_note = if let Some(ti) = tail_inflection {
        format!("尾部实际活用：{}。", ti.summary_label)
    } else {
        String::new()
    };
    vars.insert("variant_note".into(), variant_note);
    vars.insert("tail_note".into(), tail_note);
    if let Some(sem) = &mut resolved_sem {
        sem.description = interpolate(&sem.description, &vars);
        vars.insert("semantic_branch_desc".into(), sem.description.clone());
    } else {
        vars.insert("semantic_branch_desc".into(), String::new());
    }

    let instantiated_formula = interpolate(&entry.formula_template, &vars);
    let rendered_summary = interpolate(&entry.dynamic_summary_template, &vars);

    (
        ContextualProjection {
            actual_surface: actual_surface.to_string(),
            instantiated_formula,
            rendered_summary,
            matched_connection_branch_id: matched_conn_id,
            connection_branches: conn_views,
            resolved_semantic_branch: resolved_sem,
            candidate_semantic_branches: cand_sems,
            usage_notes: entry.usage_notes.clone(),
            contrast_notes: entry.contrast_notes.clone(),
            examples: entry.examples.clone(),
        },
        status,
    )
}

fn interpolate(template: &str, vars: &HashMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        let key = format!("{{{k}}}");
        if out.contains(&key) {
            out = out.replace(&key, v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules_catalog_compiles_with_all_seven_categories() {
        let cat = catalog();
        assert!(cat.rules.len() >= 35, "规则集应覆盖主要构式");
        let cats: HashSet<ConstructionCategory> = cat.rules.iter().map(|r| r.category).collect();
        assert!(cats.contains(&ConstructionCategory::CompoundPostposition));
        assert!(cats.contains(&ConstructionCategory::ClausalConnective));
        assert!(cats.contains(&ConstructionCategory::FunctionalPredicate));
        assert!(cats.contains(&ConstructionCategory::CorrelativeFrame));
        assert!(cats.contains(&ConstructionCategory::AdnominalQuotation));
        assert!(cats.contains(&ConstructionCategory::DiscourseConnective));
        assert!(cats.contains(&ConstructionCategory::IdiomaticCollocation));
    }
}
