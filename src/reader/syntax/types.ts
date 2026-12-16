import type {
  GlobalClauseRelationRef,
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
  GlobalSuppressedRelation,
} from "../construction/model.ts";
import type {
  BasicCaseRelation,
  CoordinationLink,
  LogicalSentence,
  ModificationRelation,
  MorphemeToken,
  NormalizedBunsetsu,
  PhraseUnit,
  QuoteScope,
  SyntacticClause,
  TokenIdentity,
  WordFormationUnit,
} from "../../types/nlp.ts";
import type {
  ClauseKind,
  IndependentMarkerKind,
  ModificationMethod,
  PhraseKind,
} from "./taxonomy.ts";

export type CharRange = [number, number];

export interface GlobalTokenIdentity extends TokenIdentity {
  unitId: string;
  unitIndex: number;
  globalRange: CharRange;
  surface: string;
  morpheme: MorphemeToken | null;
  cType: string;
  cForm: string;
}

export interface GlobalWordFormation extends WordFormationUnit {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalSubTokenLevels: CharRange[][];
  surface: string;
}

export interface GlobalBunsetsu extends NormalizedBunsetsu {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalHeadRange: CharRange;
  /** 剔除末尾标点后的功能附属区间（与主辞区间严格互斥）。 */
  globalAttachmentRange: CharRange | null;
  surface: string;
  headSurface: string;
  headBaseSurface: string;
  attachmentSurface: string;
  targetGlobalKey: string | null;
  constituentRanges: CharRange[];
  constituentMarkerRanges: CharRange[];
  constituentSurface: string;
}

export interface GlobalQuoteScope extends QuoteScope {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalInnerRange: CharRange;
  parentGlobalKey: string | null;
  surface: string;
}

export interface GlobalLogicalSentence extends LogicalSentence {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalTextRanges: CharRange[];
  bunsetsuGlobalKeys: string[];
  rootGlobalKey: string | null;
  surface: string;
}

export interface GlobalClause extends SyntacticClause {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  logicalSentenceGlobalKey: string | null;
  quoteScopeGlobalKey: string | null;
  parentGlobalKey: string | null;
  headGlobalKey: string;
  memberGlobalKeys: string[];
  globalTextRanges: CharRange[];
  globalRange: CharRange;
  segments: string[];
}

export interface GlobalPhrase extends PhraseUnit {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  headGlobalKey: string;
  memberGlobalKeys: string[];
  childGlobalKeys: string[];
  globalRange: CharRange;
  surface: string;
}

export interface GlobalModification extends ModificationRelation {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  modifierGlobalKey: string;
  headGlobalKey: string;
  globalModifierRange: CharRange;
  globalHeadRange: CharRange;
  globalModifierAnchorRange: CharRange;
  globalHeadAnchorRange: CharRange;
  fullModifierRanges: CharRange[];
  markerRanges: CharRange[];
  modifierSurface: string;
  fullModifierSurface: string;
  headSurface: string;
}

export interface GlobalCaseRelation extends BasicCaseRelation {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  argumentBunsetsuGlobalKey: string;
  argumentPhraseGlobalKey: string | null;
  predicateBunsetsuGlobalKey: string | null;
  clauseGlobalKey: string | null;
  globalArgumentRange: CharRange;
  globalArgumentAnchorRange: CharRange;
  fullArgumentRanges: CharRange[];
  markerRanges: CharRange[];
  globalPredicateRange: CharRange | null;
  argumentSurface: string;
  fullArgumentSurface: string;
  predicateSurface: string;
}

export interface GlobalCoordination extends CoordinationLink {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  leftGlobalKey: string;
  rightGlobalKey: string;
  phraseGlobalKey: string | null;
}

export interface GlobalFixedGroup {
  globalKey: string;
  unitId: string;
  unitIndex: number;
  headMorphemeIndex: number;
  groupKind: string;
  surface: string;
  globalRange: CharRange;
}

export interface UnitSummary {
  index: number;
  unitId: string;
  anchorRange: CharRange;
  contextOffset: number;
  preview: string;
  counts: {
    tokens: number;
    bunsetsu: number;
    clauses: number;
    phrases: number;
    modifications: number;
    caseRelations: number;
    wordFormations: number;
    quoteScopes: number;
    reconstructedSentences: number;
  };
}

export type PhenomenonCategory =
  | "multi_range_clause"
  | "reconstructed_sentence"
  | "fixed_group"
  | "word_formation"
  | "compound_case"
  | "candidate_identity"
  | "bunsetsu_adjustment"
  | "quote_scope";

export interface PhenomenonItem {
  id: string;
  category: PhenomenonCategory;
  unitIndex: number;
  globalRange: CharRange;
  title: string;
  subtitle: string;
  badge: string;
}

export interface L7CorpusIndex {
  endOffset: number;
  units: UnitSummary[];
  tokenIdentities: GlobalTokenIdentity[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  bunsetsu: GlobalBunsetsu[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  clauses: GlobalClause[];
  phrases: GlobalPhrase[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  constructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  suppressedRelations?: GlobalSuppressedRelation[];
  morphologyGroups?: GlobalMorphologyGroup[];
  bunsetsuByKey: Map<string, GlobalBunsetsu>;
  clauseByKey: Map<string, GlobalClause>;
  phraseByKey: Map<string, GlobalPhrase>;
  scopeByKey: Map<string, GlobalQuoteScope>;
  sentenceByKey: Map<string, GlobalLogicalSentence>;
  constructionByKey?: Map<string, GlobalConstructionOccurrence>;
  relationByKey?: Map<string, GlobalRelationExplanation>;
  morphologyGroupByKey?: Map<string, GlobalMorphologyGroup>;
  phenomena: Record<PhenomenonCategory, PhenomenonItem[]>;
}

export interface L7FocusContext {
  range: CharRange;
  unitIndex: number;
  tokens: GlobalTokenIdentity[];
  primaryToken: GlobalTokenIdentity | null;
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  bunsetsu: GlobalBunsetsu | null;
  bunsetsuAncestors: GlobalBunsetsu[];
  bunsetsuChildren: GlobalBunsetsu[];
  phrases: GlobalPhrase[];
  clauses: GlobalClause[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentence: GlobalLogicalSentence | null;
  outgoingCase: GlobalCaseRelation[];
  incomingCase: GlobalCaseRelation[];
  outgoingMods: GlobalModification[];
  incomingMods: GlobalModification[];
  outgoingCoords?: GlobalCoordination[];
}

export interface ParagraphL7Slice {
  bunsetsu: GlobalBunsetsu[];
  clauses: GlobalClause[];
  phrases: GlobalPhrase[];
  quoteScopes: GlobalQuoteScope[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  logicalSentences: GlobalLogicalSentence[];
  constructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  suppressedRelations?: GlobalSuppressedRelation[];
  morphologyGroups?: GlobalMorphologyGroup[];
}

/** 单单元局部坐标到全局坐标的 L7 投影缓存单元，供增量会话索引按单元复用。 */
export interface L7UnitProjection {
  unitId: string;
  unitIndex: number;
  anchorEnd: number;
  summary: UnitSummary;
  tokenIdentities: GlobalTokenIdentity[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  /** 仅归属本单元 anchor 的文节列表（去重后）。 */
  bunsetsu: GlobalBunsetsu[];
  /** 包含上下文窗口在内的本单元全部文节，用于跨界引用查表。 */
  allBunsetsu: GlobalBunsetsu[];
  quoteScopes: GlobalQuoteScope[];
  allQuoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  allLogicalSentences: GlobalLogicalSentence[];
  clauses: GlobalClause[];
  allClauses: GlobalClause[];
  phrases: GlobalPhrase[];
  allPhrases: GlobalPhrase[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  constructions?: GlobalConstructionOccurrence[];
  allConstructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  allRelationExplanations?: GlobalRelationExplanation[];
  suppressedRelations?: GlobalSuppressedRelation[];
  allSuppressedRelations?: GlobalSuppressedRelation[];
  morphologyGroups?: GlobalMorphologyGroup[];
  allMorphologyGroups?: GlobalMorphologyGroup[];
}

export interface ArcPillSpec {
  label: string;
  fontSize: number;
  pillW: number;
  pillH: number;
}

export interface CrossLineProxyLayoutInput {
  x2: number;
  containerWidth: number;
  srcHeadSurface: string;
  fullLabel: string;
  roleShort: string;
  baseFontSize?: number;
  marginPx?: number;
}

export interface CrossLineProxyLayoutResult {
  side: "left" | "right";
  chipLabel: string;
  chipX: number;
  chipW: number;
  chipH: number;
  chipFontSize: number;
  chipConnX: number;
  pillSpec: ArcPillSpec;
  pillX: number;
  occMinX: number;
  occMaxX: number;
}

export interface ArcEndpointInput {
  key: string;
  srcNodeKey: string;
  tgtNodeKey: string;
  srcCenterX: number;
  srcWidth: number;
  tgtCenterX: number;
  tgtWidth: number;
}

export interface TopArcLayoutInput {
  key: string;
  lineIndex: number;
  x1: number;
  x2: number;
  pillW: number;
  crossLine?: boolean;
}

export type TrayLayerKind = "bunsetsu" | "phrases" | "clauses";

export interface TrayLayoutInput {
  id: string;
  layer: TrayLayerKind;
  lineIndex: number;
  left: number;
  right: number;
}

export interface TrayLayerSpec {
  kind: TrayLayerKind;
  /** 同层内部是否需要防横向冲突；文节层天然互斥，固定单行排布。 */
  collideWithinLayer: boolean;
}

/** 统一后的句法关系边（合并格关系、修饰关系与中文文节依存，供句中弧线与结构图共用）。 */
export interface UnifiedSyntaxEdge {
  key: string;
  kind: "case" | "mod" | "coord" | "dep" | "construction";
  modMethod?: ModificationMethod;
  srcKey: string;
  tgtKey: string;
  srcAnchorRange: CharRange;
  fullSourceRanges: CharRange[];
  markerRanges: CharRange[];
  targetRange: CharRange;
  /** 出发文节主辞表层（供跨行目标端代理胶囊展示）。 */
  srcHeadSurface: string;
  roleShort: string;
  roleFull: string;
  label: string;
  color: string;
  softBg: string;
  border: string;
  /** 出发文节实际视觉角色配色（用于跨行代理出发词胶囊）。 */
  sourceColor: string;
  sourceSoftBg: string;
  sourceBorder: string;
  /** 目标主辞实际视觉角色配色（悬停弧线时保持目标主辞应有颜色）。 */
  targetColor: string;
  targetSoftBg: string;
  dashed: boolean;
  tooltip: string;
  /** 对应的 L9 语法解释对象全局键（供点击弧线/短标签定位右侧完整解释）。 */
  grammarKey?: string;
}

/** 文节统一视觉角色（主辞着色、文节托盘、结构图卡片色条与角色标唯一数据源）。 */
export interface BunsetsuVisualRole {
  roleLabel: string;
  color: string;
  softBg: string;
  border: string;
  isRoot: boolean;
  dashedBottom: boolean;
  hasRole: boolean;
  tooltip: string;
}

/** 感叹、填充词与插入语等独立成分标注（不向其他语素连线，仅展示标签与指向自身的插入箭头）。 */
export interface IndependentSyntaxMarker {
  key: string;
  bunsetsuKey: string;
  anchorRange: CharRange;
  kind: IndependentMarkerKind;
  label: string;
  fullLabel: string;
  color: string;
  softBg: string;
  border: string;
  tooltip: string;
}

/** 统一后的范围托盘项（合并词组、从句与主句，按真实嵌套关系分配层级）。 */
export interface SentenceScopeTray {
  key: string;
  sentenceKey: string;
  source: "clause" | "phrase";
  kind: ClauseKind | PhraseKind;
  isMain: boolean;
  headGlobalKey: string;
  grammarKey?: string;
  anchorRange?: CharRange;
  shortLabel: string;
  fullLabel: string;
  color: string;
  softBg: string;
  border: string;
  dashed: boolean;
  /** 本范围包含的有序文节索引（对应句内排好序的文节列表）。 */
  memberIndices: number[];
  /** 本范围包含的文节 globalKey 集合，便于按焦点过滤嵌套链。 */
  memberKeys: Set<string>;
  /** 合并后的连续文节索引段（结构图使用）。 */
  bunsetsuSpans: [number, number][];
  /** 与文节段一一对应的字符区间（正文叠加层使用）。 */
  charRanges: CharRange[];
  /** 逻辑嵌套层级：0 为最内层（贴近文节），越大越靠外。 */
  lane: number;
  /** 若当前名词词组直接包裹唯一连体修饰从句并同行展示，记录该从句 key。 */
  wrappedClauseKey?: string;
  /** 若当前连体修饰从句被外围名词词组直接包裹并同行展示，记录该词组 key。 */
  wrappedByPhraseKey?: string;
  /** 对多段范围，第 k 个空隙（span[k] 与 span[k+1] 之间）是否夹有嵌入从句。 */
  gapHasEmbeddedClause: boolean[];
  tooltip: string;
}

export interface UnifiedBottomTrayInput {
  id: string;
  groupId: string;
  layer: "bunsetsu" | "scope";
  lineIndex: number;
  left: number;
  right: number;
  /** 仅 scope 层使用：来自 buildSentenceScopeTrays 的真实嵌套层级。 */
  logicalLane: number;
  /** 配对同行包裹的另一组 groupId，在轨道分配时免予互相碰撞。 */
  wrappedPairGroupId?: string;
}
