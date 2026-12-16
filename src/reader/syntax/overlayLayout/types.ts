// 连续端与分页端句法叠层共用的逻辑坐标、视觉图元与布局常量定义。

import type { BookWritingMode } from "../../ast/types";
import type {
  GlobalClauseRelationRef,
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
  GlobalSuppressedRelation,
  SimplifiedGrammarDecoration,
} from "../../construction/model";
import type { PhysicalRect } from "../../paged/axis";
import type { SyntaxDisplayOptions } from "../options";
import type {
  CharRange,
  GlobalBunsetsu,
  GlobalCaseRelation,
  GlobalCoordination,
  GlobalLogicalSentence,
  GlobalModification,
  GlobalQuoteScope,
  L7CorpusIndex,
  L7FocusContext,
} from "../types";
import type {
  buildUnifiedSyntaxEdges,
  buildSentenceScopeTrays,
} from "../model";

export interface LogicalPartNode {
  el: HTMLElement;
  start: number;
  end: number;
  hasRuby: boolean;
  cachedRects?: DOMRect[];
}

export interface LogicalMeasuredSegment {
  lineIndex: number;
  rect: PhysicalRect;
  inlineStart: number;
  inlineEnd: number;
  inlineMid: number;
  blockStart: number;
  blockEnd: number;
  hasRuby: boolean;
}

export type MeasureSegmentsFn = (range: CharRange) => LogicalMeasuredSegment[];

export interface OverlayRoleTintItem {
  x: number;
  y: number;
  width: number;
  height: number;
  lineX1: number;
  lineY1: number;
  lineX2: number;
  lineY2: number;
}

export interface OverlayRoleTint {
  key: string;
  items: OverlayRoleTintItem[];
  fill: string;
  bottomStroke: string;
  dashedBottom?: boolean;
  isRoot?: boolean;
  rootDot?: { x: number; y: number };
  tooltip: string;
}

export interface OverlayBottomTray {
  key: string;
  x: number;
  y: number;
  width: number;
  height: number;
  rx: number;
  color: string;
  fill: string;
  border: string;
  dashed: boolean;
  label: string;
  labelX: number;
  labelY: number;
  labelFontSize: number;
  showLabel: boolean;
  verticalLabel: boolean;
  range: CharRange;
  tooltip: string;
  bridgePath?: string;
  wrappedRole?: "outer" | "inner";
  grammarKey?: string;
  anchorRange?: CharRange;
}

export interface OverlaySimplifiedDecorationItem {
  lineX1: number;
  lineY1: number;
  lineX2: number;
  lineY2: number;
  hitX: number;
  hitY: number;
  hitW: number;
  hitH: number;
}

export interface OverlaySimplifiedDecoration {
  key: string;
  grammarKey: string;
  category: SimplifiedGrammarDecoration["category"];
  items: OverlaySimplifiedDecorationItem[];
  anchorRange: CharRange;
  allRanges: CharRange[];
  stroke: string;
  dashed: boolean;
  tooltip: string;
}

export interface OverlayArcItem {
  key: string;
  edgeKey: string;
  variant: "same-line" | "cross-src" | "cross-tgt";
  kind: "case" | "mod" | "coord" | "dep" | "construction";
  path: string;
  color: string;
  sourceColor: string;
  sourceSoftBg: string;
  targetColor: string;
  dashed: boolean;
  crossLine: boolean;
  lane: number;
  label: string;
  labelFontSize: number;
  labelX: number;
  labelY: number;
  pillW: number;
  pillH: number;
  srcDot?: { x: number; y: number };
  arrowPoints?: string;
  proxyChip?: {
    label: string;
    x: number;
    y: number;
    width: number;
    height: number;
    fontSize: number;
    fullSurface: string;
  };
  srcAnchorRange: CharRange;
  fullSourceRanges: CharRange[];
  markerRanges: CharRange[];
  targetRange: CharRange;
  sourceHighlightRects: PhysicalRect[];
  markerHighlightRects: PhysicalRect[];
  targetHighlightRects: PhysicalRect[];
  tooltip: string;
  grammarKey?: string;
}

export interface OverlayIndependentAnnotation {
  key: string;
  bunsetsuKey: string;
  anchorRange: CharRange;
  path: string;
  arrowPoints: string;
  color: string;
  softBg: string;
  label: string;
  labelFontSize: number;
  labelX: number;
  labelY: number;
  pillW: number;
  pillH: number;
  highlightRects: PhysicalRect[];
  tooltip: string;
}

export interface OverlayHighlightGroup {
  key: string;
  rects: PhysicalRect[];
  fill: string;
  stroke: string;
  strokeDash?: string;
  expand?: number;
}

export interface OverlayLayoutConstants {
  rubyClearance: number;
  plainClearance: number;
  railGap: number;
  arcStep: number;
  baseFontSize: number;
  portStepPx: number;
  portMaxSpanPx: number;
  allowOffPageProxy: boolean;
}

export type UnifiedEdgeSet = ReturnType<typeof buildUnifiedSyntaxEdges>;
export type SentenceScopeTrayList = ReturnType<typeof buildSentenceScopeTrays>;

export interface OverlaySceneInput {
  writingMode: BookWritingMode;
  svgWidth: number;
  svgHeight: number;
  visibleRange: CharRange;
  partNodes: LogicalPartNode[];
  lineMinBlockStart: Map<number, number>;
  lineMaxBlockEnd: Map<number, number>;
  visibleBunsetsu: GlobalBunsetsu[];
  corpus: L7CorpusIndex;
  focus: L7FocusContext | null;
  hoveredRanges?: CharRange[] | null;
  options: SyntaxDisplayOptions;
  activeConstruction?: { skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null;
  edgeSet?: UnifiedEdgeSet;
  caseRelations: GlobalCaseRelation[];
  modifications: GlobalModification[];
  coordinations: GlobalCoordination[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  constructions: GlobalConstructionOccurrence[];
  clauseRelations: GlobalClauseRelationRef[];
  relationExplanations: GlobalRelationExplanation[];
  suppressedRelations?: GlobalSuppressedRelation[];
  morphologyGroups: GlobalMorphologyGroup[];
  measure: MeasureSegmentsFn;
  constants: OverlayLayoutConstants;
}

export interface OverlaySceneOutput {
  unifiedEdges: UnifiedEdgeSet["edges"];
  primaryEdgeBySrc: UnifiedEdgeSet["primaryEdgeBySrc"];
  independentMarkers: UnifiedEdgeSet["independentMarkers"];
  independentByKey: UnifiedEdgeSet["independentByKey"];
  activeEdges: UnifiedEdgeSet["edges"];
  roleTargetKeys: Set<string>;
  sentenceBunsetsuKeys: Set<string> | null;
  effectiveFocusBunsetsuKey: string | null;
  effectiveLogicalSentence: GlobalLogicalSentence | null;
  hoveredBunsetsuList: GlobalBunsetsu[];
  isHoverPreview: boolean;
  effectiveShowHighlight: boolean;
  roleTints: OverlayRoleTint[];
  bottomTrays: OverlayBottomTray[];
  sentenceScopeTrays: SentenceScopeTrayList;
  arcs: OverlayArcItem[];
  independentAnnotations: OverlayIndependentAnnotation[];
  simplifiedDecorations: OverlaySimplifiedDecoration[];
  lineStartReach: Map<number, number>;
  lineEndReach: Map<number, number>;
  minArcBlockExtent: number;
  maxTrayBlockExtent: number;
}
