import { computed, ref, shallowRef, type Ref } from "vue";
import { colorWithAlpha } from "../../../reader/syntax/overlayGeometry";
import type { CharRange, UnifiedSyntaxEdge } from "../../../reader/syntax/model";

export interface OverlayArcInteractable<TRect> {
  key: string;
  edgeKey: string;
  color: string;
  sourceColor: string;
  targetColor: string;
  srcAnchorRange: CharRange;
  markerRanges: CharRange[];
  targetRange: CharRange;
  sourceHighlightRects: TRect[];
  markerHighlightRects: TRect[];
  targetHighlightRects: TRect[];
  grammarKey?: string;
}

export interface OverlayIndependentInteractable<TRect> {
  key: string;
  anchorRange: CharRange;
  color: string;
  softBg: string;
  highlightRects: TRect[];
}

export interface OverlayTrayInteractable {
  key: string;
  color: string;
  range: CharRange;
  grammarKey?: string;
  anchorRange?: CharRange;
}

export interface OverlaySimplifiedInteractable {
  grammarKey: string;
  anchorRange: CharRange;
  allRanges: CharRange[];
}

export interface OverlayHighlightBox<TRect> {
  key: string;
  rects: TRect[];
  fill: string;
  stroke: string;
  strokeDash?: string;
  expand?: number;
}

/**
 * 滚动端与分页端句法叠加层共享的交互状态与事件派发逻辑：
 * 管理本地/外部边悬停同步、三段高亮矩形盒生成，以及弧线、托盘与简化装饰的统一下钻派发。
 */
export function useSyntaxOverlayInteraction<
  TRect,
  TArc extends OverlayArcInteractable<TRect>,
  TInd extends OverlayIndependentInteractable<TRect>,
>(params: {
  arcs: Ref<TArc[]>;
  externalHoveredEdgeKey: () => string | null | undefined;
  insideHoverSelector: string;
  emitHoverEdge: (edgeKey: string | null) => void;
  emitHoverRanges: (ranges: CharRange[] | null) => void;
  emitFocusRange: (range: CharRange) => void;
  emitSelectGrammar: (payload: { grammarKey: string; range: CharRange }) => void;
}) {
  const localHoveredEdgeKey = ref<string | null>(null);
  const hoveredArcHighlights = shallowRef<OverlayHighlightBox<TRect>[]>([]);
  const externalEdgeHighlights = shallowRef<OverlayHighlightBox<TRect>[]>([]);

  const activeHoveredEdgeKey = computed(
    () => localHoveredEdgeKey.value ?? params.externalHoveredEdgeKey() ?? null,
  );

  /** 悬停弧线置于绘制顺序末尾（跨行关系两端同步置顶），防止被其余弧线遮盖。 */
  const orderedArcs = computed(() => {
    const key = activeHoveredEdgeKey.value;
    if (!key) return params.arcs.value;
    const rest: TArc[] = [];
    const hovered: TArc[] = [];
    for (const arc of params.arcs.value) {
      if (arc.edgeKey === key) hovered.push(arc);
      else rest.push(arc);
    }
    return hovered.length ? [...rest, ...hovered] : params.arcs.value;
  });

  function clearHoverState() {
    localHoveredEdgeKey.value = null;
    hoveredArcHighlights.value = [];
  }

  function handleArcHover(arc: TArc | null) {
    localHoveredEdgeKey.value = arc?.edgeKey ?? null;
    params.emitHoverEdge(arc?.edgeKey ?? null);
    if (!arc) {
      hoveredArcHighlights.value = [];
      return;
    }
    const boxes: OverlayHighlightBox<TRect>[] = [];
    if (arc.sourceHighlightRects.length) {
      boxes.push({
        key: "arc-hover-src",
        rects: arc.sourceHighlightRects,
        fill: colorWithAlpha(arc.sourceColor, 0.13),
        stroke: arc.sourceColor,
        expand: -0.25,
      });
    }
    if (arc.markerHighlightRects.length) {
      boxes.push({
        key: "arc-hover-marker",
        rects: arc.markerHighlightRects,
        fill: colorWithAlpha(arc.color, 0.16),
        stroke: arc.color,
        expand: -0.25,
      });
    }
    if (arc.targetHighlightRects.length) {
      boxes.push({
        key: "arc-hover-tgt",
        rects: arc.targetHighlightRects,
        fill: colorWithAlpha(arc.targetColor, 0.14),
        stroke: arc.targetColor,
        expand: -0.25,
      });
    }
    hoveredArcHighlights.value = boxes;
  }

  function handleArcLeave(event: MouseEvent) {
    handleArcHover(null);
    const related = event.relatedTarget;
    if (
      !(related instanceof Element)
      || (!related.closest(params.insideHoverSelector) && !related.closest(".l7-overlay-svg"))
    ) {
      params.emitHoverRanges(null);
    }
  }

  function handleIndependentHover(ind: TInd | null) {
    localHoveredEdgeKey.value = null;
    if (!ind) {
      hoveredArcHighlights.value = [];
      return;
    }
    hoveredArcHighlights.value = ind.highlightRects.length
      ? [
          {
            key: `ind-hover:${ind.key}`,
            rects: ind.highlightRects,
            fill: ind.softBg,
            stroke: ind.color,
            expand: -0.25,
          },
        ]
      : [];
  }

  function refreshExternalEdgeHighlights(
    unifiedEdges: UnifiedSyntaxEdge[] | null | undefined,
    measureEdgeRects: (edge: UnifiedSyntaxEdge) => {
      srcRects: TRect[];
      markerRects: TRect[];
      tgtRects: TRect[];
    },
  ) {
    const extKey = params.externalHoveredEdgeKey();
    if (!unifiedEdges || !extKey || localHoveredEdgeKey.value) {
      externalEdgeHighlights.value = [];
      return;
    }
    const extEdge = unifiedEdges.find((e) => e.key === extKey);
    if (!extEdge) {
      externalEdgeHighlights.value = [];
      return;
    }
    const { srcRects, markerRects, tgtRects } = measureEdgeRects(extEdge);
    const boxes: OverlayHighlightBox<TRect>[] = [];
    if (srcRects.length) {
      boxes.push({
        key: "ext-arc-src",
        rects: srcRects,
        fill: colorWithAlpha(extEdge.sourceColor, 0.13),
        stroke: extEdge.sourceColor,
        expand: -0.25,
      });
    }
    if (markerRects.length) {
      boxes.push({
        key: "ext-arc-marker",
        rects: markerRects,
        fill: colorWithAlpha(extEdge.color, 0.16),
        stroke: extEdge.color,
        expand: -0.25,
      });
    }
    if (tgtRects.length) {
      boxes.push({
        key: "ext-arc-tgt",
        rects: tgtRects,
        fill: colorWithAlpha(extEdge.targetColor, 0.14),
        stroke: extEdge.targetColor,
        expand: -0.25,
      });
    }
    externalEdgeHighlights.value = boxes;
  }

  function handleTrayClick(tray: OverlayTrayInteractable) {
    if (tray.grammarKey) {
      params.emitSelectGrammar({ grammarKey: tray.grammarKey, range: tray.anchorRange ?? tray.range });
    } else {
      params.emitFocusRange(tray.range);
    }
  }

  function handleArcPillClick(arc: TArc) {
    if (arc.grammarKey) {
      params.emitSelectGrammar({
        grammarKey: arc.grammarKey,
        range: arc.markerRanges[0] ?? arc.srcAnchorRange,
      });
    } else {
      params.emitFocusRange(arc.targetRange);
    }
  }

  function handleSimplifiedClick(dec: OverlaySimplifiedInteractable) {
    params.emitSelectGrammar({ grammarKey: dec.grammarKey, range: dec.anchorRange });
  }

  return {
    localHoveredEdgeKey,
    hoveredArcHighlights,
    externalEdgeHighlights,
    activeHoveredEdgeKey,
    orderedArcs,
    clearHoverState,
    handleArcHover,
    handleArcLeave,
    handleIndependentHover,
    refreshExternalEdgeHighlights,
    handleTrayClick,
    handleArcPillClick,
    handleSimplifiedClick,
  };
}
