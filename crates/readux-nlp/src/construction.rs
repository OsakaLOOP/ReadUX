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
    phrase::{AnalysisStatus, ClauseKind, PhraseArtifact, QuoteScope, QuoteScopeKind, UdPos},
    source_alignment::SourceAlignmentIndex,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::OnceLock,
};

pub const SCHEMA: &str = "readux.construction-artifact.v3";
pub const ALGORITHM_REVISION: u32 = 4;

pub const CATALOG_SOURCE: &str =
    include_str!("../../../configs/unidic-nlp/constructions/compiled/construction_matcher.json");

/// 返回内置构式匹配目录的内容摘要修订号（用于缓存失效与状态诊断）。
pub fn catalog_revision() -> &'static str {
    &catalog().catalog_revision
}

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
            Self::ClausalConnective => "从句接续",
            Self::FunctionalPredicate => "复合谓语",
            Self::CorrelativeFrame => "呼应框架",
            Self::AdnominalQuotation => "连体同位",
            Self::DiscourseConnective => "话语接续",
            Self::IdiomaticCollocation => "惯用搭配",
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

/// 构式骨架内部扁平组成元素（非递归，仅记录本句组成片段）。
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
    pub variant_id: Option<String>,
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

/// L7 范围托盘从句折叠提示（用于合并功能谓语产生的机械双层从句）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseFoldingHint {
    pub outer_clause_id: Option<String>,
    pub inner_clause_id: Option<String>,
    pub folded_range: [usize; 2],
    pub label: String,
}

/// 规则审计与反例拦截诊断项（供检查器观察匹配与排除轨迹；会话投影与缓存落盘时剥离）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionDiagnostic {
    pub rule_id: String,
    pub pass: ExtractionPass,
    pub outcome: String, // "matched" | "excluded" | "superseded"
    pub char_range: [usize; 2],
    pub surface: String,
    pub reason: String,
}

/// 统一 12 类复句逻辑关系（贯通 L4 基础接续助词、L9 G2 从句接续与 G4 跨分句呼应框架）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ClauseRelationKind {
    Causal,
    Conditional,
    Concessive,
    Temporal,
    Discovery,
    Purpose,
    Result,
    ContrastParallel,
    AdditiveProgressive,
    ProportionalConcomitant,
    MannerState,
    CleftExplanation,
}

impl ClauseRelationKind {
    pub fn zh_label(self) -> &'static str {
        match self {
            Self::Causal => "因果理由",
            Self::Conditional => "条件假定",
            Self::Concessive => "逆接让步",
            Self::Temporal => "时间继起",
            Self::Discovery => "既定发现",
            Self::Purpose => "目的用途",
            Self::Result => "结果归结",
            Self::ContrastParallel => "对比并列",
            Self::AdditiveProgressive => "递进反差",
            Self::ProportionalConcomitant => "伴随比例",
            Self::MannerState => "方式付带",
            Self::CleftExplanation => "分裂解释",
        }
    }
}

/// 统一复句逻辑关系投影项（供 L7 句法图精化从句连线标签及复句分析消费）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseRelationRef {
    pub id: String,
    pub source: String, // "construction" | "l4_connective"
    pub kind: ClauseRelationKind,
    pub role_label: String,
    pub status: AnalysisStatus,
    #[serde(default)]
    pub candidate_kinds: Vec<ClauseRelationKind>,
    #[serde(default)]
    pub sub_clause_id: Option<String>,
    #[serde(default)]
    pub host_clause_id: Option<String>,
    pub marker_surface: String,
    pub marker_range: [usize; 2],
    #[serde(default)]
    pub sub_range: Option<[usize; 2]>,
    #[serde(default)]
    pub host_range: Option<[usize; 2]>,
    #[serde(default)]
    pub occurrence_id: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// 单个已识别的固定构式或搭配实例（v2 轻量实例协议：静态词条由前端按 `entry_id` 关联）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionOccurrence {
    pub id: String,
    pub rule_id: String,
    pub entry_id: String,
    pub pass: ExtractionPass,
    pub category: ConstructionCategory,
    pub status: AnalysisStatus,
    pub actual_surface: String,
    pub skeleton_ranges: Vec<[usize; 2]>,
    pub full_span_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub constituents: Vec<ConstituentElement>,
    pub slots: Vec<BoundSlot>,
    #[serde(default)]
    pub variant_ids: Vec<String>,
    #[serde(default)]
    pub tail_inflection: Option<TailInflectionSummary>,
    #[serde(default)]
    pub matched_connection_id: Option<String>,
    #[serde(default)]
    pub resolved_sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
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
    pub refined_role: Option<String>,
    #[serde(default)]
    pub clause_relation_kind: Option<ClauseRelationKind>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// 关系解释所绑定的 L7 句法目标类型（子域 B）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RelationTargetKind {
    CaseRelation,
    Modification,
    Coordination,
    ClauseLink,
    BunsetsuDep,
}

/// 助词叠加栈单层解析项（区分格关系、名词化、提示对比、限定、强调、句末语气等层次）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParticleStackLayer {
    pub surface: String,
    pub lemma: String,
    pub role: String,
    pub role_label: String,
    #[serde(default)]
    pub entry_id: Option<String>,
    pub char_range: [usize; 2],
    #[serde(default)]
    pub morpheme_indices: Vec<usize>,
}

/// 子域 B：句法关系与格助词/叠加栈解释对象（直接绑定 L7 边 ID）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RelationExplanation {
    pub id: String,
    pub target_kind: RelationTargetKind,
    pub l7_ref_id: String,
    pub entry_id: String,
    /// 图上精化或保留短标签（2–4 字）
    pub short_label: String,
    /// 面板展示的角色说明名
    pub refined_role_title: String,
    /// 为 true 表示原 L7 短标签已自洽，仅挂载下钻词条
    #[serde(default)]
    pub preserves_l7_label: bool,
    pub status: AnalysisStatus,
    #[serde(default)]
    pub resolved_sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    pub representative_surface: String,
    pub representative_range: [usize; 2],
    #[serde(default)]
    pub representative_morpheme_indices: Vec<usize>,
    pub source_surface: String,
    pub source_range: [usize; 2],
    #[serde(default)]
    pub source_morpheme_indices: Vec<usize>,
    pub target_surface: String,
    pub target_range: [usize; 2],
    #[serde(default)]
    pub target_morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub particle_stack: Vec<ParticleStackLayer>,
    /// 子域 D：关联的 L4 算子 ID 列表（仅作形态—句法桥接，不屏蔽 L4）
    #[serde(default)]
    pub related_l4_operator_ids: Vec<String>,
    /// 若该边由某条子域 A 构式主导，记录其 occurrence ID
    #[serde(default)]
    pub related_occurrence_id: Option<String>,
    #[serde(default)]
    pub clause_relation_kind: Option<ClauseRelationKind>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// 子域 C：连续活用整行分组与整体解释对象（包含而非替代 L4 算子）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MorphologyGroupExplanation {
    pub id: String,
    pub rule_id: String,
    pub chain_id: String,
    /// 显式包含的 L4 算子 ID 列表（绝不写入 shadowed_l4_operator_ids）
    pub encloses_operator_ids: Vec<String>,
    pub char_range: [usize; 2],
    #[serde(default)]
    pub morpheme_indices: Vec<usize>,
    pub surface: String,
    pub entry_id: String,
    pub group_kind: String,
    /// 接续图行头/行标短名
    pub row_label: String,
    pub status: AnalysisStatus,
    #[serde(default)]
    pub resolved_sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// 统一词元级语法索引目标类别。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GrammarRefKind {
    Construction,
    Relation,
    MorphologyGroup,
}

/// 统一词元级三角色命中分级（默认优先级：Representative > MorphologyGroup > Composition）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GrammarHitRole {
    Representative,
    MorphologyGroup,
    Composition,
}

/// 词元级多角色反查索引项（贯通构式、关系与连续活用三类对象）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MorphemeGrammarRef {
    pub target_kind: GrammarRefKind,
    pub target_id: String,
    pub entry_id: String,
    pub hit_role: GrammarHitRole,
    pub short_label: String,
}

/// 构式与句级语法解释层完整产物（挂载于 `UnifiedDocument.construction`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionArtifact {
    pub schema: String,
    /// 子域 A：固定构式与半固定表达（G1-G7）
    #[serde(default)]
    pub occurrences: Vec<ConstructionOccurrence>,
    /// 子域 B：有意义句法关系与格助词/叠加栈解释
    #[serde(default)]
    pub relation_explanations: Vec<RelationExplanation>,
    /// 子域 C：连续活用整行分组与整体解释（绑定 L4 chain_id 与 operator_ids，包含而非替代）
    #[serde(default)]
    pub morphology_groups: Vec<MorphologyGroupExplanation>,
    /// 向后兼容保留的复句关系摘要
    #[serde(default)]
    pub clause_relations: Vec<ClauseRelationRef>,
    /// 向后兼容保留的构式词元索引
    #[serde(default)]
    pub morpheme_index: BTreeMap<usize, Vec<MorphemeConstructionRef>>,
    /// 统一词元级多角色反查索引（区分 Representative / MorphologyGroup / Composition）
    #[serde(default)]
    pub grammar_index: BTreeMap<usize, Vec<MorphemeGrammarRef>>,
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
            relation_explanations: Vec::new(),
            morphology_groups: Vec::new(),
            clause_relations: Vec::new(),
            morpheme_index: BTreeMap::new(),
            grammar_index: BTreeMap::new(),
            category_index: BTreeMap::new(),
            shadowed_l4_operator_ids: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

// ============================================================================
// 二、声明式 JSON 规则配置 Schema
// ============================================================================

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct RelationMatchSpec {
    #[serde(default)]
    pub primary_particle: Option<String>,
    #[serde(default)]
    pub marker_kind: Option<String>,
    #[serde(default)]
    pub stack_surface: Option<String>,
    #[serde(default)]
    pub stack_prefix: Option<String>,
    #[serde(default)]
    pub stack_suffix: Option<String>,
    #[serde(default)]
    pub min_layers: Option<usize>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub markers: Vec<String>,
    #[serde(default)]
    pub marker_mode: Option<String>,
    #[serde(default)]
    pub l4_op_kinds: Vec<String>,
    #[serde(default)]
    pub dep_labels: Vec<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub condition: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RelationSenseBranchSpec {
    #[serde(default)]
    pub sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub short_label: Option<String>,
    #[serde(default)]
    pub dynamic_short_label: Option<String>,
    #[serde(default)]
    pub refined_role_title: Option<String>,
    #[serde(default)]
    pub preserves_l7_label: Option<bool>,
    #[serde(default)]
    pub status: Option<AnalysisStatus>,
    #[serde(default)]
    pub clause_relation_kind: Option<ClauseRelationKind>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RelationRuleSpec {
    pub id: String,
    #[allow(dead_code)]
    pub category: String,
    pub entry_id: String,
    pub target_kind: RelationTargetKind,
    pub short_label: String,
    pub refined_role_title: String,
    #[serde(default)]
    pub preserves_l7_label: bool,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub clause_relation_kind: Option<ClauseRelationKind>,
    #[serde(default)]
    pub default_sense_id: Option<String>,
    #[serde(default)]
    pub related_l4_ops: Vec<String>,
    #[serde(default)]
    pub sense_branches: Vec<RelationSenseBranchSpec>,
    #[serde(default)]
    pub r#match: RelationMatchSpec,
}

/// 返回内置编译完成的 R1/R2 关系规则清单（已按优先级降序排列）。
#[cfg(test)]
pub(crate) fn builtin_relation_rules() -> &'static [RelationRuleSpec] {
    &catalog().relation_rules
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MorphologyGroupStepSpec {
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub concept_ids: Vec<String>,
    #[serde(default)]
    pub surfaces: Vec<String>,
    #[serde(default)]
    pub normalized_forms: Vec<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MorphologyGroupRuleSpec {
    pub id: String,
    pub entry_id: String,
    pub group_kind: String,
    pub row_label: String,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default = "default_min_matched_ops")]
    pub min_matched_ops: usize,
    #[serde(default)]
    pub require_chain_pos: Vec<String>,
    #[serde(default)]
    pub default_sense_id: Option<String>,
    pub sequence: Vec<MorphologyGroupStepSpec>,
}

fn default_min_matched_ops() -> usize {
    1
}

#[derive(Debug, Clone, Deserialize)]
struct CompiledMatcherFile {
    #[allow(dead_code)]
    schema: String,
    catalog_revision: String,
    rules: Vec<ConstructionRuleSpec>,
    #[serde(default)]
    relation_rules: Vec<RelationRuleSpec>,
    #[serde(default)]
    morphology_group_rules: Vec<MorphologyGroupRuleSpec>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConstructionRuleSpec {
    id: String,
    entry_id: String,
    pass: ExtractionPass,
    category: ConstructionCategory,
    #[serde(default = "default_priority")]
    priority: i32,
    matcher: MatcherSpec,
    #[serde(default)]
    branch_rules: BranchRulesSpec,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct BranchRulesSpec {
    #[serde(default)]
    connections: Vec<BranchConditionSpec>,
    #[serde(default)]
    senses: Vec<BranchConditionSpec>,
}

#[derive(Debug, Clone, Deserialize)]
struct BranchConditionSpec {
    branch_id: String,
    when: String,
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
        refined_role: Option<String>,
        #[serde(default)]
        clause_relation_kind: Option<ClauseRelationKind>,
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
        #[serde(default)]
        refined_role: Option<String>,
        #[serde(default)]
        clause_relation_kind: Option<ClauseRelationKind>,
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
        #[serde(default)]
        head: Option<BiAnchorEndpointSpec>,
        #[serde(default)]
        tail: Option<BiAnchorEndpointSpec>,
        #[serde(default)]
        relation: Option<BiAnchorRelationSpec>,
        #[serde(default)]
        supersedes: Option<String>,
        #[serde(default)]
        refined_role: Option<String>,
        #[serde(default)]
        clause_relation_kind: Option<ClauseRelationKind>,
    },
}

#[derive(Debug, Clone, Default, Deserialize)]
struct BiAnchorEndpointSpec {
    anchor_kind: String, // "construction" | "l4_operator" | "lemma" | "particle" | "sequence" | "predicate_feature"
    #[serde(default)]
    rule_ids: Vec<String>,
    #[serde(default)]
    l4_operators: Vec<String>,
    #[serde(default)]
    lemmas: Vec<String>,
    #[serde(default)]
    surfaces: Vec<String>,
    #[serde(default)]
    particles: Vec<String>,
    #[serde(default)]
    sequences: Vec<Vec<String>>,
    #[serde(default)]
    polarity: Option<String>, // "any" | "positive" | "negative"
    #[serde(default)]
    tense: Option<String>, // "any" | "past" | "nonpast"
    #[serde(default)]
    pos_major: Vec<String>,
    #[serde(default)]
    expand_bunsetsu: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct BiAnchorRelationSpec {
    #[serde(default)]
    clause_topology: Option<String>, // "same_clause" | "dep_to_parent_clause" | "sibling_clauses" | "advmod_chain" | "any_in_hops"
    #[serde(default = "default_max_hops")]
    max_clause_hops: usize,
    #[serde(default)]
    require_same_lemma: bool,
    #[serde(default = "default_true")]
    require_head_before_tail: bool,
    #[serde(default)]
    max_token_distance: Option<usize>,
}

fn default_true() -> bool {
    true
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
    variant_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ExternalSlotSpec {
    #[serde(default)]
    accept: Vec<String>,
    #[serde(default)]
    dep_class: Option<String>,
    #[serde(default)]
    expand: Option<String>,
    #[serde(default)]
    linking_bridges: Vec<String>,
    #[serde(default)]
    optional: bool,
}

// ============================================================================
// 三、编译期锚点倒排索引
// ============================================================================

struct CompiledCatalog {
    catalog_revision: String,
    rules: Vec<ConstructionRuleSpec>,
    relation_rules: Vec<RelationRuleSpec>,
    morphology_group_rules: Vec<MorphologyGroupRuleSpec>,
    max_anchor_lookback: Vec<usize>,
    by_fixed_surface: HashMap<String, Vec<usize>>,
    by_lemma: HashMap<String, Vec<usize>>,
    by_surface: HashMap<String, Vec<usize>>,
    by_l4_op: HashMap<String, Vec<usize>>,
    collocation_rules: Vec<usize>,
    correlative_rules: Vec<usize>,
}

static CATALOG: OnceLock<CompiledCatalog> = OnceLock::new();

fn catalog() -> &'static CompiledCatalog {
    CATALOG.get_or_init(|| {
        compile_catalog(CATALOG_SOURCE).expect("内置构式编译产物 construction_matcher.json 解析失败")
    })
}

fn compile_catalog(json_str: &str) -> Result<CompiledCatalog, String> {
    let parsed: CompiledMatcherFile =
        serde_json::from_str(json_str).map_err(|e| format!("构式规则解析错误：{e}"))?;
    let mut sorted_relation_rules = parsed.relation_rules;
    sorted_relation_rules.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    let mut cat = CompiledCatalog {
        catalog_revision: parsed.catalog_revision,
        max_anchor_lookback: Vec::with_capacity(parsed.rules.len()),
        rules: parsed.rules,
        relation_rules: sorted_relation_rules,
        morphology_group_rules: parsed.morphology_group_rules,
        by_fixed_surface: HashMap::new(),
        by_lemma: HashMap::new(),
        by_surface: HashMap::new(),
        by_l4_op: HashMap::new(),
        collocation_rules: Vec::new(),
        correlative_rules: Vec::new(),
    };
    for (idx, rule) in cat.rules.iter().enumerate() {
        let mut lookback = 3usize;
        match &rule.matcher {
            MatcherSpec::LocalSkeleton { anchors, skeleton, .. } => {
                let skel_max_tokens: usize = skeleton
                    .iter()
                    .map(|s| {
                        let max_alt = s.alternatives.iter().map(|a| a.len()).max().unwrap_or(1);
                        max_alt + s.allow_gap_tokens
                    })
                    .sum();
                lookback = skel_max_tokens.clamp(3, 10);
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
        cat.max_anchor_lookback.push(lookback);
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

    fn bunsetsu_has_polite(&self, b_idx: usize) -> bool {
        self.bunsetsu_has_l4_operator(b_idx, "politeness_masu")
            || self.bunsetsu_has_l4_operator(b_idx, "politeness_desu")
            || self.bunsetsu_has_l4_operator(b_idx, "polite_negative")
    }

    fn bunsetsu_has_te_iru(&self, b_idx: usize) -> bool {
        if self.bunsetsu_has_l4_operator(b_idx, "te_iru")
            || self.bunsetsu_has_l4_operator(b_idx, "contracted_te_iru")
        {
            return true;
        }
        let b = &self.phrase.bunsetsu[b_idx];
        let mut saw_te = false;
        for &m in &b.morpheme_indices {
            let s = self.morphemes[m].surface.as_str();
            if matches!(s, "て" | "で") {
                saw_te = true;
            } else if saw_te
                && (matches!(s, "いる" | "い" | "おる" | "おり" | "てる" | "でる")
                    || self.primary_lemma(m) == "居る"
                    || self.primary_lemma(m) == "いる")
            {
                return true;
            }
        }
        false
    }

    fn quote_scope_ending_at(&self, char_end: usize) -> Option<&'a QuoteScope> {
        self.phrase
            .quote_scopes
            .iter()
            .filter(|qs| matches!(qs.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
            .filter(|qs| qs.char_range[1] == char_end)
            .max_by_key(|qs| qs.char_range[1].saturating_sub(qs.char_range[0]))
    }

    fn host_clause_for_morpheme(&self, m_idx: usize) -> Option<usize> {
        if let Some(c_idx) = self.morpheme_to_clause[m_idx] {
            if let Some(pid) = self.phrase.clauses[c_idx].parent_clause_id.as_deref() {
                if let Some(&pc) = self.clause_by_id.get(pid) {
                    return Some(pc);
                }
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if let Some(tid) = self.phrase.bunsetsu[b_idx].dep_target_bunsetsu_id.as_deref() {
                if let Some(&tb) = self.bunsetsu_by_id.get(tid) {
                    if let Some(&tm) = self.phrase.bunsetsu[tb].morpheme_indices.first() {
                        if let Some(tc) = self.morpheme_to_clause[tm] {
                            if self.morpheme_to_clause[m_idx] != Some(tc) {
                                return Some(tc);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn host_head_bunsetsu_for_morpheme(&self, m_idx: usize) -> Option<usize> {
        if let Some(hc) = self.host_clause_for_morpheme(m_idx) {
            if let Some(&hb) = self.bunsetsu_by_id.get(&self.phrase.clauses[hc].head_bunsetsu_id) {
                return Some(hb);
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if let Some(tid) = self.phrase.bunsetsu[b_idx].dep_target_bunsetsu_id.as_deref() {
                if let Some(&tb) = self.bunsetsu_by_id.get(tid) {
                    return Some(tb);
                }
            }
        }
        None
    }

    /// 校验两个词元在 L7 小句树与文节依存树上的有向拓扑关系。
    fn check_clause_topology(
        &self,
        m_a: usize,
        m_b: usize,
        topology: &str,
        max_hops: usize,
    ) -> bool {
        if !self.same_quote_scope(m_a, m_b) || !self.same_logical_sentence(m_a, m_b) {
            return false;
        }
        let ca = self.morpheme_to_clause[m_a];
        let cb = self.morpheme_to_clause[m_b];
        // 无 GiNZA 来源时，本地文节缺少跨从句 parent_clause_id 与 dep_target 边，采用同逻辑句有界小句距离回退
        if !self.alignment.has_ginza {
            return match topology {
                "same_clause" => match (ca, cb) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                    _ => true,
                },
                _ => match (ca, cb) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= max_hops + 3,
                    _ => true,
                },
            };
        }
        match topology {
            "same_clause" => match (ca, cb) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            },
            "dep_to_parent_clause" => {
                // 沿小句父链向上最多 max_hops 跳
                if let (Some(a), Some(b)) = (ca, cb) {
                    if a == b {
                        return true;
                    }
                    let mut cur = a;
                    for _ in 0..max_hops {
                        let Some(pid) = self.phrase.clauses[cur].parent_clause_id.as_deref() else {
                            break;
                        };
                        let Some(&next) = self.clause_by_id.get(pid) else {
                            break;
                        };
                        if next == b {
                            return true;
                        }
                        cur = next;
                    }
                }
                // 回退沿文节依存目标向上查找最多 max_hops + 2 跳
                if let (Some(ba), Some(bb)) =
                    (self.morpheme_to_bunsetsu[m_a], self.morpheme_to_bunsetsu[m_b])
                {
                    let mut cur = ba;
                    for _ in 0..=(max_hops + 2) {
                        if cur == bb {
                            return true;
                        }
                        let Some(tid) = self.phrase.bunsetsu[cur].dep_target_bunsetsu_id.as_deref()
                        else {
                            break;
                        };
                        let Some(&next) = self.bunsetsu_by_id.get(tid) else {
                            break;
                        };
                        cur = next;
                    }
                }
                false
            }
            "sibling_clauses" => match (ca, cb) {
                (Some(a), Some(b)) => {
                    if a == b {
                        return true;
                    }
                    let pa = self.phrase.clauses[a].parent_clause_id.as_deref();
                    let pb = self.phrase.clauses[b].parent_clause_id.as_deref();
                    if pa.is_some() && pa == pb {
                        return true;
                    }
                    // 也允许一方是另一方的直接子句（GiNZA 常把「し〜し」「も〜ば〜も」标成左从右主）
                    self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops)
                }
                _ => self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops),
            },
            "advmod_chain" => {
                if let (Some(ba), Some(bb)) =
                    (self.morpheme_to_bunsetsu[m_a], self.morpheme_to_bunsetsu[m_b])
                {
                    let mut cur = ba;
                    for _ in 0..=(max_hops + 2) {
                        if cur == bb {
                            return true;
                        }
                        let Some(tid) = self.phrase.bunsetsu[cur].dep_target_bunsetsu_id.as_deref()
                        else {
                            break;
                        };
                        let Some(&next) = self.bunsetsu_by_id.get(tid) else {
                            break;
                        };
                        cur = next;
                    }
                }
                self.check_clause_topology(m_a, m_b, "dep_to_parent_clause", max_hops)
            }
            _ => self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops),
        }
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
        if a_grand == Some(cb)
            || b_grand == Some(ca)
            || (a_grand.is_some() && a_grand == b_parent)
            || (b_grand.is_some() && b_grand == a_parent)
        {
            return Some(2);
        }
        if ca.abs_diff(cb) <= 2 {
            return Some(ca.abs_diff(cb));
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

        // 沿同一文节或同一 L4 活用链向右收集紧接在骨架之后的非标点功能活用与终助词
        let tail_b = self.morpheme_to_bunsetsu[tail_morpheme_idx];
        let tail_chains: HashSet<usize> = self.morpheme_to_chains[tail_morpheme_idx]
            .iter()
            .copied()
            .collect();
        let mut scan_end = (skeleton_end_morpheme + 1).min(self.morphemes.len());
        while scan_end < self.morphemes.len() {
            let m = scan_end;
            if self.is_punct_or_comma(m) {
                break;
            }
            let same_b = tail_b.is_some() && self.morpheme_to_bunsetsu[m] == tail_b;
            let same_chain = !tail_chains.is_empty()
                && self.morpheme_to_chains[m]
                    .iter()
                    .any(|c| tail_chains.contains(c));
            let has_any_l4 = !self.morpheme_l4_ops[m].is_empty();
            let is_final_pt = matches!(
                self.morphemes[m].surface.as_str(),
                "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな"
            ) && self.pos_major(m) == "助詞";
            if same_b || same_chain || (has_any_l4 && self.pos_major(m) != "名詞") || is_final_pt {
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
        "copula" | "copula_aru" => "断定".into(),
        "copula_de" => "断定连用".into(),
        "te_connection" | "te_form" | "de_form" => "て形接续".into(),
        "te_iru" | "contracted_te_iru" => "进行／持续".into(),
        "te_aru" => "结果存续".into(),
        "te_shimau" | "contracted_te_shimau" => "完成／遗憾".into(),
        "te_oku" | "contracted_te_oku" => "预先处置".into(),
        "te_kuru" => "趋近变化".into(),
        "te_iku" | "te_yuku" | "contracted_te_iku" => "持续发展".into(),
        "te_miru" => "尝试".into(),
        "te_ageru" | "te_yaru" => "给予".into(),
        "te_kureru" | "te_morau" | "te_itadaku" | "te_kudasaru" => "受惠".into(),
        "te_hoshii" => "希望".into(),
        "te_ii" => "许可".into(),
        "passive_potential" => "被动／可能".into(),
        "causative" => "使役".into(),
        "adjectival_naru" | "ni_naru" => "状态变化".into(),
        "darou_modality" | "deshou_modality" | "darou_question" => "推量".into(),
        "kamoshirenai" => "可能性".into(),
        "sou_modality" => "样态／传闻".into(),
        "you_modality" | "mitai_modality" => "比况／推量".into(),
        "rashii_modality" => "推量".into(),
        "hazu_modality" => "预期".into(),
        "obligation" => "当为".into(),
        "ga_connection" => "逆接／铺垫".into(),
        "node_connection" => "客观原因".into(),
        "kara_connection" => "主观理由".into(),
        "kedo_connection" | "keredomo_connection" => "口语转折".into(),
        "noni_connection" => "逆接／用途".into(),
        "ba_connection" | "tara_condition" | "nara_condition" | "to_condition" => "条件接续".into(),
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

    // 建立 Pass 2 与 Pass 1 的双向平级关联（如 導入しようとしていた [Pass 1] <-> 矢先に [Pass 2]）
    let mut reverse_p1_links: Vec<(usize, String)> = Vec::new();
    for p2 in &mut p2_resolved {
        for s in &p2.slots {
            if s.role == "argument" {
                for (p1_idx, p1) in occurrences.iter().enumerate() {
                    if p1.full_span_range[0] >= s.char_range[0]
                        && p1.full_span_range[1] <= s.char_range[1]
                        && !p2.related_occurrence_ids.contains(&p1.id)
                    {
                        p2.related_occurrence_ids.push(p1.id.clone());
                        reverse_p1_links.push((p1_idx, p2.id.clone()));
                    }
                }
            }
        }
    }
    for (p1_idx, p2_id) in reverse_p1_links {
        if !occurrences[p1_idx].related_occurrence_ids.contains(&p2_id) {
            occurrences[p1_idx].related_occurrence_ids.push(p2_id);
        }
    }
    occurrences.extend(p2_resolved);

    // ---------------- Pass 3: 跨文节/跨小句非连续呼应框架层 ----------------
    let p3_raw = run_correlative_pass(&ctx, cat, &occurrences, &mut diagnostics);
    let p3_resolved = resolve_same_pass_conflicts(p3_raw, &mut diagnostics);

    // 反向标注被 Pass 3 升级覆盖的单端构式，以及非覆盖态的双向关联构式（如 決して〜ない <-> わけではない）
    let mut superseded_map: HashMap<String, String> = HashMap::new();
    let mut related_from_p3: HashMap<String, Vec<String>> = HashMap::new();
    for p3 in &p3_resolved {
        for sid in &p3.supersedes_occurrence_ids {
            superseded_map.insert(sid.clone(), p3.id.clone());
        }
        for rid in &p3.related_occurrence_ids {
            if !p3.supersedes_occurrence_ids.contains(rid) {
                related_from_p3.entry(rid.clone()).or_default().push(p3.id.clone());
            }
        }
    }
    for occ in &mut occurrences {
        if let Some(by_id) = superseded_map.get(&occ.id) {
            occ.superseded_by_occurrence_id = Some(by_id.clone());
        }
        if let Some(p3_ids) = related_from_p3.get(&occ.id) {
            for pid in p3_ids {
                if !occ.related_occurrence_ids.contains(pid) {
                    occ.related_occurrence_ids.push(pid.clone());
                }
            }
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

    // ---------------- 构建统一复句逻辑关系层与子域 B/C 产物 ----------------
    let clause_relations = build_clause_relations(&ctx, &occurrences);
    let relation_explanations = crate::construction_relations::build_relation_explanations(
        text,
        source_tokens,
        morphemes,
        morphology,
        phrase,
        &occurrences,
        &cat.relation_rules,
    );
    let shadowed_l4_set: HashSet<String> = shadowed_set.iter().cloned().collect();
    let morphology_groups = crate::construction_morphology_groups::build_morphology_groups(
        text,
        morphemes,
        morphology,
        &cat.morphology_group_rules,
        &shadowed_l4_set,
    );
    let grammar_index = build_unified_grammar_index(
        &occurrences,
        &relation_explanations,
        &morphology_groups,
    );

    ConstructionArtifact {
        schema: SCHEMA.into(),
        occurrences,
        relation_explanations,
        morphology_groups,
        clause_relations,
        morpheme_index,
        grammar_index,
        category_index,
        shadowed_l4_operator_ids: shadowed_set.into_iter().collect(),
        diagnostics,
    }
}

/// 汇总构式、句法关系与连续活用三类对象，按「代表 > 活用 > 组成」构建统一词元索引。
fn build_unified_grammar_index(
    occurrences: &[ConstructionOccurrence],
    relation_explanations: &[RelationExplanation],
    morphology_groups: &[MorphologyGroupExplanation],
) -> BTreeMap<usize, Vec<MorphemeGrammarRef>> {
    let mut index: BTreeMap<usize, Vec<MorphemeGrammarRef>> = BTreeMap::new();

    for occ in occurrences {
        if occ.superseded_by_occurrence_id.is_some() {
            continue;
        }
        let short_label = occ
            .refined_role
            .clone()
            .unwrap_or_else(|| occ.category.zh_label().into());
        let mut rep_ms: HashSet<usize> = HashSet::new();
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                rep_ms.insert(m);
            }
        }
        if let Some(ti) = &occ.tail_inflection {
            for &m in &ti.morpheme_indices {
                rep_ms.insert(m);
            }
        }
        let mut comp_ms: HashSet<usize> = HashSet::new();
        for s in &occ.slots {
            if s.role == "argument" || s.role == "consequent" {
                for &m in &s.morpheme_indices {
                    if !rep_ms.contains(&m) {
                        comp_ms.insert(m);
                    }
                }
            }
        }
        for m in rep_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Construction,
                target_id: occ.id.clone(),
                entry_id: occ.entry_id.clone(),
                hit_role: GrammarHitRole::Representative,
                short_label: short_label.clone(),
            });
        }
        for m in comp_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Construction,
                target_id: occ.id.clone(),
                entry_id: occ.entry_id.clone(),
                hit_role: GrammarHitRole::Composition,
                short_label: short_label.clone(),
            });
        }
    }

    for rel in relation_explanations {
        let mut rep_ms: HashSet<usize> = rel.representative_morpheme_indices.iter().copied().collect();
        for &m in &rep_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Relation,
                target_id: rel.id.clone(),
                entry_id: rel.entry_id.clone(),
                hit_role: GrammarHitRole::Representative,
                short_label: rel.short_label.clone(),
            });
        }
        for &m in rel
            .source_morpheme_indices
            .iter()
            .chain(rel.target_morpheme_indices.iter())
        {
            if rep_ms.insert(m) {
                index.entry(m).or_default().push(MorphemeGrammarRef {
                    target_kind: GrammarRefKind::Relation,
                    target_id: rel.id.clone(),
                    entry_id: rel.entry_id.clone(),
                    hit_role: GrammarHitRole::Composition,
                    short_label: rel.short_label.clone(),
                });
            }
        }
    }

    for mg in morphology_groups {
        for &m in &mg.morpheme_indices {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::MorphologyGroup,
                target_id: mg.id.clone(),
                entry_id: mg.entry_id.clone(),
                hit_role: GrammarHitRole::MorphologyGroup,
                short_label: mg.row_label.clone(),
            });
        }
    }

    for refs in index.values_mut() {
        refs.sort_by(|a, b| a.hit_role.cmp(&b.hit_role).then_with(|| a.target_id.cmp(&b.target_id)));
    }
    index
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
            // 按规则骨架最大长度动态计算锚点左侧前溯窗口（兼容引述桥 + 形式名词复合骨架）
            let lookback = cat.max_anchor_lookback.get(rule_idx).copied().unwrap_or(3);
            let start_lo = m_idx.saturating_sub(lookback);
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
    let mut variant_ids = Vec::new();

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
                let mut vid: Option<String> = None;
                for (offset, tspec) in alt.iter().enumerate() {
                    if !token_spec_matches(ctx, probe + offset, tspec) {
                        ok = false;
                        break;
                    }
                    if let Some(v) = &tspec.variant_id {
                        vid = Some(v.clone());
                    }
                }
                if ok {
                    matched_here = Some((probe, probe + alt.len(), vid));
                    break 'gap_loop;
                }
            }
        }

        if let Some((s, e, vid)) = matched_here {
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
            if let Some(v) = &vid {
                if !variant_ids.contains(v) {
                    variant_ids.push(v.clone());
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
                variant_id: vid,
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
    Some((constituents, variant_ids, end_m))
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
        refined_role,
        clause_relation_kind,
        ..
    } = &rule.matcher
    else {
        return None;
    };

    let (constituents, variant_ids, end_m) = match_skeleton_slots(ctx, skeleton, start_m)?;
    let actual_start_m = *constituents.first()?.morpheme_indices.first()?;
    let skel_morphemes: Vec<usize> = constituents
        .iter()
        .flat_map(|c| c.morpheme_indices.iter().copied())
        .collect();
    if skel_morphemes.iter().any(|m| claimed_morphemes.contains(m)) {
        return None;
    }

    let skel_char_range = [
        ctx.morphemes[actual_start_m].char_range[0],
        ctx.morphemes[end_m].char_range[1],
    ];
    let skel_surface = ctx.slice(skel_char_range);
    let mut evidence = Vec::new();
    evidence.push(format!("pass:{}", rule.pass.short_label()));

    // 检查是否命中 fixed_group 快速路径
    if let Some(ti) = ctx.phrase.token_identities.get(actual_start_m) {
        if let Some(fg) = &ti.identity.fixed_group {
            evidence.push(format!("fixed_group:{}", fg.surface));
        }
    }

    // 预查宿主主句特征（用于排他条件与多义分支判定）
    let host_head_b = ctx.host_head_bunsetsu_for_morpheme(end_m);
    let host_is_negative = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
    let host_is_past = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_past(bi));

    // ---------- 负向排除检查（前置） ----------
    for ex in exclusions {
        if ex == "require_clause_initial" {
            let is_init = actual_start_m == 0
                || ctx.is_punct_or_comma(actual_start_m - 1)
                || ctx.ud_pos(actual_start_m - 1) == Some(UdPos::Cconj);
            if !is_init {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "非句首或分句首位置（require_clause_initial 拦截）".into(),
                });
                return None;
            }
            evidence.push("position:clause_initial".into());
        } else if ex == "require_non_clause_initial" {
            let is_init = actual_start_m == 0
                || ctx.is_punct_or_comma(actual_start_m - 1)
                || ctx.ud_pos(actual_start_m - 1) == Some(UdPos::Cconj);
            if is_init {
                return None;
            }
        } else if ex == "require_sentence_final" {
            let next_m = end_m + 1;
            let is_final = if next_m >= ctx.morphemes.len() || ctx.is_hard_punct(next_m) {
                true
            } else {
                let is_fp = matches!(
                    ctx.morphemes[next_m].surface.as_str(),
                    "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな"
                ) && ctx.pos_major(next_m) == "助詞";
                is_fp && (next_m + 1 >= ctx.morphemes.len() || ctx.is_hard_punct(next_m + 1))
            };
            if !is_final {
                return None;
            }
        } else if ex == "require_host_clause_negative" {
            if !host_is_negative {
                return None;
            }
        } else if ex == "require_host_clause_past" {
            if !host_is_past {
                return None;
            }
        } else if ex == "exclude_preceded_by_case_ni" {
            if actual_start_m > 0 && ctx.morphemes[actual_start_m - 1].surface == "に" {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason: "前接格助词「に」（应属 G1 复合格助词而非 G6 句首接续词）".into(),
                });
                return None;
            }
        } else if let Some(list_str) = ex.strip_prefix("exclude_preceded_by_surfaces:") {
            if actual_start_m > 0 {
                let prev_s = ctx.morphemes[actual_start_m - 1].surface.as_str();
                if list_str.split(',').any(|x| x == prev_s) {
                    return None;
                }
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
                                rule_id: rule.id.clone(),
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
                        rule_id: rule.id.clone(),
                        pass: rule.pass,
                        outcome: "excluded".into(),
                        char_range: skel_char_range,
                        surface: skel_surface,
                        reason: format!("后接「{next_s}」，排除本接续形（归属其他谓语构式）"),
                    });
                    return None;
                }
            }
        } else if let Some(list_str) = ex.strip_prefix("exclude_followed_by_particle:") {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len() && ctx.pos_major(next_m) == "助詞" {
                let next_s = ctx.morphemes[next_m].surface.as_str();
                if list_str.split(',').any(|x| x == next_s) {
                    return None;
                }
            }
        } else if ex == "exclude_followed_by_speech_verb" {
            for probe in (end_m + 1)..=(end_m + 2).min(ctx.morphemes.len().saturating_sub(1)) {
                if ctx.is_punct_or_comma(probe) {
                    break;
                }
                let lem = ctx.primary_lemma(probe);
                if matches!(
                    lem.as_str(),
                    "言う" | "いう" | "思う" | "聞く" | "話す" | "考える" | "感じる" | "伝える" | "頼む" | "命じる" | "指示" | "書く" | "呼ぶ" | "決める"
                ) {
                    return None;
                }
            }
        } else if ex == "exclude_followed_by_perception_verb" {
            for probe in (end_m + 1)..=(end_m + 2).min(ctx.morphemes.len().saturating_sub(1)) {
                if ctx.is_punct_or_comma(probe) {
                    break;
                }
                let lem = ctx.primary_lemma(probe);
                if matches!(
                    lem.as_str(),
                    "見える" | "みえる" | "感じる" | "かんじる" | "思える" | "おもえる" | "聞こえる" | "きこえる" | "映る" | "響く"
                ) {
                    return None;
                }
            }
        } else if ex == "exclude_if_followed_by_noun" {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len()
                && ctx.ud_pos(next_m).is_some_and(|p| p.is_nominal())
            {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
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
                    rule_id: rule.id.clone(),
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
    let mut antecedent_is_te_iru = false;
    let mut antecedent_is_non_volitional = false;
    let mut full_start = skel_char_range[0];
    let mut full_end = skel_char_range[1];

    if let Some(ant_spec) = antecedent {
        if actual_start_m == 0 {
            return None;
        }
        // 优先检测成对引号域前接（「…」という / 「…」って / 「…」というわけだ）
        let prev_m = actual_start_m - 1;
        let quote_ant = if matches!(ctx.morphemes[prev_m].surface.as_str(), "」" | "』")
            && ant_spec.accept.iter().any(|a| a == "quoted_span")
        {
            ctx.quote_scope_ending_at(ctx.morphemes[prev_m].char_range[1])
        } else {
            None
        };

        if let Some(qs) = quote_ant {
            let ant_range = qs.char_range;
            let ant_indices: Vec<usize> = (0..ctx.morphemes.len())
                .filter(|&i| {
                    ctx.morphemes[i].char_range[0] >= ant_range[0]
                        && ctx.morphemes[i].char_range[1] <= ant_range[1]
                })
                .collect();
            evidence.push(format!("adjacent_quote_scope:{}", qs.id));
            evidence.push("antecedent_kind:quoted_span".into());
            full_start = full_start.min(ant_range[0]);
            matched_antecedent_kind = Some("quoted_span".into());
            antecedent_head_m = ant_indices.last().copied();
            slots.push(BoundSlot {
                name: "antecedent".into(),
                role: "argument".into(),
                surface: ctx.slice(ant_range),
                char_range: ant_range,
                morpheme_indices: ant_indices,
                grammatical_form: Some("引号引语".into()),
            });
        } else {
            // 识别并回退跳过前接连体桥（の / な / である / だ）
            let mut head_m = prev_m;
            let mut linking_bridge: Option<&'static str> = None;
            let allow_no = ant_spec.linking_bridges.is_empty()
                || ant_spec.linking_bridges.iter().any(|b| b == "no");
            let allow_na = ant_spec.linking_bridges.iter().any(|b| b == "na")
                || ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "adj_na_attributive" || a == "clause" || a == "predicate_any");
            let allow_dearu = ant_spec.linking_bridges.iter().any(|b| b == "dearu")
                || ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "copula_dearu" || a == "clause" || a == "predicate_any");
            let allow_da = ant_spec.linking_bridges.iter().any(|b| b == "da");

            if allow_dearu
                && head_m >= 2
                && ctx.morphemes[head_m].surface == "ある"
                && ctx.morphemes[head_m - 1].surface == "で"
            {
                linking_bridge = Some("dearu");
                head_m -= 2;
            } else if allow_no
                && ctx.morphemes[head_m].surface == "の"
                && ctx.pos_major(head_m) == "助詞"
                && head_m > 0
                && ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "nominal" || a == "nominal_no" || a == "sahen_nominal_no")
            {
                linking_bridge = Some("no");
                head_m -= 1;
            } else if allow_na
                && ctx.morphemes[head_m].surface == "な"
                && matches!(ctx.pos_major(head_m), "助動詞" | "助詞")
                && head_m > 0
                && matches!(ctx.pos_major(head_m - 1), "形状詞" | "名詞" | "代名詞")
            {
                linking_bridge = Some("na");
                head_m -= 1;
            } else if allow_da
                && ctx.morphemes[head_m].surface == "だ"
                && ctx.pos_major(head_m) == "助動詞"
                && head_m > 0
            {
                linking_bridge = Some("da");
                head_m -= 1;
            }

            if ctx.is_punct_or_comma(head_m) {
                return None;
            }
            if !ctx.same_quote_scope(head_m, actual_start_m) {
                return None;
            }

            // 检查排除前接词性/词元（如 5人以上 -> NUM）
            for ex in exclusions {
                if let Some(pos_list) = ex.strip_prefix("exclude_antecedent_pos:") {
                    let ant_b = ctx.morpheme_to_bunsetsu[head_m];
                    let has_excluded = pos_list.split(',').any(|tag| {
                        let target_pos = UdPos::from_str_tag(tag);
                        if target_pos.is_some() && ctx.ud_pos(head_m) == target_pos {
                            return true;
                        }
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
                            rule_id: rule.id.clone(),
                            pass: rule.pass,
                            outcome: "excluded".into(),
                            char_range: skel_char_range,
                            surface: skel_surface,
                            reason: format!("前接成分命中排除词性（{ex}），如数量基准非接续构式"),
                        });
                        return None;
                    }
                } else if let Some(lem_list) = ex.strip_prefix("exclude_antecedent_lemmas:") {
                    let cands = ctx.lemma_candidates(head_m);
                    if lem_list.split(',').any(|l| cands.iter().any(|c| c == l)) {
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
            let kind_hit = classify_antecedent_kind(ctx, head_m, linking_bridge, &ant_spec.accept);
            let Some(matched_kind) = kind_hit else {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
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
                    .filter(|&m| m < actual_start_m)
                    .collect()
            } else {
                vec![head_m]
            };
            let Some(dep_ev) = ctx.check_dep_class(&ant_check_ms, &skel_morphemes, dep_class) else {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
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
                ctx.expand_antecedent_slot(head_m, actual_start_m, expand);
            if let Some(bi) = ctx.morpheme_to_bunsetsu[head_m] {
                antecedent_is_negative = ctx.bunsetsu_has_l4_operator(bi, "negative");
                antecedent_is_past = ctx.bunsetsu_has_past(bi);
                antecedent_is_te_iru = ctx.bunsetsu_has_te_iru(bi);
            }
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
    }

    // ---------- 绑定后项槽（consequent：支持 G5 体言修饰与 G2 宿主主句绑定） ----------
    if let Some(cons_spec) = consequent {
        let wants_host_clause = cons_spec.accept.iter().any(|a| a == "host_clause");
        let wants_speech = cons_spec.accept.iter().any(|a| a == "predicate_speech");
        let wants_perception = cons_spec.accept.iter().any(|a| a == "predicate_perception");
        if wants_host_clause || wants_speech || wants_perception {
            let mut matched_pred_ms: Vec<usize> = Vec::new();
            if let Some(hb_idx) = host_head_b {
                let hb = &ctx.phrase.bunsetsu[hb_idx];
                matched_pred_ms = hb
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m > end_m && !ctx.is_punct_or_comma(m))
                    .collect();
            }
            // 在缺乏独立主句文节或仅需局部接续检验时，兼容探测骨架后紧邻谓语词素
            if matched_pred_ms.is_empty() && (wants_speech || wants_perception) {
                for probe in (end_m + 1)..=(end_m + 3).min(ctx.morphemes.len().saturating_sub(1)) {
                    if ctx.is_punct_or_comma(probe) {
                        continue;
                    }
                    if matches!(ctx.pos_major(probe), "動詞" | "形容詞")
                        || ctx.ud_pos(probe).is_some_and(|p| matches!(p, UdPos::Verb | UdPos::Adj))
                    {
                        matched_pred_ms.push(probe);
                        break;
                    }
                }
            }
            let pred_ok = if wants_speech || wants_perception {
                let matches_pred_class = |m: usize| {
                    let lem = ctx.primary_lemma(m);
                    let surf = ctx.morphemes[m].surface.as_str();
                    let in_speech = matches!(
                        lem.as_str(),
                        "言う" | "いう" | "伝える" | "頼む" | "願う" | "命じる" | "指示" | "忠告" | "注意" | "勧める" | "促す" | "祈る" | "話す" | "書く" | "求める"
                    ) || matches!(surf, "言っ" | "言い" | "伝え" | "頼ん" | "頼み");
                    let in_perception = matches!(
                        lem.as_str(),
                        "見える" | "みえる" | "感じる" | "かんじる" | "思える" | "おもえる" | "聞こえる" | "きこえる" | "映る" | "響く"
                    );
                    (wants_speech && in_speech) || (wants_perception && in_perception)
                };
                let direct_probe_hit = ((end_m + 1)..=(end_m + 3).min(ctx.morphemes.len().saturating_sub(1)))
                    .take_while(|&m| !ctx.is_punct_or_comma(m))
                    .any(matches_pred_class);
                direct_probe_hit || matched_pred_ms.iter().copied().any(matches_pred_class)
            } else {
                true
            };
            if !matched_pred_ms.is_empty() && pred_ok {
                let cons_range = [
                    ctx.morphemes[*matched_pred_ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*matched_pred_ms.last().unwrap()].char_range[1],
                ];
                slots.push(BoundSlot {
                    name: "consequent".into(),
                    role: if wants_speech {
                        "predicate_speech".into()
                    } else if wants_perception {
                        "predicate_perception".into()
                    } else {
                        "host_clause".into()
                    },
                    surface: ctx.slice(cons_range),
                    char_range: cons_range,
                    morpheme_indices: matched_pred_ms,
                    grammatical_form: Some("主句谓语".into()),
                });
            } else if !cons_spec.optional {
                return None;
            }
        } else {
            let next_m = end_m + 1;
            if next_m >= ctx.morphemes.len() || ctx.is_punct_or_comma(next_m) {
                if !cons_spec.optional {
                    return None;
                }
            } else {
                // 允许中间跳过 1 个定语修饰词（如「開発という新しい試み」中「新しい」修饰「試み」）
                let mut target_m = next_m;
                if ctx.ud_pos(target_m).is_some_and(|p| matches!(p, UdPos::Adj | UdPos::Det))
                    && target_m + 1 < ctx.morphemes.len()
                    && ctx.ud_pos(target_m + 1).is_some_and(|p| p.is_nominal())
                {
                    target_m += 1;
                }
                let is_nom = ctx.ud_pos(target_m).is_some_and(|p| p.is_nominal())
                    || ctx.morpheme_to_bunsetsu[target_m].is_some_and(|bi| {
                        ctx.phrase.bunsetsu[bi].head_identity.ud_pos.is_nominal()
                            || ctx.bunsetsu_has_l4_operator(bi, "nominalization")
                    });
                if !is_nom {
                    if !cons_spec.optional {
                        return None;
                    }
                } else {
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
            }
        }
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
                label: refined_role.clone().unwrap_or_else(|| "复合谓语".into()),
            })
        } else {
            None
        }
    } else {
        None
    };

    // ---------- 判定接续分支与多义分支（静态词条交由前端按 entry_id 合成） ----------
    let actual_surface = if let Some(ti) = &tail_inflection {
        ctx.slice([skel_char_range[0], ti.char_range[1]])
    } else {
        skel_surface.clone()
    };

    let branch_eval = evaluate_branch_rules(
        &rule.branch_rules,
        &variant_ids,
        matched_antecedent_kind.as_deref(),
        antecedent_is_negative,
        antecedent_is_past,
        antecedent_is_te_iru,
        antecedent_is_non_volitional,
        host_is_past,
        host_is_negative,
    );

    let occ_id = format!("const:{}:{}:{}", rule.id, skel_char_range[0], skel_char_range[1]);
    let mut all_ms: BTreeSet<usize> = skel_morphemes.iter().copied().collect();
    if let Some(ti) = &tail_inflection {
        all_ms.extend(ti.morpheme_indices.iter().copied());
    }
    diagnostics.push(ConstructionDiagnostic {
        rule_id: rule.id.clone(),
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
            rule_id: rule.id.clone(),
            entry_id: rule.entry_id.clone(),
            pass: rule.pass,
            category: rule.category,
            status: branch_eval.status,
            actual_surface,
            skeleton_ranges: vec![skel_char_range],
            full_span_range: [full_start, full_end],
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_ids,
            tail_inflection,
            matched_connection_id: branch_eval.matched_connection_id,
            resolved_sense_id: branch_eval.resolved_sense_id,
            candidate_sense_ids: branch_eval.candidate_sense_ids,
            related_occurrence_ids: Vec::new(),
            supersedes_occurrence_ids: Vec::new(),
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids,
            clause_folding_hint,
            refined_role: refined_role.clone(),
            clause_relation_kind: *clause_relation_kind,
            evidence,
        },
    })
}

fn classify_antecedent_kind(
    ctx: &EvalContext,
    head_m: usize,
    linking_bridge: Option<&str>,
    accept: &[String],
) -> Option<String> {
    let ud_pos = ctx.ud_pos(head_m);
    let b_idx = ctx.morpheme_to_bunsetsu[head_m];
    let cform = ctx.unidic_cform(head_m);
    let had_linking_no = linking_bridge == Some("no");
    let had_linking_na = linking_bridge == Some("na");
    let had_linking_dearu = linking_bridge == Some("dearu");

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
    let is_adj_i = ctx.pos_major(head_m) == "形容詞"
        || (ud_pos == Some(UdPos::Adj) && ctx.pos_major(head_m) != "形状詞");
    let is_pred_head = b_idx.is_some_and(|bi| ctx.phrase.bunsetsu[bi].is_predicate)
        || ud_pos.is_some_and(|p| p.is_inflectable_predicate())
        || matches!(ctx.pos_major(head_m), "動詞" | "形容詞" | "助動詞" | "形状詞");
    let is_te_iru = b_idx.is_some_and(|bi| ctx.bunsetsu_has_te_iru(bi));
    let is_te = matches!(ctx.morphemes[head_m].surface.as_str(), "て" | "で")
        && matches!(ctx.pos_major(head_m), "助詞" | "助動詞")
        || ctx.has_l4_operator(head_m, "te_connection")
        || ctx.has_l4_operator(head_m, "te_form")
        || ctx.has_l4_operator(head_m, "de_form");
    let is_tara = ctx.has_l4_operator(head_m, "tara_condition")
        || matches!(ctx.morphemes[head_m].surface.as_str(), "たら" | "だら");
    let is_ba = ctx.has_l4_operator(head_m, "ba_connection")
        || (ctx.morphemes[head_m].surface == "ば" && ctx.pos_major(head_m) == "助詞");
    let is_past = b_idx.is_some_and(|bi| ctx.bunsetsu_has_past(bi))
        || (matches!(ctx.morphemes[head_m].surface.as_str(), "た" | "だ")
            && ctx.pos_major(head_m) == "助動詞");
    let is_negative = b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
    let is_polite = b_idx.is_some_and(|bi| ctx.bunsetsu_has_polite(bi));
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
    let is_verb_dict = (ctx.pos_major(head_m) == "動詞" || ud_pos == Some(UdPos::Verb))
        && !is_past
        && !is_negative
        && !is_te
        && !is_te_iru
        && !is_volitional
        && !is_irrealis
        && (cform.starts_with("終止形") || cform.starts_with("連体形") || cform.is_empty());

    for acc in accept {
        match acc.as_str() {
            "verb_volitional" if is_volitional => return Some("verb_volitional".into()),
            "verb_irrealis" if is_irrealis => return Some("verb_irrealis".into()),
            "verb_continuative" if is_continuative && is_pred_head => {
                return Some("verb_continuative".into());
            }
            "verb_te_iru" if is_te_iru && !is_past => return Some("verb_te_iru".into()),
            "verb_te" if is_te => return Some("verb_te".into()),
            "verb_tara" if is_tara => return Some("verb_tara".into()),
            "verb_conditional_ba" if is_ba => return Some("verb_conditional_ba".into()),
            "verb_past" if is_past && is_pred_head => return Some("verb_past".into()),
            "verb_negative" if is_negative && is_pred_head => return Some("verb_negative".into()),
            "verb_dict" if is_verb_dict => return Some("verb_dict".into()),
            "adj_i" if is_adj_i && !had_linking_no => return Some("adj_i".into()),
            "adj_na_attributive" if had_linking_na => return Some("adj_na_attributive".into()),
            "copula_dearu" if had_linking_dearu => return Some("copula_dearu".into()),
            "sahen_nominal_no" if had_linking_no && is_sahen_noun => {
                return Some("sahen_nominal_no".into());
            }
            "nominal_no" if had_linking_no && is_nominal_head => return Some("nominal_no".into()),
            "clause_past" if is_pred_head && is_past && !had_linking_no => {
                return Some("clause_past".into());
            }
            "clause_negative" if is_pred_head && is_negative && !had_linking_no => {
                return Some("clause_negative".into());
            }
            "clause_plain" if (is_pred_head || had_linking_na || had_linking_dearu) && !had_linking_no && !is_polite => {
                return Some("clause_plain".into());
            }
            "clause" if (is_pred_head || had_linking_na || had_linking_dearu) && !had_linking_no => {
                return Some("clause".into());
            }
            "predicate_any" if is_pred_head || had_linking_na || had_linking_dearu || linking_bridge == Some("da") => {
                return Some("predicate_any".into());
            }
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
            refined_role,
            clause_relation_kind,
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

            // 沿 L7 文节依存或 GiNZA UD 边定位目标谓语文节；无 GiNZA 时检查同文节内部或向右 4 文节窗口
            let target_b_idx = arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| ctx.bunsetsu_by_id.get(id).copied())
                .or_else(|| {
                    if ctx.alignment.has_ginza {
                        return None;
                    }
                    // 同文节内部（如「比べ物にならない」在纯 UniDic 模式下合为同一文节）
                    if arg_b.morpheme_indices.iter().any(|&m| {
                        m > arg_m && {
                            let cands = ctx.lemma_candidates(m);
                            pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                        }
                    }) {
                        return Some(arg_b_idx);
                    }
                    let hi = (arg_b_idx + 5).min(ctx.phrase.bunsetsu.len());
                    for cand_bi in (arg_b_idx + 1)..hi {
                        let cb = &ctx.phrase.bunsetsu[cand_bi];
                        let Some(&cm) = cb.morpheme_indices.first() else {
                            continue;
                        };
                        if !ctx.same_quote_scope(arg_m, cm) || !ctx.same_logical_sentence(arg_m, cm) {
                            break;
                        }
                        let matched_pred = cb.morpheme_indices.iter().any(|&m| {
                            let cands = ctx.lemma_candidates(m);
                            pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                        });
                        if matched_pred {
                            return Some(cand_bi);
                        }
                    }
                    None
                });
            let Some(pred_b_idx) = target_b_idx else {
                continue;
            };
            let pred_b = &ctx.phrase.bunsetsu[pred_b_idx];
            let pred_match_m = pred_b.morpheme_indices.iter().copied().find(|&m| {
                (pred_b_idx != arg_b_idx || m > arg_m) && {
                    let cands = ctx.lemma_candidates(m);
                    pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                }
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
                .filter(|&m| m >= arg_m && (pred_b_idx != arg_b_idx || m < pred_m) && !ctx.is_punct_or_comma(m))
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
                    variant_id: None,
                },
                ConstituentElement {
                    slot_name: "pred".into(),
                    role: "core".into(),
                    label: "搭配谓语".into(),
                    surface: pred_surf.clone(),
                    lemma: ctx.primary_lemma(pred_m),
                    char_range: pred_range,
                    morpheme_indices: pred_ms.clone(),
                    variant_id: None,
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

            let branch_eval = evaluate_branch_rules(
                &rule.branch_rules,
                &[],
                None,
                is_neg,
                ctx.bunsetsu_has_past(pred_b_idx),
                false,
                false,
                false,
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
                rule_id: rule.id.clone(),
                pass: rule.pass,
                outcome: "matched".into(),
                char_range: full_span_range,
                surface: actual_surface.clone(),
                reason: evidence.join(" | "),
            });

            results.push(RawCandidate {
                priority: rule.priority,
                occurrence: ConstructionOccurrence {
                    id: format!("const:{}:{}:{}", rule.id, arg_range[0], pred_range[1]),
                    rule_id: rule.id.clone(),
                    entry_id: rule.entry_id.clone(),
                    pass: rule.pass,
                    category: rule.category,
                    status: branch_eval.status,
                    actual_surface,
                    skeleton_ranges,
                    full_span_range,
                    morpheme_indices: all_ms.into_iter().collect(),
                    constituents,
                    slots,
                    variant_ids: Vec::new(),
                    tail_inflection,
                    matched_connection_id: branch_eval.matched_connection_id,
                    resolved_sense_id: branch_eval.resolved_sense_id,
                    candidate_sense_ids: branch_eval.candidate_sense_ids,
                    related_occurrence_ids: Vec::new(),
                    supersedes_occurrence_ids: Vec::new(),
                    superseded_by_occurrence_id: None,
                    shadowed_l4_operator_ids: Vec::new(),
                    clause_folding_hint: None,
                    refined_role: Some(
                        refined_role
                            .clone()
                            .unwrap_or_else(|| "惯用搭配".into()),
                    ),
                    clause_relation_kind: *clause_relation_kind,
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
            head,
            tail,
            relation,
            supersedes,
            ..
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
                        .or_else(|| {
                            if ctx.alignment.has_ginza {
                                return None;
                            }
                            let hi = (arg_b_idx + 5).min(ctx.phrase.bunsetsu.len());
                            for cand_bi in (arg_b_idx + 1)..hi {
                                let cb = &ctx.phrase.bunsetsu[cand_bi];
                                let Some(&cm) = cb.morpheme_indices.first() else {
                                    continue;
                                };
                                if !ctx.same_quote_scope(m_idx, cm)
                                    || !ctx.same_logical_sentence(m_idx, cm)
                                {
                                    break;
                                }
                                if cb.is_predicate
                                    && tail_l4_operators
                                        .iter()
                                        .any(|op| ctx.bunsetsu_has_l4_operator(cand_bi, op))
                                {
                                    return Some(cand_bi);
                                }
                            }
                            None
                        })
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
                // 如 にせよ〜にせよ，或异类构式对（当 tail_rule_ids 与 head_rule_ids 不同时）
                let same_pool = tail_rule_ids.is_empty() || tail_rule_ids == head_rule_ids;
                let head_occs: Vec<&ConstructionOccurrence> = prior_occurrences
                    .iter()
                    .filter(|o| head_rule_ids.contains(&o.rule_id))
                    .collect();
                let tail_occs: Vec<&ConstructionOccurrence> = if same_pool {
                    head_occs.clone()
                } else {
                    prior_occurrences
                        .iter()
                        .filter(|o| tail_rule_ids.contains(&o.rule_id))
                        .collect()
                };
                let mut used_head: HashSet<String> = HashSet::new();
                let mut used_tail: HashSet<String> = HashSet::new();
                for a in &head_occs {
                    if used_head.contains(&a.id) {
                        continue;
                    }
                    let Some(&am) = a.morpheme_indices.first() else {
                        continue;
                    };
                    for b in &tail_occs {
                        if a.id == b.id
                            || used_tail.contains(&b.id)
                            || b.skeleton_ranges[0][0] <= a.skeleton_ranges[0][0]
                        {
                            continue;
                        }
                        let Some(&bm) = b.morpheme_indices.first() else {
                            continue;
                        };
                        if ctx.clause_hops(am, bm).is_some_and(|h| h <= *max_clause_hops) {
                            let mut supersedes = Vec::new();
                            if *supersedes_both {
                                supersedes.push(a.id.clone());
                                supersedes.push(b.id.clone());
                            } else {
                                if *supersedes_head {
                                    supersedes.push(a.id.clone());
                                }
                                if *supersedes_tail {
                                    supersedes.push(b.id.clone());
                                }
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
                            used_head.insert(a.id.clone());
                            used_tail.insert(b.id.clone());
                            if same_pool {
                                used_head.insert(b.id.clone());
                            }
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
            "bi_anchor" => {
                if let (Some(h_spec), Some(t_spec)) = (head, tail) {
                    let rel = relation.clone().unwrap_or_default();
                    let sup = supersedes.as_deref().unwrap_or("none");
                    let cands = run_bi_anchor_rule(
                        ctx,
                        rule,
                        prior_occurrences,
                        h_spec,
                        t_spec,
                        &rel,
                        sup,
                        diagnostics,
                    );
                    results.extend(cands);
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
        if !b.is_predicate || b.char_range[0] < ctx.morphemes[adv_m].char_range[1] {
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
            variant_id: None,
        },
        ConstituentElement {
            slot_name: "tail".into(),
            role: "core".into(),
            label: "呼应后项".into(),
            surface: tail_surf.clone(),
            lemma: tail_ms.first().map(|&m| ctx.primary_lemma(m)).unwrap_or_default(),
            char_range: tail_range,
            morpheme_indices: tail_ms.to_vec(),
            variant_id: None,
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

    let branch_eval = evaluate_branch_rules(
        &rule.branch_rules,
        &[],
        None,
        false,
        false,
        false,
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
        rule_id: rule.id.clone(),
        pass: rule.pass,
        outcome: "matched".into(),
        char_range: full_span_range,
        surface: actual_surface.clone(),
        reason: evidence.join(" | "),
    });

    let (corr_refined_role, corr_cr_kind) = match &rule.matcher {
        MatcherSpec::Correlative {
            refined_role,
            clause_relation_kind,
            ..
        } => (
            refined_role.clone().unwrap_or_else(|| "呼应框架".into()),
            *clause_relation_kind,
        ),
        _ => ("呼应框架".into(), None),
    };

    RawCandidate {
        priority: rule.priority,
        occurrence: ConstructionOccurrence {
            id: format!("const:{}:{}:{}", rule.id, head_range[0], tail_range[1]),
            rule_id: rule.id.clone(),
            entry_id: rule.entry_id.clone(),
            pass: rule.pass,
            category: rule.category,
            status: branch_eval.status,
            actual_surface,
            skeleton_ranges: vec![head_range, tail_range],
            full_span_range,
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_ids: Vec::new(),
            tail_inflection: None,
            matched_connection_id: branch_eval.matched_connection_id,
            resolved_sense_id: branch_eval.resolved_sense_id,
            candidate_sense_ids: branch_eval.candidate_sense_ids,
            related_occurrence_ids: related_ids,
            supersedes_occurrence_ids: supersedes_ids,
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: Vec::new(),
            clause_folding_hint: None,
            refined_role: Some(corr_refined_role),
            clause_relation_kind: corr_cr_kind,
            evidence,
        },
    }
}

struct BiAnchorHit {
    char_range: [usize; 2],
    morpheme_indices: Vec<usize>,
    anchor_m: usize,
    core_lemma: Option<String>,
    occurrence_id: Option<String>,
}

fn check_endpoint_polarity_tense(
    ctx: &EvalContext,
    anchor_m: usize,
    spec: &BiAnchorEndpointSpec,
) -> bool {
    let b_idx = ctx.morpheme_to_bunsetsu[anchor_m];
    if let Some(pol) = spec.polarity.as_deref() {
        let is_neg = b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
        match pol {
            "negative" if !is_neg => return false,
            "positive" if is_neg => return false,
            _ => {}
        }
    }
    if let Some(tense) = spec.tense.as_deref() {
        let is_past = b_idx.is_some_and(|bi| ctx.bunsetsu_has_past(bi));
        match tense {
            "past" if !is_past => return false,
            "nonpast" if is_past => return false,
            _ => {}
        }
    }
    true
}

fn expand_endpoint_span(
    ctx: &EvalContext,
    raw_ms: Vec<usize>,
    expand_bunsetsu: bool,
) -> ([usize; 2], Vec<usize>, Option<String>) {
    let anchor_m = *raw_ms.first().unwrap_or(&0);
    let core_lemma = ctx.morpheme_to_bunsetsu[anchor_m]
        .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
        .map(|hm| ctx.primary_lemma(hm))
        .or_else(|| Some(ctx.primary_lemma(anchor_m)));
    if expand_bunsetsu {
        if let Some(bi) = ctx.morpheme_to_bunsetsu[anchor_m] {
            let ms: Vec<usize> = ctx.phrase.bunsetsu[bi]
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| !ctx.is_punct_or_comma(m))
                .collect();
            if !ms.is_empty() {
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                return (r, ms, core_lemma);
            }
        }
    }
    let r = [
        ctx.morphemes[*raw_ms.first().unwrap()].char_range[0],
        ctx.morphemes[*raw_ms.last().unwrap()].char_range[1],
    ];
    (r, raw_ms, core_lemma)
}

fn collect_bi_anchor_hits(
    ctx: &EvalContext,
    prior_occurrences: &[ConstructionOccurrence],
    spec: &BiAnchorEndpointSpec,
) -> Vec<BiAnchorHit> {
    let mut hits = Vec::new();
    match spec.anchor_kind.as_str() {
        "construction" => {
            for occ in prior_occurrences {
                if !spec.rule_ids.is_empty() && !spec.rule_ids.contains(&occ.rule_id) {
                    continue;
                }
                let Some(&anchor_m) = occ.morpheme_indices.first() else {
                    continue;
                };
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let char_range = occ.skeleton_ranges[0];
                let core_lemma = ctx.morpheme_to_bunsetsu[anchor_m]
                    .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
                    .map(|hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range,
                    morpheme_indices: occ.morpheme_indices.clone(),
                    anchor_m,
                    core_lemma,
                    occurrence_id: Some(occ.id.clone()),
                });
            }
        }
        "l4_operator" => {
            for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
                let matched_op = spec
                    .l4_operators
                    .iter()
                    .any(|op| ctx.bunsetsu_has_l4_operator(bi, op));
                if !matched_op {
                    continue;
                }
                let ms: Vec<usize> = b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| !ctx.is_punct_or_comma(m))
                    .collect();
                if ms.is_empty() {
                    continue;
                }
                let anchor_m = *ms.first().unwrap();
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                let core_lemma = b
                    .head_morpheme_indices
                    .first()
                    .map(|&hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "lemma" => {
            for m_idx in 0..ctx.morphemes.len() {
                if !spec.pos_major.is_empty()
                    && !spec.pos_major.iter().any(|p| p == ctx.pos_major(m_idx))
                {
                    continue;
                }
                let cands = ctx.lemma_candidates(m_idx);
                let ok_lem = !spec.lemmas.is_empty()
                    && spec.lemmas.iter().any(|l| cands.iter().any(|c| c == l));
                let ok_surf = !spec.surfaces.is_empty()
                    && spec.surfaces.iter().any(|s| s == &ctx.morphemes[m_idx].surface);
                if !ok_lem && !ok_surf {
                    continue;
                }
                if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                    continue;
                }
                let (r, ms, core_lemma) =
                    expand_endpoint_span(ctx, vec![m_idx], spec.expand_bunsetsu);
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m: m_idx,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "particle" => {
            for m_idx in 0..ctx.morphemes.len() {
                if ctx.pos_major(m_idx) != "助詞" {
                    continue;
                }
                if !spec
                    .particles
                    .iter()
                    .any(|p| p == &ctx.morphemes[m_idx].surface)
                {
                    continue;
                }
                if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                    continue;
                }
                let (r, ms, core_lemma) =
                    expand_endpoint_span(ctx, vec![m_idx], spec.expand_bunsetsu);
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m: m_idx,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "sequence" => {
            for m_idx in 0..ctx.morphemes.len() {
                for seq in &spec.sequences {
                    if seq.is_empty() || m_idx + seq.len() > ctx.morphemes.len() {
                        continue;
                    }
                    let matched = seq
                        .iter()
                        .enumerate()
                        .all(|(off, s)| &ctx.morphemes[m_idx + off].surface == s);
                    if !matched {
                        continue;
                    }
                    if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                        continue;
                    }
                    let raw_ms: Vec<usize> = (m_idx..m_idx + seq.len()).collect();
                    let (r, ms, core_lemma) =
                        expand_endpoint_span(ctx, raw_ms, spec.expand_bunsetsu);
                    hits.push(BiAnchorHit {
                        char_range: r,
                        morpheme_indices: ms,
                        anchor_m: m_idx,
                        core_lemma,
                        occurrence_id: None,
                    });
                    break;
                }
            }
        }
        "predicate_feature" => {
            for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
                if !b.is_predicate {
                    continue;
                }
                let ms: Vec<usize> = b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| !ctx.is_punct_or_comma(m))
                    .collect();
                if ms.is_empty() {
                    continue;
                }
                let anchor_m = *ms.first().unwrap();
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let op_ok = spec.l4_operators.is_empty()
                    || spec
                        .l4_operators
                        .iter()
                        .any(|op| ctx.bunsetsu_has_l4_operator(bi, op));
                if !op_ok {
                    continue;
                }
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                let core_lemma = b
                    .head_morpheme_indices
                    .first()
                    .map(|&hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        _ => {}
    }
    hits
}

#[allow(clippy::too_many_arguments)]
fn run_bi_anchor_rule(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    prior_occurrences: &[ConstructionOccurrence],
    head_spec: &BiAnchorEndpointSpec,
    tail_spec: &BiAnchorEndpointSpec,
    rel: &BiAnchorRelationSpec,
    supersedes_mode: &str,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let head_hits = collect_bi_anchor_hits(ctx, prior_occurrences, head_spec);
    if head_hits.is_empty() {
        return Vec::new();
    }
    let tail_hits = collect_bi_anchor_hits(ctx, prior_occurrences, tail_spec);
    if tail_hits.is_empty() {
        return Vec::new();
    }

    let topology = rel.clause_topology.as_deref().unwrap_or("any_in_hops");
    let mut results = Vec::new();
    let mut used_head_ranges: HashSet<[usize; 2]> = HashSet::new();

    for h in &head_hits {
        if used_head_ranges.contains(&h.char_range) {
            continue;
        }
        for t in &tail_hits {
            if h.char_range == t.char_range {
                continue;
            }
            if rel.require_head_before_tail && t.char_range[0] < h.char_range[1] {
                continue;
            }
            if let Some(max_d) = rel.max_token_distance {
                if t.anchor_m.saturating_sub(h.anchor_m) > max_d {
                    continue;
                }
            }
            if !ctx.check_clause_topology(h.anchor_m, t.anchor_m, topology, rel.max_clause_hops) {
                continue;
            }
            if rel.require_same_lemma {
                match (&h.core_lemma, &t.core_lemma) {
                    (Some(hl), Some(tl)) if hl == tl && !hl.is_empty() => {}
                    _ => continue,
                }
            }

            let mut related = Vec::new();
            let mut supersedes = Vec::new();
            if let Some(hid) = &h.occurrence_id {
                related.push(hid.clone());
                if matches!(supersedes_mode, "head" | "both") {
                    supersedes.push(hid.clone());
                }
            }
            if let Some(tid) = &t.occurrence_id {
                if !related.contains(tid) {
                    related.push(tid.clone());
                }
                if matches!(supersedes_mode, "tail" | "both") && !supersedes.contains(tid) {
                    supersedes.push(tid.clone());
                }
            }
            let mid_range = if t.char_range[0] > h.char_range[1] {
                Some([h.char_range[1], t.char_range[0]])
            } else {
                None
            };
            let cand = build_correlative_candidate(
                ctx,
                rule,
                h.char_range,
                &h.morpheme_indices,
                t.char_range,
                &t.morpheme_indices,
                mid_range,
                related,
                supersedes,
                vec![
                    format!("pass:{}", rule.pass.short_label()),
                    format!(
                        "bi_anchor({topology}):{} ... {}",
                        ctx.slice(h.char_range),
                        ctx.slice(t.char_range)
                    ),
                ],
                diagnostics,
            );
            results.push(cand);
            used_head_ranges.insert(h.char_range);
            break;
        }
    }
    results
}

/// 构建统一复句逻辑关系层（整合 L9 G2/G4 构式与 L4 基础接续助词的形式化多义细化）。
fn build_clause_relations(
    ctx: &EvalContext,
    occurrences: &[ConstructionOccurrence],
) -> Vec<ClauseRelationRef> {
    let mut relations = Vec::new();
    let mut covered_sub_clauses: HashSet<String> = HashSet::new();

    // 1. 收集所有已命中且未被覆盖的带复句逻辑标签的 L9 构式（G2 / G4）
    for occ in occurrences {
        if occ.superseded_by_occurrence_id.is_some() {
            continue;
        }
        let Some(kind) = occ.clause_relation_kind else {
            continue;
        };
        let sub_clause_id = occ
            .morpheme_indices
            .first()
            .and_then(|&m| ctx.morpheme_to_clause[m])
            .map(|ci| ctx.phrase.clauses[ci].id.clone());
        let host_clause_id = occ
            .morpheme_indices
            .last()
            .and_then(|&m| ctx.host_clause_for_morpheme(m))
            .map(|ci| ctx.phrase.clauses[ci].id.clone());
        let host_range = occ
            .slots
            .iter()
            .find(|s| s.role == "host_clause")
            .map(|s| s.char_range)
            .or_else(|| {
                host_clause_id
                    .as_deref()
                    .and_then(|cid| ctx.clause_by_id.get(cid).copied())
                    .and_then(|ci| ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[ci].head_bunsetsu_id).copied())
                    .map(|bi| ctx.phrase.bunsetsu[bi].char_range)
            });
        let sub_range = occ
            .slots
            .iter()
            .find(|s| s.name == "antecedent")
            .map(|s| s.char_range)
            .or(Some(occ.full_span_range));
        if let Some(scid) = &sub_clause_id {
            covered_sub_clauses.insert(scid.clone());
        }
        let marker_range = occ.skeleton_ranges[0];
        relations.push(ClauseRelationRef {
            id: format!("crel:const:{}", occ.id),
            source: "construction".into(),
            kind,
            role_label: occ
                .refined_role
                .clone()
                .unwrap_or_else(|| kind.zh_label().into()),
            status: occ.status,
            candidate_kinds: Vec::new(),
            sub_clause_id,
            host_clause_id,
            marker_surface: occ.actual_surface.clone(),
            marker_range,
            sub_range,
            host_range,
            occurrence_id: Some(occ.id.clone()),
            evidence: vec![format!("construction:{}", occ.rule_id)],
        });
    }

    // 2. 对未被 L9 覆盖的 L7 状语小句执行 L4 基础接续助词的形式化复句语义细化
    for cl in &ctx.phrase.clauses {
        if cl.kind != ClauseKind::Adverbial || covered_sub_clauses.contains(&cl.id) {
            continue;
        }
        let Some(&head_bi) = ctx.bunsetsu_by_id.get(&cl.head_bunsetsu_id) else {
            continue;
        };
        let hb = &ctx.phrase.bunsetsu[head_bi];
        let host_clause_id = cl.parent_clause_id.clone();
        let host_head_b = host_clause_id
            .as_deref()
            .and_then(|pid| ctx.clause_by_id.get(pid).copied())
            .and_then(|pci| ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[pci].head_bunsetsu_id).copied());
        let host_past = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_past(bi));
        let host_lemma = host_head_b
            .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
            .map(|m| ctx.primary_lemma(m))
            .unwrap_or_default();

        // 检测小句主辞末尾的 L4 接续算子或显式接续助词
        let mut detected: Option<(ClauseRelationKind, &'static str, AnalysisStatus, Vec<ClauseRelationKind>, String, [usize; 2])> = None;

        // 优先检测「ても／でも」让步条件
        let clean_ms: Vec<usize> = hb
            .morpheme_indices
            .iter()
            .copied()
            .filter(|&m| !ctx.is_punct_or_comma(m))
            .collect();
        if clean_ms.len() >= 2 {
            let last = clean_ms[clean_ms.len() - 1];
            let prev = clean_ms[clean_ms.len() - 2];
            if matches!(ctx.morphemes[prev].surface.as_str(), "て" | "で")
                && ctx.morphemes[last].surface == "も"
            {
                let mr = [ctx.morphemes[prev].char_range[0], ctx.morphemes[last].char_range[1]];
                detected = Some((
                    ClauseRelationKind::Concessive,
                    "让步条件",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    ctx.slice(mr),
                    mr,
                ));
            } else if ctx.morphemes[last].surface == "し" && ctx.pos_major(last) == "助詞" {
                let mr = ctx.morphemes[last].char_range;
                detected = Some((
                    ClauseRelationKind::ContrastParallel,
                    "理由并列",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    "し".into(),
                    mr,
                ));
            }
        }

        if detected.is_none() {
            let find_op = |kinds: &[&str]| -> Option<(String, [usize; 2])> {
                for &m in hb.morpheme_indices.iter().rev() {
                    for (op_id, k, _) in &ctx.morpheme_l4_ops[m] {
                        if kinds.iter().any(|tk| tk == k) {
                            let (r, s) = ctx
                                .find_operator_span(op_id)
                                .unwrap_or((ctx.morphemes[m].char_range, ctx.morphemes[m].surface.clone()));
                            return Some((s, r));
                        }
                    }
                }
                None
            };

            if let Some((s, r)) = find_op(&["to_condition", "tara_condition"]) {
                if host_past {
                    detected = Some((
                        ClauseRelationKind::Discovery,
                        "既定发现",
                        AnalysisStatus::Observed,
                        vec![ClauseRelationKind::Conditional],
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::Conditional,
                        "条件接续",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["nagara_connection"]) {
                let has_mo = clean_ms
                    .last()
                    .is_some_and(|&m| ctx.morphemes[m].surface == "も");
                let is_nom_or_adj = hb.head_identity.ud_pos.is_nominal()
                    || hb.head_identity.ud_pos == UdPos::Adj;
                if has_mo || is_nom_or_adj {
                    detected = Some((
                        ClauseRelationKind::Concessive,
                        "逆接让步",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::ProportionalConcomitant,
                        "同时伴随",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["noni_connection"]) {
                let is_purpose_host = matches!(
                    host_lemma.as_str(),
                    "使う" | "用いる" | "役立つ" | "便利" | "必要" | "十分" | "かかる" | "要る" | "適する" | "向く" | "良い" | "いい"
                );
                if is_purpose_host {
                    detected = Some((
                        ClauseRelationKind::Purpose,
                        "用途基准",
                        AnalysisStatus::Observed,
                        vec![ClauseRelationKind::Concessive],
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::Concessive,
                        "逆接落差",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["kara_connection", "node_connection"]) {
                detected = Some((
                    ClauseRelationKind::Causal,
                    "原因理由",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&[
                "ba_connection",
                "nara_condition",
                "tewa_condition",
                "negative_ba",
                "negative_tewa",
                "negative_to",
            ]) {
                detected = Some((
                    ClauseRelationKind::Conditional,
                    "条件接续",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) =
                find_op(&["ga_connection", "kedo_connection", "keredomo_connection"])
            {
                detected = Some((
                    ClauseRelationKind::Concessive,
                    "逆接转折",
                    AnalysisStatus::Candidate,
                    vec![ClauseRelationKind::ContrastParallel],
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&["negative_de", "negative_zuni"]) {
                detected = Some((
                    ClauseRelationKind::MannerState,
                    "否定付带",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&["tsutsu_connection"]) {
                let has_mo = clean_ms
                    .last()
                    .is_some_and(|&m| ctx.morphemes[m].surface == "も");
                let (k, lbl) = if has_mo {
                    (ClauseRelationKind::Concessive, "逆接让步")
                } else {
                    (ClauseRelationKind::ProportionalConcomitant, "伴随持续")
                };
                detected = Some((k, lbl, AnalysisStatus::Observed, Vec::new(), s, r));
            }
        }

        if let Some((kind, role_label, status, candidate_kinds, marker_surface, marker_range)) =
            detected
        {
            let sub_range = cl.text_ranges.first().copied();
            let host_range = host_head_b.map(|bi| ctx.phrase.bunsetsu[bi].char_range);
            relations.push(ClauseRelationRef {
                id: format!("crel:l4:{}:{}:{}", cl.id, marker_range[0], marker_range[1]),
                source: "l4_connective".into(),
                kind,
                role_label: role_label.into(),
                status,
                candidate_kinds,
                sub_clause_id: Some(cl.id.clone()),
                host_clause_id,
                marker_surface,
                marker_range,
                sub_range,
                host_range,
                occurrence_id: None,
                evidence: vec![format!("l4_clause_refinement:{role_label}")],
            });
        }
    }

    relations
}

// ============================================================================
// 九、冲突消解与轻量分支判定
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
                surface: cand.occurrence.actual_surface.clone(),
                reason: "同层骨架区间存在更高优先级构式，已消解".into(),
            });
            continue;
        }
        accepted.push(cand.occurrence);
    }
    accepted
}

struct BranchEvaluation {
    matched_connection_id: Option<String>,
    resolved_sense_id: Option<String>,
    candidate_sense_ids: Vec<String>,
    status: AnalysisStatus,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_branch_rules(
    branch_rules: &BranchRulesSpec,
    variant_ids: &[String],
    matched_antecedent_kind: Option<&str>,
    antecedent_is_negative: bool,
    antecedent_is_past: bool,
    antecedent_is_te_iru: bool,
    antecedent_is_non_volitional: bool,
    host_is_past: bool,
    host_is_negative: bool,
) -> BranchEvaluation {
    // 1. 判定命中的接续分支 ID：变体条件（variant:*）优先级高于通用前接条件
    let mut matched_conn_id: Option<String> = None;
    for cb in &branch_rules.connections {
        if let Some(vreq) = cb.when.strip_prefix("variant:") {
            if variant_ids.iter().any(|v| v == vreq) {
                matched_conn_id = Some(cb.branch_id.clone());
                break;
            }
        }
    }
    if matched_conn_id.is_none() {
        for cb in &branch_rules.connections {
            if cb.when.starts_with("variant:") {
                continue;
            }
            let hit = match cb.when.as_str() {
                "default" => matched_conn_id.is_none(),
                "antecedent_negative" => antecedent_is_negative,
                "antecedent_past" => antecedent_is_past,
                "antecedent_te_iru" => antecedent_is_te_iru,
                "antecedent_quoted" => matched_antecedent_kind == Some("quoted_span"),
                other => matched_antecedent_kind == Some(other),
            };
            if hit {
                matched_conn_id = Some(cb.branch_id.clone());
                break;
            }
        }
    }
    if matched_conn_id.is_none() {
        if let Some(first) = branch_rules.connections.first() {
            matched_conn_id = Some(first.branch_id.clone());
        }
    }

    // 2. 判定语义分支 ID（Observed vs Candidate）
    let mut resolved_sense_id: Option<String> = None;
    let mut candidate_sense_ids: Vec<String> = Vec::new();
    let mut status = AnalysisStatus::Observed;
    if !branch_rules.senses.is_empty() {
        for sb in &branch_rules.senses {
            let cond_hit = if let Some(vreq) = sb.when.strip_prefix("variant:") {
                variant_ids.iter().any(|v| v == vreq)
            } else {
                match sb.when.as_str() {
                    "antecedent_is_clause" => matches!(
                        matched_antecedent_kind,
                        Some("clause" | "clause_past" | "clause_plain" | "clause_negative" | "verb_dict" | "verb_past" | "verb_te_iru")
                    ),
                    "antecedent_quoted" => matched_antecedent_kind == Some("quoted_span"),
                    "antecedent_te_iru" => antecedent_is_te_iru || matched_antecedent_kind == Some("verb_te_iru"),
                    "antecedent_past" => antecedent_is_past || matched_antecedent_kind == Some("verb_past") || matched_antecedent_kind == Some("clause_past"),
                    "antecedent_dict" => matched_antecedent_kind == Some("verb_dict"),
                    "antecedent_negative" => antecedent_is_negative || matched_antecedent_kind == Some("verb_negative") || matched_antecedent_kind == Some("clause_negative"),
                    "antecedent_past_or_nominal" => {
                        antecedent_is_past
                            || matches!(matched_antecedent_kind, Some("nominal" | "nominal_no" | "verb_past" | "clause_past"))
                    }
                    "antecedent_non_volitional" => antecedent_is_non_volitional,
                    "host_past" => host_is_past,
                    "host_negative" => host_is_negative,
                    "default" => resolved_sense_id.is_none(),
                    other => matched_antecedent_kind == Some(other),
                }
            };
            if cond_hit && resolved_sense_id.is_none() {
                resolved_sense_id = Some(sb.branch_id.clone());
            } else {
                candidate_sense_ids.push(sb.branch_id.clone());
            }
        }
        if resolved_sense_id.is_none() && !candidate_sense_ids.is_empty() {
            resolved_sense_id = Some(candidate_sense_ids.remove(0));
            status = AnalysisStatus::Candidate;
        }
    }

    BranchEvaluation {
        matched_connection_id: matched_conn_id,
        resolved_sense_id,
        candidate_sense_ids,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FeatureField, FIELD_LABELS, FIELD_NAMES};
    use crate::phrase::{
        BunsetsuAttachments, GrammaticalIdentity, NormalizedBunsetsu, SyntacticClause,
        TokenIdentity,
    };

    fn make_token(
        idx: usize,
        surface: &str,
        start: usize,
        pos1: &str,
        lemma: &str,
        cform: &str,
    ) -> (ProviderToken, MorphemeToken) {
        let end = start + surface.chars().count();
        let mut fields: Vec<FeatureField> = (0..29)
            .map(|i| FeatureField {
                index: i,
                name: FIELD_NAMES[i].into(),
                label: FIELD_LABELS[i].into(),
                raw: None,
                value: None,
            })
            .collect();
        fields[0].value = Some(pos1.into());
        fields[5].value = Some(cform.into());
        fields[7].value = Some(lemma.into());
        let pt = ProviderToken {
            index: idx,
            surface: surface.into(),
            char_range: [start, end],
            byte_range: [0, 0],
            lexicon_type: "test".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields,
        };
        let mt = MorphemeToken {
            id: format!("m{idx}"),
            source_index: idx,
            surface: surface.into(),
            char_range: [start, end],
            pos: [Some(pos1.into()), None, None, None],
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        };
        (pt, mt)
    }

    fn make_identity(m_idx: usize, range: [usize; 2], ud_pos: UdPos) -> TokenIdentity {
        TokenIdentity {
            morpheme_index: m_idx,
            ginza_token_id: None,
            char_range: range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity {
                ud_pos,
                subkind: None,
                fixed_group: None,
                entity_label: None,
                evidence: Vec::new(),
                candidate_identities: Vec::new(),
                status: AnalysisStatus::Observed,
            },
        }
    }

    #[test]
    fn compiled_catalog_loads_all_seven_categories_and_revision() {
        let cat = catalog();
        assert!(
            cat.rules.len() >= 220,
            "正式构式目录应包含完整扩展规则集（当前 {} 条）",
            cat.rules.len()
        );
        assert!(!catalog_revision().is_empty(), "catalog_revision 不能为空");
        let cats: HashSet<ConstructionCategory> = cat.rules.iter().map(|r| r.category).collect();
        assert_eq!(cats.len(), 7, "应完整覆盖 G1-G7 七大构式类别");
        for rule in &cat.rules {
            assert!(
                rule.entry_id.starts_with("construction."),
                "规则 {} 的 entry_id 格式无效：{}",
                rule.id,
                rule.entry_id
            );
            if let MatcherSpec::LocalSkeleton { anchors, .. } = &rule.matcher {
                let count = anchors.fixed_surfaces.len()
                    + anchors.lemmas.len()
                    + anchors.surfaces.len()
                    + anchors.l4_operators.len();
                assert!(count > 0, "规则 {} 缺少编译期锚点", rule.id);
            }
        }
    }

    #[test]
    fn matches_local_skeleton_variant_and_exclusions() {
        // 正例：「環境問題についての調査」-> g1.ni_tsuite + variant_id = adnominal
        let text = "環境問題についての調査";
        let specs = [
            ("環境問題", "名詞", "環境問題", "", UdPos::Noun),
            ("に", "助詞", "に", "", UdPos::Adp),
            ("つい", "動詞", "つく", "連用形", UdPos::Verb),
            ("て", "助詞", "て", "", UdPos::Sconj),
            ("の", "助詞", "の", "", UdPos::Adp),
            ("調査", "名詞", "調査", "", UdPos::Noun),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut cursor = 0usize;
        for (i, (surf, pos1, lem, cform, ud)) in specs.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor, pos1, lem, cform);
            tis.push(make_identity(i, mt.char_range, *ud));
            cursor = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![
                NormalizedBunsetsu {
                    id: "b0".into(),
                    char_range: [0, 9],
                    morpheme_indices: vec![0, 1, 2, 3, 4],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [0, 4],
                    head_morpheme_indices: vec![0],
                    head_chain_id: None,
                    head_identity: make_identity(0, [0, 4], UdPos::Noun).identity,
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: false,
                    dep_target_bunsetsu_id: Some("b1".into()),
                    dep_label: Some("nmod".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b1".into(),
                    char_range: [9, 11],
                    morpheme_indices: vec![5],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [9, 11],
                    head_morpheme_indices: vec![5],
                    head_chain_id: None,
                    head_identity: make_identity(5, [9, 11], UdPos::Noun).identity,
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: false,
                    dep_target_bunsetsu_id: None,
                    dep_label: Some("root".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
            ],
            clauses: vec![SyntacticClause {
                id: "cl0".into(),
                kind: crate::phrase::ClauseKind::Main,
                logical_sentence_id: None,
                quote_scope_id: None,
                parent_clause_id: None,
                head_bunsetsu_id: "b1".into(),
                member_bunsetsu_ids: vec!["b0".into(), "b1".into()],
                text_ranges: vec![[0, 11]],
                connective_surface: None,
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let align = SourceAlignmentIndex::build(&mts, &[]);

        let artifact = analyze(text, &pts, &mts, &morph, &phrase, &align);
        assert_eq!(artifact.schema, SCHEMA);
        let hit = artifact
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g1.ni_tsuite")
            .expect("应命中 g1.ni_tsuite");
        assert_eq!(hit.entry_id, "construction.ni_tsuite");
        assert_eq!(hit.variant_ids, vec!["adnominal".to_string()]);
        assert_eq!(hit.matched_connection_id.as_deref(), Some("nom_no"));
        assert_eq!(hit.refined_role.as_deref(), Some("主题对象"));
        assert_eq!(hit.actual_surface, "についての");
    }

    #[test]
    fn excludes_numeric_ijou_counter_example() {
        // 反例：「5人以上」-> g2.ijou 应被 exclude_antecedent_pos:NUM 拦截
        let text = "5人以上";
        let specs = [
            ("5", "名詞", "5", "", UdPos::Num),
            ("人", "接尾辞", "人", "", UdPos::Noun),
            ("以上", "名詞", "以上", "", UdPos::Noun),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut cursor = 0usize;
        for (i, (surf, pos1, lem, cform, ud)) in specs.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor, pos1, lem, cform);
            tis.push(make_identity(i, mt.char_range, *ud));
            cursor = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 4],
                morpheme_indices: vec![0, 1, 2],
                ginza_token_ids: Vec::new(),
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0, 1],
                head_chain_id: None,
                head_identity: make_identity(1, [1, 2], UdPos::Noun).identity,
                attachments: BunsetsuAttachments::default(),
                is_predicate: false,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let align = SourceAlignmentIndex::build(&mts, &[]);

        let artifact = analyze(text, &pts, &mts, &morph, &phrase, &align);
        assert!(
            !artifact.occurrences.iter().any(|o| o.rule_id == "g2.ijou"),
            "数量基准「5人以上」不得误报 g2.ijou"
        );
    }
}
