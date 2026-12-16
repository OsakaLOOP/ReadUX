// 句法叠层统一布局计算管线：整合焦点解析、角色着色、托盘、弧线与简化装饰。

import { buildUnifiedSyntaxEdges } from "../model";
import { resolveActiveOverlayTargets, resolveOverlayFocusState } from "../overlayGeometry";
import { buildArcsAndIndependent } from "./arcs";
import { buildRoleTints } from "./roleTints";
import { buildSimplifiedDecorations } from "./simplified";
import { buildBottomTrays } from "./trays";
import type { OverlaySceneInput, OverlaySceneOutput } from "./types";

export * from "./arcs";
export * from "./domMeasure";
export * from "./roleTints";
export * from "./simplified";
export * from "./trays";
export * from "./types";

export function buildOverlayScene(input: OverlaySceneInput): OverlaySceneOutput {
  const {
    writingMode,
    svgWidth,
    svgHeight,
    visibleRange,
    partNodes,
    lineMinBlockStart,
    lineMaxBlockEnd,
    visibleBunsetsu,
    corpus,
    focus,
    hoveredRanges,
    options,
    activeConstruction,
    caseRelations,
    modifications,
    coordinations,
    quoteScopes,
    logicalSentences,
    constructions,
    clauseRelations,
    relationExplanations,
    suppressedRelations,
    morphologyGroups,
    measure,
    constants,
  } = input;

  const {
    hoveredBunsetsuList,
    isHoverPreview,
    effectiveFocusBunsetsuKey,
    effectiveLogicalSentence,
  } = resolveOverlayFocusState({
    visibleRange,
    hoveredRanges,
    visibleBunsetsu,
    phrases: corpus.phrases,
    clauses: corpus.clauses,
    logicalSentences: corpus.logicalSentences,
    focusBunsetsuKey: focus?.bunsetsu?.globalKey ?? null,
    lockedSentence: focus?.logicalSentence ?? null,
  });

  const edgeSet =
    input.edgeSet
    ?? buildUnifiedSyntaxEdges({
      bunsetsu: visibleBunsetsu,
      caseRelations,
      modifications,
      coordinations,
      bunsetsuByKey: corpus.bunsetsuByKey,
      quoteScopes,
      logicalSentences,
      constructions,
      clauseRelations,
      relationExplanations,
      suppressedRelations,
    });

  const {
    edges: unifiedEdges,
    primaryEdgeBySrc,
    independentMarkers,
    independentByKey,
  } = edgeSet;

  const showFocusHighlight = options.highlight === "focus";
  const effectiveShowHighlight = showFocusHighlight || isHoverPreview;
  const sentenceBunsetsuKeys = effectiveLogicalSentence
    ? new Set(effectiveLogicalSentence.bunsetsuGlobalKeys)
    : null;

  const { activeEdges, roleTargetKeys } = resolveActiveOverlayTargets({
    showHighlight: effectiveShowHighlight,
    effectiveFocusBunsetsuKey,
    hoveredBunsetsuList,
    unifiedEdges,
    sentenceBunsetsuKeys,
  });

  const roleTints = buildRoleTints({
    writingMode,
    visibleRange,
    visibleBunsetsu,
    corpus,
    roleTargetKeys,
    effectiveShowHighlight,
    activeEdges,
    primaryEdgeBySrc,
    independentByKey,
    activeConstruction,
    measure,
  });

  const {
    bottomTrays,
    sentenceScopeTrays,
    lineEndReach,
    maxTrayBlockExtent,
  } = buildBottomTrays({
    writingMode,
    visibleRange,
    partNodes,
    lineMaxBlockEnd,
    visibleBunsetsu,
    corpus,
    options,
    effectiveFocusBunsetsuKey,
    effectiveLogicalSentence,
    caseRelations,
    modifications,
    constructions,
    relationExplanations,
    morphologyGroups,
    primaryEdgeBySrc,
    independentByKey,
    measure,
  });

  const {
    arcs,
    independentAnnotations,
    lineStartReach,
    minArcBlockExtent,
  } = buildArcsAndIndependent({
    writingMode,
    svgWidth,
    svgHeight,
    lineMinBlockStart,
    activeEdges,
    independentMarkers,
    effectiveShowHighlight,
    effectiveFocusBunsetsuKey,
    hoveredBunsetsuList,
    roleTargetKeys,
    measure,
    constants,
  });

  const simplifiedDecorations = buildSimplifiedDecorations({
    writingMode,
    options,
    visibleRange,
    constructions,
    relationExplanations,
    morphologyGroups,
    measure,
  });

  return {
    unifiedEdges,
    primaryEdgeBySrc,
    independentMarkers,
    independentByKey,
    activeEdges,
    roleTargetKeys,
    sentenceBunsetsuKeys,
    effectiveFocusBunsetsuKey,
    effectiveLogicalSentence,
    hoveredBunsetsuList,
    isHoverPreview,
    effectiveShowHighlight,
    roleTints,
    bottomTrays,
    sentenceScopeTrays,
    arcs,
    independentAnnotations,
    simplifiedDecorations,
    lineStartReach,
    lineEndReach,
    minArcBlockExtent,
    maxTrayBlockExtent,
  };
}
