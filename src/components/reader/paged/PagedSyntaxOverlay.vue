<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { BookWritingMode } from "../../../reader/ast/types";
import { logicalToPhysicalPoint, rectToLogical, type PhysicalRect } from "../../../reader/paged/axis";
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
  type GlobalLogicalSentence,
  type L7CorpusIndex,
  type L7FocusContext,
  type UnifiedBottomTrayInput,
} from "../../../reader/syntax/model";
import {
  collectSimplifiedGrammarDecorations,
  type SimplifiedGrammarDecoration,
} from "../../../reader/construction/model";
import type { LineStrutSpec, SyntaxDisplayOptions } from "../../../reader/syntax/options";
import { formatPosChinese } from "../../../reader/syntax/taxonomy";

interface LogicalSegment {
  lineIndex: number;
  rect: PhysicalRect;
  inlineStart: number;
  inlineEnd: number;
  inlineMid: number;
  blockStart: number;
  blockEnd: number;
  hasRuby: boolean;
}

interface RoleTint {
  key: string;
  items: Array<{
    x: number;
    y: number;
    width: number;
    height: number;
    lineX1: number;
    lineY1: number;
    lineX2: number;
    lineY2: number;
  }>;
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
  verticalLabel: boolean;
  range: CharRange;
  tooltip: string;
  bridgePath?: string;
  wrappedRole?: "outer" | "inner";
  grammarKey?: string;
  anchorRange?: CharRange;
}

interface SimplifiedDecorationVisual {
  key: string;
  grammarKey: string;
  category: SimplifiedGrammarDecoration["category"];
  items: Array<{
    lineX1: number;
    lineY1: number;
    lineX2: number;
    lineY2: number;
    hitX: number;
    hitY: number;
    hitW: number;
    hitH: number;
  }>;
  anchorRange: CharRange;
  allRanges: CharRange[];
  stroke: string;
  dashed: boolean;
  tooltip: string;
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

interface HighlightBox {
  key: string;
  rects: PhysicalRect[];
  fill: string;
  stroke: string;
  strokeDash?: string;
  expand?: number;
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
  highlightRects: PhysicalRect[];
  tooltip: string;
}

interface PartNode {
  el: HTMLElement;
  start: number;
  end: number;
  hasRuby: boolean;
  cachedRects?: DOMRect[];
}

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
  fontSize?: number;
  lineHeight?: number;
  hoveredEdgeKey?: string | null;
  hoveredRanges?: CharRange[] | null;
  /** 当前焦点激活的 L9 构式范围（仅做正文轻量范围高亮，不增设底部托盘）。 */
  activeConstruction?: { skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null;
  isLensMode?: boolean;
  scopeRange?: [number, number] | null;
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
const roleTints = shallowRef<RoleTint[]>([]);
const bottomTrays = shallowRef<BottomTray[]>([]);
const arcs = shallowRef<ArcItem[]>([]);
const independentAnnotations = shallowRef<IndependentAnnotation[]>([]);
const simplifiedDecorations = shallowRef<SimplifiedDecorationVisual[]>([]);
const localHoveredEdgeKey = ref<string | null>(null);
const hoveredArcHighlights = shallowRef<HighlightBox[]>([]);
const externalEdgeHighlights = shallowRef<HighlightBox[]>([]);

const activeHoveredEdgeKey = computed(() => localHoveredEdgeKey.value ?? props.hoveredEdgeKey ?? null);

/** 悬停弧线置于绘制顺序末尾（跨行关系同步置顶），防止被其余弧线遮盖。 */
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

let cachedSnapshot: {
  partNodes: PartNode[];
  vpRect: DOMRect;
  clipRect: DOMRect;
  lineBlocks: number[];
  unifiedEdges: ReturnType<typeof buildUnifiedSyntaxEdges>["edges"];
} | null = null;
let recomputeScheduled = false;
let hoveringTray = false;
let overlayDisposed = false;
let recomputeGeneration = 0;
let lastLineStruts: Record<string, LineStrutSpec> = {};

function lineStrutsEqual(
  a: Record<string, LineStrutSpec>,
  b: Record<string, LineStrutSpec>,
): boolean {
  const keysA = Object.keys(a);
  const keysB = Object.keys(b);
  if (keysA.length !== keysB.length) return false;
  for (const key of keysA) {
    const va = a[key];
    const vb = b[key];
    if (!va || !vb) return false;
    if (va.heightPx !== vb.heightPx || va.verticalAlignPx !== vb.verticalAlignPx) return false;
  }
  return true;
}

function overlaps(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

function colorWithAlpha(color: string, alpha: number): string {
  const match = /^#([0-9a-f]{6})$/i.exec(color.trim());
  if (!match) return `rgba(37, 99, 235, ${alpha})`;
  const value = Number.parseInt(match[1], 16);
  return `rgba(${(value >> 16) & 255}, ${(value >> 8) & 255}, ${value & 255}, ${alpha})`;
}

function estimateRawTextWidth(text: string, fontSize = 8.6): number {
  let width = 0;
  for (const ch of text) {
    width += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.58;
  }
  return Math.ceil(width);
}

/**
 * 测量单个 DOM 片段在指定全局字符区间上的客户端矩形；局部覆盖时按 Unicode scalar 裁剪文本节点。
 */
function collectNodeRects(node: PartNode, range: CharRange): DOMRect[] {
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

/** 将相对视口（且经分页裁剪盒过滤）的客户端矩形按视觉行/列聚合为逻辑分段。 */
function measureRangeSegments(
  partNodes: PartNode[],
  range: CharRange,
  vpRect: DOMRect,
  clipRect: DOMRect,
  lineBlocks: number[],
  wm: BookWritingMode,
): LogicalSegment[] {
  const raw: Array<{ rect: PhysicalRect; logical: ReturnType<typeof rectToLogical>; hasRuby: boolean }> = [];
  for (const node of partNodes) {
    if (node.end <= range[0] || node.start >= range[1]) continue;
    for (const r of collectNodeRects(node, range)) {
      if (r.width < 0.5 || r.height < 0.5) continue;
      if (r.right < clipRect.left + 1 || r.left > clipRect.right - 1) continue;
      if (r.bottom < clipRect.top + 1 || r.top > clipRect.bottom - 1) continue;
      const left = Math.max(clipRect.left, r.left) - vpRect.left;
      const right = Math.min(clipRect.right, r.right) - vpRect.left;
      const top = Math.max(clipRect.top, r.top) - vpRect.top;
      const bottom = Math.min(clipRect.bottom, r.bottom) - vpRect.top;
      if (right <= left || bottom <= top) continue;
      const phys: PhysicalRect = {
        left,
        right,
        top,
        bottom,
        width: right - left,
        height: bottom - top,
      };
      raw.push({ rect: phys, logical: rectToLogical(phys, wm), hasRuby: node.hasRuby });
    }
  }
  if (!raw.length) return [];

  const byLine = new Map<number, LogicalSegment>();
  for (const item of raw) {
    const center = (item.logical.blockStart + item.logical.blockEnd) / 2;
    let lineIndex = lineBlocks.findIndex((b) => Math.abs(b - center) < 12);
    if (lineIndex < 0) {
      lineBlocks.push(center);
      lineBlocks.sort((a, b) => a - b);
      lineIndex = lineBlocks.findIndex((b) => Math.abs(b - center) < 12);
    }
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

/** 逻辑坐标系正交圆角折线路径（横排在上方、竖排在列右侧）。 */
function buildLogicalOrthogonalPath(
  i1: number,
  b1: number,
  i2: number,
  b2: number,
  railB: number,
  wm: BookWritingMode,
): string {
  const di = i2 - i1;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(6.5, Math.abs(di) / 2, Math.max(0, b1 - railB - 1.5), Math.max(0, b2 - railB - 1.5)));
  const pt = (i: number, b: number) => {
    const p = logicalToPhysicalPoint(i, b, wm);
    return `${p.x.toFixed(1)},${p.y.toFixed(1)}`;
  };
  if (r < 1.2) {
    return `M ${pt(i1, b1)} L ${pt(i1, railB)} L ${pt(i2, railB)} L ${pt(i2, b2)}`;
  }
  return [
    `M ${pt(i1, b1)}`,
    `L ${pt(i1, railB + r)}`,
    `Q ${pt(i1, railB)} ${pt(i1 + dir * r, railB)}`,
    `L ${pt(i2 - dir * r, railB)}`,
    `Q ${pt(i2, railB)} ${pt(i2, railB + r)}`,
    `L ${pt(i2, b2)}`,
  ].join(" ");
}

/** 逻辑坐标系跨行源端入边路径。 */
function buildLogicalSourceStubPath(
  i1: number,
  b1: number,
  labelInline: number,
  railB: number,
  labelSpan: number,
  pillB: number,
  wm: BookWritingMode,
): string {
  const pt = (i: number, b: number) => {
    const p = logicalToPhysicalPoint(i, b, wm);
    return `${p.x.toFixed(1)},${p.y.toFixed(1)}`;
  };
  if (Math.abs(labelInline - i1) <= Math.max(2, labelSpan / 2 - 4)) {
    return `M ${pt(i1, b1)} L ${pt(i1, railB)}`;
  }
  const elbowB = Math.min(b1 - 2, railB + pillB / 2 + 4);
  const di = labelInline - i1;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(
    0,
    Math.min(4.5, Math.abs(di) / 2, Math.max(0, b1 - elbowB - 1), Math.max(0, elbowB - railB - 1)),
  );
  if (r < 1) {
    return `M ${pt(i1, b1)} L ${pt(i1, elbowB)} L ${pt(labelInline, elbowB)} L ${pt(labelInline, railB)}`;
  }
  return [
    `M ${pt(i1, b1)}`,
    `L ${pt(i1, elbowB + r)}`,
    `Q ${pt(i1, elbowB)} ${pt(i1 + dir * r, elbowB)}`,
    `L ${pt(labelInline - dir * r, elbowB)}`,
    `Q ${pt(labelInline, elbowB)} ${pt(labelInline, elbowB - r)}`,
    `L ${pt(labelInline, railB)}`,
  ].join(" ");
}

/** 逻辑坐标系跨行目标端代理肘形连线。 */
function buildLogicalProxyElbowPath(
  connInline: number,
  railB: number,
  i2: number,
  b2: number,
  wm: BookWritingMode,
): string {
  const pt = (i: number, b: number) => {
    const p = logicalToPhysicalPoint(i, b, wm);
    return `${p.x.toFixed(1)},${p.y.toFixed(1)}`;
  };
  const di = i2 - connInline;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(6.5, Math.abs(di) - 1, Math.max(0, b2 - railB - 1.5)));
  if (r < 1.2) {
    return `M ${pt(connInline, railB)} L ${pt(i2, railB)} L ${pt(i2, b2)}`;
  }
  return [
    `M ${pt(connInline, railB)}`,
    `L ${pt(i2 - dir * r, railB)}`,
    `Q ${pt(i2, railB)} ${pt(i2, railB + r)}`,
    `L ${pt(i2, b2)}`,
  ].join(" ");
}

/** 分段主句外侧绕行虚线路径（横排在托盘下方、竖排在托盘左侧）。 */
function buildLogicalBypassPath(
  prevEnd: number,
  prevSpan: number,
  nextStart: number,
  nextSpan: number,
  trayOuterB: number,
  dropPx: number,
  wm: BookWritingMode,
): string {
  const pt = (i: number, b: number) => {
    const p = logicalToPhysicalPoint(i, b, wm);
    return `${p.x.toFixed(1)},${p.y.toFixed(1)}`;
  };
  const startI = prevEnd - Math.min(4.5, prevSpan * 0.35);
  const endI = nextStart + Math.min(4.5, nextSpan * 0.35);
  const detourB = trayOuterB + dropPx;
  const r = Math.max(1.5, Math.min(4.5, dropPx, (endI - startI) / 2));
  if (endI <= startI + 2) {
    return `M ${pt(prevEnd, trayOuterB - 3)} L ${pt(nextStart, trayOuterB - 3)}`;
  }
  return [
    `M ${pt(startI, trayOuterB)}`,
    `L ${pt(startI, detourB - r)}`,
    `Q ${pt(startI, detourB)} ${pt(startI + r, detourB)}`,
    `L ${pt(endI - r, detourB)}`,
    `Q ${pt(endI, detourB)} ${pt(endI, detourB - r)}`,
    `L ${pt(endI, trayOuterB)}`,
  ].join(" ");
}

function buildLogicalArrow(inline: number, blockTip: number, wm: BookWritingMode): string {
  const a = logicalToPhysicalPoint(inline - 3.1, blockTip - 4.8, wm);
  const b = logicalToPhysicalPoint(inline, blockTip, wm);
  const c = logicalToPhysicalPoint(inline + 3.1, blockTip - 4.8, wm);
  return `${a.x.toFixed(1)},${a.y.toFixed(1)} ${b.x.toFixed(1)},${b.y.toFixed(1)} ${c.x.toFixed(1)},${c.y.toFixed(1)}`;
}

function trimRangeWhitespace(partNodes: PartNode[], range: CharRange): CharRange | null {
  let [start, end] = range;
  if (end <= start) return null;
  const charAt = (offset: number): string | null => {
    for (const node of partNodes) {
      if (offset >= node.start && offset < node.end) {
        return Array.from(node.el.textContent ?? "")[offset - node.start] ?? null;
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
    || (!related.closest("[data-part-key]") && !related.closest(".paged-syntax-overlay"))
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
          expand: -0.25,
        },
      ]
    : [];
}

function handleTrayHover(tray: BottomTray | null) {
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
  if (!snap || !props.hoveredEdgeKey || localHoveredEdgeKey.value) {
    externalEdgeHighlights.value = [];
    return;
  }
  const extEdge = snap.unifiedEdges.find((e) => e.key === props.hoveredEdgeKey);
  if (!extEdge) {
    externalEdgeHighlights.value = [];
    return;
  }
  const measureRects = (range: CharRange) =>
    measureRangeSegments(snap.partNodes, range, snap.vpRect, snap.clipRect, [...snap.lineBlocks], props.writingMode)
      .map((seg) => seg.rect);
  const boxes: HighlightBox[] = [];
  const srcRects = extEdge.fullSourceRanges.flatMap((r) => measureRects(r));
  const markerRects = extEdge.markerRanges.flatMap((r) => measureRects(r));
  const tgtRects = measureRects(extEdge.targetRange);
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

function clearOverlay() {
  recomputeGeneration += 1;
  cachedSnapshot = null;
  roleTints.value = [];
  bottomTrays.value = [];
  arcs.value = [];
  independentAnnotations.value = [];
  simplifiedDecorations.value = [];
  hoveredArcHighlights.value = [];
  externalEdgeHighlights.value = [];
  if (Object.keys(lastLineStruts).length > 0) {
    lastLineStruts = {};
    emit("lineStruts", {});
  }
}

function recompute(settlePass = 0) {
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
  svgWidth.value = Math.max(0, Math.round(vpRect.width));
  svgHeight.value = Math.max(0, Math.round(vpRect.height));
  if (svgWidth.value === 0 || svgHeight.value === 0) {
    clearOverlay();
    return;
  }

  const wm = props.writingMode;
  const spans = Array.from(clipEl.querySelectorAll<HTMLElement>("[data-part-key][data-char-start][data-char-end]"));
  const partNodes: PartNode[] = [];
  const lineBlocks: number[] = [];

  const scope = props.scopeRange;
  for (const el of spans) {
    const start = Number(el.dataset.charStart);
    const end = Number(el.dataset.charEnd);
    if (!Number.isFinite(start) || !Number.isFinite(end)) continue;
    if (scope && (end < scope[0] - 200 || start > scope[1] + 200)) continue;
    const cachedRects = Array.from(el.getClientRects());
    let visibleRect = cachedRects.find((r) =>
      r.width >= 0.5
      && r.height >= 0.5
      && r.right >= clipRect.left + 1
      && r.left <= clipRect.right - 1
      && r.bottom >= clipRect.top + 1
      && r.top <= clipRect.bottom - 1,
    );
    if (!visibleRect && props.isLensMode) {
      visibleRect = cachedRects.find((r) => r.width >= 0.5 && r.height >= 0.5);
    }
    if (!visibleRect) continue;

    const rubyEl = el.closest("ruby");
    const hasRuby = props.rubyMode !== "none" && Boolean(
      rubyEl && (props.rubyMode === "all"
        ? rubyEl.querySelector("rt")
        : rubyEl.querySelector('rt[data-ruby-source="author"]')),
    );
    partNodes.push({ el, start, end, hasRuby, cachedRects });

    const phys: PhysicalRect = {
      left: Math.max(clipRect.left, visibleRect.left) - vpRect.left,
      right: Math.min(clipRect.right, visibleRect.right) - vpRect.left,
      top: Math.max(clipRect.top, visibleRect.top) - vpRect.top,
      bottom: Math.min(clipRect.bottom, visibleRect.bottom) - vpRect.top,
      width: visibleRect.width,
      height: visibleRect.height,
    };
    const logical = rectToLogical(phys, wm);
    const center = (logical.blockStart + logical.blockEnd) / 2;
    if (!lineBlocks.some((b) => Math.abs(b - center) < 12)) {
      lineBlocks.push(center);
    }
  }
  lineBlocks.sort((a, b) => a - b);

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

  const measure = (range: CharRange) =>
    measureRangeSegments(partNodes, range, vpRect, clipRect, lineBlocks, wm);

  const focus = props.focus;
  const hoverRanges = props.hoveredRanges?.filter((r) => overlaps(r, visibleRange)) ?? [];
  const visibleBunsetsu = corpus.bunsetsu.filter((b) => overlaps(b.globalRange, visibleRange));
  const lockedSentence = props.sentence ?? focus?.logicalSentence ?? null;
  const lockedKeys = lockedSentence ? new Set(lockedSentence.bunsetsuGlobalKeys) : null;

  const hoveredBunsetsuList = hoverRanges.length
    ? visibleBunsetsu.filter(
        (b) => hoverRanges.some((r) => overlaps(b.globalRange, r)) && (!lockedKeys || lockedKeys.has(b.globalKey)),
      )
    : [];
  const isHoverPreview = hoveredBunsetsuList.length > 0;

  let effectiveFocusBunsetsuKey: string | null = focus?.bunsetsu?.globalKey ?? null;
  if (hoveredBunsetsuList.length === 1) {
    effectiveFocusBunsetsuKey = hoveredBunsetsuList[0].globalKey;
  } else if (hoveredBunsetsuList.length > 1) {
    const hoveredKeys = new Set(hoveredBunsetsuList.map((b) => b.globalKey));
    const matchedPhrase = corpus.phrases.find(
      (ph) => hoveredKeys.has(ph.headGlobalKey) && hoverRanges.some((r) => ph.globalRange[0] === r[0] && ph.globalRange[1] === r[1]),
    );
    const matchedClause = corpus.clauses.find(
      (cl) => hoveredKeys.has(cl.headGlobalKey) && hoverRanges.some((r) => cl.globalRange[0] === r[0] && cl.globalRange[1] === r[1]),
    );
    effectiveFocusBunsetsuKey =
      matchedPhrase?.headGlobalKey
      ?? matchedClause?.headGlobalKey
      ?? hoveredBunsetsuList[hoveredBunsetsuList.length - 1].globalKey;
  }

  const effectiveLogicalSentence =
    (effectiveFocusBunsetsuKey
      ? corpus.logicalSentences.find((ls) => ls.bunsetsuGlobalKeys.includes(effectiveFocusBunsetsuKey))
      : null)
    ?? lockedSentence;

  const scopeBunsetsu = effectiveLogicalSentence
    ? effectiveLogicalSentence.bunsetsuGlobalKeys
        .map((k) => corpus.bunsetsuByKey.get(k))
        .filter((item): item is GlobalBunsetsu => Boolean(item))
    : visibleBunsetsu;
  const scopeKeys = new Set(scopeBunsetsu.map((b) => b.globalKey));
  const scopeMods = corpus.modifications.filter((m) => scopeKeys.has(m.modifierGlobalKey) || scopeKeys.has(m.headGlobalKey));
  const scopeCases = corpus.caseRelations.filter(
    (c) => scopeKeys.has(c.argumentBunsetsuGlobalKey) || (c.predicateBunsetsuGlobalKey !== null && scopeKeys.has(c.predicateBunsetsuGlobalKey)),
  );
  const scopeCoords = (corpus.coordinations ?? []).filter((c) => scopeKeys.has(c.leftGlobalKey) || scopeKeys.has(c.rightGlobalKey));

  const {
    edges: unifiedEdges,
    primaryEdgeBySrc,
    independentMarkers,
    independentByKey,
  } = buildUnifiedSyntaxEdges({
    bunsetsu: scopeBunsetsu,
    caseRelations: scopeCases,
    modifications: scopeMods,
    coordinations: scopeCoords,
    bunsetsuByKey: corpus.bunsetsuByKey,
    quoteScopes: corpus.quoteScopes,
    logicalSentences: corpus.logicalSentences,
    constructions: corpus.constructions,
    clauseRelations: corpus.clauseRelations,
    relationExplanations: corpus.relationExplanations,
  });

  cachedSnapshot = { partNodes, vpRect, clipRect, lineBlocks, unifiedEdges };

  const showFocusHighlight = props.options.highlight === "focus";
  const effectiveShowHighlight = showFocusHighlight || isHoverPreview;
  const activeEdges = effectiveShowHighlight && effectiveFocusBunsetsuKey
    ? unifiedEdges.filter(
        (e) =>
          (e.srcKey === effectiveFocusBunsetsuKey || e.tgtKey === effectiveFocusBunsetsuKey)
          && scopeKeys.has(e.srcKey)
          && scopeKeys.has(e.tgtKey),
      )
    : [];

  const roleTargetKeys = new Set<string>();
  if (effectiveShowHighlight) {
    if (hoveredBunsetsuList.length > 1) {
      for (const hb of hoveredBunsetsuList) roleTargetKeys.add(hb.globalKey);
    }
    if (effectiveFocusBunsetsuKey) roleTargetKeys.add(effectiveFocusBunsetsuKey);
    for (const e of activeEdges) {
      roleTargetKeys.add(e.srcKey);
      roleTargetKeys.add(e.tgtKey);
    }
  }

  const nextRoles: RoleTint[] = [];
  const nextTrays: BottomTray[] = [];
  const nextArcs: ArcItem[] = [];
  const nextIndependent: IndependentAnnotation[] = [];

  const makeRoleItems = (segs: LogicalSegment[]) =>
    segs.map((seg) => {
      if (wm === "vertical-rl") {
        return {
          x: seg.rect.left,
          y: seg.rect.top,
          width: seg.rect.width,
          height: seg.rect.height,
          lineX1: seg.rect.left - 0.5,
          lineY1: seg.rect.top + 1,
          lineX2: seg.rect.left - 0.5,
          lineY2: seg.rect.bottom - 1,
        };
      }
      return {
        x: seg.rect.left,
        y: seg.rect.top,
        width: seg.rect.width,
        height: seg.rect.height,
        lineX1: seg.rect.left + 1,
        lineY1: seg.rect.bottom + 0.5,
        lineX2: seg.rect.right - 1,
        lineY2: seg.rect.bottom + 0.5,
      };
    });

  // 1. 焦点作用域内的成分角色着色
  if (roleTargetKeys.size > 0) {
    for (const b of visibleBunsetsu) {
      if (!roleTargetKeys.has(b.globalKey)) continue;
      const role = resolveBunsetsuVisualRole(b, primaryEdgeBySrc.get(b.globalKey), independentByKey.get(b.globalKey));
      if (!role.hasRole) continue;
      const headSegs = measure(b.globalHeadRange);
      if (headSegs.length) {
        const last = headSegs[headSegs.length - 1];
        const rootDot = role.isRoot
          ? (wm === "vertical-rl"
              ? { x: last.rect.left - 0.5, y: last.inlineMid }
              : { x: last.inlineMid, y: last.rect.bottom + 0.5 })
          : undefined;
        nextRoles.push({
          key: `role-head:${b.globalKey}`,
          items: makeRoleItems(headSegs),
          fill: role.softBg,
          bottomStroke: role.isRoot ? "rgba(200, 62, 62, 0.72)" : role.color,
          dashedBottom: role.dashedBottom,
          isRoot: role.isRoot,
          rootDot,
          tooltip: role.tooltip,
        });
      }
      if (b.globalAttachmentRange) {
        const attSegs = measure(b.globalAttachmentRange);
        if (attSegs.length) {
          nextRoles.push({
            key: `role-att:${b.globalKey}`,
            items: makeRoleItems(attSegs),
            fill: "rgba(180, 83, 9, 0.055)",
            bottomStroke: "rgba(180, 83, 9, 0.36)",
            dashedBottom: true,
            tooltip: `附属成分：${b.attachmentSurface}`,
          });
        }
      }
    }
  }

  // 1b. 连体修饰小句完整前项成员补全同类虚线底色
  if (effectiveShowHighlight && activeEdges.length > 0) {
    const handled = new Set<string>();
    for (const e of activeEdges) {
      if (e.kind !== "mod" || e.modMethod !== "adnominal_clause" || !e.fullSourceRanges.length) continue;
      const srcB = corpus.bunsetsuByKey.get(e.srcKey);
      if (!srcB) continue;
      for (const b of visibleBunsetsu) {
        if (roleTargetKeys.has(b.globalKey) || handled.has(b.globalKey)) continue;
        if (b.globalRange[1] > srcB.globalRange[1]) continue;
        if (!e.fullSourceRanges.some((r) => overlaps(b.globalRange, r))) continue;
        handled.add(b.globalKey);
        const spanStart = Math.min(b.globalHeadRange[0], b.globalAttachmentRange?.[0] ?? b.globalHeadRange[0]);
        const spanEnd = Math.max(b.globalHeadRange[1], b.globalAttachmentRange?.[1] ?? b.globalHeadRange[1]);
        const segs = measure([spanStart, spanEnd]);
        if (!segs.length) continue;
        nextRoles.push({
          key: `role-acl-span:${e.key}:${b.globalKey}`,
          items: makeRoleItems(segs),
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
      if (!overlaps(r, visibleRange)) return;
      const segs = measure(r);
      if (!segs.length) return;
      nextRoles.push({
        key: `const-skel:${idx}:${r[0]}:${r[1]}`,
        items: makeRoleItems(segs),
        fill: "rgba(37, 99, 235, 0.11)",
        bottomStroke: "rgba(37, 99, 235, 0.72)",
        dashedBottom: false,
        tooltip: label,
      });
    });
    props.activeConstruction.argumentRanges.forEach((r, idx) => {
      if (!overlaps(r, visibleRange)) return;
      const segs = measure(r);
      if (!segs.length) return;
      nextRoles.push({
        key: `const-arg:${idx}:${r[0]}:${r[1]}`,
        items: makeRoleItems(segs),
        fill: "rgba(37, 99, 235, 0.045)",
        bottomStroke: "rgba(37, 99, 235, 0.42)",
        dashedBottom: true,
        tooltip: `${label} · 关联内容`,
      });
    });
  }

  // 根据当前行距与列间空隙计算紧凑且不碰撞的叠加层插入高度
  const lineMinBlockStart = new Map<number, number>();
  const lineMaxBlockEnd = new Map<number, number>();
  const lineHasRuby = new Map<number, boolean>();
  for (const node of partNodes) {
    for (const r of node.cachedRects ?? []) {
      if (r.width < 0.5 || r.height < 0.5) continue;
      if (r.right < clipRect.left + 1 || r.left > clipRect.right - 1) continue;
      if (r.bottom < clipRect.top + 1 || r.top > clipRect.bottom - 1) continue;
      const phys: PhysicalRect = {
        left: Math.max(clipRect.left, r.left) - vpRect.left,
        right: Math.min(clipRect.right, r.right) - vpRect.left,
        top: Math.max(clipRect.top, r.top) - vpRect.top,
        bottom: Math.min(clipRect.bottom, r.bottom) - vpRect.top,
        width: r.width,
        height: r.height,
      };
      const logical = rectToLogical(phys, wm);
      const center = (logical.blockStart + logical.blockEnd) / 2;
      const idx = lineBlocks.findIndex((b) => Math.abs(b - center) < 12);
      if (idx < 0) continue;
      if (node.hasRuby) lineHasRuby.set(idx, true);
      const prevStart = lineMinBlockStart.get(idx);
      const prevEnd = lineMaxBlockEnd.get(idx);
      lineMinBlockStart.set(idx, prevStart === undefined ? logical.blockStart : Math.min(prevStart, logical.blockStart));
      lineMaxBlockEnd.set(idx, prevEnd === undefined ? logical.blockEnd : Math.max(prevEnd, logical.blockEnd));
    }
  }

  // 采用与连续视图一致的舒适间距常量，配合按行撑杆自动占据高度
  const TRAY_THICKNESS = 14.5;
  const TRAY_STEP = 17.5;
  const TRAY_START_GAP = 4.5;
  const BYPASS_DROP = 5.5;
  const WRAP_TOP_PAD = 1.5;
  const WRAP_BOTTOM_PAD = 1.5;

  // 2. 分层结构托盘（文节 + 范围，横排在行下方、竖排在列左侧）
  interface PendingTray extends UnifiedBottomTrayInput {
    segIdx: number;
    rectIdx: number;
    inlineStart: number;
    inlineSpan: number;
    baseBlockEnd: number;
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
    labelInline?: number;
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
    grammarKey?: string;
    anchorRange?: CharRange;
  }) => {
    const insetI = 0.75;
    params.ranges.forEach((rawRange, segIdx) => {
      if (!overlaps(rawRange, visibleRange)) return;
      const segRange = trimRangeWhitespace(partNodes, rawRange);
      if (!segRange) return;
      const segs = measure(segRange);
      if (!segs.length) return;
      segs.forEach((seg, rIdx) => {
        const rawSpan = Math.max(6, seg.inlineEnd - seg.inlineStart);
        const iStart = seg.inlineStart + insetI;
        const iSpan = Math.max(4, rawSpan - insetI * 2);
        pendingTrays.push({
          id: `${params.keyPrefix}:${segIdx}:${rIdx}`,
          groupId: params.keyPrefix,
          segIdx,
          rectIdx: rIdx,
          layer: params.layer,
          lineIndex: seg.lineIndex,
          left: seg.inlineStart,
          right: seg.inlineEnd,
          logicalLane: params.logicalLane,
          wrappedPairGroupId: params.wrappedPairGroupId,
          wrappedRole: params.wrappedRole,
          inlineStart: iStart,
          inlineSpan: iSpan,
          baseBlockEnd: lineMaxBlockEnd.get(seg.lineIndex) ?? seg.blockEnd,
          color: params.color,
          fill: params.fill,
          border: params.border,
          dashed: params.dashed,
          label: params.shortLabel,
          fallbackLabel: params.fallbackLabel ?? params.shortLabel,
          fullLabel: params.fullLabel ?? params.shortLabel,
          showLabel: false,
          displayLabel: params.shortLabel,
          labelFontSize: 8.4,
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

  let sentenceScopeTrays: ReturnType<typeof buildSentenceScopeTrays> = [];
  if (props.options.showClauses && effectiveLogicalSentence && scopeBunsetsu.length) {
    sentenceScopeTrays = buildSentenceScopeTrays({
      sentence: effectiveLogicalSentence,
      bunsetsu: scopeBunsetsu,
      clauses: corpus.clauses,
      phrases: corpus.phrases,
      modifications: scopeMods,
      caseRelations: scopeCases,
      constructions: corpus.constructions,
      relationExplanations: corpus.relationExplanations,
      morphologyGroups: corpus.morphologyGroups,
      primaryEdgeBySrc,
    });
  }

  if (props.options.showBunsetsu && effectiveFocusBunsetsuKey) {
    const focusB = visibleBunsetsu.find((b) => b.globalKey === effectiveFocusBunsetsuKey);
    if (focusB) {
      const role = resolveBunsetsuVisualRole(focusB, primaryEdgeBySrc.get(focusB.globalKey), independentByKey.get(focusB.globalKey));
      const baseTip = focusB.headBaseSurface !== focusB.headSurface
        ? `${focusB.headBaseSurface}（原文：${focusB.headSurface}）`
        : focusB.headSurface;
      const posLabel = formatPosChinese(focusB.head_identity.ud_pos, focusB.head_identity.subkind);
      const bunsetsuGrammarKey = resolveBunsetsuGrammarKey({
        bunsetsu: focusB,
        primaryEdge: primaryEdgeBySrc.get(focusB.globalKey),
        constructions: corpus.constructions,
        relationExplanations: corpus.relationExplanations,
        morphologyGroups: corpus.morphologyGroups,
      });
      collectTrayGroup({
        layer: "bunsetsu",
        keyPrefix: `tray-nb:${focusB.globalKey}`,
        ranges: [focusB.globalRange],
        shortLabel: focusB.headBaseSurface,
        fallbackLabel: focusB.headSurface,
        color: role.color,
        fill: role.softBg,
        border: role.border,
        dashed: false,
        tooltip: `文节：${baseTip}${focusB.attachmentSurface ? `｜${focusB.attachmentSurface}` : ""}（${role.roleLabel ? `${role.roleLabel} · ` : ""}${posLabel}）`,
        logicalLane: 0,
        grammarKey: bunsetsuGrammarKey,
        anchorRange: focusB.globalRange,
      });
    }
  }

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
      const best = [...group].sort((a, b) => b.inlineSpan - a.inlineSpan)[0];
      if (!best) continue;
      if (best.inlineSpan >= estimateRawTextWidth(best.label, 8.4) + 3) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = 8.4;
      } else if (best.inlineSpan >= estimateRawTextWidth(best.label, 7.2) + 2) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = 7.2;
      } else if (best.fallbackLabel !== best.label && best.inlineSpan >= estimateRawTextWidth(best.fallbackLabel, 7.6) + 2) {
        best.showLabel = true;
        best.displayLabel = best.fallbackLabel;
        best.labelFontSize = 7.6;
      }
    } else if (group[0].wrappedRole === "outer" && hasActivePair(group[0])) {
      const innerGroup = traysByGroup.get(group[0].wrappedPairGroupId!) ?? [];
      const minFull = estimateRawTextWidth(group[0].fullLabel, 8.4) + 6;
      const minShort = estimateRawTextWidth(group[0].label, 8.0) + 4;
      const minChar = estimateRawTextWidth("名", 7.4) + 2;
      const byLine = new Map<number, PendingTray[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const [lineIdx, lineItems] of byLine.entries()) {
        const innerOnLine = innerGroup.filter((it) => it.lineIndex === lineIdx);
        let bestGap: { item: PendingTray; width: number; midI: number } | null = null;
        for (const item of lineItems) {
          const segStart = item.inlineStart;
          const segEnd = item.inlineStart + item.inlineSpan;
          if (!innerOnLine.length) {
            if (!bestGap || item.inlineSpan > bestGap.width) {
              bestGap = { item, width: item.inlineSpan, midI: (segStart + segEnd) / 2 };
            }
            continue;
          }
          const inMin = Math.min(...innerOnLine.map((it) => it.inlineStart));
          const inMax = Math.max(...innerOnLine.map((it) => it.inlineStart + it.inlineSpan));
          const leftGap = Math.max(0, Math.min(segEnd, inMin) - segStart);
          const rightGap = Math.max(0, segEnd - Math.max(segStart, inMax));
          const candW = rightGap >= leftGap ? rightGap : leftGap;
          const candMid = rightGap >= leftGap
            ? (Math.max(segStart, inMax) + segEnd) / 2
            : (segStart + Math.min(segEnd, inMin)) / 2;
          if (!bestGap || candW > bestGap.width) {
            bestGap = { item, width: candW, midI: candMid };
          }
        }
        if (!bestGap) continue;
        if (bestGap.width >= minFull) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.fullLabel;
          bestGap.item.labelFontSize = 8.4;
          bestGap.item.labelInline = bestGap.midI;
        } else if (bestGap.width >= minShort) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.label;
          bestGap.item.labelFontSize = 8.0;
          bestGap.item.labelInline = bestGap.midI;
        } else if (bestGap.width >= minChar) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = Array.from(bestGap.item.label)[0] ?? "名";
          bestGap.item.labelFontSize = 7.4;
          bestGap.item.labelInline = bestGap.midI;
        }
      }
    } else {
      const minShort = estimateRawTextWidth(group[0].label, 8.4) + 4;
      const minFull = estimateRawTextWidth(group[0].fullLabel, 8.4) + 6;
      const byLine = new Map<number, PendingTray[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const lineItems of byLine.values()) {
        const best = lineItems.filter((item) => item.inlineSpan >= minShort).sort((a, b) => b.inlineSpan - a.inlineSpan)[0];
        if (best) {
          best.showLabel = true;
          best.displayLabel = best.inlineSpan >= minFull ? best.fullLabel : best.label;
          best.labelFontSize = 8.4;
        }
      }
    }
  }

  const { lanesById } = layoutUnifiedBottomTrays(pendingTrays);
  const WRAP_PAD = 1.5;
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

  const lineEndReach = new Map<number, number>();
  const lastEndByGroup = new Map<string, { lineIndex: number; endInline: number; span: number; blockPos: number }>();
  for (const item of pendingTrays) {
    const lane = lanesById.get(item.id) ?? 0;
    const wrappedList = wrappedLanesByLine.get(item.lineIndex) ?? [];
    const wrappedBefore = wrappedList.filter((l) => l < lane).length;
    const isWrappedRow = wrappedList.includes(lane);
    const blockBase =
      item.baseBlockEnd
      + TRAY_START_GAP
      + lane * TRAY_STEP
      + wrappedBefore * WRAP_PAD * 2
      + (isWrappedRow ? WRAP_PAD : 0);

    const activeWrapped = hasActivePair(item) ? item.wrappedRole : undefined;
    const boxI = activeWrapped === "inner" ? item.inlineStart + 2 : item.inlineStart;
    const boxSpan = activeWrapped === "inner" ? Math.max(6, item.inlineSpan - 4) : item.inlineSpan;
    const boxB = activeWrapped === "outer" ? blockBase - 1.5 : activeWrapped === "inner" ? blockBase + 0.5 : blockBase;
    const boxThick = activeWrapped === "outer" ? TRAY_THICKNESS + 2.5 : activeWrapped === "inner" ? TRAY_THICKNESS - 1 : TRAY_THICKNESS;
    const boxRx = activeWrapped === "outer" ? 4.5 : activeWrapped === "inner" ? 3 : 3.5;

    const prevEnd = lastEndByGroup.get(item.groupId);
    let bridgePath: string | undefined;
    if (
      item.segIdx > 0
      && item.rectIdx === 0
      && prevEnd
      && prevEnd.lineIndex === item.lineIndex
      && Math.abs(prevEnd.blockPos - blockBase) < 2
    ) {
      const useBypass = item.isMain && Boolean(item.gapHasEmbeddedClause[item.segIdx - 1]);
      if (useBypass) {
        bridgePath = buildLogicalBypassPath(prevEnd.endInline, prevEnd.span, boxI, boxSpan, boxB + boxThick, BYPASS_DROP, wm);
      } else {
        const midB = boxB + boxThick / 2;
        const p1 = logicalToPhysicalPoint(prevEnd.endInline, midB, wm);
        const p2 = logicalToPhysicalPoint(boxI, midB, wm);
        bridgePath = `M ${p1.x.toFixed(1)},${p1.y.toFixed(1)} L ${p2.x.toFixed(1)},${p2.y.toFixed(1)}`;
      }
    }

    const labelI = item.labelInline ?? boxI + boxSpan / 2;
    if (wm === "vertical-rl") {
      const topLeft = logicalToPhysicalPoint(boxI, boxB + boxThick, wm);
      const labelPos = logicalToPhysicalPoint(labelI, boxB + boxThick / 2, wm);
      nextTrays.push({
        key: item.id,
        x: topLeft.x,
        y: topLeft.y,
        width: boxThick,
        height: boxSpan,
        rx: boxRx,
        color: item.color,
        fill: item.fill,
        border: item.border,
        dashed: item.dashed,
        label: item.displayLabel,
        labelX: labelPos.x,
        labelY: labelPos.y,
        labelFontSize: item.labelFontSize,
        showLabel: item.showLabel,
        verticalLabel: true,
        range: item.range,
        tooltip: item.tooltip,
        bridgePath,
        wrappedRole: activeWrapped,
        grammarKey: item.grammarKey,
        anchorRange: item.anchorRange,
      });
    } else {
      nextTrays.push({
        key: item.id,
        x: boxI,
        y: boxB,
        width: boxSpan,
        height: boxThick,
        rx: boxRx,
        color: item.color,
        fill: item.fill,
        border: item.border,
        dashed: item.dashed,
        label: item.displayLabel,
        labelX: labelI,
        labelY: boxB + boxThick / 2 + 3.0,
        labelFontSize: item.labelFontSize,
        showLabel: item.showLabel,
        verticalLabel: false,
        range: item.range,
        tooltip: item.tooltip,
        bridgePath,
        wrappedRole: activeWrapped,
        grammarKey: item.grammarKey,
        anchorRange: item.anchorRange,
      });
    }
    lastEndByGroup.set(item.groupId, { lineIndex: item.lineIndex, endInline: boxI + boxSpan, span: boxSpan, blockPos: blockBase });
    const trayReach = (boxB + boxThick - item.baseBlockEnd) + (bridgePath ? BYPASS_DROP + 3 : 0) + 4;
    lineEndReach.set(item.lineIndex, Math.max(lineEndReach.get(item.lineIndex) ?? 0, trayReach));
  }
  nextTrays.sort((a, b) => (a.wrappedRole === "outer" ? 0 : 1) - (b.wrappedRole === "outer" ? 0 : 1));

  // 3. 上方 / 右侧正交圆角弧线层与跨行/跨页代理芯片
  const RUBY_CLEARANCE = 14;
  const PLAIN_CLEARANCE = 4;
  const RAIL_GAP = 10;
  const ARC_STEP = 18;
  const inlineAxisLength = wm === "vertical-rl" ? svgHeight.value : svgWidth.value;
  const pillInlineSpan = (spec: { pillW: number; pillH: number }) =>
    (wm === "vertical-rl" ? spec.pillH : spec.pillW);

  const layoutArcGroup = (
    edgesToLayout: typeof activeEdges,
    markersToLayout: typeof independentMarkers,
  ) => {
    const measured = edgesToLayout
      .map((arc) => {
        const srcSegs = measure(arc.srcAnchorRange);
        const tgtSegs = measure(arc.targetRange);
        if (!srcSegs.length && !tgtSegs.length) return null;
        return {
          arc,
          srcSeg: srcSegs.length ? srcSegs[srcSegs.length - 1] : null,
          tgtSeg: tgtSegs.length ? tgtSegs[0] : null,
        };
      })
      .filter((item): item is NonNullable<typeof item> => Boolean(item));

    const portInputs = measured.flatMap(({ arc, srcSeg, tgtSeg }) => {
      const sameLine = Boolean(srcSeg && tgtSeg && srcSeg.lineIndex === tgtSeg.lineIndex);
      if (sameLine && srcSeg && tgtSeg) {
        return [
          {
            key: arc.key,
            srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
            tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
            srcCenterX: srcSeg.inlineMid,
            srcWidth: srcSeg.inlineEnd - srcSeg.inlineStart,
            tgtCenterX: tgtSeg.inlineMid,
            tgtWidth: tgtSeg.inlineEnd - tgtSeg.inlineStart,
          },
        ];
      }
      const list: Parameters<typeof assignArcEndpointAnchors>[0] = [];
      if (srcSeg) {
        list.push({
          key: `${arc.key}:src`,
          srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
          tgtNodeKey: `__cross_stub__:${arc.key}`,
          srcCenterX: srcSeg.inlineMid,
          srcWidth: srcSeg.inlineEnd - srcSeg.inlineStart,
          tgtCenterX: srcSeg.inlineMid,
          tgtWidth: 0,
        });
      }
      if (tgtSeg) {
        const prelim = layoutCrossLineProxyArc({
          x2: tgtSeg.inlineMid,
          containerWidth: inlineAxisLength,
          srcHeadSurface: arc.srcHeadSurface,
          fullLabel: arc.label,
          roleShort: arc.roleShort,
          baseFontSize: 8.8,
        });
        list.push({
          key: `${arc.key}:tgt`,
          srcNodeKey: `__cross_proxy__:${arc.key}`,
          tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
          srcCenterX: prelim.chipX + prelim.chipW / 2,
          srcWidth: prelim.chipW,
          tgtCenterX: tgtSeg.inlineMid,
          tgtWidth: tgtSeg.inlineEnd - tgtSeg.inlineStart,
        });
      }
      return list;
    });
    const portAnchors = assignArcEndpointAnchors(portInputs, { stepPx: 3.6, maxSpanPx: 10, maxWidthRatio: 0.38 });

    const arcLaneInputs: Parameters<typeof layoutTopArcLanes>[0] = [];
    const preparedArcs = measured.map(({ arc, srcSeg, tgtSeg }) => {
      const sameLine = Boolean(srcSeg && tgtSeg && srcSeg.lineIndex === tgtSeg.lineIndex);
      if (sameLine && srcSeg && tgtSeg) {
        const anchor = portAnchors.get(arc.key);
        const i1 = anchor?.x1 ?? srcSeg.inlineMid;
        const i2 = anchor?.x2 ?? tgtSeg.inlineMid;
        const pillSpec = fitArcPillLabel({
          fullLabel: arc.label,
          roleShort: arc.roleShort,
          spanPx: Math.abs(i2 - i1),
          baseFontSize: 8.8,
        });
        arcLaneInputs.push({
          key: arc.key,
          lineIndex: srcSeg.lineIndex,
          x1: i1,
          x2: i2,
          pillW: pillInlineSpan(pillSpec),
          crossLine: false,
        });
        return { arc, srcSeg, tgtSeg, sameLine: true as const, i1, i2, pillSpec, srcLabelI: (i1 + i2) / 2, proxy: null };
      }

      const i1 = srcSeg ? (portAnchors.get(`${arc.key}:src`)?.x1 ?? srcSeg.inlineMid) : 0;
      const i2 = tgtSeg ? (portAnchors.get(`${arc.key}:tgt`)?.x2 ?? tgtSeg.inlineMid) : 0;
      const srcPillSpec = fitArcPillLabel({
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        spanPx: Number.POSITIVE_INFINITY,
        baseFontSize: 8.8,
      });
      const srcHalf = pillInlineSpan(srcPillSpec) / 2 + 4;
      const srcLabelI = srcSeg
        ? Math.max(srcHalf, Math.min(Math.max(srcHalf, inlineAxisLength - srcHalf), i1))
        : 0;
      const proxy = tgtSeg
        ? layoutCrossLineProxyArc({
            x2: i2,
            containerWidth: inlineAxisLength,
            srcHeadSurface: arc.srcHeadSurface,
            fullLabel: arc.label,
            roleShort: arc.roleShort,
            baseFontSize: 8.8,
          })
        : null;

      if (srcSeg) {
        arcLaneInputs.push({
          key: `${arc.key}:src`,
          lineIndex: srcSeg.lineIndex,
          x1: Math.min(i1, srcLabelI - srcHalf + 4),
          x2: Math.max(i1, srcLabelI + srcHalf - 4),
          pillW: pillInlineSpan(srcPillSpec),
          crossLine: true,
        });
      }
      if (tgtSeg && proxy) {
        arcLaneInputs.push({
          key: `${arc.key}:tgt`,
          lineIndex: tgtSeg.lineIndex,
          x1: proxy.occMinX,
          x2: proxy.occMaxX,
          pillW: pillInlineSpan(proxy.pillSpec),
          crossLine: true,
        });
      }
      return { arc, srcSeg, tgtSeg, sameLine: false as const, i1, i2, pillSpec: srcPillSpec, srcLabelI, proxy };
    });

    const measuredIndependent = markersToLayout
      .map((marker) => {
        const segs = measure(marker.anchorRange);
        if (!segs.length) return null;
        const seg = segs[segs.length - 1];
        const pillSpec = fitArcPillLabel({
          fullLabel: marker.label,
          roleShort: marker.label,
          spanPx: Number.POSITIVE_INFINITY,
          baseFontSize: 8.8,
        });
        const half = pillInlineSpan(pillSpec) / 2 + 2;
        const labelI = Math.max(
          half,
          Math.min(Math.max(half, inlineAxisLength - half), seg.inlineMid),
        );
        arcLaneInputs.push({
          key: marker.key,
          lineIndex: seg.lineIndex,
          x1: Math.min(seg.inlineMid, labelI - half + 2),
          x2: Math.max(seg.inlineMid, labelI + half - 2),
          pillW: pillInlineSpan(pillSpec),
          crossLine: false,
        });
        return { marker, seg, pillSpec, labelI };
      })
      .filter((item): item is NonNullable<typeof item> => Boolean(item));

    const arcLanesByKey = layoutTopArcLanes(arcLaneInputs);
    const arcLineHasRuby = new Map<number, boolean>();
    for (const item of preparedArcs) {
      if (item.srcSeg?.hasRuby) arcLineHasRuby.set(item.srcSeg.lineIndex, true);
      if (item.tgtSeg?.hasRuby) arcLineHasRuby.set(item.tgtSeg.lineIndex, true);
    }
    for (const item of measuredIndependent) {
      if (item.seg.hasRuby) arcLineHasRuby.set(item.seg.lineIndex, true);
    }

    return { preparedArcs, measuredIndependent, arcLanesByKey, arcLineHasRuby };
  };

  const activeIndependent = effectiveShowHighlight && effectiveFocusBunsetsuKey
    ? independentMarkers.filter((m) =>
        hoveredBunsetsuList.length > 1 ? roleTargetKeys.has(m.bunsetsuKey) : m.bunsetsuKey === effectiveFocusBunsetsuKey,
      )
    : [];
  const { preparedArcs, measuredIndependent, arcLanesByKey, arcLineHasRuby } = layoutArcGroup(
    activeEdges,
    activeIndependent,
  );
  const lineStartReach = new Map<number, number>();

  const verticalPillBoxes: Array<{ x: number; y: number; w: number; h: number }> = [];
  const resolveVerticalLabelPos = (x: number, y: number, w: number, h: number) => {
    let lx = x;
    let ly = y;
    for (let attempt = 0; attempt < 3; attempt++) {
      const hit = verticalPillBoxes.some((b) => Math.abs(b.x - lx) < (b.w + w) / 2 && Math.abs(b.y - ly) < (b.h + h) / 2);
      if (!hit) break;
      lx += 11;
    }
    verticalPillBoxes.push({ x: lx, y: ly, w, h });
    return { lx, ly };
  };

  for (const { arc, srcSeg, tgtSeg, sameLine, i1, i2, pillSpec, srcLabelI, proxy } of preparedArcs) {
    const sourceHighlightRects = arc.fullSourceRanges.flatMap((r) => measure(r).map((s) => s.rect));
    const markerHighlightRects = arc.markerRanges.flatMap((r) => measure(r).map((s) => s.rect));
    const targetHighlightRects = measure(arc.targetRange).map((s) => s.rect);

    if (sameLine && srcSeg && tgtSeg) {
      const lane = arcLanesByKey.get(arc.key) ?? 0;
      const bStart = lineMinBlockStart.get(srcSeg.lineIndex) ?? Math.min(srcSeg.blockStart, tgtSeg.blockStart);
      const lineClear = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const railB = bStart - lineClear - RAIL_GAP - lane * ARC_STEP;
      const b1 = srcSeg.blockStart - (srcSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const b2 = tgtSeg.blockStart - (tgtSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const srcPt = logicalToPhysicalPoint(i1, b1, wm);
      const rawMid = logicalToPhysicalPoint((i1 + i2) / 2, railB, wm);
      const labelPos = wm === "vertical-rl"
        ? resolveVerticalLabelPos(rawMid.x, rawMid.y, pillSpec.pillW, pillSpec.pillH)
        : { lx: rawMid.x, ly: rawMid.y };

      const reach = Math.min(srcSeg.blockStart, tgtSeg.blockStart) - (railB - 9);
      lineStartReach.set(srcSeg.lineIndex, Math.max(lineStartReach.get(srcSeg.lineIndex) ?? 0, reach));

      nextArcs.push({
        key: arc.key,
        edgeKey: arc.key,
        variant: "same-line",
        kind: arc.kind,
        path: buildLogicalOrthogonalPath(i1, b1, i2, b2, railB, wm),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: arc.dashed,
        crossLine: false,
        lane,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX: labelPos.lx,
        labelY: labelPos.ly,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: srcPt,
        arrowPoints: buildLogicalArrow(i2, b2, wm),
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
      continue;
    }

    if (srcSeg) {
      const srcLane = arcLanesByKey.get(`${arc.key}:src`) ?? 0;
      const srcLineB = lineMinBlockStart.get(srcSeg.lineIndex) ?? srcSeg.blockStart;
      const srcLineClear = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const srcRailB = srcLineB - srcLineClear - RAIL_GAP - srcLane * ARC_STEP;
      const b1 = srcSeg.blockStart - (srcSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const srcPt = logicalToPhysicalPoint(i1, b1, wm);
      const rawMid = logicalToPhysicalPoint(srcLabelI, srcRailB, wm);
      lineStartReach.set(srcSeg.lineIndex, Math.max(lineStartReach.get(srcSeg.lineIndex) ?? 0, srcSeg.blockStart - (srcRailB - 9)));
      const labelPos = wm === "vertical-rl"
        ? resolveVerticalLabelPos(rawMid.x, rawMid.y, pillSpec.pillW, pillSpec.pillH)
        : { lx: rawMid.x, ly: rawMid.y };

      nextArcs.push({
        key: `${arc.key}:src`,
        edgeKey: arc.key,
        variant: "cross-src",
        kind: arc.kind,
        path: buildLogicalSourceStubPath(i1, b1, srcLabelI, srcRailB, pillSpec.pillW, pillSpec.pillH, wm),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        lane: srcLane,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX: labelPos.lx,
        labelY: labelPos.ly,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: srcPt,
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

    if (tgtSeg && proxy) {
      const tgtLane = arcLanesByKey.get(`${arc.key}:tgt`) ?? 0;
      const tgtLineB = lineMinBlockStart.get(tgtSeg.lineIndex) ?? tgtSeg.blockStart;
      const tgtLineClear = arcLineHasRuby.get(tgtSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const tgtRailB = tgtLineB - tgtLineClear - RAIL_GAP - tgtLane * ARC_STEP;
      const b2 = tgtSeg.blockStart - (tgtSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      lineStartReach.set(tgtSeg.lineIndex, Math.max(lineStartReach.get(tgtSeg.lineIndex) ?? 0, tgtSeg.blockStart - (tgtRailB - 10)));
      const connPt = logicalToPhysicalPoint(proxy.chipConnX, tgtRailB, wm);
      const pillPt = logicalToPhysicalPoint(proxy.pillX, tgtRailB, wm);
      const chipCenterPt = logicalToPhysicalPoint(proxy.chipX + proxy.chipW / 2, tgtRailB, wm);
      const chipW = wm === "vertical-rl" ? Math.max(proxy.chipW, 24) : proxy.chipW;
      const chipH = proxy.chipH;

      nextArcs.push({
        key: `${arc.key}:tgt`,
        edgeKey: arc.key,
        variant: "cross-tgt",
        kind: arc.kind,
        path: buildLogicalProxyElbowPath(proxy.chipConnX, tgtRailB, i2, b2, wm),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        lane: tgtLane,
        label: proxy.pillSpec.label,
        labelFontSize: proxy.pillSpec.fontSize,
        labelX: pillPt.x,
        labelY: pillPt.y,
        pillW: proxy.pillSpec.pillW,
        pillH: proxy.pillSpec.pillH,
        srcDot: connPt,
        arrowPoints: buildLogicalArrow(i2, b2, wm),
        proxyChip: {
          label: proxy.chipLabel,
          x: chipCenterPt.x - chipW / 2,
          y: chipCenterPt.y - chipH / 2,
          width: chipW,
          height: chipH,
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

  for (const { marker, seg, pillSpec, labelI } of measuredIndependent) {
    const lane = arcLanesByKey.get(marker.key) ?? 0;
    const lineB = lineMinBlockStart.get(seg.lineIndex) ?? seg.blockStart;
    const lineClear = arcLineHasRuby.get(seg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const railB = lineB - lineClear - RAIL_GAP - lane * ARC_STEP;
    const b2 = seg.blockStart - (seg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
    lineStartReach.set(seg.lineIndex, Math.max(lineStartReach.get(seg.lineIndex) ?? 0, seg.blockStart - (railB - 9)));
    const stemStartB = railB + pillSpec.pillH / 2;
    const pStart = logicalToPhysicalPoint(Math.abs(labelI - seg.inlineMid) < 1.5 ? seg.inlineMid : labelI, stemStartB, wm);
    const pEnd = logicalToPhysicalPoint(seg.inlineMid, b2, wm);
    const pillPt = logicalToPhysicalPoint(labelI, railB, wm);

    nextIndependent.push({
      key: marker.key,
      bunsetsuKey: marker.bunsetsuKey,
      anchorRange: marker.anchorRange,
      path: `M ${pStart.x.toFixed(1)},${pStart.y.toFixed(1)} L ${pEnd.x.toFixed(1)},${pEnd.y.toFixed(1)}`,
      arrowPoints: buildLogicalArrow(seg.inlineMid, b2, wm),
      color: marker.color,
      softBg: marker.softBg,
      label: pillSpec.label,
      labelFontSize: pillSpec.fontSize,
      labelX: pillPt.x,
      labelY: pillPt.y,
      pillW: pillSpec.pillW,
      pillH: pillSpec.pillH,
      highlightRects: measure(marker.anchorRange).map((s) => s.rect),
      tooltip: marker.tooltip,
    });
  }

  if (localHoveredEdgeKey.value && !nextArcs.some((a) => a.edgeKey === localHoveredEdgeKey.value)) {
    localHoveredEdgeKey.value = null;
    hoveredArcHighlights.value = [];
    emit("hoverEdge", null);
  }

  // 4. 锁定句法焦点或启用常驻显示时，按逻辑句包络为对应视觉行生成撑杆高度，避免压住注音或相邻行碰撞
  const hasAnyActiveOption =
    props.options.highlight === "focus" || props.options.showBunsetsu || props.options.showClauses;
  const nextLineStruts: Record<string, LineStrutSpec> = {};

  if (!isHoverPreview && hasAnyActiveOption && effectiveLogicalSentence) {
    const sentenceLineIndices = new Set<number>();
    for (const bKey of effectiveLogicalSentence.bunsetsuGlobalKeys) {
      const b = corpus.bunsetsuByKey.get(bKey);
      if (!b || !overlaps(b.globalRange, visibleRange)) continue;
      for (const seg of measure(b.globalRange)) {
        sentenceLineIndices.add(seg.lineIndex);
      }
    }
    for (const tray of sentenceScopeTrays) {
      for (const rawRange of tray.charRanges) {
        if (!overlaps(rawRange, visibleRange)) continue;
        for (const seg of measure(rawRange)) {
          sentenceLineIndices.add(seg.lineIndex);
        }
      }
    }

    // 整句包络按单文节激活时的空行需求取最大值：同一行间空隙仅取单个文节实际同时需要的上下占用之和，避免不同文节上下最大值重复累加
    const perBunsetsuStartReach = new Map<string, Map<number, number>>();
    const perBunsetsuEndReach = new Map<string, Map<number, number>>();
    const sentKeys = effectiveLogicalSentence.bunsetsuGlobalKeys;
    const ensureReachMap = (store: Map<string, Map<number, number>>, bKey: string) => {
      let map = store.get(bKey);
      if (!map) {
        map = new Map<number, number>();
        store.set(bKey, map);
      }
      return map;
    };

    if (props.options.highlight === "focus") {
      for (const bKey of sentKeys) {
        const bEdges = unifiedEdges.filter(
          (e) =>
            (e.srcKey === bKey || e.tgtKey === bKey)
            && scopeKeys.has(e.srcKey)
            && scopeKeys.has(e.tgtKey),
        );
        const bMarkers = independentMarkers.filter((m) => m.bunsetsuKey === bKey);
        if (!bEdges.length && !bMarkers.length) continue;
        const layout = layoutArcGroup(bEdges, bMarkers);
        const bStartMap = ensureReachMap(perBunsetsuStartReach, bKey);
        for (const item of layout.preparedArcs) {
          if (item.sameLine && item.srcSeg && item.tgtSeg) {
            const lane = layout.arcLanesByKey.get(item.arc.key) ?? 0;
            const bStart = lineMinBlockStart.get(item.srcSeg.lineIndex) ?? Math.min(item.srcSeg.blockStart, item.tgtSeg.blockStart);
            const clear = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
            const railB = bStart - clear - RAIL_GAP - lane * ARC_STEP;
            const reach = Math.min(item.srcSeg.blockStart, item.tgtSeg.blockStart) - (railB - 9);
            bStartMap.set(item.srcSeg.lineIndex, Math.max(bStartMap.get(item.srcSeg.lineIndex) ?? 0, reach));
          } else {
            if (item.srcSeg) {
              const srcLane = layout.arcLanesByKey.get(`${item.arc.key}:src`) ?? 0;
              const srcLineB = lineMinBlockStart.get(item.srcSeg.lineIndex) ?? item.srcSeg.blockStart;
              const srcClear = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
              const srcRailB = srcLineB - srcClear - RAIL_GAP - srcLane * ARC_STEP;
              bStartMap.set(item.srcSeg.lineIndex, Math.max(bStartMap.get(item.srcSeg.lineIndex) ?? 0, item.srcSeg.blockStart - (srcRailB - 9)));
            }
            if (item.tgtSeg && item.proxy) {
              const tgtLane = layout.arcLanesByKey.get(`${item.arc.key}:tgt`) ?? 0;
              const tgtLineB = lineMinBlockStart.get(item.tgtSeg.lineIndex) ?? item.tgtSeg.blockStart;
              const tgtClear = layout.arcLineHasRuby.get(item.tgtSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
              const tgtRailB = tgtLineB - tgtClear - RAIL_GAP - tgtLane * ARC_STEP;
              bStartMap.set(item.tgtSeg.lineIndex, Math.max(bStartMap.get(item.tgtSeg.lineIndex) ?? 0, item.tgtSeg.blockStart - (tgtRailB - 10)));
            }
          }
        }
        for (const item of layout.measuredIndependent) {
          const lane = layout.arcLanesByKey.get(item.marker.key) ?? 0;
          const lineB = lineMinBlockStart.get(item.seg.lineIndex) ?? item.seg.blockStart;
          const clear = layout.arcLineHasRuby.get(item.seg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
          const railB = lineB - clear - RAIL_GAP - lane * ARC_STEP;
          bStartMap.set(item.seg.lineIndex, Math.max(bStartMap.get(item.seg.lineIndex) ?? 0, item.seg.blockStart - (railB - 9)));
        }
      }
    }

    if (props.options.showBunsetsu || props.options.showClauses) {
      const scopeInputsByKey = new Map<string, UnifiedBottomTrayInput[]>();
      const scopeExtraByKey = new Map<string, { wrapped: boolean; hasBypass: boolean }>();
      if (props.options.showClauses && sentenceScopeTrays.length) {
        for (const tray of sentenceScopeTrays) {
          const inputs: UnifiedBottomTrayInput[] = [];
          const wrappedPairGroupId = tray.wrappedClauseKey ?? tray.wrappedByPhraseKey;
          let hasBypass = false;
          tray.charRanges.forEach((rawRange, segIdx) => {
            if (!overlaps(rawRange, visibleRange)) return;
            const segRange = trimRangeWhitespace(partNodes, rawRange);
            if (!segRange) return;
            const segs = measure(segRange);
            if (segIdx > 0 && tray.isMain && tray.gapHasEmbeddedClause[segIdx - 1]) {
              hasBypass = true;
            }
            segs.forEach((seg, rIdx) => {
              inputs.push({
                id: `${tray.key}:${segIdx}:${rIdx}`,
                groupId: tray.key,
                layer: "scope",
                lineIndex: seg.lineIndex,
                left: seg.inlineStart,
                right: seg.inlineEnd,
                logicalLane: tray.lane,
                wrappedPairGroupId,
              });
            });
          });
          scopeInputsByKey.set(tray.key, inputs);
          scopeExtraByKey.set(tray.key, { wrapped: Boolean(wrappedPairGroupId), hasBypass });
        }
      }

      for (const bKey of sentKeys) {
        const b = corpus.bunsetsuByKey.get(bKey);
        if (!b || !overlaps(b.globalRange, visibleRange)) continue;
        const bInputs: UnifiedBottomTrayInput[] = [];
        if (props.options.showBunsetsu) {
          measure(b.globalRange).forEach((seg, rIdx) => {
            bInputs.push({
              id: `env-nb:${bKey}:${rIdx}`,
              groupId: `env-nb:${bKey}`,
              layer: "bunsetsu",
              lineIndex: seg.lineIndex,
              left: seg.inlineStart,
              right: seg.inlineEnd,
              logicalLane: 0,
            });
          });
        }
        let hasBypass = false;
        let hasWrapped = false;
        if (props.options.showClauses) {
          for (const tray of sentenceScopeTrays) {
            if (!tray.memberKeys.has(bKey)) continue;
            const inputs = scopeInputsByKey.get(tray.key);
            if (inputs?.length) bInputs.push(...inputs);
            const ex = scopeExtraByKey.get(tray.key);
            if (ex?.hasBypass) hasBypass = true;
            if (ex?.wrapped) hasWrapped = true;
          }
        }
        if (!bInputs.length) continue;
        const { rowCountByLine: envRows } = layoutUnifiedBottomTrays(bInputs);
        const bEndMap = ensureReachMap(perBunsetsuEndReach, bKey);
        for (const [idx, rowCount] of envRows.entries()) {
          if (rowCount > 0) {
            const reach =
              TRAY_START_GAP
              + (rowCount - 1) * TRAY_STEP
              + TRAY_THICKNESS
              + (hasWrapped ? WRAP_TOP_PAD + WRAP_BOTTOM_PAD : 0)
              + (hasBypass ? BYPASS_DROP + 3 : 0)
              + 4;
            bEndMap.set(idx, Math.max(bEndMap.get(idx) ?? 0, reach));
          }
        }
      }
    }

    if (lineBlocks.length >= 1 && sentenceLineIndices.size > 0) {
      const glyphSize = props.fontSize ?? 19;
      const baseLinePx = Math.max(glyphSize * 1.45, glyphSize * (props.lineHeight ?? 2.05));
      const naturalHalfLeading = Math.max(0, (baseLinePx - glyphSize) / 2);
      const naturalLineGap = naturalHalfLeading * 2;
      const descentPx = Math.ceil(glyphSize * 0.22);
      const ascentPx = Math.ceil(glyphSize * 0.82);
      const lastLineIndex = lineBlocks.length - 1;
      const sentStart = effectiveLogicalSentence.globalRange[0];
      const sentEnd = effectiveLogicalSentence.globalRange[1];

      const abovePxByLine = new Map<number, number>();
      const belowPxByLine = new Map<number, number>();

      if (sentenceLineIndices.has(0)) {
        let top0 = 0;
        for (const bKey of sentKeys) {
          top0 = Math.max(top0, perBunsetsuStartReach.get(bKey)?.get(0) ?? 0);
        }
        if (top0 > naturalHalfLeading) {
          abovePxByLine.set(0, Math.ceil(top0 + 4));
        }
      }

      if (lastLineIndex >= 0 && sentenceLineIndices.has(lastLineIndex)) {
        let botLast = 0;
        for (const bKey of sentKeys) {
          botLast = Math.max(botLast, perBunsetsuEndReach.get(bKey)?.get(lastLineIndex) ?? 0);
        }
        if (botLast > naturalHalfLeading) {
          belowPxByLine.set(lastLineIndex, Math.ceil(botLast + 4));
        }
      }

      for (let i = 0; i < lastLineIndex; i++) {
        if (!sentenceLineIndices.has(i) && !sentenceLineIndices.has(i + 1)) continue;
        const nextHasRuby = Boolean(lineHasRuby.get(i + 1));
        let maxGap = 0;
        let maxNeedBot = 0;
        let maxNeedTopNext = 0;
        for (const bKey of sentKeys) {
          const bBot = perBunsetsuEndReach.get(bKey)?.get(i) ?? 0;
          const bTopNext = perBunsetsuStartReach.get(bKey)?.get(i + 1) ?? 0;
          const needBot = bBot > 0 ? Math.ceil(bBot + 4 + (nextHasRuby && bTopNext <= 0 ? 5 : 0)) : 0;
          const needTopNext = bTopNext > 0 ? Math.ceil(bTopNext + 4) : 0;
          maxNeedBot = Math.max(maxNeedBot, needBot);
          maxNeedTopNext = Math.max(maxNeedTopNext, needTopNext);
          maxGap = Math.max(maxGap, needBot + needTopNext);
        }
        if (maxGap > naturalLineGap && maxNeedBot + maxNeedTopNext > 0) {
          const sumMax = maxNeedBot + maxNeedTopNext;
          const splitBelow = Math.round((maxGap * maxNeedBot) / sumMax);
          const splitAbove = maxGap - splitBelow;
          if (splitBelow > 0) belowPxByLine.set(i, splitBelow);
          if (splitAbove > 0) abovePxByLine.set(i + 1, splitAbove);
        }
      }

      // 按 (分栏桶, 行号) 寻找锚点胶囊，确保双栏模式下左右栏各自独立撑开
      const anchorBySlot = new Map<string, { lineIdx: number; partKey: string }>();
      const fallbackBySlot = new Map<string, { lineIdx: number; partKey: string }>();
      for (const node of partNodes) {
        if (node.end <= sentStart || node.start >= sentEnd) continue;
        const partKey = node.el.dataset.partKey;
        if (!partKey) continue;
        const capsuleEl = node.el.closest(".reader-capsule");
        const capsuleParts = capsuleEl ? capsuleEl.querySelectorAll("[data-part-key]") : null;
        if (capsuleParts && capsuleParts[capsuleParts.length - 1] !== node.el) continue;
        const rects = (node.cachedRects ?? []).filter(
          (r) =>
            r.width >= 0.5
            && r.height >= 0.5
            && (props.isLensMode || (
              r.right >= clipRect.left + 1
              && r.left <= clipRect.right - 1
              && r.bottom >= clipRect.top + 1
              && r.top <= clipRect.bottom - 1
            )),
        );
        if (!rects.length) continue;
        const lineIndices = rects.map((r) => {
          const phys: PhysicalRect = {
            left: Math.max(clipRect.left, r.left) - vpRect.left,
            right: Math.min(clipRect.right, r.right) - vpRect.left,
            top: Math.max(clipRect.top, r.top) - vpRect.top,
            bottom: Math.min(clipRect.bottom, r.bottom) - vpRect.top,
            width: r.width,
            height: r.height,
          };
          const logical = rectToLogical(phys, wm);
          const center = (logical.blockStart + logical.blockEnd) / 2;
          return lineBlocks.findIndex((b) => Math.abs(b - center) < 12);
        });
        const firstIdx = lineIndices[0];
        const lastIdx = lineIndices[lineIndices.length - 1];
        const lastRect = rects[rects.length - 1];
        const colBucket = wm === "horizontal-tb" && lastRect.left - clipRect.left > clipRect.width * 0.48 ? 1 : 0;
        if (lastIdx >= 0) {
          const slot = `${colBucket}:${lastIdx}`;
          if (!fallbackBySlot.has(slot)) fallbackBySlot.set(slot, { lineIdx: lastIdx, partKey });
        }
        if (firstIdx >= 0 && lineIndices.every((idx) => idx === firstIdx) && !node.hasRuby) {
          const slot = `${colBucket}:${firstIdx}`;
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

  const strutsChanged = !isHoverPreview && !lineStrutsEqual(lastLineStruts, nextLineStruts);
  if (strutsChanged) {
    lastLineStruts = nextLineStruts;
    emit("lineStruts", Object.keys(nextLineStruts).length ? nextLineStruts : {});
    if (settlePass < 1) {
      void nextTick().then(() => {
        if (overlayDisposed || generation !== recomputeGeneration) return;
        recompute(settlePass + 1);
      });
      return;
    }
  }

  roleTints.value = nextRoles;
  bottomTrays.value = nextTrays;
  arcs.value = nextArcs;
  independentAnnotations.value = nextIndependent;

  // 关闭弧线与托盘时：无行距扩张简化正文装饰（仅高信息量复合语法对象，支持横排与竖排）
  const nextSimplified: SimplifiedDecorationVisual[] = [];
  if (
    props.options.highlight === "off"
    && !props.options.showBunsetsu
    && !props.options.showClauses
  ) {
    const rawDecs = collectSimplifiedGrammarDecorations({
      constructions: corpus.constructions?.filter((c) => c.skeletonRanges.some((r) => overlaps(r, visibleRange))),
      relationExplanations: corpus.relationExplanations?.filter((r) => overlaps(r.representativeRange, visibleRange)),
      morphologyGroups: corpus.morphologyGroups?.filter((g) => overlaps(g.charRange, visibleRange)),
    });
    for (const dec of rawDecs) {
      const segs: LogicalSegment[] = [];
      for (const r of dec.ranges) {
        if (!overlaps(r, visibleRange)) continue;
        segs.push(...measure(r));
      }
      if (!segs.length) continue;
      const stroke = dec.category === "correlative"
        ? "rgba(180, 83, 9, 0.55)"
        : dec.category === "stack"
          ? "rgba(15, 118, 110, 0.55)"
          : dec.category === "morphology_group"
            ? "rgba(109, 40, 217, 0.45)"
            : "rgba(37, 99, 235, 0.52)";
      const items = segs.map((seg) => {
        if (wm === "vertical-rl") {
          return {
            lineX1: seg.rect.left - 0.5,
            lineY1: seg.rect.top + 1,
            lineX2: seg.rect.left - 0.5,
            lineY2: seg.rect.bottom - 1,
            hitX: seg.rect.left - 3,
            hitY: seg.rect.top,
            hitW: 6,
            hitH: Math.max(4, seg.rect.height),
          };
        }
        return {
          lineX1: seg.rect.left + 1,
          lineY1: seg.rect.bottom + 0.5,
          lineX2: seg.rect.right - 1,
          lineY2: seg.rect.bottom + 0.5,
          hitX: seg.rect.left,
          hitY: seg.rect.bottom - 3,
          hitW: Math.max(4, seg.rect.width),
          hitH: 6,
        };
      });
      nextSimplified.push({
        key: dec.key,
        grammarKey: dec.grammarKey,
        category: dec.category,
        items,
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
  if (!isHoverPreview) {
    emit("settled");
  }
}

function scheduleRecompute() {
  if (recomputeScheduled) return;
  recomputeScheduled = true;
  void nextTick(() => {
    recomputeScheduled = false;
    if (!overlayDisposed) recompute();
  });
}

function handleCrossProxyClick(arc: ArcItem) {
  const snap = cachedSnapshot;
  const onPage = snap
    ? measureRangeSegments(snap.partNodes, arc.srcAnchorRange, snap.vpRect, snap.clipRect, [...snap.lineBlocks], props.writingMode).length > 0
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
    props.activeConstruction,
  ],
  () => {
    localHoveredEdgeKey.value = null;
    hoveredArcHighlights.value = [];
    scheduleRecompute();
  },
  { immediate: true, flush: "post" },
);

watch(
  () => props.hoveredRanges,
  (next) => {
    if (hoveringTray) return;
    if (!next?.length && hoveredArcHighlights.value.some((hl) => hl.key.startsWith("tray-hover:"))) {
      hoveredArcHighlights.value = [];
      return;
    }
    if (next?.length) {
      localHoveredEdgeKey.value = null;
      hoveredArcHighlights.value = [];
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

onMounted(() => scheduleRecompute());
onBeforeUnmount(() => {
  overlayDisposed = true;
  recomputeScheduled = false;
  hoveringTray = false;
  clearOverlay();
});
</script>

<template>
  <svg
    v-if="visible && svgWidth > 0 && svgHeight > 0"
    class="paged-syntax-overlay l7-overlay-svg"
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
        <g v-for="(box, idx) in dec.items" :key="`${dec.key}:${idx}`">
          <line
            :x1="box.lineX1"
            :y1="box.lineY1"
            :x2="box.lineX2"
            :y2="box.lineY2"
            :stroke="dec.stroke"
            stroke-width="1.25"
            :stroke-dasharray="dec.dashed ? '3 2' : undefined"
            stroke-linecap="round"
          />
          <rect
            :x="box.hitX"
            :y="box.hitY"
            :width="box.hitW"
            :height="box.hitH"
            fill="transparent"
          />
        </g>
      </g>
    </g>

    <!-- 1. 成分角色柔和着色与底边强调线 -->
    <g class="l7-layer-roles">
      <template v-for="item in roleTints" :key="item.key">
        <g v-for="(box, idx) in item.items" :key="`${item.key}:${idx}`">
          <rect
            :x="box.x"
            :y="box.y"
            :width="box.width"
            :height="box.height"
            rx="3.5"
            :fill="item.fill"
          />
          <line
            :x1="box.lineX1"
            :y1="box.lineY1"
            :x2="box.lineX2"
            :y2="box.lineY2"
            :stroke="item.bottomStroke"
            :stroke-width="item.isRoot ? 2 : 1.5"
            :stroke-dasharray="item.dashedBottom ? '3 2' : undefined"
            stroke-linecap="round"
          />
        </g>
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

    <!-- 2. 关系弧线悬停与结构图联动高亮 -->
    <g class="l7-layer-highlights">
      <template v-for="hl in [...externalEdgeHighlights, ...hoveredArcHighlights]" :key="hl.key">
        <rect
          v-for="(rect, idx) in hl.rects"
          :key="`${hl.key}:${idx}`"
          :x="rect.left - (hl.expand ?? 1)"
          :y="rect.top - 1"
          :width="Math.max(2, rect.width + (hl.expand ?? 1) * 2)"
          :height="rect.height + 2"
          rx="4"
          :fill="hl.fill"
          :stroke="hl.stroke"
          :stroke-dasharray="hl.strokeDash"
          stroke-width="1.15"
        />
      </template>
    </g>

    <!-- 3. 统一文节与嵌套范围托盘 -->
    <g class="l7-layer-trays">
      <g
        v-for="tray in bottomTrays"
        :key="tray.key"
        class="l7-tray"
        @mouseenter="handleTrayHover(tray)"
        @mouseleave="handleTrayHover(null)"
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
          :dominant-baseline="tray.verticalLabel ? 'central' : undefined"
          :class="{ 'l7-tray__vertical-text': tray.verticalLabel }"
          :fill="tray.color"
          :font-size="tray.labelFontSize"
          font-weight="600"
        >{{ tray.label }}</text>
      </g>
    </g>

    <!-- 4. 正交圆角统一句法弧线与独立语标注 -->
    <g class="l7-layer-arcs">
      <g
        v-for="arc in orderedArcs"
        :key="arc.key"
        class="l7-arc"
        :class="{
          'l7-arc--cross': arc.crossLine,
          'l7-arc--stacked': arc.lane > 1 && activeHoveredEdgeKey !== arc.edgeKey,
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
          @click.stop="handleCrossProxyClick(arc)"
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
  z-index: 12;
  overflow: visible;
  pointer-events: none;
  font-family: var(--font-ui);
  animation: l7-overlay-fade-in 140ms cubic-bezier(0.2, 0, 0, 1);
}

@keyframes l7-overlay-fade-in {
  from { opacity: 0; }
  to { opacity: 1; }
}

@media (prefers-reduced-motion: reduce) {
  .l7-overlay-svg { animation: none; }
}

.l7-arc {
  opacity: 0.94;
  transition: opacity 120ms ease;
}

.l7-arc--stacked {
  opacity: 0.62;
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

.l7-tray__vertical-text {
  writing-mode: vertical-rl;
  text-orientation: upright;
}
</style>
