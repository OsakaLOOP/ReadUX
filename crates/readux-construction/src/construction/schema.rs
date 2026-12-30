//! L9 构式识别引擎公开协议、声明式配置 Schema 与编译期锚点倒排索引。

use crate::phrase::AnalysisStatus;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, OnceLock, RwLock,
    },
};

pub const SCHEMA: &str = "readux.construction-artifact.v3";
pub const ALGORITHM_REVISION: u32 = 16;

fn load_default_compiled_catalog() -> CompiledCatalog {
    let pack = readux_pack::default_knowledge_pack()
        .expect("默认知识包装载失败（请检查 packs/free.rkpack 或 READUX_KNOWLEDGE_PACK）");
    let bytes = pack
        .read_l9_matcher_bytes()
        .expect("默认知识包读取 l9_matcher 段失败");
    let parsed: RawCatalog =
        rmp_serde::from_slice(&bytes).expect("默认知识包 l9_matcher MessagePack 解析失败");
    compile_raw_catalog(parsed).expect("默认知识包 l9_matcher 编译失败")
}

static CATALOG_EPOCH: AtomicU64 = AtomicU64::new(0);

/// 返回当前活跃构式匹配目录的内容摘要修订号（用于缓存失效与状态诊断）。
pub fn catalog_revision() -> String {
    catalog().catalog_revision.clone()
}

/// 返回指定词条的单条目内容摘要修订号（未找到时回退至条目名占位，不再连坐无关词条）。
pub fn entry_revision(entry_id: &str) -> String {
    let cat = catalog();
    cat.entry_revisions
        .get(entry_id)
        .cloned()
        .unwrap_or_else(|| format!("entry:{entry_id}"))
}

/// 返回全部词条的单条目修订号快照（用于数据库元数据记录与差异比对）。
pub fn entry_revisions_snapshot() -> BTreeMap<String, String> {
    let cat = catalog();
    cat.entry_revisions
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// 返回当前构式目录的编译生成序号/时间戳（供跨 worktree 写保护比较）。
pub fn catalog_generated_at() -> u64 {
    catalog().catalog_generated_at
}

/// 返回构式目录热重载代数（供运行时判定目录是否更新）。
pub fn catalog_epoch() -> u64 {
    CATALOG_EPOCH.load(Ordering::Acquire)
}

/// 预编译但尚未写入全局槽位的构式匹配目录，供多段知识包原子热装载使用。
pub struct PreparedCatalog(Arc<CompiledCatalog>);

/// 从 MessagePack 字节流预解析并编译构式匹配目录（不修改全局状态）。
pub fn prepare_catalog_from_msgpack(bytes: &[u8]) -> Result<PreparedCatalog, String> {
    let parsed: RawCatalog =
        rmp_serde::from_slice(bytes).map_err(|e| format!("构式规则 MessagePack 解析错误：{e}"))?;
    let compiled = Arc::new(compile_raw_catalog(parsed)?);
    Ok(PreparedCatalog(compiled))
}

/// 原子提交预编译的构式匹配目录至全局槽位（不可失败）。
pub fn commit_prepared_catalog(prepared: PreparedCatalog) -> String {
    let compiled = prepared.0;
    let rev = compiled.catalog_revision.clone();
    let mut initialized = false;
    let lock = CATALOG.get_or_init(|| {
        initialized = true;
        RwLock::new(Arc::clone(&compiled))
    });
    if !initialized {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = compiled;
    }
    CATALOG_EPOCH.fetch_add(1, Ordering::Release);
    rev
}

/// 从外部 JSON 文本热重载运行期构式与关系匹配目录（开发态免重编桌面端生效）。
pub fn reload_catalog_from_str(json_str: &str) -> Result<String, String> {
    let parsed: RawCatalog =
        serde_json::from_str(json_str).map_err(|e| format!("构式规则解析错误：{e}"))?;
    install_catalog(parsed)
}

/// 从 MessagePack 字节流热装载运行期构式与关系匹配目录（`.rkpack` `l9_matcher` 段入口）。
pub fn reload_catalog_from_msgpack(bytes: &[u8]) -> Result<String, String> {
    let prepared = prepare_catalog_from_msgpack(bytes)?;
    Ok(commit_prepared_catalog(prepared))
}

/// 安装已反序列化的构式匹配目录（供 `readux-pack` 运行期装配使用）。
pub fn install_catalog(parsed: RawCatalog) -> Result<String, String> {
    let compiled = Arc::new(compile_raw_catalog(parsed)?);
    Ok(commit_prepared_catalog(PreparedCatalog(compiled)))
}

/// 返回当前 L9 匹配目录摘要（仅纳入 Layer B2 缓存键，不使 Layer B1 失效）。
pub fn l9_matcher_digest() -> String {
    catalog_revision()
}

/// 按规则 ID 查询当前活跃目录中是否存在指定候选项（供列表投影零分配校验）。
pub fn active_rule_has_option(rule_id: &str, option_id: &str) -> Option<bool> {
    let cat = catalog();
    let (_, options) = cat.disambiguation_by_rule_id.get(rule_id)?;
    if options.is_empty() {
        return None;
    }
    Some(options.iter().any(|o| o.option_id == option_id))
}

/// 按规则 ID 查询当前活跃目录中的消歧候选集与默认分档（供读时实时投影使用）。
pub fn active_rule_disambiguation(
    rule_id: &str,
    entry_id: &str,
) -> Option<(
    crate::disambiguation::DecisionTier,
    Vec<crate::disambiguation::DecisionOption>,
)> {
    let cat = catalog();
    let (tier, items) = cat.disambiguation_by_rule_id.get(rule_id)?;
    let options = items
        .iter()
        .map(|item| crate::disambiguation::DecisionOption {
            option_id: item.option_id.clone(),
            global_slot_key: Some(format!("{entry_id}::{}", item.option_id)),
            label: item.label.clone(),
            gloss: item.gloss.clone(),
            is_fallback: item.is_fallback,
        })
        .collect();
    Some((*tier, options))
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

/// L9 构式/连续活用统一活用档案（复用 L4 词法状态机推导）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionInflectionStep {
    pub operator_id: String,
    pub kind: String,
    pub label: String,
    pub surface: String,
    pub char_range: [usize; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConstructionInflectionProfile {
    pub pos: String,
    pub pos_label: String,
    pub base_form: String,
    pub inflected_surface: String,
    pub form_key: String,
    pub form_label: String,
    pub is_inflected: bool,
    #[serde(default)]
    pub steps: Vec<ConstructionInflectionStep>,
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
    pub inflection: Option<ConstructionInflectionProfile>,
    #[serde(default)]
    pub matched_connection_id: Option<String>,
    #[serde(default)]
    pub resolved_sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    #[serde(default)]
    pub resolution_kind: crate::disambiguation::SenseResolutionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sense_scores: Vec<crate::disambiguation::SenseCandidateScore>,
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
    pub matched_branch_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    #[serde(default)]
    pub resolution_kind: crate::disambiguation::SenseResolutionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sense_scores: Vec<crate::disambiguation::SenseCandidateScore>,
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
    pub resolution_kind: crate::disambiguation::SenseResolutionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sense_scores: Vec<crate::disambiguation::SenseCandidateScore>,
    #[serde(default)]
    pub inflection: Option<ConstructionInflectionProfile>,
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

/// L9 阶段一显式抑制/分流诊断记录（供单句诊断、标注审计与前端句法投影过滤使用）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SuppressedRelationDiagnostic {
    pub l7_ref_id: String,
    pub rule_id: String,
    pub entry_id: String,
    pub suppressed_by: String,
    #[serde(default)]
    pub divert_to: Option<String>,
    pub representative_range: [usize; 2],
    pub representative_surface: String,
}

/// 构式与句级语法解释层完整产物（挂载于 `UnifiedDocument.construction`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConstructionArtifact {
    pub schema: String,
    /// 子域 A：固定构式与半固定表达（G1-G7）
    #[serde(default)]
    pub occurrences: Vec<ConstructionOccurrence>,
    /// 子域 B：有意义句法关系与格助词/叠加栈解释
    #[serde(default)]
    pub relation_explanations: Vec<RelationExplanation>,
    /// 子域 B 阶段一被显式 `suppressions` 拦截或分流的候选关系诊断
    #[serde(default)]
    pub suppressed_relations: Vec<SuppressedRelationDiagnostic>,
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
            suppressed_relations: Vec::new(),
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
    #[serde(skip)]
    pub(crate) compiled_condition: Option<super::expr::CompiledExpr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BranchResolution {
    Hard,
    Candidate,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RelationSuppressionSpec {
    #[serde(default)]
    pub expose_internal: bool,
    pub id: String,
    pub when: String,
    #[serde(default)]
    pub divert_to: Option<String>,
    #[serde(skip)]
    pub(crate) compiled_when: Option<super::expr::CompiledExpr>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RelationSenseBranchSpec {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub resolution: Option<BranchResolution>,
    #[serde(default)]
    pub sense_id: Option<String>,
    #[serde(default)]
    pub candidate_sense_ids: Vec<String>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(skip)]
    pub(crate) compiled_when: Option<super::expr::CompiledExpr>,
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
    #[serde(default)]
    pub display_mode: Option<String>,
    #[serde(default)]
    pub deterministic: bool,
    #[serde(default)]
    pub disambiguation_pool: Option<crate::disambiguation::DisambiguationPool>,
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
    pub suppressions: Vec<RelationSuppressionSpec>,
    #[serde(default)]
    pub sense_branches: Vec<RelationSenseBranchSpec>,
    #[serde(default)]
    pub r#match: RelationMatchSpec,
}

/// 返回默认知识包编译完成的 R1/R2 关系规则清单（已按优先级降序排列）。
#[cfg(test)]
pub(crate) fn builtin_relation_rules() -> &'static [RelationRuleSpec] {
    static BUILTIN: OnceLock<CompiledCatalog> = OnceLock::new();
    &BUILTIN
        .get_or_init(load_default_compiled_catalog)
        .relation_rules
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
pub(crate) struct MorphologyGroupBranchSpec {
    #[serde(default)]
    pub last_op_kinds: Vec<String>,
    #[serde(default)]
    pub last_cforms: Vec<String>,
    #[serde(default)]
    pub sentence_final: Option<bool>,
    #[serde(default)]
    pub row_label: Option<String>,
    #[serde(default)]
    pub entry_id: Option<String>,
    #[serde(default)]
    pub sense_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct ConstructionInflectionSpec {
    pub pos: String,
    #[serde(default)]
    pub base_form: Option<String>,
    #[serde(default)]
    pub anchor_slot: Option<String>,
    #[serde(default = "default_true")]
    pub allow_bare_stem: bool,
    #[serde(default)]
    pub accept_forms: Vec<String>,
    #[serde(default)]
    pub accept_ops: Vec<String>,
    #[serde(default)]
    pub exclude_ops: Vec<String>,
    #[serde(default = "default_true")]
    pub consumes_tail: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MorphologyGroupRuleSpec {
    #[serde(default)]
    pub disambiguation_pool: Option<crate::disambiguation::DisambiguationPool>,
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
    #[serde(default)]
    pub sense_branches: Vec<MorphologyGroupBranchSpec>,
    #[serde(default)]
    pub inflection: Option<ConstructionInflectionSpec>,
    pub sequence: Vec<MorphologyGroupStepSpec>,
}

fn default_min_matched_ops() -> usize {
    1
}

/// 公开的原始 L9 匹配目录结构（字段默认支持向后兼容演进，供 `readux-pack` 注入）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RawCatalog {
    #[allow(dead_code)]
    pub(super) schema: String,
    pub(super) catalog_revision: String,
    pub(super) catalog_generated_at: u64,
    pub(super) entry_revisions: BTreeMap<String, String>,
    pub(super) construction_pos_types: BTreeMap<String, String>,
    pub(super) inflection_form_keys: BTreeMap<String, String>,
    pub(super) rules: Vec<ConstructionRuleSpec>,
    pub(super) relation_rules: Vec<RelationRuleSpec>,
    pub(super) morphology_group_rules: Vec<MorphologyGroupRuleSpec>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub(crate) struct InternalRelationPolicy {
    pub expose_underlying_relations: bool,
    pub entry_ids: Vec<String>,
    pub sense_overrides: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct ConstructionRuleSpec {
    #[serde(default)]
    pub(super) internal_relations: Option<InternalRelationPolicy>,
    #[serde(default)]
    pub(super) display_mode: Option<String>,
    #[serde(default)]
    pub disambiguation_pool: Option<crate::disambiguation::DisambiguationPool>,
    #[serde(default)]
    pub(super) deterministic: bool,
    pub(super) id: String,
    pub(super) entry_id: String,
    pub(super) pass: ExtractionPass,
    pub(super) category: ConstructionCategory,
    #[serde(default = "default_priority")]
    pub(super) priority: i32,
    pub(super) matcher: MatcherSpec,
    #[serde(default)]
    pub(super) branch_rules: BranchRulesSpec,
    #[serde(default)]
    pub(super) inflection: Option<ConstructionInflectionSpec>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct BranchRulesSpec {
    #[serde(default)]
    pub(super) connections: Vec<BranchConditionSpec>,
    #[serde(default)]
    pub(super) senses: Vec<BranchConditionSpec>,
}

#[derive(Debug, Clone)]
pub(super) struct CompiledExclusionSpec {
    pub(super) raw: String,
    pub(super) is_antecedent: bool,
    pub(super) expr: super::expr::CompiledExpr,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct BranchConditionSpec {
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) resolution: Option<BranchResolution>,
    pub(super) branch_id: String,
    pub(super) when: String,
    #[serde(skip)]
    pub(super) compiled_when: Option<super::expr::CompiledExpr>,
}

fn default_priority() -> i32 {
    100
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum MatcherSpec {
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
        #[serde(skip)]
        compiled_exclusions: Vec<CompiledExclusionSpec>,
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
pub(super) struct BiAnchorEndpointSpec {
    pub(super) anchor_kind: String, // "construction" | "l4_operator" | "lemma" | "particle" | "sequence" | "predicate_feature"
    #[serde(default)]
    pub(super) rule_ids: Vec<String>,
    #[serde(default)]
    pub(super) l4_operators: Vec<String>,
    #[serde(default)]
    pub(super) lemmas: Vec<String>,
    #[serde(default)]
    pub(super) surfaces: Vec<String>,
    #[serde(default)]
    pub(super) particles: Vec<String>,
    #[serde(default)]
    pub(super) sequences: Vec<Vec<String>>,
    #[serde(default)]
    pub(super) polarity: Option<String>, // "any" | "positive" | "negative"
    #[serde(default)]
    pub(super) tense: Option<String>, // "any" | "past" | "nonpast"
    #[serde(default)]
    pub(super) pos_major: Vec<String>,
    #[serde(default)]
    pub(super) expand_bunsetsu: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct BiAnchorRelationSpec {
    #[serde(default)]
    pub(super) clause_topology: Option<String>, // "same_clause" | "dep_to_parent_clause" | "sibling_clauses" | "advmod_chain" | "any_in_hops"
    #[serde(default = "default_max_hops")]
    pub(super) max_clause_hops: usize,
    #[serde(default)]
    pub(super) require_same_lemma: bool,
    #[serde(default = "default_true")]
    pub(super) require_head_before_tail: bool,
    #[serde(default)]
    pub(super) max_token_distance: Option<usize>,
}

fn default_true() -> bool {
    true
}

fn default_max_hops() -> usize {
    2
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct AnchorSpec {
    #[serde(default)]
    pub(super) fixed_surfaces: Vec<String>,
    #[serde(default)]
    pub(super) lemmas: Vec<String>,
    #[serde(default)]
    pub(super) surfaces: Vec<String>,
    #[serde(default)]
    pub(super) l4_operators: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct SkeletonSlotSpec {
    pub(super) name: String,
    pub(super) role: String,
    pub(super) label: String,
    #[serde(default)]
    pub(super) optional: bool,
    #[serde(default)]
    pub(super) allow_gap_tokens: usize,
    pub(super) alternatives: Vec<Vec<TokenMatcherSpec>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct TokenMatcherSpec {
    #[serde(default)]
    pub(super) surfaces: Vec<String>,
    #[serde(default)]
    pub(super) lemmas: Vec<String>,
    #[serde(default)]
    pub(super) pos_major: Vec<String>,
    #[serde(default)]
    pub(super) ud_pos: Vec<String>,
    #[serde(default)]
    pub(super) not_surfaces: Vec<String>,
    #[serde(default)]
    pub(super) variant_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct ExternalSlotSpec {
    #[serde(default)]
    pub(super) accept: Vec<String>,
    #[serde(default)]
    pub(super) dep_class: Option<String>,
    #[serde(default)]
    pub(super) expand: Option<String>,
    #[serde(default)]
    pub(super) linking_bridges: Vec<String>,
    #[serde(default)]
    pub(super) optional: bool,
}

// ============================================================================
// 三、编译期锚点倒排索引
// ============================================================================

pub(super) struct PrebuiltDisambiguationOption {
    pub(super) option_id: String,
    pub(super) label: String,
    pub(super) gloss: String,
    pub(super) is_fallback: bool,
}

pub(super) struct CompiledCatalog {
    pub(super) catalog_revision: String,
    pub(super) catalog_generated_at: u64,
    pub(super) entry_revisions: HashMap<String, String>,
    pub(super) construction_pos_types: BTreeMap<String, String>,
    pub(super) inflection_form_keys: BTreeMap<String, String>,
    pub(super) rules: Vec<ConstructionRuleSpec>,
    pub(super) relation_rules: Vec<RelationRuleSpec>,
    pub(super) morphology_group_rules: Vec<MorphologyGroupRuleSpec>,
    pub(super) disambiguation_by_rule_id:
        HashMap<String, (crate::disambiguation::DecisionTier, Vec<PrebuiltDisambiguationOption>)>,
    pub(super) max_anchor_lookback: Vec<usize>,
    pub(super) by_fixed_surface: HashMap<String, Vec<usize>>,
    pub(super) by_lemma: HashMap<String, Vec<usize>>,
    pub(super) by_surface: HashMap<String, Vec<usize>>,
    pub(super) by_l4_op: HashMap<String, Vec<usize>>,
    pub(super) collocation_rules: Vec<usize>,
    pub(super) correlative_rules: Vec<usize>,
}

static CATALOG: OnceLock<RwLock<Arc<CompiledCatalog>>> = OnceLock::new();

pub(super) fn catalog() -> Arc<CompiledCatalog> {
    let lock = CATALOG.get_or_init(|| RwLock::new(Arc::new(load_default_compiled_catalog())));
    Arc::clone(&lock.read().unwrap())
}

fn build_disambiguation_entry(
    pool: &crate::disambiguation::DisambiguationPool,
) -> (
    crate::disambiguation::DecisionTier,
    Vec<PrebuiltDisambiguationOption>,
) {
    let options = pool
        .candidate_pool
        .iter()
        .filter_map(|id| {
            let display = pool.sense_display_map.get(id)?;
            Some(PrebuiltDisambiguationOption {
                option_id: id.clone(),
                label: display.label.clone(),
                gloss: display.gloss.clone(),
                is_fallback: pool.default_sense_id == *id,
            })
        })
        .collect();
    (pool.default_tier, options)
}

fn compile_raw_catalog(parsed: RawCatalog) -> Result<CompiledCatalog, String> {
    let mut compiled_rules = parsed.rules;
    for rule in &mut compiled_rules {
        for cb in &mut rule.branch_rules.connections {
            cb.compiled_when = Some(
                super::expr::compile_branch_expr(&cb.when).map_err(|e| {
                    format!("构式规则 {} branch_rules.connections 编译失败：{e}", rule.id)
                })?,
            );
        }
        for sb in &mut rule.branch_rules.senses {
            sb.compiled_when = Some(
                super::expr::compile_branch_expr(&sb.when).map_err(|e| {
                    format!("构式规则 {} branch_rules.senses 编译失败：{e}", rule.id)
                })?,
            );
        }
        if let MatcherSpec::LocalSkeleton {
            exclusions,
            compiled_exclusions,
            ..
        } = &mut rule.matcher
        {
            for ex in exclusions.iter() {
                let expr = super::expr::compile_exclusion_expr(ex).map_err(|e| {
                    format!("构式规则 {} exclusion[{}] 编译失败：{e}", rule.id, ex)
                })?;
                let is_antecedent = expr.is_antecedent_exclusion();
                compiled_exclusions.push(CompiledExclusionSpec {
                    raw: ex.clone(),
                    is_antecedent,
                    expr,
                });
            }
        }
    }
    let mut sorted_relation_rules = parsed.relation_rules;
    sorted_relation_rules.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    for rule in &mut sorted_relation_rules {
        if let Some(cond) = rule.r#match.condition.as_deref() {
            rule.r#match.compiled_condition = Some(
                super::expr::compile_expr(cond)
                    .map_err(|e| format!("关系规则 {} match.condition 编译失败：{e}", rule.id))?,
            );
        }
        for sup in &mut rule.suppressions {
            sup.compiled_when = Some(
                super::expr::compile_expr(&sup.when).map_err(|e| {
                    format!("关系规则 {} suppression[{}] 编译失败：{e}", rule.id, sup.id)
                })?,
            );
        }
        for br in &mut rule.sense_branches {
            if let Some(when) = br.when.as_deref() {
                br.compiled_when = Some(
                    super::expr::compile_expr(when)
                        .map_err(|e| format!("关系规则 {} branch 编译失败：{e}", rule.id))?,
                );
            }
        }
    }
    let mut cat = CompiledCatalog {
        catalog_revision: parsed.catalog_revision,
        catalog_generated_at: parsed.catalog_generated_at,
        entry_revisions: parsed.entry_revisions.into_iter().collect(),
        construction_pos_types: parsed.construction_pos_types,
        inflection_form_keys: parsed.inflection_form_keys,
        max_anchor_lookback: Vec::with_capacity(compiled_rules.len()),
        rules: compiled_rules,
        relation_rules: sorted_relation_rules,
        morphology_group_rules: parsed.morphology_group_rules,
        disambiguation_by_rule_id: HashMap::new(),
        by_fixed_surface: HashMap::new(),
        by_lemma: HashMap::new(),
        by_surface: HashMap::new(),
        by_l4_op: HashMap::new(),
        collocation_rules: Vec::new(),
        correlative_rules: Vec::new(),
    };
    let mut fallback_hashers: BTreeMap<String, crate::external::FastHasher128> = BTreeMap::new();
    let hash_pool = |h: &mut crate::external::FastHasher128,
                     pool: Option<&crate::disambiguation::DisambiguationPool>| {
        if let Some(p) = pool {
            h.update_str(&p.default_sense_id);
            h.update_usize(p.candidate_pool.len());
            for c in &p.candidate_pool {
                h.update_str(c);
            }
            h.update_usize(p.hard_branches.len());
            for hb in &p.hard_branches {
                h.update_str(hb);
            }
        }
    };
    for rule in &cat.rules {
        if !cat.entry_revisions.contains_key(&rule.entry_id) {
            let h = fallback_hashers
                .entry(rule.entry_id.clone())
                .or_insert_with(crate::external::FastHasher128::new);
            h.update_str("c");
            h.update_str(&rule.id);
            h.update_str(&rule.entry_id);
            h.update(&[rule.deterministic as u8]);
            hash_pool(h, rule.disambiguation_pool.as_ref());
        }
        if let Some(pool) = &rule.disambiguation_pool {
            cat.disambiguation_by_rule_id
                .entry(rule.id.clone())
                .or_insert_with(|| build_disambiguation_entry(pool));
        }
    }
    for rule in &cat.relation_rules {
        if !cat.entry_revisions.contains_key(&rule.entry_id) {
            let h = fallback_hashers
                .entry(rule.entry_id.clone())
                .or_insert_with(crate::external::FastHasher128::new);
            h.update_str("r");
            h.update_str(&rule.id);
            h.update_str(&rule.entry_id);
            if let Some(def) = &rule.default_sense_id {
                h.update_str(def);
            }
            for b in &rule.sense_branches {
                if let Some(s) = &b.sense_id {
                    h.update_str(s);
                }
                if let Some(w) = &b.when {
                    h.update_str(w);
                }
            }
            hash_pool(h, rule.disambiguation_pool.as_ref());
        }
        if let Some(pool) = &rule.disambiguation_pool {
            cat.disambiguation_by_rule_id
                .entry(rule.id.clone())
                .or_insert_with(|| build_disambiguation_entry(pool));
        }
    }
    for rule in &cat.morphology_group_rules {
        if !cat.entry_revisions.contains_key(&rule.entry_id) {
            let h = fallback_hashers
                .entry(rule.entry_id.clone())
                .or_insert_with(crate::external::FastHasher128::new);
            h.update_str("g");
            h.update_str(&rule.id);
            h.update_str(&rule.entry_id);
            hash_pool(h, rule.disambiguation_pool.as_ref());
        }
        if let Some(pool) = &rule.disambiguation_pool {
            cat.disambiguation_by_rule_id
                .entry(rule.id.clone())
                .or_insert_with(|| build_disambiguation_entry(pool));
        }
    }
    for (entry_id, hasher) in fallback_hashers {
        cat.entry_revisions
            .entry(entry_id)
            .or_insert_with(|| hasher.finish_hex());
    }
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
