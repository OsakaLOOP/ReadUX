<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { BookWritingMode } from "../../../reader/ast/types";
import { rectToLogical, type PhysicalRect } from "../../../reader/paged/axis";
import type {
  CharRange,
  GlobalLogicalSentence,
  L7CorpusIndex,
  L7FocusContext,
} from "../../../reader/syntax/model";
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
import { colorWithAlpha, lineStrutsEqual, overlapsRange as overlaps } from "../../../reader/syntax/overlayGeometry";
import type { LineStrutSpec, SyntaxDisplayOptions } from "../../../reader/syntax/options";
import {
  computePagedLineGapAdjustments,
  findOrRegisterPagedLineSlot,
  isRectInClipBounds,
  resolvePagedColBucket,
  resolvePagedStrutSettleDecision,
  type PagedLineSlot,
} from "../../../reader/paged/syntaxHelpers";
import SyntaxOverlaySvg from "../syntax/SyntaxOverlaySvg.vue";
import { useSyntaxOverlayInteraction } from "../syntax/useSyntaxOverlayInteraction";

const PAGED_LAYOUT_CONSTANTS: OverlayLayoutConstants = {
  rubyClearance: 14,
  plainClearance: 4,
  railGap: 10,
  arcStep: 18,
  baseFontSize: 8.8,
  portStepPx: 3.6,
  portMaxSpanPx: 10,
  allowOffPageProxy: true,
};

const props = defineProps<{
  stageViewportEl: HTMLElement | null;
  stageClipEl: HTMLElement | null;
  writingMode: BookWritingMode;
  rubyMode: "all" | "author" | "none";
  corpus: L7CorpusIndex | null;
  focus: L7FocusContext | null;
  sentence: GlobalLogicalSentence | null;
  options: SyntaxDisplayOptions;
  visible: boolean;
  layoutEpoch: number;
  /** 仅触发叠加层重绘而不重置撑杆收敛预算的代次（如视窗平移对齐与选中高亮变化）。 */
  redrawEpoch?: number;
  fontSize?: number;
  lineHeight?: number;
  hoveredEdgeKey?: string | null;
  hoveredRanges?: CharRange[] | null;
  /** 当前焦点激活的 L9 构式范围（仅做正文轻量范围高亮，不增设底部托盘）。 */
  activeConstruction?: { skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null;
  isLensMode?: boolean;
  scopeRange?: [number, number] | null;
  columnCount?: 1 | 2;
  lineStruts?: Record<string, LineStrutSpec>;
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  selectGrammar: [payload: { grammarKey: string; range: CharRange }];
  jumpToOffset: [offset: number];
  hoverEdge: [edgeKey: string | null];
  hoverRanges: [ranges: CharRange[] | null];
  lineStruts: [struts: Record<string, LineStrutSpec>];
  settled: [];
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
  externalHoveredEdgeKey: () => props.hoveredEdgeKey,
  insideHoverSelector: "[data-part-key]",
  emitHoverEdge: (edgeKey) => emit("hoverEdge", edgeKey),
  emitHoverRanges: (ranges) => emit("hoverRanges", ranges),
  emitFocusRange: (range) => emit("focusRange", range),
  emitSelectGrammar: (payload) => emit("selectGrammar", payload),
});

let cachedSnapshot: {
  partNodes: LogicalPartNode[];
  vpRect: DOMRect;
  clipRect: DOMRect;
  lineBlocks: PagedLineSlot[];
  columnCount: 1 | 2;
  unifiedEdges: UnifiedEdgeSet["edges"];
} | null = null;
let recomputeScheduled = false;
let rafId: number | null = null;
let hoveringTray = false;
let overlayDisposed = false;
let recomputeGeneration = 0;
let strutSettleRound = 0;
let lastLineStruts: Record<string, LineStrutSpec> = {};
let resizeObserver: ResizeObserver | null = null;
const lastObservedSizes = new Map<Element, { width: number; height: number }>();

function getObservedContainers(): HTMLElement[] {
  const list: HTMLElement[] = [];
  if (props.stageViewportEl) list.push(props.stageViewportEl);
  if (props.stageClipEl && props.stageClipEl !== props.stageViewportEl) {
    list.push(props.stageClipEl);
  }
  return list;
}

function snapshotObservedSizes() {
  lastObservedSizes.clear();
  for (const el of getObservedContainers()) {
    const rect = el.getBoundingClientRect();
    lastObservedSizes.set(el, { width: rect.width, height: rect.height });
  }
}

/** 将相对视口（且经分页裁剪盒过滤）的客户端矩形按分栏桶与视觉行/列聚合为逻辑分段。 */
function measureRangeSegments(
  partNodes: LogicalPartNode[],
  range: CharRange,
  vpRect: DOMRect,
  clipRect: DOMRect,
  lineBlocks: PagedLineSlot[],
  wm: BookWritingMode,
  columnCount: 1 | 2 = 1,
): LogicalMeasuredSegment[] {
  const raw: Array<{ rect: PhysicalRect; logical: ReturnType<typeof rectToLogical>; colBucket: 0 | 1; hasRuby: boolean }> = [];
  for (const node of partNodes) {
    if (node.end <= range[0] || node.start >= range[1]) continue;
    for (const r of collectNodeRects(node, range)) {
      if (!isRectInClipBounds(r, clipRect)) continue;
      const clippedLeft = Math.max(clipRect.left, r.left);
      const clippedRight = Math.min(clipRect.right, r.right);
      const left = clippedLeft - vpRect.left;
      const right = clippedRight - vpRect.left;
      const top = Math.max(clipRect.top, r.top) - vpRect.top;
      const bottom = Math.min(clipRect.bottom, r.bottom) - vpRect.top;
      if (right <= left || bottom <= top) continue;
      const phys: PhysicalRect = { left, right, top, bottom, width: right - left, height: bottom - top };
      const colBucket = resolvePagedColBucket({
        writingMode: wm,
        columnCount,
        rectLeft: clippedLeft,
        rectRight: clippedRight,
        clipLeft: clipRect.left,
        clipWidth: clipRect.width,
      });
      raw.push({ rect: phys, logical: rectToLogical(phys, wm), colBucket, hasRuby: node.hasRuby });
    }
  }
  if (!raw.length) return [];

  const byLine = new Map<number, LogicalMeasuredSegment>();
  for (const item of raw) {
    const center = (item.logical.blockStart + item.logical.blockEnd) / 2;
    const lineIndex = findOrRegisterPagedLineSlot(lineBlocks, item.colBucket, center);
    const existing = byLine.get(lineIndex);
    if (!existing) {
      byLine.set(lineIndex, {
        lineIndex,
        rect: { ...item.rect },
        inlineStart: item.logical.inlineStart,
        inlineEnd: item.logical.inlineEnd,
        inlineMid: (item.logical.inlineStart + item.logical.inlineEnd) / 2,
        blockStart: item.logical.blockStart,
        blockEnd: item.logical.blockEnd,
        hasRuby: item.hasRuby,
      });
    } else {
      const left = Math.min(existing.rect.left, item.rect.left);
      const top = Math.min(existing.rect.top, item.rect.top);
      const right = Math.max(existing.rect.right, item.rect.right);
      const bottom = Math.max(existing.rect.bottom, item.rect.bottom);
      existing.rect = { left, top, right, bottom, width: right - left, height: bottom - top };
      const merged = rectToLogical(existing.rect, wm);
      existing.inlineStart = merged.inlineStart;
      existing.inlineEnd = merged.inlineEnd;
      existing.inlineMid = (merged.inlineStart + merged.inlineEnd) / 2;
      existing.blockStart = merged.blockStart;
      existing.blockEnd = merged.blockEnd;
      existing.hasRuby = existing.hasRuby || item.hasRuby;
    }
  }
  return [...byLine.values()].sort((a, b) => a.lineIndex - b.lineIndex || a.inlineStart - b.inlineStart);
}

function handleTrayHover(tray: OverlayBottomTray | null) {
  hoveringTray = Boolean(tray);
  localHoveredEdgeKey.value = null;
  emit("hoverRanges", tray ? [tray.range] : null);
  if (!tray || !cachedSnapshot) {
    hoveredArcHighlights.value = [];
    return;
  }
  const snap = cachedSnapshot;
  const rects = measureRangeSegments(
    snap.partNodes,
    tray.range,
    snap.vpRect,
    snap.clipRect,
    [...snap.lineBlocks],
    props.writingMode,
    snap.columnCount,
  ).map((s) => s.rect);
  hoveredArcHighlights.value = rects.length
    ? [
        {
          key: `tray-hover:${tray.key}`,
          rects,
          fill: colorWithAlpha(tray.color, 0.13),
          stroke: "transparent",
          expand: 0,
        },
      ]
    : [];
}

function refreshExternalEdgeHighlights() {
  const snap = cachedSnapshot;
  if (!snap) {
    externalEdgeHighlights.value = [];
    return;
  }
  const measureRects = (range: CharRange) =>
    measureRangeSegments(snap.partNodes, range, snap.vpRect, snap.clipRect, [...snap.lineBlocks], props.writingMode, snap.columnCount)
      .map((seg) => seg.rect);
  refreshExternalEdgeHighlightsCore(snap.unifiedEdges, (extEdge) => ({
    srcRects: extEdge.fullSourceRanges.flatMap((r) => measureRects(r)),
    markerRects: extEdge.markerRanges.flatMap((r) => measureRects(r)),
    tgtRects: measureRects(extEdge.targetRange),
  }));
}

function cancelScheduledRecompute() {
  recomputeScheduled = false;
  if (rafId !== null && typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(rafId);
  }
  rafId = null;
}

function clearOverlay() {
  cancelScheduledRecompute();
  recomputeGeneration += 1;
  strutSettleRound = 0;
  cachedSnapshot = null;
  roleTints.value = [];
  bottomTrays.value = [];
  arcs.value = [];
  independentAnnotations.value = [];
  simplifiedDecorations.value = [];
  hoveredArcHighlights.value = [];
  externalEdgeHighlights.value = [];
  if (Object.keys(lastLineStruts).length > 0 || Object.keys(props.lineStruts ?? {}).length > 0) {
    lastLineStruts = {};
    emit("lineStruts", {});
  }
}

function recompute(settlePass = strutSettleRound) {
  cancelScheduledRecompute();
  const generation = ++recomputeGeneration;
  const vp = props.stageViewportEl;
  const clipEl = props.stageClipEl ?? vp;
  const corpus = props.corpus;
  if (!props.visible || !vp || !clipEl || !corpus) {
    clearOverlay();
    return;
  }

  const vpRect = vp.getBoundingClientRect();
  const clipRect = clipEl.getBoundingClientRect();
  snapshotObservedSizes();
  svgWidth.value = Math.max(0, Math.round(vpRect.width));
  svgHeight.value = Math.max(0, Math.round(vpRect.height));
  if (svgWidth.value === 0 || svgHeight.value === 0) {
    clearOverlay();
    return;
  }

  const wm = props.writingMode;
  const colCount: 1 | 2 = props.columnCount ?? 1;
  const spans = Array.from(clipEl.querySelectorAll<HTMLElement>("[data-part-key][data-char-start][data-char-end]"));
  const partNodes: LogicalPartNode[] = [];
  const lineBlocks: PagedLineSlot[] = [];

  const scope = props.scopeRange;
  for (const el of spans) {
    const start = Number(el.dataset.charStart);
    const end = Number(el.dataset.charEnd);
    if (!Number.isFinite(start) || !Number.isFinite(end)) continue;
    if (scope && (end < scope[0] - 200 || start > scope[1] + 200)) continue;
    const cachedRects = Array.from(el.getClientRects());
    const visibleRects = cachedRects.filter((r) => isRectInClipBounds(r, clipRect));
    if (!visibleRects.length) continue;

    const rubyEl = el.closest("ruby");
    const hasRuby = props.rubyMode !== "none" && Boolean(
      rubyEl && (props.rubyMode === "all"
        ? rubyEl.querySelector("rt")
        : rubyEl.querySelector('rt[data-ruby-source="author"]')),
    );
    partNodes.push({ el, start, end, hasRuby, cachedRects });

    for (const r of visibleRects) {
      const clippedLeft = Math.max(clipRect.left, r.left);
      const clippedRight = Math.min(clipRect.right, r.right);
      const phys: PhysicalRect = {
        left: clippedLeft - vpRect.left,
        right: clippedRight - vpRect.left,
        top: Math.max(clipRect.top, r.top) - vpRect.top,
        bottom: Math.min(clipRect.bottom, r.bottom) - vpRect.top,
        width: Math.max(0, clippedRight - clippedLeft),
        height: Math.max(0, Math.min(clipRect.bottom, r.bottom) - Math.max(clipRect.top, r.top)),
      };
      const logical = rectToLogical(phys, wm);
      const center = (logical.blockStart + logical.blockEnd) / 2;
      const colBucket = resolvePagedColBucket({
        writingMode: wm,
        columnCount: colCount,
        rectLeft: clippedLeft,
        rectRight: clippedRight,
        clipLeft: clipRect.left,
        clipWidth: clipRect.width,
      });
      if (!lineBlocks.some((b) => b.colBucket === colBucket && Math.abs(b.center - center) < 12)) {
        lineBlocks.push({ colBucket, center });
      }
    }
  }
  lineBlocks.sort((a, b) => a.colBucket - b.colBucket || a.center - b.center);

  if (partNodes.length === 0) {
    clearOverlay();
    return;
  }

  let visibleMinChar = Infinity;
  let visibleMaxChar = -Infinity;
  for (const node of partNodes) {
    visibleMinChar = Math.min(visibleMinChar, node.start);
    visibleMaxChar = Math.max(visibleMaxChar, node.end);
  }
  const visibleRange: CharRange = [visibleMinChar, visibleMaxChar];

  const lineMinBlockStart = new Map<number, number>();
  const lineMaxBlockEnd = new Map<number, number>();
  const lineHasRuby = new Map<number, boolean>();
  for (const node of partNodes) {
    for (const r of node.cachedRects ?? []) {
      if (!isRectInClipBounds(r, clipRect)) continue;
      const clippedLeft = Math.max(clipRect.left, r.left);
      const clippedRight = Math.min(clipRect.right, r.right);
      const phys: PhysicalRect = {
        left: clippedLeft - vpRect.left,
        right: clippedRight - vpRect.left,
        top: Math.max(clipRect.top, r.top) - vpRect.top,
        bottom: Math.min(clipRect.bottom, r.bottom) - vpRect.top,
        width: r.width,
        height: r.height,
      };
      const logical = rectToLogical(phys, wm);
      const center = (logical.blockStart + logical.blockEnd) / 2;
      const colBucket = resolvePagedColBucket({
        writingMode: wm,
        columnCount: colCount,
        rectLeft: clippedLeft,
        rectRight: clippedRight,
        clipLeft: clipRect.left,
        clipWidth: clipRect.width,
      });
      const idx = lineBlocks.findIndex((b) => b.colBucket === colBucket && Math.abs(b.center - center) < 12);
      if (idx < 0) continue;
      if (node.hasRuby) lineHasRuby.set(idx, true);
      const prevStart = lineMinBlockStart.get(idx);
      const prevEnd = lineMaxBlockEnd.get(idx);
      lineMinBlockStart.set(idx, prevStart === undefined ? logical.blockStart : Math.min(prevStart, logical.blockStart));
      lineMaxBlockEnd.set(idx, prevEnd === undefined ? logical.blockEnd : Math.max(prevEnd, logical.blockEnd));
    }
  }

  const measure = (range: CharRange) =>
    measureRangeSegments(partNodes, range, vpRect, clipRect, lineBlocks, wm, colCount);

  const visibleBunsetsu = corpus.bunsetsu.filter((b) => overlaps(b.globalRange, visibleRange));

  const focusSentence = props.sentence ?? props.focus?.logicalSentence ?? null;
  const sentenceKeys = new Set(focusSentence?.bunsetsuGlobalKeys ?? []);
  const scopeBunsetsu = focusSentence
    ? corpus.bunsetsu.filter((b) => sentenceKeys.has(b.globalKey))
    : visibleBunsetsu;
  const activeScopeKeys = new Set(scopeBunsetsu.map((b) => b.globalKey));
  const scopeCases = corpus.caseRelations.filter(
    (c) => activeScopeKeys.has(c.argumentBunsetsuGlobalKey) && (!c.predicateBunsetsuGlobalKey || activeScopeKeys.has(c.predicateBunsetsuGlobalKey)),
  );
  const scopeMods = corpus.modifications.filter(
    (m) => activeScopeKeys.has(m.modifierGlobalKey) && activeScopeKeys.has(m.headGlobalKey),
  );
  const scopeCoords = (corpus.coordinations ?? []).filter(
    (c) => activeScopeKeys.has(c.leftGlobalKey) && activeScopeKeys.has(c.rightGlobalKey),
  );

  const scene = buildOverlayScene({
    writingMode: wm,
    svgWidth: svgWidth.value,
    svgHeight: svgHeight.value,
    visibleRange,
    partNodes,
    lineMinBlockStart,
    lineMaxBlockEnd,
    visibleBunsetsu,
    corpus,
    focus: props.focus,
    hoveredRanges: props.hoveredRanges,
    options: props.options,
    activeConstruction: props.activeConstruction,
    caseRelations: scopeCases,
    modifications: scopeMods,
    coordinations: scopeCoords,
    quoteScopes: corpus.quoteScopes.filter((q) => overlaps(q.globalRange, visibleRange)),
    logicalSentences: corpus.logicalSentences.filter((s) => overlaps(s.globalRange, visibleRange)),
    constructions: corpus.constructions ?? [],
    clauseRelations: corpus.clauseRelations ?? [],
    relationExplanations: corpus.relationExplanations ?? [],
    suppressedRelations: corpus.suppressedRelations ?? [],
    morphologyGroups: corpus.morphologyGroups ?? [],
    measure,
    constants: PAGED_LAYOUT_CONSTANTS,
  });

  cachedSnapshot = { partNodes, vpRect, clipRect, lineBlocks, columnCount: colCount, unifiedEdges: scene.unifiedEdges };

  if (localHoveredEdgeKey.value && !scene.arcs.some((a) => a.edgeKey === localHoveredEdgeKey.value)) {
    clearHoverState();
    emit("hoverEdge", null);
  }

  // 4. 锁定句法焦点或启用常驻显示时，按逻辑句包络为对应视觉行生成撑杆高度，避免压住注音或相邻行碰撞
  const hasAnyActiveOption =
    props.options.highlight === "focus" || props.options.showBunsetsu || props.options.showClauses;
  const nextLineStruts: Record<string, LineStrutSpec> = {};

  if (!scene.isHoverPreview && hasAnyActiveOption && scene.effectiveLogicalSentence) {
    const sentenceLineIndices = new Set<number>();
    for (const bKey of scene.effectiveLogicalSentence.bunsetsuGlobalKeys) {
      const b = corpus.bunsetsuByKey.get(bKey);
      if (!b || !overlaps(b.globalRange, visibleRange)) continue;
      for (const seg of measure(b.globalRange)) sentenceLineIndices.add(seg.lineIndex);
    }
    for (const tray of scene.sentenceScopeTrays) {
      for (const rawRange of tray.charRanges) {
        if (!overlaps(rawRange, visibleRange)) continue;
        for (const seg of measure(rawRange)) sentenceLineIndices.add(seg.lineIndex);
      }
    }

    const perBunsetsuStartReach = new Map<string, Map<number, number>>();
    const sentKeys = scene.effectiveLogicalSentence.bunsetsuGlobalKeys;
    const inlineAxisLength = wm === "vertical-rl" ? svgHeight.value : svgWidth.value;

    if (props.options.highlight === "focus") {
      for (const bKey of sentKeys) {
        const bEdges = scene.unifiedEdges.filter(
          (e) => (e.srcKey === bKey || e.tgtKey === bKey) && activeScopeKeys.has(e.srcKey) && activeScopeKeys.has(e.tgtKey),
        );
        const bMarkers = scene.independentMarkers.filter((m) => m.bunsetsuKey === bKey);
        if (!bEdges.length && !bMarkers.length) continue;
        const layout = layoutArcGroup({
          writingMode: wm,
          inlineAxisLength,
          edges: bEdges,
          markers: bMarkers,
          measure,
          constants: PAGED_LAYOUT_CONSTANTS,
        });
        const { reachByLine } = collectArcGroupStartReaches({
          layout,
          lineMinBlockStart,
          constants: PAGED_LAYOUT_CONSTANTS,
        });
        if (reachByLine.size > 0) {
          perBunsetsuStartReach.set(bKey, reachByLine);
        }
      }
    }

    const { perBunsetsuEndReach } = buildSentenceTrayProbeInputs({
      sentKeys,
      visibleRange,
      partNodes,
      corpus,
      options: props.options,
      sentenceScopeTrays: scene.sentenceScopeTrays,
      measure,
      reachMode: "paged",
    });

    if (lineBlocks.length >= 1 && sentenceLineIndices.size > 0) {
      const glyphSize = props.fontSize ?? 19;
      const baseLinePx = Math.max(glyphSize * 1.45, glyphSize * (props.lineHeight ?? 1.75));
      const naturalHalfLeading = Math.max(0, (baseLinePx - glyphSize) / 2);
      const naturalLineGap = naturalHalfLeading * 2;
      const descentPx = Math.ceil(glyphSize * 0.22);
      const ascentPx = Math.ceil(glyphSize * 0.82);
      const sentStart = scene.effectiveLogicalSentence.globalRange[0];
      const sentEnd = scene.effectiveLogicalSentence.globalRange[1];

      const { abovePxByLine, belowPxByLine } = computePagedLineGapAdjustments({
        lineBlocks,
        sentenceLineIndices,
        sentKeys,
        perBunsetsuStartReach,
        perBunsetsuEndReach,
        lineHasRuby,
        naturalHalfLeading,
        naturalLineGap,
      });

      const anchorBySlot = new Map<string, { lineIdx: number; partKey: string }>();
      const fallbackBySlot = new Map<string, { lineIdx: number; partKey: string }>();
      for (const node of partNodes) {
        if (node.end <= sentStart || node.start >= sentEnd) continue;
        const partKey = node.el.dataset.partKey;
        if (!partKey) continue;
        const capsuleEl = node.el.closest(".reader-capsule");
        const capsuleParts = capsuleEl ? capsuleEl.querySelectorAll("[data-part-key]") : null;
        if (capsuleParts && capsuleParts[capsuleParts.length - 1] !== node.el) continue;
        const rects = (node.cachedRects ?? []).filter((r) => isRectInClipBounds(r, clipRect));
        if (!rects.length) continue;
        const lineIndices = rects.map((r) => {
          const clippedLeft = Math.max(clipRect.left, r.left);
          const clippedRight = Math.min(clipRect.right, r.right);
          const phys: PhysicalRect = {
            left: clippedLeft - vpRect.left,
            right: clippedRight - vpRect.left,
            top: Math.max(clipRect.top, r.top) - vpRect.top,
            bottom: Math.min(clipRect.bottom, r.bottom) - vpRect.top,
            width: r.width,
            height: r.height,
          };
          const logical = rectToLogical(phys, wm);
          const center = (logical.blockStart + logical.blockEnd) / 2;
          const colBucket = resolvePagedColBucket({
            writingMode: wm,
            columnCount: colCount,
            rectLeft: clippedLeft,
            rectRight: clippedRight,
            clipLeft: clipRect.left,
            clipWidth: clipRect.width,
          });
          return lineBlocks.findIndex((b) => b.colBucket === colBucket && Math.abs(b.center - center) < 12);
        });
        const firstIdx = lineIndices[0];
        const lastIdx = lineIndices[lineIndices.length - 1];
        if (lastIdx >= 0) {
          const slot = `${lineBlocks[lastIdx].colBucket}:${lastIdx}`;
          if (!fallbackBySlot.has(slot)) fallbackBySlot.set(slot, { lineIdx: lastIdx, partKey });
        }
        if (firstIdx >= 0 && lineIndices.every((idx) => idx === firstIdx) && !node.hasRuby) {
          const slot = `${lineBlocks[firstIdx].colBucket}:${firstIdx}`;
          if (!anchorBySlot.has(slot)) anchorBySlot.set(slot, { lineIdx: firstIdx, partKey });
        }
      }

      const slots = new Set<string>([...anchorBySlot.keys(), ...fallbackBySlot.keys()]);
      for (const slot of slots) {
        const chosen = anchorBySlot.get(slot) ?? fallbackBySlot.get(slot);
        if (!chosen || !sentenceLineIndices.has(chosen.lineIdx)) continue;
        const lineIdx = chosen.lineIdx;
        const abovePx = abovePxByLine.get(lineIdx) ?? 0;
        const belowPx = belowPxByLine.get(lineIdx) ?? 0;
        if (abovePx <= 0 && belowPx <= 0) continue;
        const effectiveAscent = abovePx > 0 ? ascentPx : Math.max(1, Math.floor(glyphSize * 0.45));
        const effectiveDescent = belowPx > 0 ? descentPx : Math.max(1, Math.floor(glyphSize * 0.12));
        nextLineStruts[chosen.partKey] = {
          heightPx: abovePx + effectiveAscent + effectiveDescent + belowPx,
          verticalAlignPx: -(belowPx + effectiveDescent),
        };
      }
    }
  }

  const effectivePass = Math.max(settlePass, strutSettleRound);
  const baselineStruts = props.lineStruts ?? lastLineStruts;
  const strutsChanged = !scene.isHoverPreview && !lineStrutsEqual(baselineStruts, nextLineStruts, 2);
  const settleDecision = resolvePagedStrutSettleDecision({
    isHoverPreview: scene.isHoverPreview,
    strutsChanged,
    settlePass: effectivePass,
  });
  if (settleDecision.shouldEmitStruts) {
    strutSettleRound = effectivePass + 1;
    lastLineStruts = nextLineStruts;
    emit("lineStruts", Object.keys(nextLineStruts).length ? nextLineStruts : {});
    if (settleDecision.shouldScheduleNextPass) {
      void nextTick().then(() => {
        if (overlayDisposed || generation !== recomputeGeneration) return;
        recompute(strutSettleRound);
      });
      return;
    }
  }

  roleTints.value = scene.roleTints;
  bottomTrays.value = scene.bottomTrays;
  arcs.value = scene.arcs;
  independentAnnotations.value = scene.independentAnnotations;
  simplifiedDecorations.value = scene.simplifiedDecorations;
  if (!hoveringTray) {
    if (props.options.highlight === "off" && props.hoveredRanges?.length) {
      const rects = props.hoveredRanges.flatMap((r) => measure(r).map((s) => s.rect));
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
  }
  refreshExternalEdgeHighlights();
  if (!scene.isHoverPreview) {
    emit("settled");
  }
}

function scheduleRecompute() {
  if (recomputeScheduled || overlayDisposed) return;
  recomputeScheduled = true;
  if (typeof requestAnimationFrame === "function") {
    rafId = requestAnimationFrame(() => {
      rafId = null;
      recomputeScheduled = false;
      if (!overlayDisposed) recompute(strutSettleRound);
    });
    return;
  }
  void nextTick(() => {
    recomputeScheduled = false;
    if (!overlayDisposed) recompute(strutSettleRound);
  });
}

function handleCrossProxyClick(arc: OverlayArcItem) {
  const snap = cachedSnapshot;
  const onPage = snap
    ? measureRangeSegments(snap.partNodes, arc.srcAnchorRange, snap.vpRect, snap.clipRect, [...snap.lineBlocks], props.writingMode, snap.columnCount).length > 0
    : false;
  if (onPage) emit("focusRange", arc.srcAnchorRange);
  else emit("jumpToOffset", arc.srcAnchorRange[0]);
}

watch(
  () => [
    props.visible,
    props.corpus,
    props.focus,
    props.sentence,
    props.writingMode,
    props.rubyMode,
    props.options.highlight,
    props.options.showBunsetsu,
    props.options.showClauses,
    props.layoutEpoch,
    props.stageViewportEl,
    props.stageClipEl,
    props.fontSize,
    props.lineHeight,
    props.isLensMode,
    props.scopeRange,
    props.columnCount,
  ],
  () => {
    strutSettleRound = 0;
    clearHoverState();
    scheduleRecompute();
  },
  { immediate: true, flush: "post" },
);

watch(
  () => [props.redrawEpoch, props.activeConstruction],
  () => {
    clearHoverState();
    scheduleRecompute();
  },
  { flush: "post" },
);

watch(
  () => props.lineStruts,
  (next) => {
    const normalized = next ?? {};
    if (lineStrutsEqual(lastLineStruts, normalized, 2)) return;
    lastLineStruts = { ...normalized };
    scheduleRecompute();
  },
  { flush: "post" },
);

function reconnectResizeObserver() {
  resizeObserver?.disconnect();
  resizeObserver = null;
  lastObservedSizes.clear();
  if (overlayDisposed || !props.visible || typeof ResizeObserver === "undefined") return;
  const targets = getObservedContainers();
  if (!targets.length) return;
  snapshotObservedSizes();
  resizeObserver = new ResizeObserver((entries) => {
    let changed = false;
    for (const entry of entries) {
      const rect = entry.target.getBoundingClientRect();
      const prev = lastObservedSizes.get(entry.target);
      if (!prev || Math.abs(rect.width - prev.width) >= 0.5 || Math.abs(rect.height - prev.height) >= 0.5) {
        changed = true;
        break;
      }
    }
    if (changed) {
      strutSettleRound = 0;
      scheduleRecompute();
    }
  });
  for (const el of targets) {
    resizeObserver.observe(el, { box: "border-box" });
  }
}

watch(
  () => [props.stageViewportEl, props.stageClipEl, props.isLensMode, props.visible],
  () => reconnectResizeObserver(),
  { immediate: true, flush: "post" },
);

watch(
  () => props.hoveredRanges,
  (next) => {
    if (hoveringTray) return;
    if (!next?.length && hoveredArcHighlights.value.some((hl) => hl.key.startsWith("tray-hover:") || hl.key === "range-hover")) {
      hoveredArcHighlights.value = [];
      return;
    }
    if (next?.length) {
      clearHoverState();
    }
    scheduleRecompute();
  },
  { flush: "post" },
);

watch(
  () => props.hoveredEdgeKey,
  () => refreshExternalEdgeHighlights(),
  { flush: "post" },
);

onMounted(() => {
  scheduleRecompute();
  if (typeof document !== "undefined" && document.fonts && document.fonts.status !== "loaded") {
    void document.fonts.ready.then(() => {
      if (!overlayDisposed) scheduleRecompute();
    });
  }
});

onBeforeUnmount(() => {
  overlayDisposed = true;
  cancelScheduledRecompute();
  hoveringTray = false;
  resizeObserver?.disconnect();
  resizeObserver = null;
  lastObservedSizes.clear();
  clearOverlay();
});
</script>

<template>
  <SyntaxOverlaySvg
    :visible="visible"
    svg-class="paged-syntax-overlay l7-overlay-svg"
    :dim-stacked-lanes="true"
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
    @tray-hover="handleTrayHover($event)"
    @tray-click="handleTrayClick($event)"
    @arc-hover="handleArcHover($event)"
    @arc-leave="handleArcLeave($event)"
    @arc-pill-click="handleArcPillClick($event)"
    @proxy-click="handleCrossProxyClick($event)"
    @independent-hover="handleIndependentHover($event)"
    @independent-click="emit('focusRange', $event.anchorRange)"
    @simplified-click="handleSimplifiedClick($event)"
  />
</template>
