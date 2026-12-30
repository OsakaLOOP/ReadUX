<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { PhysicalRect } from "../../../reader/paged/axis";
import type { CharRange, L7CorpusIndex, L7FocusContext, ParagraphL7Slice } from "../../../reader/syntax/model";
import {
  buildOverlayScene,
  buildSentenceTrayProbeInputs,
  collectArcGroupStartReaches,
  collectNodeRects,
  layoutArcGroup,
  type LogicalMeasuredSegment,
  type LogicalPartNode,
  type OverlayArcItem,
  type OverlayBottomTray,
  type OverlayIndependentAnnotation,
  type OverlayLayoutConstants,
  type OverlayRoleTint,
  type OverlaySimplifiedDecoration,
  type UnifiedEdgeSet,
} from "../../../reader/syntax/overlayLayout";
import { lineStrutsEqual, overlapsRange as overlaps } from "../../../reader/syntax/overlayGeometry";
import type { LineStrutSpec, ParagraphSyntaxMetrics, SyntaxDisplayOptions } from "../../../reader/syntax/options";
import SyntaxOverlaySvg from "./SyntaxOverlaySvg.vue";
import { useSyntaxOverlayInteraction } from "./useSyntaxOverlayInteraction";

const SCROLL_LAYOUT_CONSTANTS: OverlayLayoutConstants = {
  rubyClearance: 9,
  plainClearance: 3.5,
  railGap: 11,
  arcStep: 19,
  baseFontSize: 9.2,
  portStepPx: 3.8,
  portMaxSpanPx: 11,
  allowOffPageProxy: false,
};

const props = defineProps<{
  container: HTMLElement | null;
  corpus: L7CorpusIndex;
  paraRange: CharRange;
  slice: ParagraphL7Slice;
  focus: L7FocusContext | null;
  /** 来自侧栏或下方语法结构图的悬停高亮区间（支持多段非连续区间）。 */
  hoveredHighlightRanges?: CharRange[] | null;
  /** 来自下方语法结构图的悬停关系边 key，用于跨组件同步高亮。 */
  externalHoveredEdgeKey?: string | null;
  /** 当前焦点激活的 L9 构式范围（仅做正文轻量范围高亮，不增设底部托盘）。 */
  activeConstruction?: { skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null;
  options: SyntaxDisplayOptions;
  layoutVersion: number;
  baseLineHeightPx?: number;
  resetMetricsOnUnmount?: boolean;
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  selectGrammar: [payload: { grammarKey: string; range: CharRange }];
  hoverEdge: [edgeKey: string | null];
  hoverRanges: [ranges: CharRange[] | null];
  metrics: [payload: ParagraphSyntaxMetrics];
}>();

const svgWidth = ref(0);
const svgHeight = ref(0);
const roleTints = shallowRef<OverlayRoleTint[]>([]);
const bottomTrays = shallowRef<OverlayBottomTray[]>([]);
const arcs = shallowRef<OverlayArcItem[]>([]);
const independentAnnotations = shallowRef<OverlayIndependentAnnotation[]>([]);
const simplifiedDecorations = shallowRef<OverlaySimplifiedDecoration[]>([]);

const {
  localHoveredEdgeKey,
  hoveredArcHighlights,
  externalEdgeHighlights,
  activeHoveredEdgeKey,
  orderedArcs,
  clearHoverState,
  handleArcHover,
  handleArcLeave,
  handleIndependentHover,
  refreshExternalEdgeHighlights: refreshExternalEdgeHighlightsCore,
  handleTrayClick,
  handleArcPillClick,
  handleSimplifiedClick,
} = useSyntaxOverlayInteraction<PhysicalRect, OverlayArcItem, OverlayIndependentAnnotation>({
  arcs,
  externalHoveredEdgeKey: () => props.externalHoveredEdgeKey,
  insideHoverSelector: ".reader-view__paragraph-text",
  emitHoverEdge: (edgeKey) => emit("hoverEdge", edgeKey),
  emitHoverRanges: (ranges) => emit("hoverRanges", ranges),
  emitFocusRange: (range) => emit("focusRange", range),
  emitSelectGrammar: (payload) => emit("selectGrammar", payload),
});

let resizeObserver: ResizeObserver | null = null;
let rafId: number | null = null;
let recomputeGeneration = 0;
let overlayDisposed = false;
let lastMeasuredStageWidth = 0;
let lastMeasuredStageHeight = 0;
let lastTopPad = 0;
let lastBottomPad = 0;
let lastMinLineHeight = 0;
let lastLineStruts: Record<string, LineStrutSpec> = {};
let cachedOverlaySnapshot: {
  partNodes: LogicalPartNode[];
  lineTops: number[];
  unifiedEdges: UnifiedEdgeSet["edges"];
} | null = null;

function measureRangeSegments(
  partNodes: LogicalPartNode[],
  range: CharRange,
  containerRect: DOMRect,
  lineTops: number[],
): LogicalMeasuredSegment[] {
  const raw: { left: number; right: number; top: number; bottom: number; hasRuby: boolean }[] = [];
  for (const node of partNodes) {
    if (node.end <= range[0] || node.start >= range[1]) continue;
    for (const r of collectNodeRects(node, range)) {
      if (r.width < 0.5 || r.height < 0.5) continue;
      raw.push({
        left: r.left - containerRect.left,
        right: r.right - containerRect.left,
        top: r.top - containerRect.top,
        bottom: r.bottom - containerRect.top,
        hasRuby: node.hasRuby,
      });
    }
  }
  if (!raw.length) return [];

  const byLine = new Map<number, LogicalMeasuredSegment>();
  for (const r of raw) {
    let lineIndex = lineTops.findIndex((t) => Math.abs(t - r.top) < 12);
    if (lineIndex < 0) {
      lineTops.push(r.top);
      lineTops.sort((a, b) => a - b);
      lineIndex = lineTops.findIndex((t) => Math.abs(t - r.top) < 12);
    }
    const existing = byLine.get(lineIndex);
    if (!existing) {
      const rect: PhysicalRect = {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        width: r.right - r.left,
        height: r.bottom - r.top,
      };
      byLine.set(lineIndex, {
        lineIndex,
        rect,
        inlineStart: rect.left,
        inlineEnd: rect.right,
        inlineMid: (rect.left + rect.right) / 2,
        blockStart: rect.top,
        blockEnd: rect.bottom,
        hasRuby: r.hasRuby,
      });
    } else {
      const left = Math.min(existing.rect.left, r.left);
      const right = Math.max(existing.rect.right, r.right);
      const top = Math.min(existing.rect.top, r.top);
      const bottom = Math.max(existing.rect.bottom, r.bottom);
      existing.rect = { left, right, top, bottom, width: right - left, height: bottom - top };
      existing.inlineStart = left;
      existing.inlineEnd = right;
      existing.inlineMid = (left + right) / 2;
      existing.blockStart = top;
      existing.blockEnd = bottom;
      existing.hasRuby = existing.hasRuby || r.hasRuby;
    }
  }
  return [...byLine.values()].sort((a, b) => a.lineIndex - b.lineIndex || a.inlineStart - b.inlineStart);
}

function refreshExternalEdgeHighlights() {
  const snap = cachedOverlaySnapshot;
  const container = props.container;
  if (!snap || !container) {
    externalEdgeHighlights.value = [];
    return;
  }
  const containerRect = container.getBoundingClientRect();
  const lineTops = [...snap.lineTops];
  const measure = (range: CharRange) =>
    measureRangeSegments(snap.partNodes, range, containerRect, lineTops).map((s) => s.rect);
  refreshExternalEdgeHighlightsCore(snap.unifiedEdges, (extEdge) => ({
    srcRects: extEdge.fullSourceRanges.flatMap((r) => (overlaps(r, props.paraRange) ? measure(r) : [])),
    markerRects: extEdge.markerRanges.flatMap((r) => (overlaps(r, props.paraRange) ? measure(r) : [])),
    tgtRects: overlaps(extEdge.targetRange, props.paraRange) ? measure(extEdge.targetRange) : [],
  }));
}

function recompute(settlePass = 0) {
  const generation = ++recomputeGeneration;
  const container = props.container;
  if (!container) {
    cachedOverlaySnapshot = null;
    lastMeasuredStageWidth = 0;
    lastMeasuredStageHeight = 0;
    roleTints.value = [];
    externalEdgeHighlights.value = [];
    bottomTrays.value = [];
    arcs.value = [];
    independentAnnotations.value = [];
    simplifiedDecorations.value = [];
    return;
  }

  const containerRect = container.getBoundingClientRect();
  lastMeasuredStageWidth = containerRect.width;
  lastMeasuredStageHeight = containerRect.height;
  svgWidth.value = Math.ceil(containerRect.width);
  svgHeight.value = Math.ceil(containerRect.height);

  const elements = container.querySelectorAll<HTMLElement>("[data-char-start][data-char-end]");
  const partNodes: LogicalPartNode[] = [];
  const lineTops: number[] = [];

  elements.forEach((el) => {
    const start = Number(el.dataset.charStart);
    const end = Number(el.dataset.charEnd);
    if (!Number.isFinite(start) || !Number.isFinite(end)) return;
    const rubyEl = el.closest("ruby");
    const hasRuby = Boolean(rubyEl && rubyEl.querySelector("rt"));
    const cachedRects = Array.from(el.getClientRects());
    partNodes.push({ el, start, end, hasRuby, cachedRects });
    const first = cachedRects[0];
    if (first && first.width > 0.5) {
      const top = first.top - containerRect.top;
      if (!lineTops.some((t) => Math.abs(t - top) < 12)) lineTops.push(top);
    }
  });
  lineTops.sort((a, b) => a - b);

  const lineMinBlockStart = new Map<number, number>();
  const lineMaxBlockEnd = new Map<number, number>();
  const lineHasRuby = new Map<number, boolean>();
  let glyphHeight = 22;
  for (const node of partNodes) {
    const r = node.cachedRects?.[0];
    if (!r || r.width < 0.5) continue;
    const top = r.top - containerRect.top;
    const bottom = r.bottom - containerRect.top;
    const idx = lineTops.findIndex((t) => Math.abs(t - top) < 12);
    if (idx < 0) continue;
    if (node.hasRuby) lineHasRuby.set(idx, true);
    const prevTop = lineMinBlockStart.get(idx);
    lineMinBlockStart.set(idx, prevTop === undefined ? top : Math.min(prevTop, top));
    lineMaxBlockEnd.set(idx, Math.max(lineMaxBlockEnd.get(idx) ?? 0, bottom));
    glyphHeight = Math.max(glyphHeight, Math.min(48, Math.ceil(r.height)));
  }

  const measure = (range: CharRange) =>
    measureRangeSegments(partNodes, range, containerRect, lineTops);

  const constructions = props.slice.constructions ?? props.corpus.constructions;
  const clauseRelations = props.slice.clauseRelations ?? props.corpus.clauseRelations;
  const relationExplanations = props.slice.relationExplanations ?? props.corpus.relationExplanations;

  const scene = buildOverlayScene({
    writingMode: "horizontal-tb",
    svgWidth: svgWidth.value,
    svgHeight: svgHeight.value,
    visibleRange: props.paraRange,
    partNodes,
    lineMinBlockStart,
    lineMaxBlockEnd,
    visibleBunsetsu: props.slice.bunsetsu,
    corpus: props.corpus,
    focus: props.focus,
    hoveredRanges: props.hoveredHighlightRanges,
    options: props.options,
    activeConstruction: props.activeConstruction,
    caseRelations: props.slice.caseRelations,
    modifications: props.slice.modifications,
    coordinations: props.slice.coordinations ?? [],
    quoteScopes: props.slice.quoteScopes,
    logicalSentences: props.slice.logicalSentences,
    constructions: constructions ?? [],
    clauseRelations: clauseRelations ?? [],
    relationExplanations: relationExplanations ?? [],
    suppressedRelations: props.slice.suppressedRelations ?? props.corpus.suppressedRelations ?? [],
    morphologyGroups: props.slice.morphologyGroups ?? [],
    measure,
    constants: SCROLL_LAYOUT_CONSTANTS,
  });

  cachedOverlaySnapshot = { partNodes, lineTops, unifiedEdges: scene.unifiedEdges };

  // 仅针对当前激活句涉及的视觉行动态计算每行所需的上/下净空，其余行保持原排版不变。
  const hasAnyActiveOption =
    props.options.highlight === "focus" || props.options.showBunsetsu || props.options.showClauses;
  const sentenceLineIndices = new Set<number>();
  if (hasAnyActiveOption && scene.effectiveLogicalSentence) {
    for (const bKey of scene.effectiveLogicalSentence.bunsetsuGlobalKeys) {
      const b = props.corpus.bunsetsuByKey.get(bKey);
      if (!b || !overlaps(b.globalRange, props.paraRange)) continue;
      for (const seg of measure(b.globalRange)) sentenceLineIndices.add(seg.lineIndex);
    }
  }
  for (const tray of scene.bottomTrays) {
    for (const seg of measure(tray.range)) sentenceLineIndices.add(seg.lineIndex);
  }

  const envTopReach = new Map<number, number>(scene.lineStartReach);
  const envBottomReach = new Map<number, number>(scene.lineEndReach);

  if (!scene.isHoverPreview && hasAnyActiveOption && scene.effectiveLogicalSentence) {
    const sentKeys = scene.effectiveLogicalSentence.bunsetsuGlobalKeys;
    if (props.options.highlight === "focus") {
      for (const bKey of sentKeys) {
        if (bKey === scene.effectiveFocusBunsetsuKey) continue;
        const bEdges = scene.unifiedEdges.filter(
          (e) =>
            (e.srcKey === bKey || e.tgtKey === bKey)
            && (!scene.sentenceBunsetsuKeys || (scene.sentenceBunsetsuKeys.has(e.srcKey) && scene.sentenceBunsetsuKeys.has(e.tgtKey))),
        );
        const bMarkers = scene.independentMarkers.filter((m) => m.bunsetsuKey === bKey);
        if (!bEdges.length && !bMarkers.length) continue;
        const layout = layoutArcGroup({
          writingMode: "horizontal-tb",
          inlineAxisLength: svgWidth.value,
          edges: bEdges,
          markers: bMarkers,
          measure,
          constants: SCROLL_LAYOUT_CONSTANTS,
        });
        const { reachByLine } = collectArcGroupStartReaches({
          layout,
          lineMinBlockStart,
          constants: SCROLL_LAYOUT_CONSTANTS,
        });
        for (const [idx, reach] of reachByLine.entries()) {
          envTopReach.set(idx, Math.max(envTopReach.get(idx) ?? 0, reach));
        }
      }
    }

    const { perBunsetsuEndReach } = buildSentenceTrayProbeInputs({
      sentKeys,
      visibleRange: props.paraRange,
      partNodes,
      corpus: props.corpus,
      options: props.options,
      sentenceScopeTrays: scene.sentenceScopeTrays,
      measure,
      reachMode: "scroll",
    });
    for (const reachMap of perBunsetsuEndReach.values()) {
      for (const [idx, reach] of reachMap.entries()) {
        envBottomReach.set(idx, Math.max(envBottomReach.get(idx) ?? 0, reach));
      }
    }
  }

  const lastLineIndex = lineTops.length - 1;
  const line0Top = lineMinBlockStart.get(0) ?? 0;
  const line0EnvTop = sentenceLineIndices.has(0) ? (envTopReach.get(0) ?? 0) : 0;
  const needTopFromEnv = line0EnvTop > line0Top ? Math.min(160, Math.ceil(line0EnvTop - line0Top) + 6) : 0;
  const needTop = Math.max(
    scene.minArcBlockExtent < 0 ? Math.min(160, Math.ceil(-scene.minArcBlockExtent) + 6) : 0,
    needTopFromEnv,
  );

  const lastLineEnvBottom =
    lastLineIndex >= 0 && sentenceLineIndices.has(lastLineIndex)
      ? (envBottomReach.get(lastLineIndex) ?? 0)
      : 0;
  const lastLineBottomY =
    lastLineIndex >= 0 ? (lineMaxBlockEnd.get(lastLineIndex) ?? svgHeight.value) : svgHeight.value;
  const envMaxBottomY = lastLineEnvBottom > 0 ? lastLineBottomY + lastLineEnvBottom + 4 : svgHeight.value;
  const effectiveMaxBottomY = Math.max(svgHeight.value, scene.maxTrayBlockExtent, envMaxBottomY);
  const needBottom =
    effectiveMaxBottomY > svgHeight.value
      ? Math.min(160, Math.ceil(effectiveMaxBottomY - svgHeight.value) + 6)
      : 0;

  const nextLineStruts: Record<string, LineStrutSpec> = {};
  if (!scene.isHoverPreview && lineTops.length >= 2 && sentenceLineIndices.size > 0) {
    const baseLinePx = props.baseLineHeightPx && props.baseLineHeightPx > glyphHeight
      ? props.baseLineHeightPx
      : glyphHeight * 1.45;
    const naturalHalfLeading = Math.max(0, (baseLinePx - glyphHeight) / 2);
    const descentPx = Math.ceil(glyphHeight * 0.22);
    const ascentPx = Math.ceil(glyphHeight * 0.82);

    const anchorPartByLine = new Map<number, string>();
    const fallbackPartByLine = new Map<number, string>();
    for (const node of partNodes) {
      const partKey = node.el.dataset.partKey;
      if (!partKey) continue;
      const capsuleEl = node.el.closest(".reader-capsule");
      const capsuleParts = capsuleEl ? capsuleEl.querySelectorAll("[data-part-key]") : null;
      if (capsuleParts && capsuleParts[capsuleParts.length - 1] !== node.el) continue;
      const rects = (node.cachedRects ?? Array.from(node.el.getClientRects())).filter(
        (r) => r.width >= 0.5 && r.height >= 0.5,
      );
      if (!rects.length) continue;
      const lineIndices = rects.map((r) => {
        const top = r.top - containerRect.top;
        return lineTops.findIndex((t) => Math.abs(t - top) < 12);
      });
      const firstIdx = lineIndices[0];
      const lastIdx = lineIndices[lineIndices.length - 1];
      if (lastIdx >= 0 && !fallbackPartByLine.has(lastIdx)) {
        fallbackPartByLine.set(lastIdx, partKey);
      }
      if (firstIdx >= 0 && lineIndices.every((idx) => idx === firstIdx) && !node.hasRuby && !anchorPartByLine.has(firstIdx)) {
        anchorPartByLine.set(firstIdx, partKey);
      }
    }

    for (const lineIdx of sentenceLineIndices) {
      if (lineIdx < 0 || lineIdx > lastLineIndex) continue;
      const topReach = lineIdx > 0 ? (envTopReach.get(lineIdx) ?? 0) : 0;
      const botReach = lineIdx < lastLineIndex ? (envBottomReach.get(lineIdx) ?? 0) : 0;
      const nextHasRuby = lineIdx < lastLineIndex && Boolean(lineHasRuby.get(lineIdx + 1));
      const abovePx = topReach > naturalHalfLeading ? Math.ceil(topReach + 4) : 0;
      const belowPx =
        botReach > naturalHalfLeading
          ? Math.ceil(botReach + 4 + (nextHasRuby ? 5 : 0))
          : 0;
      if (abovePx <= 0 && belowPx <= 0) continue;
      const anchorKey = anchorPartByLine.get(lineIdx) ?? fallbackPartByLine.get(lineIdx);
      if (!anchorKey) continue;
      const effectiveAscent = abovePx > 0 ? ascentPx : Math.max(1, Math.floor(glyphHeight * 0.45));
      const effectiveDescent = belowPx > 0 ? descentPx : Math.max(1, Math.floor(glyphHeight * 0.12));
      nextLineStruts[anchorKey] = {
        heightPx: abovePx + effectiveAscent + effectiveDescent + belowPx,
        verticalAlignPx: -(belowPx + effectiveDescent),
      };
    }
  }

  const metricsChanged =
    !scene.isHoverPreview
    && (
      Math.abs(needTop - lastTopPad) >= 2
      || Math.abs(needBottom - lastBottomPad) >= 2
      || lastMinLineHeight !== 0
      || !lineStrutsEqual(lastLineStruts, nextLineStruts, 2)
    );
  if (metricsChanged) {
    lastTopPad = needTop;
    lastBottomPad = needBottom;
    lastMinLineHeight = 0;
    lastLineStruts = nextLineStruts;
    emit("metrics", {
      topPadding: needTop,
      bottomPadding: needBottom,
      minLineHeightPx: 0,
      lineStruts: Object.keys(nextLineStruts).length ? nextLineStruts : undefined,
    });
    if (settlePass < 1) {
      void nextTick().then(() => {
        if (overlayDisposed || generation !== recomputeGeneration) return;
        recompute(settlePass + 1);
      });
      return;
    }
  }

  if (localHoveredEdgeKey.value && !scene.arcs.some((a) => a.edgeKey === localHoveredEdgeKey.value)) {
    clearHoverState();
    emit("hoverEdge", null);
  }

  roleTints.value = scene.roleTints;
  bottomTrays.value = scene.bottomTrays;
  arcs.value = scene.arcs;
  independentAnnotations.value = scene.independentAnnotations;
  simplifiedDecorations.value = scene.simplifiedDecorations;
  if (props.options.highlight === "off" && props.hoveredHighlightRanges?.length) {
    const rects = props.hoveredHighlightRanges.flatMap((r) => measure(r).map((s) => s.rect));
    hoveredArcHighlights.value = rects.length
      ? [
          {
            key: "range-hover",
            rects,
            fill: "rgba(37, 99, 235, 0.12)",
            stroke: "transparent",
            expand: 0,
          },
        ]
      : [];
  } else if (hoveredArcHighlights.value.some((hl) => hl.key === "range-hover")) {
    hoveredArcHighlights.value = [];
  }
  refreshExternalEdgeHighlights();
}

function scheduleRecompute() {
  if (rafId !== null) cancelAnimationFrame(rafId);
  rafId = requestAnimationFrame(() => {
    rafId = null;
    recompute();
  });
}

watch(
  () => [
    props.container,
    props.paraRange[0],
    props.paraRange[1],
    props.slice,
    props.focus,
    props.options.highlight,
    props.options.showBunsetsu,
    props.options.showClauses,
    props.layoutVersion,
    props.baseLineHeightPx,
    props.activeConstruction,
  ],
  () => {
    clearHoverState();
    recompute();
  },
  { immediate: true, flush: "post" },
);

watch(
  () => props.hoveredHighlightRanges,
  (next) => {
    if (next?.length) {
      clearHoverState();
    }
    scheduleRecompute();
  },
  { flush: "post" },
);

watch(
  () => props.externalHoveredEdgeKey,
  () => {
    refreshExternalEdgeHighlights();
  },
  { flush: "post" },
);

watch(
  () => props.container,
  (el) => {
    resizeObserver?.disconnect();
    resizeObserver = null;
    if (el) {
      resizeObserver = new ResizeObserver((entries) => {
        const entry = entries[0];
        const rect = entry?.borderBoxSize?.[0];
        const nextW = rect ? rect.inlineSize : el.getBoundingClientRect().width;
        const nextH = rect ? rect.blockSize : el.getBoundingClientRect().height;
        if (
          Math.abs(nextW - lastMeasuredStageWidth) < 0.5
          && Math.abs(nextH - lastMeasuredStageHeight) < 0.5
        ) {
          return;
        }
        scheduleRecompute();
      });
      resizeObserver.observe(el, { box: "border-box" });
    }
  },
  { immediate: true },
);

onMounted(() => {
  if (document.fonts && document.fonts.status !== "loaded") {
    void document.fonts.ready.then(() => {
      if (!overlayDisposed) scheduleRecompute();
    });
  }
});

onBeforeUnmount(() => {
  overlayDisposed = true;
  if (rafId !== null) cancelAnimationFrame(rafId);
  resizeObserver?.disconnect();
  if (props.resetMetricsOnUnmount && (lastTopPad || lastBottomPad || lastMinLineHeight || Object.keys(lastLineStruts).length)) {
    lastTopPad = 0;
    lastBottomPad = 0;
    lastMinLineHeight = 0;
    lastLineStruts = {};
    emit("metrics", { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0, lineStruts: undefined });
  }
});
</script>

<template>
  <SyntaxOverlaySvg
    :width="svgWidth"
    :height="svgHeight"
    :role-tints="roleTints"
    :bottom-trays="bottomTrays"
    :ordered-arcs="orderedArcs"
    :independent-annotations="independentAnnotations"
    :simplified-decorations="simplifiedDecorations"
    :external-edge-highlights="externalEdgeHighlights"
    :hovered-arc-highlights="hoveredArcHighlights"
    :active-hovered-edge-key="activeHoveredEdgeKey"
    @hover-ranges="emit('hoverRanges', $event)"
    @tray-hover="emit('hoverRanges', $event ? [$event.range] : null)"
    @tray-click="handleTrayClick($event)"
    @arc-hover="handleArcHover($event)"
    @arc-leave="handleArcLeave($event)"
    @arc-pill-click="handleArcPillClick($event)"
    @proxy-click="emit('focusRange', $event.srcAnchorRange)"
    @independent-hover="handleIndependentHover($event)"
    @independent-click="emit('focusRange', $event.anchorRange)"
    @simplified-click="handleSimplifiedClick($event)"
  />
</template>
