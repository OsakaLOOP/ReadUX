<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import {
  assignArcEndpointAnchors,
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
  fitArcPillLabel,
  layoutCrossLineProxyArc,
  layoutTopArcLanes,
  layoutUnifiedBottomTrays,
  resolveBunsetsuGrammarKey,
  resolveBunsetsuVisualRole,
  type CharRange,
  type GlobalBunsetsu,
  type L7CorpusIndex,
  type L7FocusContext,
  type ParagraphL7Slice,
  type UnifiedBottomTrayInput,
} from "../../../reader/syntax/model";
import type { LineStrutSpec, ParagraphSyntaxMetrics, SyntaxDisplayOptions } from "../../../reader/syntax/options";
import {
  collectSimplifiedGrammarDecorations,
  type SimplifiedGrammarDecoration,
} from "../../../reader/construction/model";
import { formatPosChinese } from "../../../reader/syntax/taxonomy";

interface LineSegment {
  left: number;
  right: number;
  top: number;
  bottom: number;
  midX: number;
  lineIndex: number;
  hasRuby: boolean;
}

interface RoleTint {
  key: string;
  rects: LineSegment[];
  fill: string;
  bottomStroke: string;
  dashedBottom?: boolean;
  isRoot?: boolean;
  rootDot?: { x: number; y: number };
  tooltip: string;
}

interface BottomTray {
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
  range: CharRange;
  tooltip: string;
  bridgePath?: string;
  wrappedRole?: "outer" | "inner";
  grammarKey?: string;
  anchorRange?: CharRange;
}

interface ArcItem {
  key: string;
  edgeKey: string;
  variant: "same-line" | "cross-src" | "cross-tgt";
  kind: "case" | "mod" | "coord" | "dep";
  path: string;
  color: string;
  sourceColor: string;
  sourceSoftBg: string;
  targetColor: string;
  dashed: boolean;
  crossLine: boolean;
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
  sourceHighlightRects: LineSegment[];
  markerHighlightRects: LineSegment[];
  targetHighlightRects: LineSegment[];
  tooltip: string;
  grammarKey?: string;
}

interface SimplifiedDecorationVisual {
  key: string;
  grammarKey: string;
  category: SimplifiedGrammarDecoration["category"];
  rects: LineSegment[];
  anchorRange: CharRange;
  allRanges: CharRange[];
  stroke: string;
  dashed: boolean;
  tooltip: string;
}

interface HighlightBox {
  key: string;
  rects: LineSegment[];
  fill: string;
  stroke: string;
  strokeDash?: string;
  expandX?: number;
}

interface IndependentAnnotation {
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
  highlightRects: LineSegment[];
  tooltip: string;
}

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
const roleTints = shallowRef<RoleTint[]>([]);
const bottomTrays = shallowRef<BottomTray[]>([]);
const arcs = shallowRef<ArcItem[]>([]);
const independentAnnotations = shallowRef<IndependentAnnotation[]>([]);
const simplifiedDecorations = shallowRef<SimplifiedDecorationVisual[]>([]);
const localHoveredEdgeKey = ref<string | null>(null);
const hoveredArcHighlights = shallowRef<HighlightBox[]>([]);
const externalEdgeHighlights = shallowRef<HighlightBox[]>([]);

const activeHoveredEdgeKey = computed(() => localHoveredEdgeKey.value ?? props.externalHoveredEdgeKey ?? null);

/** 悬停弧线置于绘制顺序末尾（跨行关系两端同步置顶），防止中心汇聚线段被淡化弧线遮盖。 */
const orderedArcs = computed(() => {
  const key = activeHoveredEdgeKey.value;
  if (!key) return arcs.value;
  const rest: ArcItem[] = [];
  const hovered: ArcItem[] = [];
  for (const arc of arcs.value) {
    if (arc.edgeKey === key) hovered.push(arc);
    else rest.push(arc);
  }
  return hovered.length ? [...rest, ...hovered] : arcs.value;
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
  partNodes: { el: HTMLElement; start: number; end: number; hasRuby: boolean; cachedRects?: DOMRect[] }[];
  lineTops: number[];
  unifiedEdges: ReturnType<typeof buildUnifiedSyntaxEdges>["edges"];
} | null = null;

function lineStrutsEqual(
  a: Record<string, LineStrutSpec>,
  b: Record<string, LineStrutSpec>,
): boolean {
  const keysA = Object.keys(a);
  const keysB = Object.keys(b);
  if (keysA.length !== keysB.length) return false;
  for (const k of keysA) {
    const va = a[k];
    const vb = b[k];
    if (!va || !vb) return false;
    if (Math.abs(va.heightPx - vb.heightPx) >= 2 || Math.abs(va.verticalAlignPx - vb.verticalAlignPx) >= 2) {
      return false;
    }
  }
  return true;
}

function overlaps(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

/** 裁剪托盘字符区间两端的前导/尾随空白字符，避免换行处空白产生无文字幽灵托盘。 */
function trimRangeWhitespace(
  partNodes: { el: HTMLElement; start: number; end: number }[],
  range: CharRange,
): CharRange | null {
  let [start, end] = range;
  if (end <= start) return null;
  const charAt = (offset: number): string | null => {
    for (const node of partNodes) {
      if (offset >= node.start && offset < node.end) {
        const chars = Array.from(node.el.textContent ?? "");
        return chars[offset - node.start] ?? null;
      }
    }
    return null;
  };
  while (start < end) {
    const ch = charAt(start);
    if (ch !== null && /\s/u.test(ch)) start += 1;
    else break;
  }
  while (end > start) {
    const ch = charAt(end - 1);
    if (ch !== null && /\s/u.test(ch)) end -= 1;
    else break;
  }
  return end > start ? [start, end] : null;
}

/** 纯文本像素宽估算（不含胶囊外边距，供托盘文字适配判定使用）。 */
function estimateRawTextWidth(text: string, fontSize = 8.8): number {
  let width = 0;
  for (const ch of text) {
    width += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.58;
  }
  return Math.ceil(width);
}

/** 测量单个 DOM 片段在指定全局字符范围上的客户端矩形，全覆盖时优先复用首轮缓存避免重复触发布局。 */
function collectNodeRects(
  node: { el: HTMLElement; start: number; end: number; cachedRects?: DOMRect[] },
  range: CharRange,
): DOMRect[] {
  if (node.start >= range[0] && node.end <= range[1]) {
    if (node.cachedRects) return node.cachedRects;
    const rects = Array.from(node.el.getClientRects());
    node.cachedRects = rects;
    return rects;
  }
  const clipStart = Math.max(range[0], node.start) - node.start;
  const clipEnd = Math.min(range[1], node.end) - node.start;
  if (clipEnd <= clipStart) return [];

  const walker = document.createTreeWalker(node.el, NodeFilter.SHOW_TEXT);
  const domRange = document.createRange();
  let codePointOffset = 0;
  let startBound: { textNode: Text; offset: number } | null = null;
  let endBound: { textNode: Text; offset: number } | null = null;

  while (walker.nextNode()) {
    const textNode = walker.currentNode as Text;
    const chars = Array.from(textNode.data);
    const nextOffset = codePointOffset + chars.length;
    if (!startBound && clipStart >= codePointOffset && clipStart <= nextOffset) {
      startBound = { textNode, offset: chars.slice(0, clipStart - codePointOffset).join("").length };
    }
    if (!endBound && clipEnd >= codePointOffset && clipEnd <= nextOffset) {
      endBound = { textNode, offset: chars.slice(0, clipEnd - codePointOffset).join("").length };
      break;
    }
    codePointOffset = nextOffset;
  }

  if (!startBound || !endBound) {
    return Array.from(node.el.getClientRects());
  }
  domRange.setStart(startBound.textNode, startBound.offset);
  domRange.setEnd(endBound.textNode, endBound.offset);
  return Array.from(domRange.getClientRects());
}

function measureRangeSegments(
  partNodes: { el: HTMLElement; start: number; end: number; hasRuby: boolean; cachedRects?: DOMRect[] }[],
  range: CharRange,
  containerRect: DOMRect,
  lineTops: number[],
): LineSegment[] {
  const raw: { left: number; right: number; top: number; bottom: number; hasRuby: boolean }[] = [];
  for (const node of partNodes) {
    if (node.end <= range[0] || node.start >= range[1]) continue;
    const rectList = collectNodeRects(node, range);
    for (const r of rectList) {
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

  const byLine = new Map<number, LineSegment>();
  for (const r of raw) {
    let lineIndex = lineTops.findIndex((t) => Math.abs(t - r.top) < 12);
    if (lineIndex < 0) {
      lineTops.push(r.top);
      lineTops.sort((a, b) => a - b);
      lineIndex = lineTops.findIndex((t) => Math.abs(t - r.top) < 12);
    }
    const existing = byLine.get(lineIndex);
    if (!existing) {
      byLine.set(lineIndex, {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        midX: (r.left + r.right) / 2,
        lineIndex,
        hasRuby: r.hasRuby,
      });
    } else {
      existing.left = Math.min(existing.left, r.left);
      existing.right = Math.max(existing.right, r.right);
      existing.top = Math.min(existing.top, r.top);
      existing.bottom = Math.max(existing.bottom, r.bottom);
      existing.midX = (existing.left + existing.right) / 2;
      existing.hasRuby = existing.hasRuby || r.hasRuby;
    }
  }
  return [...byLine.values()].sort((a, b) => a.lineIndex - b.lineIndex || a.left - b.left);
}

/** 生成正交圆角折线路径（用于文字上方同行句法弧线）。 */
function buildOrthogonalPath(x1: number, y1: number, x2: number, y2: number, railY: number): string {
  const dx = x2 - x1;
  const dir = dx >= 0 ? 1 : -1;
  const maxR = Math.min(7, Math.abs(dx) / 2, Math.max(0, y1 - railY - 2), Math.max(0, y2 - railY - 2));
  const r = Math.max(0, maxR);
  if (r < 1.2) {
    return `M ${x1.toFixed(1)},${y1.toFixed(1)} L ${x1.toFixed(1)},${railY.toFixed(1)} L ${x2.toFixed(1)},${railY.toFixed(1)} L ${x2.toFixed(1)},${y2.toFixed(1)}`;
  }
  return [
    `M ${x1.toFixed(1)},${y1.toFixed(1)}`,
    `L ${x1.toFixed(1)},${(railY + r).toFixed(1)}`,
    `Q ${x1.toFixed(1)},${railY.toFixed(1)} ${(x1 + dir * r).toFixed(1)},${railY.toFixed(1)}`,
    `L ${(x2 - dir * r).toFixed(1)},${railY.toFixed(1)}`,
    `Q ${x2.toFixed(1)},${railY.toFixed(1)} ${x2.toFixed(1)},${(railY + r).toFixed(1)}`,
    `L ${x2.toFixed(1)},${y2.toFixed(1)}`,
  ].join(" ");
}

/** 生成跨行关系源端入边路径（出发词向上直连标签，若标签因边距偏移过远则微折接回）。 */
function buildSourceStubPath(
  x1: number,
  y1: number,
  labelX: number,
  railY: number,
  pillW: number,
  pillH: number,
): string {
  if (Math.abs(labelX - x1) <= Math.max(2, pillW / 2 - 4)) {
    return `M ${x1.toFixed(1)},${y1.toFixed(1)} L ${x1.toFixed(1)},${railY.toFixed(1)}`;
  }
  const elbowY = Math.min(y1 - 2, railY + pillH / 2 + 4);
  const dx = labelX - x1;
  const dir = dx >= 0 ? 1 : -1;
  const r = Math.max(
    0,
    Math.min(4.5, Math.abs(dx) / 2, Math.max(0, y1 - elbowY - 1), Math.max(0, elbowY - railY - 1)),
  );
  if (r < 1) {
    return `M ${x1.toFixed(1)},${y1.toFixed(1)} L ${x1.toFixed(1)},${elbowY.toFixed(1)} L ${labelX.toFixed(1)},${elbowY.toFixed(1)} L ${labelX.toFixed(1)},${railY.toFixed(1)}`;
  }
  return [
    `M ${x1.toFixed(1)},${y1.toFixed(1)}`,
    `L ${x1.toFixed(1)},${(elbowY + r).toFixed(1)}`,
    `Q ${x1.toFixed(1)},${elbowY.toFixed(1)} ${(x1 + dir * r).toFixed(1)},${elbowY.toFixed(1)}`,
    `L ${(labelX - dir * r).toFixed(1)},${elbowY.toFixed(1)}`,
    `Q ${labelX.toFixed(1)},${elbowY.toFixed(1)} ${labelX.toFixed(1)},${(elbowY - r).toFixed(1)}`,
    `L ${labelX.toFixed(1)},${railY.toFixed(1)}`,
  ].join(" ");
}

/** 生成跨行关系目标端代理实线路径（从出发词胶囊侧边水平穿过标签，再圆角直落目标主辞）。 */
function buildProxyElbowPath(connX: number, railY: number, x2: number, y2: number): string {
  const dx = x2 - connX;
  const dir = dx >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(7, Math.abs(dx) - 1, Math.max(0, y2 - railY - 2)));
  if (r < 1.2) {
    return `M ${connX.toFixed(1)},${railY.toFixed(1)} L ${x2.toFixed(1)},${railY.toFixed(1)} L ${x2.toFixed(1)},${y2.toFixed(1)}`;
  }
  return [
    `M ${connX.toFixed(1)},${railY.toFixed(1)}`,
    `L ${(x2 - dir * r).toFixed(1)},${railY.toFixed(1)}`,
    `Q ${x2.toFixed(1)},${railY.toFixed(1)} ${x2.toFixed(1)},${(railY + r).toFixed(1)}`,
    `L ${x2.toFixed(1)},${y2.toFixed(1)}`,
  ].join(" ");
}

/** 生成分段主句的下方绕行虚线路径（略低的水平直线 + 两端短圆弧接入底边）。 */
function buildBottomBypassPath(
  prevRight: number,
  prevWidth: number,
  nextLeft: number,
  nextWidth: number,
  trayBottomY: number,
  dropPx = 5.5,
): string {
  const startX = prevRight - Math.min(5, prevWidth * 0.35);
  const endX = nextLeft + Math.min(5, nextWidth * 0.35);
  const detourY = trayBottomY + dropPx;
  const r = Math.max(1.5, Math.min(4.8, dropPx, (endX - startX) / 2));
  if (endX <= startX + 2) {
    return `M ${prevRight.toFixed(1)},${(trayBottomY - 4).toFixed(1)} L ${nextLeft.toFixed(1)},${(trayBottomY - 4).toFixed(1)}`;
  }
  return [
    `M ${startX.toFixed(1)},${trayBottomY.toFixed(1)}`,
    `L ${startX.toFixed(1)},${(detourY - r).toFixed(1)}`,
    `Q ${startX.toFixed(1)},${detourY.toFixed(1)} ${(startX + r).toFixed(1)},${detourY.toFixed(1)}`,
    `L ${(endX - r).toFixed(1)},${detourY.toFixed(1)}`,
    `Q ${endX.toFixed(1)},${detourY.toFixed(1)} ${endX.toFixed(1)},${(detourY - r).toFixed(1)}`,
    `L ${endX.toFixed(1)},${trayBottomY.toFixed(1)}`,
  ].join(" ");
}

function buildDownArrow(x: number, y: number): string {
  return `${(x - 3.3).toFixed(1)},${(y - 5.2).toFixed(1)} ${x.toFixed(1)},${y.toFixed(1)} ${(x + 3.3).toFixed(1)},${(y - 5.2).toFixed(1)}`;
}

function colorWithAlpha(color: string, alpha: number): string {
  const hex = color.trim();
  const match = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!match) return `rgba(37, 99, 235, ${alpha})`;
  const value = Number.parseInt(match[1], 16);
  const r = (value >> 16) & 255;
  const g = (value >> 8) & 255;
  const b = value & 255;
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function handleArcHover(arc: ArcItem | null) {
  localHoveredEdgeKey.value = arc?.edgeKey ?? null;
  emit("hoverEdge", arc?.edgeKey ?? null);
  if (!arc) {
    hoveredArcHighlights.value = [];
    return;
  }
  const boxes: HighlightBox[] = [];
  if (arc.sourceHighlightRects.length) {
    boxes.push({
      key: "arc-hover-src",
      rects: arc.sourceHighlightRects,
      fill: colorWithAlpha(arc.sourceColor, 0.13),
      stroke: arc.sourceColor,
      expandX: -0.25,
    });
  }
  if (arc.markerHighlightRects.length) {
    boxes.push({
      key: "arc-hover-marker",
      rects: arc.markerHighlightRects,
      fill: colorWithAlpha(arc.color, 0.16),
      stroke: arc.color,
      expandX: -0.25,
    });
  }
  if (arc.targetHighlightRects.length) {
    boxes.push({
      key: "arc-hover-tgt",
      rects: arc.targetHighlightRects,
      fill: colorWithAlpha(arc.targetColor, 0.14),
      stroke: arc.targetColor,
      expandX: -0.25,
    });
  }
  hoveredArcHighlights.value = boxes;
}

function handleArcLeave(event: MouseEvent) {
  handleArcHover(null);
  const related = event.relatedTarget;
  if (
    !(related instanceof Element)
    || (!related.closest(".reader-view__paragraph-text") && !related.closest(".l7-overlay-svg"))
  ) {
    emit("hoverRanges", null);
  }
}

function handleIndependentHover(ind: IndependentAnnotation | null) {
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
          expandX: -0.25,
        },
      ]
    : [];
}

function refreshExternalEdgeHighlights() {
  const snap = cachedOverlaySnapshot;
  const container = props.container;
  if (!snap || !container || !props.externalHoveredEdgeKey || localHoveredEdgeKey.value) {
    externalEdgeHighlights.value = [];
    return;
  }
  const extEdge = snap.unifiedEdges.find((e) => e.key === props.externalHoveredEdgeKey);
  if (!extEdge) {
    externalEdgeHighlights.value = [];
    return;
  }
  const containerRect = container.getBoundingClientRect();
  const lineTops = [...snap.lineTops];
  const measure = (range: CharRange) =>
    measureRangeSegments(snap.partNodes, range, containerRect, lineTops);
  const nextExternalEdgeHighlights: HighlightBox[] = [];
  const srcRects = extEdge.fullSourceRanges.flatMap((r) => (overlaps(r, props.paraRange) ? measure(r) : []));
  const markerRects = extEdge.markerRanges.flatMap((r) => (overlaps(r, props.paraRange) ? measure(r) : []));
  const tgtRects = overlaps(extEdge.targetRange, props.paraRange) ? measure(extEdge.targetRange) : [];
  if (srcRects.length) {
    nextExternalEdgeHighlights.push({
      key: "ext-arc-src",
      rects: srcRects,
      fill: colorWithAlpha(extEdge.sourceColor, 0.13),
      stroke: extEdge.sourceColor,
      expandX: -0.25,
    });
  }
  if (markerRects.length) {
    nextExternalEdgeHighlights.push({
      key: "ext-arc-marker",
      rects: markerRects,
      fill: colorWithAlpha(extEdge.color, 0.16),
      stroke: extEdge.color,
      expandX: -0.25,
    });
  }
  if (tgtRects.length) {
    nextExternalEdgeHighlights.push({
      key: "ext-arc-tgt",
      rects: tgtRects,
      fill: colorWithAlpha(extEdge.targetColor, 0.14),
      stroke: extEdge.targetColor,
      expandX: -0.25,
    });
  }
  externalEdgeHighlights.value = nextExternalEdgeHighlights;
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
  const partNodes: { el: HTMLElement; start: number; end: number; hasRuby: boolean; cachedRects?: DOMRect[] }[] = [];
  const lineTops: number[] = [];

  elements.forEach((el) => {
    const start = Number(el.dataset.charStart);
    const end = Number(el.dataset.charEnd);
    if (!Number.isFinite(start) || !Number.isFinite(end)) return;
    const rubyEl = el.closest("ruby");
    const hasRuby = Boolean(rubyEl && rubyEl.querySelector("rt"));
    // 首轮统一采集并缓存每个元素的 DOMRects，后续着色/托盘/弧线测量零重复触发布局。
    const cachedRects = Array.from(el.getClientRects());
    partNodes.push({ el, start, end, hasRuby, cachedRects });
    const first = cachedRects[0];
    if (first && first.width > 0.5) {
      const top = first.top - containerRect.top;
      if (!lineTops.some((t) => Math.abs(t - top) < 12)) lineTops.push(top);
    }
  });
  lineTops.sort((a, b) => a - b);

  const measure = (range: CharRange) =>
    measureRangeSegments(partNodes, range, containerRect, lineTops);

  const focus = props.focus;
  const lockedSentence = focus?.logicalSentence ?? null;
  const lockedSentenceKeys = lockedSentence ? new Set(lockedSentence.bunsetsuGlobalKeys) : null;
  const hoverRanges = props.hoveredHighlightRanges?.filter((r) => overlaps(r, props.paraRange)) ?? [];
  const hoveredBunsetsuList = hoverRanges.length
    ? props.slice.bunsetsu.filter(
        (b) =>
          hoverRanges.some((r) => overlaps(b.globalRange, r))
          && (!lockedSentenceKeys || lockedSentenceKeys.has(b.globalKey)),
      )
    : [];
  const isHoverPreview = hoveredBunsetsuList.length > 0;

  let effectiveFocusBunsetsuKey: string | null = focus?.bunsetsu?.globalKey ?? null;
  if (hoveredBunsetsuList.length === 1) {
    effectiveFocusBunsetsuKey = hoveredBunsetsuList[0].globalKey;
  } else if (hoveredBunsetsuList.length > 1) {
    // 悬浮多文节词组/小句范围时，优先选取落在该范围内的中心文节作为焦点锚点
    const hoveredKeys = new Set(hoveredBunsetsuList.map((b) => b.globalKey));
    const matchedPhrase = props.slice.phrases.find(
      (ph) =>
        hoveredKeys.has(ph.headGlobalKey)
        && hoverRanges.some((r) => ph.globalRange[0] === r[0] && ph.globalRange[1] === r[1]),
    );
    const matchedClause = props.slice.clauses.find(
      (cl) =>
        hoveredKeys.has(cl.headGlobalKey)
        && hoverRanges.some((r) => cl.globalRange[0] === r[0] && cl.globalRange[1] === r[1]),
    );
    effectiveFocusBunsetsuKey =
      matchedPhrase?.headGlobalKey
      ?? matchedClause?.headGlobalKey
      ?? hoveredBunsetsuList[hoveredBunsetsuList.length - 1].globalKey;
  }

  const effectiveLogicalSentence =
    (effectiveFocusBunsetsuKey
      ? props.slice.logicalSentences.find((ls) => ls.bunsetsuGlobalKeys.includes(effectiveFocusBunsetsuKey))
      : null)
    ?? focus?.logicalSentence
    ?? null;

  // 统一关系边与每个文节的主视觉角色（正文着色、文节托盘、句法弧线三处唯一同源）
  const {
    edges: unifiedEdges,
    primaryEdgeBySrc,
    independentMarkers,
    independentByKey,
  } = buildUnifiedSyntaxEdges({
    bunsetsu: props.slice.bunsetsu,
    caseRelations: props.slice.caseRelations,
    modifications: props.slice.modifications,
    coordinations: props.slice.coordinations,
    bunsetsuByKey: props.corpus.bunsetsuByKey,
    quoteScopes: props.slice.quoteScopes,
    logicalSentences: props.slice.logicalSentences,
    constructions: props.slice.constructions ?? props.corpus.constructions,
    clauseRelations: props.slice.clauseRelations ?? props.corpus.clauseRelations,
    relationExplanations: props.slice.relationExplanations ?? props.corpus.relationExplanations,
  });

  cachedOverlaySnapshot = { partNodes, lineTops, unifiedEdges };

  const nextRoles: RoleTint[] = [];
  const nextTrays: BottomTray[] = [];
  const nextArcs: ArcItem[] = [];
  const nextIndependent: IndependentAnnotation[] = [];
  const showFocusHighlight = props.options.highlight === "focus";
  const effectiveShowHighlight = showFocusHighlight || isHoverPreview;

  const sentenceBunsetsuKeys = effectiveLogicalSentence
    ? new Set(effectiveLogicalSentence.bunsetsuGlobalKeys)
    : null;
  // 上方正交圆角弧线与正文着色共享同一焦点作用域（仅当前焦点文节及其本句直接关联关系涉及的文节，不再跨句或全句着色）
  const activeEdges = effectiveShowHighlight && effectiveFocusBunsetsuKey
    ? unifiedEdges.filter(
        (e) =>
          (e.srcKey === effectiveFocusBunsetsuKey || e.tgtKey === effectiveFocusBunsetsuKey)
          && (!sentenceBunsetsuKeys || (sentenceBunsetsuKeys.has(e.srcKey) && sentenceBunsetsuKeys.has(e.tgtKey))),
      )
    : [];

  const roleTargetKeys = new Set<string>();
  if (effectiveShowHighlight) {
    if (hoveredBunsetsuList.length > 1) {
      for (const hb of hoveredBunsetsuList) roleTargetKeys.add(hb.globalKey);
    }
    if (effectiveFocusBunsetsuKey) {
      roleTargetKeys.add(effectiveFocusBunsetsuKey);
    }
    for (const e of activeEdges) {
      roleTargetKeys.add(e.srcKey);
      roleTargetKeys.add(e.tgtKey);
    }
  }

  // 1. 焦点作用域下的句法成分着色（主辞颜色严格由对应关系决定，句根使用柔和红色，统一与关系箭头作用域一致）
  if (roleTargetKeys.size > 0) {
    const visibleBunsetsuForRoles = props.slice.bunsetsu.filter((b) =>
      roleTargetKeys.has(b.globalKey),
    );

    for (const b of visibleBunsetsuForRoles) {
      const role = resolveBunsetsuVisualRole(
        b,
        primaryEdgeBySrc.get(b.globalKey),
        independentByKey.get(b.globalKey),
      );
      if (!role.hasRole) continue;
      const headRects = measure(b.globalHeadRange);
      if (!headRects.length) continue;

      const lastRect = headRects[headRects.length - 1];
      nextRoles.push({
        key: `role-head:${b.globalKey}`,
        rects: headRects,
        fill: role.softBg,
        bottomStroke: role.isRoot ? "rgba(200, 62, 62, 0.72)" : role.color,
        dashedBottom: role.dashedBottom,
        isRoot: role.isRoot,
        rootDot: role.isRoot ? { x: lastRect.midX, y: lastRect.bottom + 0.5 } : undefined,
        tooltip: role.tooltip,
      });

      // 功能附属成分仅覆盖剔除标点后的有效区间，与主辞严格互斥
      if (b.globalAttachmentRange) {
        const attRects = measure(b.globalAttachmentRange);
        if (attRects.length) {
          nextRoles.push({
            key: `role-att:${b.globalKey}`,
            rects: attRects,
            fill: "rgba(180, 83, 9, 0.055)",
            bottomStroke: "rgba(180, 83, 9, 0.36)",
            dashedBottom: true,
            tooltip: `附属成分：${b.attachmentSurface}`,
          });
        }
      }
    }
  }

  // 1b. 连体修饰小句（连体句）激活时，对其展开范围（fullSourceRanges）内的其余从属成分补全同类连体句背景高亮，
  //     使背景高亮范围与悬浮「连体句」连线时的完整前项高亮范围保持一致。
  if (effectiveShowHighlight && activeEdges.length > 0) {
    const adnominalMemberHandled = new Set<string>();
    for (const e of activeEdges) {
      if (e.kind !== "mod" || e.modMethod !== "adnominal_clause" || !e.fullSourceRanges.length) continue;
      const srcB = props.corpus.bunsetsuByKey.get(e.srcKey) ?? props.slice.bunsetsu.find((x) => x.globalKey === e.srcKey);
      if (!srcB) continue;
      for (const b of props.slice.bunsetsu) {
        if (roleTargetKeys.has(b.globalKey) || adnominalMemberHandled.has(b.globalKey)) continue;
        if (b.globalRange[1] > srcB.globalRange[1]) continue;
        if (!e.fullSourceRanges.some((r) => overlaps(b.globalRange, r))) continue;
        adnominalMemberHandled.add(b.globalKey);
        const spanStart = Math.min(b.globalHeadRange[0], b.globalAttachmentRange?.[0] ?? b.globalHeadRange[0]);
        const spanEnd = Math.max(b.globalHeadRange[1], b.globalAttachmentRange?.[1] ?? b.globalHeadRange[1]);
        const memberRects = measure([spanStart, spanEnd]);
        if (!memberRects.length) continue;
        nextRoles.push({
          key: `role-acl-span:${e.key}:${b.globalKey}`,
          rects: memberRects,
          fill: e.sourceSoftBg,
          bottomStroke: e.sourceColor,
          dashedBottom: true,
          tooltip: e.tooltip,
        });
      }
    }
  }

  // 1c. L9 焦点构式范围高亮（本体实线柔和底色 + 引数浅虚线底边；不增设底部托盘）
  if (props.activeConstruction) {
    const label = props.activeConstruction.label || "构式";
    props.activeConstruction.skeletonRanges.forEach((r, idx) => {
      if (!overlaps(r, props.paraRange)) return;
      const rects = measure(r);
      if (!rects.length) return;
      nextRoles.push({
        key: `const-skel:${idx}:${r[0]}:${r[1]}`,
        rects,
        fill: "rgba(37, 99, 235, 0.11)",
        bottomStroke: "rgba(37, 99, 235, 0.72)",
        dashedBottom: false,
        tooltip: label,
      });
    });
    props.activeConstruction.argumentRanges.forEach((r, idx) => {
      if (!overlaps(r, props.paraRange)) return;
      const rects = measure(r);
      if (!rects.length) return;
      nextRoles.push({
        key: `const-arg:${idx}:${r[0]}:${r[1]}`,
        rects,
        fill: "rgba(37, 99, 235, 0.045)",
        bottomStroke: "rgba(37, 99, 235, 0.42)",
        dashedBottom: true,
        tooltip: `${label} · 关联内容`,
      });
    });
  }

  // 2. 分层底部托盘（仅 文节托盘 + 统一范围托盘）
  const lineBottomY = new Map<number, number>();
  for (const node of partNodes) {
    const r = node.el.getClientRects()[0];
    if (!r || r.width < 0.5) continue;
    const top = r.top - containerRect.top;
    const bottom = r.bottom - containerRect.top;
    const idx = lineTops.findIndex((t) => Math.abs(t - top) < 12);
    if (idx >= 0) {
      lineBottomY.set(idx, Math.max(lineBottomY.get(idx) ?? 0, bottom));
    }
  }

  const TRAY_H = 14.5;
  const TRAY_STEP = 17.5;
  const TRAY_START_GAP = 4.5;
  const BYPASS_DROP = 5.5;

  interface PendingTray extends UnifiedBottomTrayInput {
    segIdx: number;
    rectIdx: number;
    x: number;
    width: number;
    baseBottom: number;
    color: string;
    fill: string;
    border: string;
    dashed: boolean;
    label: string;
    fallbackLabel: string;
    fullLabel: string;
    showLabel: boolean;
    displayLabel: string;
    labelFontSize: number;
    labelX?: number;
    range: CharRange;
    tooltip: string;
    isMain: boolean;
    gapHasEmbeddedClause: boolean[];
    wrappedRole?: "outer" | "inner";
    grammarKey?: string;
    anchorRange?: CharRange;
  }

  const pendingTrays: PendingTray[] = [];

  const collectTrayGroup = (params: {
    layer: "bunsetsu" | "scope";
    keyPrefix: string;
    ranges: CharRange[];
    shortLabel: string;
    fallbackLabel?: string;
    fullLabel?: string;
    color: string;
    fill: string;
    border: string;
    dashed: boolean;
    tooltip: string;
    logicalLane: number;
    isMain?: boolean;
    gapHasEmbeddedClause?: boolean[];
    wrappedRole?: "outer" | "inner";
    wrappedPairGroupId?: string;
    insetX?: number;
    grammarKey?: string;
    anchorRange?: CharRange;
  }) => {
    const insetX = params.insetX ?? 0.75;
    params.ranges.forEach((rawRange, segIdx) => {
      if (!overlaps(rawRange, props.paraRange)) return;
      const segRange = trimRangeWhitespace(partNodes, rawRange);
      if (!segRange) return;
      const rects = measure(segRange);
      if (!rects.length) return;
      rects.forEach((rect, rIdx) => {
        const rawW = Math.max(6, rect.right - rect.left);
        const x = rect.left + insetX;
        const w = Math.max(4, rawW - insetX * 2);
        pendingTrays.push({
          id: `${params.keyPrefix}:${segIdx}:${rIdx}`,
          groupId: params.keyPrefix,
          segIdx,
          rectIdx: rIdx,
          layer: params.layer,
          lineIndex: rect.lineIndex,
          left: rect.left,
          right: rect.right,
          logicalLane: params.logicalLane,
          wrappedPairGroupId: params.wrappedPairGroupId,
          wrappedRole: params.wrappedRole,
          x,
          width: w,
          baseBottom: lineBottomY.get(rect.lineIndex) ?? rect.bottom,
          color: params.color,
          fill: params.fill,
          border: params.border,
          dashed: params.dashed,
          label: params.shortLabel,
          fallbackLabel: params.fallbackLabel ?? params.shortLabel,
          fullLabel: params.fullLabel ?? params.shortLabel,
          showLabel: false,
          displayLabel: params.shortLabel,
          labelFontSize: 8.8,
          range: segRange,
          tooltip: params.tooltip,
          isMain: Boolean(params.isMain),
          gapHasEmbeddedClause: params.gapHasEmbeddedClause ?? [],
          grammarKey: params.grammarKey,
          anchorRange: params.anchorRange,
        });
      });
    });
  };

  // 2a. 文节结构托盘（仅焦点文节，单行固定排布、主辞显示原型，颜色与主辞一致）
  let sentenceScopeTrays: ReturnType<typeof buildSentenceScopeTrays> = [];
  if (props.options.showClauses && effectiveLogicalSentence) {
    const sentBunsetsu = effectiveLogicalSentence.bunsetsuGlobalKeys
      .map((k) => props.corpus.bunsetsuByKey.get(k))
      .filter((item): item is GlobalBunsetsu => Boolean(item));
    sentenceScopeTrays = buildSentenceScopeTrays({
      sentence: effectiveLogicalSentence,
      bunsetsu: sentBunsetsu,
      clauses: props.slice.clauses,
      phrases: props.slice.phrases,
      modifications: props.slice.modifications,
      caseRelations: props.slice.caseRelations,
      constructions: props.slice.constructions ?? props.corpus.constructions,
      relationExplanations: props.slice.relationExplanations ?? props.corpus.relationExplanations,
      morphologyGroups: props.slice.morphologyGroups ?? props.corpus.morphologyGroups,
      primaryEdgeBySrc,
    });
  }

  if (props.options.showBunsetsu && effectiveFocusBunsetsuKey) {
    const visibleB = props.slice.bunsetsu.filter((b) => effectiveFocusBunsetsuKey === b.globalKey);
    for (const b of visibleB) {
      const role = resolveBunsetsuVisualRole(
        b,
        primaryEdgeBySrc.get(b.globalKey),
        independentByKey.get(b.globalKey),
      );
      const baseTip = b.headBaseSurface !== b.headSurface
        ? `${b.headBaseSurface}（原文：${b.headSurface}）`
        : b.headSurface;
      const posLabel = formatPosChinese(b.head_identity.ud_pos, b.head_identity.subkind);
      const bunsetsuGrammarKey = resolveBunsetsuGrammarKey({
        bunsetsu: b,
        primaryEdge: primaryEdgeBySrc.get(b.globalKey),
        constructions: props.slice.constructions ?? props.corpus.constructions,
        relationExplanations: props.slice.relationExplanations ?? props.corpus.relationExplanations,
        morphologyGroups: props.slice.morphologyGroups ?? props.corpus.morphologyGroups,
      });
      collectTrayGroup({
        layer: "bunsetsu",
        keyPrefix: `tray-nb:${b.globalKey}`,
        ranges: [b.globalRange],
        shortLabel: b.headBaseSurface,
        fallbackLabel: b.headSurface,
        color: role.color,
        fill: role.softBg,
        border: role.border,
        dashed: false,
        tooltip: `文节：${baseTip}${b.attachmentSurface ? `｜${b.attachmentSurface}` : ""}（${role.roleLabel ? `${role.roleLabel} · ` : ""}${posLabel}）`,
        logicalLane: 0,
        grammarKey: bunsetsuGrammarKey,
        anchorRange: b.globalRange,
      });
    }
  }

  // 2b. 从句/范围结构托盘（仅当前焦点所属嵌套结构）
  if (props.options.showClauses && sentenceScopeTrays.length) {
    const visibleTrays = sentenceScopeTrays.filter((t) =>
      Boolean(effectiveFocusBunsetsuKey && t.memberKeys.has(effectiveFocusBunsetsuKey)),
    );

    for (const tray of visibleTrays) {
      collectTrayGroup({
        layer: "scope",
        keyPrefix: tray.key,
        ranges: tray.charRanges,
        shortLabel: tray.shortLabel,
        fullLabel: tray.fullLabel,
        color: tray.color,
        fill: tray.softBg,
        border: tray.border,
        dashed: tray.dashed,
        tooltip: tray.tooltip,
        logicalLane: tray.lane,
        isMain: tray.isMain,
        gapHasEmbeddedClause: tray.gapHasEmbeddedClause,
        wrappedRole: tray.wrappedClauseKey ? "outer" : tray.wrappedByPhraseKey ? "inner" : undefined,
        wrappedPairGroupId: tray.wrappedClauseKey ?? tray.wrappedByPhraseKey,
        grammarKey: tray.grammarKey,
        anchorRange: tray.anchorRange,
      });
    }
  }

  // 为跨行及多段托盘分配标签显示位：使用纯文本宽度精确判定，避免窄文节出现空白托盘；
  // 同行内嵌外围名词词组仅在未被内层连体从句覆盖的空余区间显示标签。
  const traysByGroup = new Map<string, PendingTray[]>();
  for (const item of pendingTrays) {
    const group = traysByGroup.get(item.groupId) ?? [];
    group.push(item);
    traysByGroup.set(item.groupId, group);
  }
  const hasActivePair = (item: PendingTray): boolean =>
    Boolean(item.wrappedRole && item.wrappedPairGroupId && traysByGroup.has(item.wrappedPairGroupId));

  for (const group of traysByGroup.values()) {
    if (group[0].layer === "bunsetsu") {
      const best = [...group].sort((a, b) => b.width - a.width)[0];
      if (!best) continue;
      const primaryW88 = estimateRawTextWidth(best.label, 8.8) + 3;
      const primaryW75 = estimateRawTextWidth(best.label, 7.5) + 2;
      const fallbackW80 = estimateRawTextWidth(best.fallbackLabel, 8.0) + 2;
      if (best.width >= primaryW88) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = 8.8;
      } else if (best.width >= primaryW75) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = 7.5;
      } else if (best.fallbackLabel !== best.label && best.width >= fallbackW80) {
        best.showLabel = true;
        best.displayLabel = best.fallbackLabel;
        best.labelFontSize = 8.0;
      }
    } else if (group[0].wrappedRole === "outer" && hasActivePair(group[0])) {
      const innerGroup = traysByGroup.get(group[0].wrappedPairGroupId!) ?? [];
      const minFullW = estimateRawTextWidth(group[0].fullLabel, 8.8) + 6;
      const minShortW = estimateRawTextWidth(group[0].label, 8.4) + 4;
      const minCharW = estimateRawTextWidth("名", 7.6) + 2;
      const byLine = new Map<number, PendingTray[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const [lineIdx, lineItems] of byLine.entries()) {
        const innerOnLine = innerGroup.filter((it) => it.lineIndex === lineIdx);
        let bestGap: { item: PendingTray; width: number; midX: number } | null = null;
        for (const item of lineItems) {
          const segStart = item.x;
          const segEnd = item.x + item.width;
          if (!innerOnLine.length) {
            if (!bestGap || item.width > bestGap.width) {
              bestGap = { item, width: item.width, midX: (segStart + segEnd) / 2 };
            }
            continue;
          }
          const inMin = Math.min(...innerOnLine.map((it) => it.x));
          const inMax = Math.max(...innerOnLine.map((it) => it.x + it.width));
          const leftGapW = Math.max(0, Math.min(segEnd, inMin) - segStart);
          const rightGapW = Math.max(0, segEnd - Math.max(segStart, inMax));
          const candW = rightGapW >= leftGapW ? rightGapW : leftGapW;
          const candMidX =
            rightGapW >= leftGapW
              ? (Math.max(segStart, inMax) + segEnd) / 2
              : (segStart + Math.min(segEnd, inMin)) / 2;
          if (!bestGap || candW > bestGap.width) {
            bestGap = { item, width: candW, midX: candMidX };
          }
        }
        if (!bestGap) continue;
        if (bestGap.width >= minFullW) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.fullLabel;
          bestGap.item.labelFontSize = 8.8;
          bestGap.item.labelX = bestGap.midX;
        } else if (bestGap.width >= minShortW) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.label;
          bestGap.item.labelFontSize = 8.4;
          bestGap.item.labelX = bestGap.midX;
        } else if (bestGap.width >= minCharW) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = Array.from(bestGap.item.label)[0] ?? "名";
          bestGap.item.labelFontSize = 7.6;
          bestGap.item.labelX = bestGap.midX;
        }
      }
    } else {
      const minShortW = estimateRawTextWidth(group[0].label, 8.8) + 4;
      const minFullW = estimateRawTextWidth(group[0].fullLabel, 8.8) + 6;
      const byLine = new Map<number, PendingTray[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const lineItems of byLine.values()) {
        const best = lineItems
          .filter((item) => item.width >= minShortW)
          .sort((a, b) => b.width - a.width)[0];
        if (best) {
          best.showLabel = true;
          best.displayLabel = best.width >= minFullW ? best.fullLabel : best.label;
          best.labelFontSize = 8.8;
        }
      }
    }
  }

  const { lanesById, rowCountByLine } = layoutUnifiedBottomTrays(pendingTrays);
  const WRAP_TOP_PAD = 1.5;
  const WRAP_BOTTOM_PAD = 2.0;
  const wrappedLanesByLine = new Map<number, number[]>();
  for (const item of pendingTrays) {
    if (!hasActivePair(item)) continue;
    const lane = lanesById.get(item.id) ?? 0;
    const list = wrappedLanesByLine.get(item.lineIndex) ?? [];
    if (!list.includes(lane)) {
      list.push(lane);
      list.sort((a, b) => a - b);
      wrappedLanesByLine.set(item.lineIndex, list);
    }
  }

  const lastEndByGroup = new Map<string, { lineIndex: number; right: number; width: number; y: number }>();
  const lineBypassExtra = new Map<number, number>();

  for (const item of pendingTrays) {
    const lane = lanesById.get(item.id) ?? 0;
    const wrappedList = wrappedLanesByLine.get(item.lineIndex) ?? [];
    const wrappedBefore = wrappedList.filter((l) => l < lane).length;
    const isWrappedRow = wrappedList.includes(lane);
    const y =
      item.baseBottom
      + TRAY_START_GAP
      + lane * TRAY_STEP
      + wrappedBefore * (WRAP_TOP_PAD + WRAP_BOTTOM_PAD)
      + (isWrappedRow ? WRAP_TOP_PAD : 0);

    const activeWrapped = hasActivePair(item) ? item.wrappedRole : undefined;
    const boxX = activeWrapped === "inner" ? item.x + 2 : item.x;
    const boxW = activeWrapped === "inner" ? Math.max(6, item.width - 4) : item.width;
    const boxY = activeWrapped === "outer" ? y - 1.5 : activeWrapped === "inner" ? y + 0.5 : y;
    const boxH = activeWrapped === "outer" ? TRAY_H + 3 : activeWrapped === "inner" ? TRAY_H - 1 : TRAY_H;
    const boxRx = activeWrapped === "outer" ? 4.5 : activeWrapped === "inner" ? 3 : 3.5;

    const prevEnd = lastEndByGroup.get(item.groupId);
    let bridgePath: string | undefined;

    if (
      item.segIdx > 0
      && item.rectIdx === 0
      && prevEnd
      && prevEnd.lineIndex === item.lineIndex
      && Math.abs(prevEnd.y - y) < 2
    ) {
      const useBypass = item.isMain && Boolean(item.gapHasEmbeddedClause[item.segIdx - 1]);
      if (useBypass) {
        bridgePath = buildBottomBypassPath(
          prevEnd.right,
          prevEnd.width,
          boxX,
          boxW,
          boxY + boxH,
          BYPASS_DROP,
        );
        lineBypassExtra.set(item.lineIndex, Math.max(lineBypassExtra.get(item.lineIndex) ?? 0, BYPASS_DROP + 3));
      } else {
        const midY = boxY + boxH / 2;
        bridgePath = `M ${prevEnd.right.toFixed(1)},${midY.toFixed(1)} L ${boxX.toFixed(1)},${midY.toFixed(1)}`;
      }
    }

    nextTrays.push({
      key: item.id,
      x: boxX,
      y: boxY,
      width: boxW,
      height: boxH,
      rx: boxRx,
      color: item.color,
      fill: item.fill,
      border: item.border,
      dashed: item.dashed,
      label: item.displayLabel,
      labelX: item.labelX ?? boxX + boxW / 2,
      labelY: boxY + boxH / 2 + 3.1,
      labelFontSize: item.labelFontSize,
      showLabel: item.showLabel,
      range: item.range,
      tooltip: item.tooltip,
      bridgePath,
      wrappedRole: activeWrapped,
      grammarKey: item.grammarKey,
      anchorRange: item.anchorRange,
    });
    lastEndByGroup.set(item.groupId, { lineIndex: item.lineIndex, right: boxX + boxW, width: boxW, y });
  }
  // 确保外围包裹框绘制在最底、内层连体从句框绘制在其上
  nextTrays.sort(
    (a, b) =>
      (a.wrappedRole === "outer" ? 0 : 1) - (b.wrappedRole === "outer" ? 0 : 1),
  );

  // 3. 上方正交圆角弧线层（锚定文节主辞 + 同目标中心窄带错开，已在上方计算 activeEdges）
  const RUBY_CLEARANCE = 9;
  const PLAIN_CLEARANCE = 3.5;
  const RAIL_GAP = 11;
  const ARC_STEP = 19;

  const lineTopReach = new Map<number, number>();
  const lineBottomReach = new Map<number, number>();
  const lineHasRuby = new Map<number, boolean>();
  const lineMinTop = new Map<number, number>();
  let glyphHeight = 22;
  for (const node of partNodes) {
    const r = node.el.getClientRects()[0];
    if (!r || r.width < 0.5) continue;
    const top = r.top - containerRect.top;
    const idx = lineTops.findIndex((t) => Math.abs(t - top) < 12);
    if (idx >= 0) {
      if (node.hasRuby) lineHasRuby.set(idx, true);
      const prevTop = lineMinTop.get(idx);
      lineMinTop.set(idx, prevTop === undefined ? top : Math.min(prevTop, top));
      glyphHeight = Math.max(glyphHeight, Math.min(48, Math.ceil(r.height)));
    }
  }
  for (const [idx, rowCount] of rowCountByLine.entries()) {
    if (rowCount > 0) {
      const bypassExtra = lineBypassExtra.get(idx) ?? 0;
      const wrappedExtra = (wrappedLanesByLine.get(idx)?.length ?? 0) * (WRAP_TOP_PAD + WRAP_BOTTOM_PAD);
      lineBottomReach.set(idx, TRAY_START_GAP + rowCount * TRAY_STEP + wrappedExtra + bypassExtra + 2);
    }
  }

  const layoutArcGroup = (
    edges: typeof activeEdges,
    markers: typeof independentMarkers,
  ) => {
    const measuredArcs = edges
      .map((arc) => {
        const srcSegs = measure(arc.srcAnchorRange);
        const tgtSegs = measure(arc.targetRange);
        if (!srcSegs.length || !tgtSegs.length) return null;
        const srcSeg = srcSegs[srcSegs.length - 1];
        const tgtSeg = tgtSegs[0];
        return { arc, srcSeg, tgtSeg };
      })
      .filter((item): item is NonNullable<typeof item> => Boolean(item));

    // 为起止端口分配精确横坐标：同节点兼有左右来去连边时分居中心两侧，使相邻弧线不碰撞；
    // 跨行关系的源端入边与目标端代理短弧同样参与端口错开分配。
    const portInputs = measuredArcs.flatMap(({ arc, srcSeg, tgtSeg }) => {
      const crossLine = srcSeg.lineIndex !== tgtSeg.lineIndex;
      if (!crossLine) {
        return [
          {
            key: arc.key,
            srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
            tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
            srcCenterX: srcSeg.midX,
            srcWidth: srcSeg.right - srcSeg.left,
            tgtCenterX: tgtSeg.midX,
            tgtWidth: tgtSeg.right - tgtSeg.left,
          },
        ];
      }
      const prelimProxy = layoutCrossLineProxyArc({
        x2: tgtSeg.midX,
        containerWidth: svgWidth.value,
        srcHeadSurface: arc.srcHeadSurface,
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        baseFontSize: 9.2,
      });
      return [
        {
          key: `${arc.key}:src`,
          srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
          tgtNodeKey: `__cross_stub__:${arc.key}`,
          srcCenterX: srcSeg.midX,
          srcWidth: srcSeg.right - srcSeg.left,
          tgtCenterX: srcSeg.midX,
          tgtWidth: 0,
        },
        {
          key: `${arc.key}:tgt`,
          srcNodeKey: `__cross_proxy__:${arc.key}`,
          tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
          srcCenterX: prelimProxy.chipX + prelimProxy.chipW / 2,
          srcWidth: prelimProxy.chipW,
          tgtCenterX: tgtSeg.midX,
          tgtWidth: tgtSeg.right - tgtSeg.left,
        },
      ];
    });
    const portAnchors = assignArcEndpointAnchors(portInputs, {
      stepPx: 3.8,
      maxSpanPx: 11,
      maxWidthRatio: 0.38,
    });

    const preparedArcs = measuredArcs.map(({ arc, srcSeg, tgtSeg }) => {
      const crossLine = srcSeg.lineIndex !== tgtSeg.lineIndex;
      if (!crossLine) {
        const anchor = portAnchors.get(arc.key);
        const x1 = anchor?.x1 ?? srcSeg.midX;
        const x2 = anchor?.x2 ?? tgtSeg.midX;
        const pillSpec = fitArcPillLabel({
          fullLabel: arc.label,
          roleShort: arc.roleShort,
          spanPx: Math.abs(x2 - x1),
          baseFontSize: 9.2,
        });
        return {
          arc,
          srcSeg,
          tgtSeg,
          crossLine: false as const,
          x1,
          x2,
          pillSpec,
          srcLabelX: (x1 + x2) / 2,
          proxy: null,
        };
      }
      const x1 = portAnchors.get(`${arc.key}:src`)?.x1 ?? srcSeg.midX;
      const x2 = portAnchors.get(`${arc.key}:tgt`)?.x2 ?? tgtSeg.midX;
      const srcPillSpec = fitArcPillLabel({
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        spanPx: Number.POSITIVE_INFINITY,
        baseFontSize: 9.2,
      });
      const srcLabelX = Math.max(
        srcPillSpec.pillW / 2 + 4,
        Math.min(Math.max(srcPillSpec.pillW / 2 + 4, svgWidth.value - srcPillSpec.pillW / 2 - 4), x1),
      );
      const proxy = layoutCrossLineProxyArc({
        x2,
        containerWidth: svgWidth.value,
        srcHeadSurface: arc.srcHeadSurface,
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        baseFontSize: 9.2,
      });
      return {
        arc,
        srcSeg,
        tgtSeg,
        crossLine: true as const,
        x1,
        x2,
        pillSpec: srcPillSpec,
        srcLabelX,
        proxy,
      };
    });

    const arcLaneInputs: {
      key: string;
      lineIndex: number;
      x1: number;
      x2: number;
      pillW: number;
      crossLine: boolean;
    }[] = [];
    for (const item of preparedArcs) {
      if (!item.crossLine || !item.proxy) {
        arcLaneInputs.push({
          key: item.arc.key,
          lineIndex: item.srcSeg.lineIndex,
          x1: item.x1,
          x2: item.x2,
          pillW: item.pillSpec.pillW,
          crossLine: false,
        });
      } else {
        arcLaneInputs.push(
          {
            key: `${item.arc.key}:src`,
            lineIndex: item.srcSeg.lineIndex,
            x1: Math.min(item.x1, item.srcLabelX - item.pillSpec.pillW / 2),
            x2: Math.max(item.x1, item.srcLabelX + item.pillSpec.pillW / 2),
            pillW: item.pillSpec.pillW,
            crossLine: true,
          },
          {
            key: `${item.arc.key}:tgt`,
            lineIndex: item.tgtSeg.lineIndex,
            x1: item.proxy.occMinX,
            x2: item.proxy.occMaxX,
            pillW: item.proxy.pillSpec.pillW,
            crossLine: true,
          },
        );
      }
    }

    const measuredIndependent = markers
      .map((marker) => {
        const segs = measure(marker.anchorRange);
        if (!segs.length) return null;
        const seg = segs[segs.length - 1];
        const pillSpec = fitArcPillLabel({
          fullLabel: marker.label,
          roleShort: marker.label,
          spanPx: Number.POSITIVE_INFINITY,
          baseFontSize: 9.2,
        });
        const labelX = Math.max(
          pillSpec.pillW / 2 + 2,
          Math.min(Math.max(pillSpec.pillW / 2 + 2, svgWidth.value - pillSpec.pillW / 2 - 2), seg.midX),
        );
        return { marker, seg, pillSpec, labelX };
      })
      .filter((item): item is NonNullable<typeof item> => Boolean(item));

    for (const { marker, seg, pillSpec, labelX } of measuredIndependent) {
      arcLaneInputs.push({
        key: marker.key,
        lineIndex: seg.lineIndex,
        x1: Math.min(seg.midX, labelX - pillSpec.pillW / 2),
        x2: Math.max(seg.midX, labelX + pillSpec.pillW / 2),
        pillW: pillSpec.pillW,
        crossLine: false,
      });
    }

    const arcLanesByKey = layoutTopArcLanes(arcLaneInputs);
    const arcLineHasRuby = new Map<number, boolean>();
    for (const item of preparedArcs) {
      if (item.srcSeg.hasRuby) arcLineHasRuby.set(item.srcSeg.lineIndex, true);
      if (item.tgtSeg.hasRuby) arcLineHasRuby.set(item.tgtSeg.lineIndex, true);
    }
    for (const item of measuredIndependent) {
      if (item.seg.hasRuby) arcLineHasRuby.set(item.seg.lineIndex, true);
    }

    return { preparedArcs, measuredIndependent, arcLanesByKey, arcLineHasRuby };
  };

  const activeIndependentMarkers =
    effectiveShowHighlight && effectiveFocusBunsetsuKey
      ? independentMarkers.filter((m) =>
          hoveredBunsetsuList.length > 1
            ? roleTargetKeys.has(m.bunsetsuKey)
            : m.bunsetsuKey === effectiveFocusBunsetsuKey,
        )
      : [];

  const {
    preparedArcs,
    measuredIndependent,
    arcLanesByKey,
    arcLineHasRuby,
  } = layoutArcGroup(activeEdges, activeIndependentMarkers);

  let minTopY = 0;
  let maxBottomY = svgHeight.value;

  for (const { arc, srcSeg, tgtSeg, crossLine, x1, x2, pillSpec, srcLabelX, proxy } of preparedArcs) {
    const srcClearance = srcSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const tgtClearance = tgtSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const y1 = srcSeg.top - srcClearance;
    const y2 = tgtSeg.top - tgtClearance;
    const sourceHighlightRects = arc.fullSourceRanges.flatMap((r) => measure(r));
    const markerHighlightRects = arc.markerRanges.flatMap((r) => measure(r));
    const targetHighlightRects = measure(arc.targetRange);

    if (!crossLine) {
      const lane = arcLanesByKey.get(arc.key) ?? 0;
      const lineTop = lineMinTop.get(srcSeg.lineIndex) ?? Math.min(srcSeg.top, tgtSeg.top);
      const lineClearance = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const lineBaseRailY = lineTop - lineClearance - RAIL_GAP;
      const railY = lineBaseRailY - lane * ARC_STEP;
      const reachAboveText = Math.min(srcSeg.top, tgtSeg.top) - (railY - 9);
      lineTopReach.set(srcSeg.lineIndex, Math.max(lineTopReach.get(srcSeg.lineIndex) ?? 0, reachAboveText));
      minTopY = Math.min(minTopY, railY - 9);
      const path = buildOrthogonalPath(x1, y1, x2, y2, railY);
      const labelX = (x1 + x2) / 2;
      nextArcs.push({
        key: arc.key,
        edgeKey: arc.key,
        variant: "same-line",
        kind: arc.kind,
        path,
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: arc.dashed,
        crossLine: false,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX,
        labelY: railY,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: { x: x1, y: y1 },
        arrowPoints: buildDownArrow(x2, y2),
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });
    } else if (proxy) {
      // 1) 源端（出发词上方）：仅保留实线入边与标签，移除跨行出边
      const srcLane = arcLanesByKey.get(`${arc.key}:src`) ?? 0;
      const srcLineTop = lineMinTop.get(srcSeg.lineIndex) ?? srcSeg.top;
      const srcLineClearance = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const srcRailY = srcLineTop - srcLineClearance - RAIL_GAP - srcLane * ARC_STEP;
      lineTopReach.set(
        srcSeg.lineIndex,
        Math.max(lineTopReach.get(srcSeg.lineIndex) ?? 0, srcSeg.top - (srcRailY - 9)),
      );
      minTopY = Math.min(minTopY, srcRailY - 9);
      nextArcs.push({
        key: `${arc.key}:src`,
        edgeKey: arc.key,
        variant: "cross-src",
        kind: arc.kind,
        path: buildSourceStubPath(x1, y1, srcLabelX, srcRailY, pillSpec.pillW, pillSpec.pillH),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX: srcLabelX,
        labelY: srcRailY,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: { x: x1, y: y1 },
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });

      // 2) 目标端（目标主辞上方）：在目标上方补充靠近的出发词胶囊、关系标签与实线连接
      const tgtLane = arcLanesByKey.get(`${arc.key}:tgt`) ?? 0;
      const tgtLineTop = lineMinTop.get(tgtSeg.lineIndex) ?? tgtSeg.top;
      const tgtLineClearance = arcLineHasRuby.get(tgtSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const tgtRailY = tgtLineTop - tgtLineClearance - RAIL_GAP - tgtLane * ARC_STEP;
      lineTopReach.set(
        tgtSeg.lineIndex,
        Math.max(lineTopReach.get(tgtSeg.lineIndex) ?? 0, tgtSeg.top - (tgtRailY - 10)),
      );
      minTopY = Math.min(minTopY, tgtRailY - 10);
      nextArcs.push({
        key: `${arc.key}:tgt`,
        edgeKey: arc.key,
        variant: "cross-tgt",
        kind: arc.kind,
        path: buildProxyElbowPath(proxy.chipConnX, tgtRailY, x2, y2),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        label: proxy.pillSpec.label,
        labelFontSize: proxy.pillSpec.fontSize,
        labelX: proxy.pillX,
        labelY: tgtRailY,
        pillW: proxy.pillSpec.pillW,
        pillH: proxy.pillSpec.pillH,
        srcDot: { x: proxy.chipConnX, y: tgtRailY },
        arrowPoints: buildDownArrow(x2, y2),
        proxyChip: {
          label: proxy.chipLabel,
          x: proxy.chipX,
          y: tgtRailY - proxy.chipH / 2,
          width: proxy.chipW,
          height: proxy.chipH,
          fontSize: proxy.chipFontSize,
          fullSurface: arc.srcHeadSurface,
        },
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });
    }
  }

  for (const { marker, seg, pillSpec, labelX } of measuredIndependent) {
    const lane = arcLanesByKey.get(marker.key) ?? 0;
    const lineTop = lineMinTop.get(seg.lineIndex) ?? seg.top;
    const lineClearance = arcLineHasRuby.get(seg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const railY = lineTop - lineClearance - RAIL_GAP - lane * ARC_STEP;
    const segClearance = seg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const y2 = seg.top - segClearance;
    const reachAboveText = seg.top - (railY - 9);
    lineTopReach.set(seg.lineIndex, Math.max(lineTopReach.get(seg.lineIndex) ?? 0, reachAboveText));
    minTopY = Math.min(minTopY, railY - 9);
    const stemStartY = railY + pillSpec.pillH / 2;
    const path =
      Math.abs(labelX - seg.midX) < 1.5
        ? `M ${seg.midX.toFixed(1)},${stemStartY.toFixed(1)} L ${seg.midX.toFixed(1)},${y2.toFixed(1)}`
        : `M ${labelX.toFixed(1)},${stemStartY.toFixed(1)} L ${seg.midX.toFixed(1)},${y2.toFixed(1)}`;
    nextIndependent.push({
      key: marker.key,
      bunsetsuKey: marker.bunsetsuKey,
      anchorRange: marker.anchorRange,
      path,
      arrowPoints: buildDownArrow(seg.midX, y2),
      color: marker.color,
      softBg: marker.softBg,
      label: pillSpec.label,
      labelFontSize: pillSpec.fontSize,
      labelX,
      labelY: railY,
      pillW: pillSpec.pillW,
      pillH: pillSpec.pillH,
      highlightRects: measure(marker.anchorRange),
      tooltip: marker.tooltip,
    });
  }

  for (const tray of nextTrays) {
    const extra = tray.bridgePath ? BYPASS_DROP + 3 : 0;
    maxBottomY = Math.max(maxBottomY, tray.y + tray.height + extra + 4);
  }

  // 仅针对当前激活句涉及的视觉行动态计算每行所需的上/下净空，其余行保持原排版不变。
  const hasAnyActiveOption =
    props.options.highlight === "focus" || props.options.showBunsetsu || props.options.showClauses;
  const sentenceLineIndices = new Set<number>();
  if (hasAnyActiveOption && effectiveLogicalSentence) {
    for (const bKey of effectiveLogicalSentence.bunsetsuGlobalKeys) {
      const b = props.corpus.bunsetsuByKey.get(bKey);
      if (!b || !overlaps(b.globalRange, props.paraRange)) continue;
      for (const seg of measure(b.globalRange)) {
        sentenceLineIndices.add(seg.lineIndex);
      }
    }
  }
  for (const tray of nextTrays) {
    const segs = measure(tray.range);
    for (const seg of segs) sentenceLineIndices.add(seg.lineIndex);
  }

  const envTopReach = new Map<number, number>(lineTopReach);
  const envBottomReach = new Map<number, number>(lineBottomReach);

  if (!isHoverPreview && hasAnyActiveOption && effectiveLogicalSentence) {
    const sentKeys = effectiveLogicalSentence.bunsetsuGlobalKeys;
    if (props.options.highlight === "focus") {
      for (const bKey of sentKeys) {
        if (bKey === effectiveFocusBunsetsuKey) continue;
        const bEdges = unifiedEdges.filter(
          (e) =>
            (e.srcKey === bKey || e.tgtKey === bKey)
            && (!sentenceBunsetsuKeys || (sentenceBunsetsuKeys.has(e.srcKey) && sentenceBunsetsuKeys.has(e.tgtKey))),
        );
        const bMarkers = independentMarkers.filter((m) => m.bunsetsuKey === bKey);
        if (!bEdges.length && !bMarkers.length) continue;
        const layout = layoutArcGroup(bEdges, bMarkers);
        for (const item of layout.preparedArcs) {
          if (!item.crossLine) {
            const lane = layout.arcLanesByKey.get(item.arc.key) ?? 0;
            const lineTop = lineMinTop.get(item.srcSeg.lineIndex) ?? Math.min(item.srcSeg.top, item.tgtSeg.top);
            const lineClearance = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
            const railY = lineTop - lineClearance - RAIL_GAP - lane * ARC_STEP;
            const reach = Math.min(item.srcSeg.top, item.tgtSeg.top) - (railY - 9);
            envTopReach.set(item.srcSeg.lineIndex, Math.max(envTopReach.get(item.srcSeg.lineIndex) ?? 0, reach));
          } else if (item.proxy) {
            const srcLane = layout.arcLanesByKey.get(`${item.arc.key}:src`) ?? 0;
            const srcLineTop = lineMinTop.get(item.srcSeg.lineIndex) ?? item.srcSeg.top;
            const srcClear = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
            const srcRailY = srcLineTop - srcClear - RAIL_GAP - srcLane * ARC_STEP;
            envTopReach.set(item.srcSeg.lineIndex, Math.max(envTopReach.get(item.srcSeg.lineIndex) ?? 0, item.srcSeg.top - (srcRailY - 9)));

            const tgtLane = layout.arcLanesByKey.get(`${item.arc.key}:tgt`) ?? 0;
            const tgtLineTop = lineMinTop.get(item.tgtSeg.lineIndex) ?? item.tgtSeg.top;
            const tgtClear = layout.arcLineHasRuby.get(item.tgtSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
            const tgtRailY = tgtLineTop - tgtClear - RAIL_GAP - tgtLane * ARC_STEP;
            envTopReach.set(item.tgtSeg.lineIndex, Math.max(envTopReach.get(item.tgtSeg.lineIndex) ?? 0, item.tgtSeg.top - (tgtRailY - 10)));
          }
        }
        for (const item of layout.measuredIndependent) {
          const lane = layout.arcLanesByKey.get(item.marker.key) ?? 0;
          const lineTop = lineMinTop.get(item.seg.lineIndex) ?? item.seg.top;
          const lineClearance = layout.arcLineHasRuby.get(item.seg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
          const railY = lineTop - lineClearance - RAIL_GAP - lane * ARC_STEP;
          envTopReach.set(item.seg.lineIndex, Math.max(envTopReach.get(item.seg.lineIndex) ?? 0, item.seg.top - (railY - 9)));
        }
      }
    }

    if (props.options.showBunsetsu || props.options.showClauses) {
      const scopeRectsByKey = new Map<string, UnifiedBottomTrayInput[]>();
      const scopeExtraByKey = new Map<string, { wrapped: boolean; hasBypass: boolean }>();
      if (props.options.showClauses && sentenceScopeTrays.length) {
        for (const tray of sentenceScopeTrays) {
          const inputs: UnifiedBottomTrayInput[] = [];
          const wrappedPairGroupId = tray.wrappedClauseKey ?? tray.wrappedByPhraseKey;
          let hasBypass = false;
          tray.charRanges.forEach((rawRange, segIdx) => {
            if (!overlaps(rawRange, props.paraRange)) return;
            const segRange = trimRangeWhitespace(partNodes, rawRange);
            if (!segRange) return;
            const rects = measure(segRange);
            if (segIdx > 0 && tray.isMain && tray.gapHasEmbeddedClause[segIdx - 1]) {
              hasBypass = true;
            }
            rects.forEach((rect, rIdx) => {
              inputs.push({
                id: `${tray.key}:${segIdx}:${rIdx}`,
                groupId: tray.key,
                layer: "scope",
                lineIndex: rect.lineIndex,
                left: rect.left,
                right: rect.right,
                logicalLane: tray.lane,
                wrappedPairGroupId,
              });
            });
          });
          scopeRectsByKey.set(tray.key, inputs);
          scopeExtraByKey.set(tray.key, { wrapped: Boolean(wrappedPairGroupId), hasBypass });
        }
      }

      for (const bKey of sentKeys) {
        const b = props.corpus.bunsetsuByKey.get(bKey);
        if (!b || !overlaps(b.globalRange, props.paraRange)) continue;
        const bInputs: UnifiedBottomTrayInput[] = [];
        if (props.options.showBunsetsu) {
          const bRects = measure(b.globalRange);
          bRects.forEach((rect, rIdx) => {
            bInputs.push({
              id: `env-nb:${bKey}:${rIdx}`,
              groupId: `env-nb:${bKey}`,
              layer: "bunsetsu",
              lineIndex: rect.lineIndex,
              left: rect.left,
              right: rect.right,
              logicalLane: 0,
            });
          });
        }
        let hasBypass = false;
        let hasWrapped = false;
        if (props.options.showClauses) {
          for (const tray of sentenceScopeTrays) {
            if (!tray.memberKeys.has(bKey)) continue;
            const inputs = scopeRectsByKey.get(tray.key);
            if (inputs?.length) bInputs.push(...inputs);
            const ex = scopeExtraByKey.get(tray.key);
            if (ex?.hasBypass) hasBypass = true;
            if (ex?.wrapped) hasWrapped = true;
          }
        }
        if (!bInputs.length) continue;
        const { rowCountByLine: envRows } = layoutUnifiedBottomTrays(bInputs);
        for (const [idx, rowCount] of envRows.entries()) {
          if (rowCount > 0) {
            const reach =
              TRAY_START_GAP
              + rowCount * TRAY_STEP
              + (hasWrapped ? WRAP_TOP_PAD + WRAP_BOTTOM_PAD : 0)
              + (hasBypass ? BYPASS_DROP + 3 : 0)
              + 2;
            envBottomReach.set(idx, Math.max(envBottomReach.get(idx) ?? 0, reach));
          }
        }
      }
    }
  }

  const lastLineIndex = lineTops.length - 1;
  const line0Top = lineMinTop.get(0) ?? 0;
  const line0EnvTop = sentenceLineIndices.has(0) ? (envTopReach.get(0) ?? 0) : 0;
  const needTopFromEnv = line0EnvTop > line0Top ? Math.min(160, Math.ceil(line0EnvTop - line0Top) + 6) : 0;
  const needTop = Math.max(minTopY < 0 ? Math.min(160, Math.ceil(-minTopY) + 6) : 0, needTopFromEnv);

  const lastLineEnvBottom =
    lastLineIndex >= 0 && sentenceLineIndices.has(lastLineIndex)
      ? (envBottomReach.get(lastLineIndex) ?? 0)
      : 0;
  const lastLineBottomY =
    lastLineIndex >= 0 ? (lineBottomY.get(lastLineIndex) ?? svgHeight.value) : svgHeight.value;
  const envMaxBottomY = lastLineEnvBottom > 0 ? lastLineBottomY + lastLineEnvBottom + 4 : svgHeight.value;
  const effectiveMaxBottomY = Math.max(maxBottomY, envMaxBottomY);
  const needBottom =
    effectiveMaxBottomY > svgHeight.value
      ? Math.min(160, Math.ceil(effectiveMaxBottomY - svgHeight.value) + 6)
      : 0;

  const nextLineStruts: Record<string, LineStrutSpec> = {};
  if (!isHoverPreview && lineTops.length >= 2 && sentenceLineIndices.size > 0) {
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
      // 单向撑开时收敛非撑开侧高度在字框内部，防止第 0 行顶部或末行底部被估算值反推引发二次度量漂移。
      const effectiveAscent = abovePx > 0 ? ascentPx : Math.max(1, Math.floor(glyphHeight * 0.45));
      const effectiveDescent = belowPx > 0 ? descentPx : Math.max(1, Math.floor(glyphHeight * 0.12));
      nextLineStruts[anchorKey] = {
        heightPx: abovePx + effectiveAscent + effectiveDescent + belowPx,
        verticalAlignPx: -(belowPx + effectiveDescent),
      };
    }
  }

  // 瞬态悬停预览不调整段落行距与留白，避免鼠标下文本跳动；仅在锁定焦点或配置变更时上报按行度量
  const metricsChanged =
    !isHoverPreview
    && (
      Math.abs(needTop - lastTopPad) >= 2
      || Math.abs(needBottom - lastBottomPad) >= 2
      || lastMinLineHeight !== 0
      || !lineStrutsEqual(lastLineStruts, nextLineStruts)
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
    // 等待父组件将新 padding 与行撑杆同步写入 DOM 后，在同帧微任务内完成终态重测再提交 SVG，消除旧坐标闪烁帧。
    if (settlePass < 1) {
      void nextTick().then(() => {
        if (overlayDisposed || generation !== recomputeGeneration) return;
        recompute(settlePass + 1);
      });
      return;
    }
  }

  // 若当前重算导致原先悬停的弧线不再存在，立即清理滞留的边悬停状态，避免后续新弧线出现虚影或旧框残留
  if (localHoveredEdgeKey.value && !nextArcs.some((a) => a.edgeKey === localHoveredEdgeKey.value)) {
    localHoveredEdgeKey.value = null;
    hoveredArcHighlights.value = [];
    emit("hoverEdge", null);
  }

  roleTints.value = nextRoles;
  bottomTrays.value = nextTrays;
  arcs.value = nextArcs;
  independentAnnotations.value = nextIndependent;

  // 关闭弧线与托盘时：以不扩张任何行距的极细底线提示高信息量跨词构式/叠加栈/连续活用，支持点击定位右侧完整讲解。
  const nextSimplified: SimplifiedDecorationVisual[] = [];
  if (
    props.options.highlight === "off"
    && !props.options.showBunsetsu
    && !props.options.showClauses
  ) {
    const rawDecs = collectSimplifiedGrammarDecorations({
      constructions: props.slice.constructions,
      relationExplanations: props.slice.relationExplanations,
      morphologyGroups: props.slice.morphologyGroups,
    });
    for (const dec of rawDecs) {
      const rects: LineSegment[] = [];
      for (const r of dec.ranges) {
        if (!overlaps(r, props.paraRange)) continue;
        rects.push(...measure(r));
      }
      if (!rects.length) continue;
      const stroke = dec.category === "correlative"
        ? "rgba(180, 83, 9, 0.55)"
        : dec.category === "stack"
          ? "rgba(15, 118, 110, 0.55)"
          : dec.category === "morphology_group"
            ? "rgba(109, 40, 217, 0.45)"
            : "rgba(37, 99, 235, 0.52)";
      nextSimplified.push({
        key: dec.key,
        grammarKey: dec.grammarKey,
        category: dec.category,
        rects,
        anchorRange: dec.anchorRange,
        allRanges: dec.ranges,
        stroke,
        dashed: dec.category === "correlative" || dec.category === "morphology_group",
        tooltip: dec.tooltip,
      });
    }
  }
  simplifiedDecorations.value = nextSimplified;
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
    localHoveredEdgeKey.value = null;
    hoveredArcHighlights.value = [];
    recompute();
  },
  { immediate: true, flush: "post" },
);

watch(
  () => props.hoveredHighlightRanges,
  (next) => {
    if (next?.length) {
      localHoveredEdgeKey.value = null;
      hoveredArcHighlights.value = [];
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
  <svg
    v-if="svgWidth > 0 && svgHeight > 0"
    class="l7-overlay-svg"
    :width="svgWidth"
    :height="svgHeight"
    :viewBox="`0 0 ${svgWidth} ${svgHeight}`"
    aria-hidden="true"
  >
    <!-- 0. 关闭弧线与托盘时的无行距简化正文装饰（仅高价值跨词构式/叠加栈/连续活用） -->
    <g v-if="simplifiedDecorations.length" class="l7-layer-simplified">
      <g
        v-for="dec in simplifiedDecorations"
        :key="dec.key"
        class="l7-simplified-dec"
        @mouseenter="emit('hoverRanges', dec.allRanges)"
        @mouseleave="emit('hoverRanges', null)"
        @click.stop="emit('selectGrammar', { grammarKey: dec.grammarKey, range: dec.anchorRange })"
      >
        <title>{{ dec.tooltip }}</title>
        <g v-for="(rect, idx) in dec.rects" :key="`${dec.key}:${idx}`">
          <line
            :x1="rect.left + 1"
            :y1="rect.bottom + 0.5"
            :x2="rect.right - 1"
            :y2="rect.bottom + 0.5"
            :stroke="dec.stroke"
            stroke-width="1.25"
            :stroke-dasharray="dec.dashed ? '3 2' : undefined"
            stroke-linecap="round"
          />
          <rect
            :x="rect.left"
            :y="rect.bottom - 3"
            :width="Math.max(4, rect.right - rect.left)"
            height="6"
            fill="transparent"
          />
        </g>
      </g>
    </g>

    <!-- 1. 主谓宾/成分风格着色层 -->
    <g class="l7-layer-roles">
      <template v-for="item in roleTints" :key="item.key">
        <g v-for="(rect, idx) in item.rects" :key="`${item.key}:${idx}`">
          <rect
            :x="rect.left"
            :y="rect.top"
            :width="rect.right - rect.left"
            :height="rect.bottom - rect.top"
            rx="3.5"
            :fill="item.fill"
          />
          <line
            :x1="rect.left + 1"
            :y1="rect.bottom + 0.5"
            :x2="rect.right - 1"
            :y2="rect.bottom + 0.5"
            :stroke="item.bottomStroke"
            :stroke-width="item.isRoot ? 2 : 1.5"
            :stroke-dasharray="item.dashedBottom ? '3 2' : undefined"
            stroke-linecap="round"
          />
        </g>
        <!-- 句根极简柔和红点角标 -->
        <circle
          v-if="item.isRoot && item.rootDot"
          :cx="item.rootDot.x"
          :cy="item.rootDot.y"
          r="3"
          fill="#c83e3e"
          stroke="#ffffff"
          stroke-width="1"
        />
      </template>
    </g>

    <!-- 2. 关系弧线悬停完整三段高亮 -->
    <g class="l7-layer-highlights">
      <template v-for="hl in [...externalEdgeHighlights, ...hoveredArcHighlights]" :key="hl.key">
        <rect
          v-for="(rect, idx) in hl.rects"
          :key="`${hl.key}:${idx}`"
          :x="rect.left - (hl.expandX ?? 1)"
          :y="rect.top - 1"
          :width="Math.max(2, rect.right - rect.left + (hl.expandX ?? 1) * 2)"
          :height="rect.bottom - rect.top + 2"
          rx="4"
          :fill="hl.fill"
          :stroke="hl.stroke"
          :stroke-dasharray="hl.strokeDash"
          stroke-width="1.15"
        />
      </template>
    </g>

    <!-- 3. 统一底部托盘（文节托盘 + 嵌套范围托盘 + 分段主句下方绕行虚线） -->
    <g class="l7-layer-trays">
      <g
        v-for="tray in bottomTrays"
        :key="tray.key"
        class="l7-tray"
        @mouseenter="emit('hoverRanges', [tray.range])"
        @mouseleave="emit('hoverRanges', null)"
        @click.stop="
          tray.grammarKey
            ? emit('selectGrammar', { grammarKey: tray.grammarKey, range: tray.anchorRange ?? tray.range })
            : emit('focusRange', tray.range)
        "
      >
        <title>{{ tray.tooltip }}</title>
        <path
          v-if="tray.bridgePath"
          :d="tray.bridgePath"
          fill="none"
          :stroke="tray.color"
          stroke-dasharray="3 2.5"
          stroke-width="1.2"
          stroke-opacity="0.78"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <rect
          :x="tray.x"
          :y="tray.y"
          :width="tray.width"
          :height="tray.height"
          :rx="tray.rx"
          :fill="tray.fill"
          :stroke="tray.border"
          :stroke-dasharray="tray.dashed ? '3 2' : undefined"
          stroke-width="0.95"
        />
        <text
          v-if="tray.showLabel"
          :x="tray.labelX"
          :y="tray.labelY"
          text-anchor="middle"
          :fill="tray.color"
          :font-size="tray.labelFontSize"
          font-weight="600"
        >{{ tray.label }}</text>
      </g>
    </g>

    <!-- 4. 上方正交圆角统一句法弧线（跨行关系简化为源端入边标签 + 目标端代理出发词与实线连线） -->
    <g class="l7-layer-arcs">
      <g
        v-for="arc in orderedArcs"
        :key="arc.key"
        class="l7-arc"
        :class="{
          'l7-arc--cross': arc.crossLine,
          'l7-arc--hovered': activeHoveredEdgeKey === arc.edgeKey,
          'l7-arc--dimmed': activeHoveredEdgeKey && activeHoveredEdgeKey !== arc.edgeKey,
        }"
      >
        <path
          :d="arc.path"
          fill="none"
          :stroke="arc.color"
          :stroke-width="activeHoveredEdgeKey === arc.edgeKey ? 2.1 : 1.45"
          :stroke-dasharray="arc.dashed ? '4 2.5' : undefined"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <polyline
          v-if="arc.arrowPoints"
          :points="arc.arrowPoints"
          fill="none"
          :stroke="arc.color"
          :stroke-width="activeHoveredEdgeKey === arc.edgeKey ? 2 : 1.45"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <g
          v-if="arc.proxyChip"
          class="l7-arc-proxy-chip"
          @mouseenter="handleArcHover(arc)"
          @mouseleave="handleArcLeave($event)"
          @click.stop="emit('focusRange', arc.srcAnchorRange)"
        >
          <title>跳回出发词「{{ arc.proxyChip.fullSurface }}」｜{{ arc.tooltip }}</title>
          <rect
            :x="arc.proxyChip.x"
            :y="arc.proxyChip.y"
            :width="arc.proxyChip.width"
            :height="arc.proxyChip.height"
            rx="4"
            fill="#ffffff"
            fill-opacity="0.96"
          />
          <rect
            :x="arc.proxyChip.x"
            :y="arc.proxyChip.y"
            :width="arc.proxyChip.width"
            :height="arc.proxyChip.height"
            rx="4"
            :fill="arc.sourceSoftBg"
            :stroke="arc.sourceColor"
            :stroke-opacity="activeHoveredEdgeKey === arc.edgeKey ? 1 : 0.78"
            :stroke-width="activeHoveredEdgeKey === arc.edgeKey ? 1.5 : 1"
          />
          <text
            :x="arc.proxyChip.x + arc.proxyChip.width / 2"
            :y="arc.proxyChip.y + arc.proxyChip.height / 2 + arc.proxyChip.fontSize * 0.34"
            text-anchor="middle"
            fill="#1c2438"
            :font-size="arc.proxyChip.fontSize"
            font-weight="600"
            class="l7-arc-proxy-chip__text"
          >{{ arc.proxyChip.label }}</text>
        </g>
        <circle v-if="arc.srcDot" :cx="arc.srcDot.x" :cy="arc.srcDot.y" r="2.1" :fill="arc.color" />
        <g
          class="l7-arc-pill"
          @mouseenter="handleArcHover(arc)"
          @mouseleave="handleArcLeave($event)"
          @click.stop="
            arc.grammarKey
              ? emit('selectGrammar', { grammarKey: arc.grammarKey, range: arc.markerRanges[0] ?? arc.srcAnchorRange })
              : emit('focusRange', arc.targetRange)
          "
        >
          <title>{{ arc.tooltip }}</title>
          <rect
            :x="arc.labelX - arc.pillW / 2"
            :y="arc.labelY - arc.pillH / 2"
            :width="arc.pillW"
            :height="arc.pillH"
            rx="4.5"
            fill="#ffffff"
            fill-opacity="0.96"
            :stroke="arc.color"
            :stroke-width="activeHoveredEdgeKey === arc.edgeKey ? 1.5 : 1"
          />
          <text
            :x="arc.labelX"
            :y="arc.labelY + arc.labelFontSize * 0.35"
            text-anchor="middle"
            :fill="arc.color"
            :font-size="arc.labelFontSize"
            font-weight="600"
          >{{ arc.label }}</text>
        </g>
      </g>

      <!-- 独立语（感叹/填充/插入语/呼语：仅标签与指向自身的插入箭头，无其他语素连线） -->
      <g
        v-for="ind in independentAnnotations"
        :key="ind.key"
        class="l7-arc l7-ind-marker"
        @mouseenter="handleIndependentHover(ind)"
        @mouseleave="handleIndependentHover(null)"
        @click.stop="emit('focusRange', ind.anchorRange)"
      >
        <title>{{ ind.tooltip }}</title>
        <path
          :d="ind.path"
          fill="none"
          :stroke="ind.color"
          stroke-width="1.35"
          stroke-dasharray="3 2"
          stroke-linecap="round"
        />
        <polyline
          :points="ind.arrowPoints"
          fill="none"
          :stroke="ind.color"
          stroke-width="1.45"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <g class="l7-arc-pill">
          <rect
            :x="ind.labelX - ind.pillW / 2"
            :y="ind.labelY - ind.pillH / 2"
            :width="ind.pillW"
            :height="ind.pillH"
            rx="4.5"
            fill="#ffffff"
            fill-opacity="0.96"
            :stroke="ind.color"
            stroke-width="1"
          />
          <text
            :x="ind.labelX"
            :y="ind.labelY + ind.labelFontSize * 0.35"
            text-anchor="middle"
            :fill="ind.color"
            :font-size="ind.labelFontSize"
            font-weight="600"
          >{{ ind.label }}</text>
        </g>
      </g>
    </g>
  </svg>
</template>

<style scoped>
.l7-overlay-svg {
  position: absolute;
  inset: 0;
  z-index: 2;
  overflow: visible;
  pointer-events: none;
  font-family: var(--font-ui);
  animation: l7-overlay-fade-in 140ms cubic-bezier(0.2, 0, 0, 1);
}

@keyframes l7-overlay-fade-in {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  .l7-overlay-svg {
    animation: none;
  }
}

.l7-arc {
  opacity: 0.94;
  transition: opacity 120ms ease;
}

.l7-arc--hovered {
  opacity: 1 !important;
}

.l7-arc--dimmed {
  opacity: 0.22;
}

.l7-arc-pill,
.l7-arc-proxy-chip,
.l7-tray,
.l7-simplified-dec {
  pointer-events: auto;
  cursor: pointer;
}

.l7-arc-proxy-chip__text {
  font-family: var(--font-ja);
}
</style>
