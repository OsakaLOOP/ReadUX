<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
  distributeCenteredOffsets,
  layoutUnifiedBottomTrays,
  resolveBunsetsuVisualRole,
  type CharRange,
  type GlobalBunsetsu,
  type L7CorpusIndex,
  type L7FocusContext,
  type ParagraphL7Slice,
  type UnifiedBottomTrayInput,
} from "./l7Model";
import { formatPosChinese } from "./l7Taxonomy";

export interface OverlayOptions {
  scope: "focus" | "sentence" | "paragraph";
  showRoles: boolean;
  showArcs: boolean;
  showBunsetsu: boolean;
  showScopes: boolean;
}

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
  color: string;
  fill: string;
  border: string;
  dashed: boolean;
  label: string;
  labelFontSize: number;
  showLabel: boolean;
  range: CharRange;
  tooltip: string;
  bridgePath?: string;
}

interface ArcItem {
  key: string;
  kind: "case" | "mod" | "dep";
  path: string;
  color: string;
  dashed: boolean;
  crossLine: boolean;
  label: string;
  labelX: number;
  labelY: number;
  pillW: number;
  srcDot: { x: number; y: number };
  arrowPoints: string;
  fullSourceRanges: CharRange[];
  markerRanges: CharRange[];
  targetRange: CharRange;
  sourceHighlightRects: LineSegment[];
  markerHighlightRects: LineSegment[];
  targetHighlightRects: LineSegment[];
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

const props = defineProps<{
  container: HTMLElement | null;
  corpus: L7CorpusIndex;
  paraRange: CharRange;
  slice: ParagraphL7Slice;
  focus: L7FocusContext | null;
  hoveredHighlightRange: CharRange | null;
  options: OverlayOptions;
  layoutVersion: number;
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  metrics: [payload: { topPadding: number; bottomPadding: number; minLineHeightPx: number }];
}>();

const svgWidth = ref(0);
const svgHeight = ref(0);
const roleTints = ref<RoleTint[]>([]);
const highlights = ref<HighlightBox[]>([]);
const bottomTrays = ref<BottomTray[]>([]);
const arcs = ref<ArcItem[]>([]);
const hoveredArcKey = ref<string | null>(null);
const hoveredArcHighlights = ref<HighlightBox[]>([]);

/** 悬停弧线置于绘制顺序末尾，防止中心汇聚线段被淡化弧线遮盖。 */
const orderedArcs = computed(() => {
  if (!hoveredArcKey.value) return arcs.value;
  const rest: ArcItem[] = [];
  let hovered: ArcItem | null = null;
  for (const arc of arcs.value) {
    if (arc.key === hoveredArcKey.value) hovered = arc;
    else rest.push(arc);
  }
  return hovered ? [...rest, hovered] : arcs.value;
});

let resizeObserver: ResizeObserver | null = null;
let rafId: number | null = null;
let lastTopPad = 0;
let lastBottomPad = 0;
let lastMinLineHeight = 0;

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

/** 弧线标签胶囊宽度估算（含左右胶囊留白与最小宽度下限）。 */
function estimateTextWidth(text: string, fontSize = 9.5): number {
  return Math.max(24, estimateRawTextWidth(text, fontSize) + 10);
}

/** 测量单个 DOM 片段在指定全局字符范围上的客户端矩形，必要时按 Unicode 码点偏移精确裁剪。 */
function collectNodeRects(
  node: { el: HTMLElement; start: number; end: number },
  range: CharRange,
): DOMRect[] {
  if (node.start >= range[0] && node.end <= range[1]) {
    return Array.from(node.el.getClientRects());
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
  partNodes: { el: HTMLElement; start: number; end: number; hasRuby: boolean }[],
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

/** 生成正交圆角折线路径（用于文字上方句法弧线）。 */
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
  hoveredArcKey.value = arc?.key ?? null;
  if (!arc) {
    hoveredArcHighlights.value = [];
    return;
  }
  const boxes: HighlightBox[] = [];
  if (arc.sourceHighlightRects.length) {
    boxes.push({
      key: "arc-hover-src",
      rects: arc.sourceHighlightRects,
      fill: "rgba(37, 99, 235, 0.13)",
      stroke: "#2563eb",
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
      fill: "rgba(217, 119, 6, 0.14)",
      stroke: "#d97706",
      expandX: -0.25,
    });
  }
  hoveredArcHighlights.value = boxes;
}

function recompute() {
  const container = props.container;
  if (!container) {
    roleTints.value = [];
    highlights.value = [];
    bottomTrays.value = [];
    arcs.value = [];
    return;
  }

  const containerRect = container.getBoundingClientRect();
  svgWidth.value = Math.ceil(containerRect.width);
  svgHeight.value = Math.ceil(containerRect.height);

  const elements = container.querySelectorAll<HTMLElement>("[data-char-start][data-char-end]");
  const partNodes: { el: HTMLElement; start: number; end: number; hasRuby: boolean }[] = [];
  const lineTops: number[] = [];

  elements.forEach((el) => {
    const start = Number(el.dataset.charStart);
    const end = Number(el.dataset.charEnd);
    if (!Number.isFinite(start) || !Number.isFinite(end)) return;
    const rubyEl = el.closest("ruby");
    const hasRuby = Boolean(rubyEl && rubyEl.querySelector("rt"));
    partNodes.push({ el, start, end, hasRuby });
    const first = el.getClientRects()[0];
    if (first && first.width > 0.5) {
      const top = first.top - containerRect.top;
      if (!lineTops.some((t) => Math.abs(t - top) < 12)) lineTops.push(top);
    }
  });
  lineTops.sort((a, b) => a - b);

  const measure = (range: CharRange) =>
    measureRangeSegments(partNodes, range, containerRect, lineTops);

  const focus = props.focus;
  const activeSentenceBunsetsu = new Set(focus?.logicalSentence?.bunsetsuGlobalKeys ?? []);
  const focusBunsetsuKey = focus?.bunsetsu?.globalKey ?? null;

  // 统一关系边与每个文节的主视觉角色（正文着色、文节托盘、句法弧线三处唯一同源）
  const { edges: unifiedEdges, primaryEdgeBySrc } = buildUnifiedSyntaxEdges({
    bunsetsu: props.slice.bunsetsu,
    caseRelations: props.slice.caseRelations,
    modifications: props.slice.modifications,
    bunsetsuByKey: props.corpus.bunsetsuByKey,
  });

  const nextRoles: RoleTint[] = [];
  const nextHighlights: HighlightBox[] = [];
  const nextTrays: BottomTray[] = [];
  const nextArcs: ArcItem[] = [];

  // 0. 侧栏悬停预览范围高亮
  if (props.hoveredHighlightRange && overlaps(props.hoveredHighlightRange, props.paraRange)) {
    const rects = measure(props.hoveredHighlightRange);
    if (rects.length) {
      nextHighlights.push({
        key: "hover-preview",
        rects,
        fill: "rgba(43, 76, 126, 0.14)",
        stroke: "rgba(43, 76, 126, 0.65)",
        strokeDash: "3 2",
      });
    }
  }

  // 1. 句法成分风格着色（主辞颜色严格由对应关系决定，句根使用略淡红色，不叠加多余底线）
  if (props.options.showRoles) {
    const visibleBunsetsuForRoles = props.slice.bunsetsu.filter((b) => {
      if (props.options.scope === "paragraph") return true;
      if (!focus) return false;
      return activeSentenceBunsetsu.has(b.globalKey);
    });

    for (const b of visibleBunsetsuForRoles) {
      const role = resolveBunsetsuVisualRole(b, primaryEdgeBySrc.get(b.globalKey));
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
    range: CharRange;
    tooltip: string;
    isMain: boolean;
    gapHasEmbeddedClause: boolean[];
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
    insetX?: number;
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
        });
      });
    });
  };

  // 2a. 文节托盘（单行固定排布、主辞显示原型，颜色与主辞严格一致）
  if (props.options.showBunsetsu) {
    const visibleB = props.slice.bunsetsu.filter((b) => {
      if (props.options.scope === "paragraph") return true;
      if (props.options.scope === "sentence") return activeSentenceBunsetsu.has(b.globalKey);
      return focusBunsetsuKey === b.globalKey;
    });
    for (const b of visibleB) {
      const role = resolveBunsetsuVisualRole(b, primaryEdgeBySrc.get(b.globalKey));
      const baseTip = b.headBaseSurface !== b.headSurface
        ? `${b.headBaseSurface}（原文：${b.headSurface}）`
        : b.headSurface;
      const posLabel = formatPosChinese(b.head_identity.ud_pos, b.head_identity.subkind);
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
      });
    }
  }

  // 2b. 统一范围托盘（词组、从句、主句统一按真实嵌套关系排布）
  if (props.options.showScopes) {
    const targetSentences =
      props.options.scope === "paragraph"
        ? props.slice.logicalSentences
        : focus?.logicalSentence
          ? [focus.logicalSentence]
          : [];

    for (const sentence of targetSentences) {
      const sentBunsetsu = sentence.bunsetsuGlobalKeys
        .map((k) => props.corpus.bunsetsuByKey.get(k))
        .filter((item): item is GlobalBunsetsu => Boolean(item));
      const scopeTrays = buildSentenceScopeTrays({
        sentence,
        bunsetsu: sentBunsetsu,
        clauses: props.slice.clauses,
        phrases: props.slice.phrases,
        modifications: props.slice.modifications,
        caseRelations: props.slice.caseRelations,
      });

      const visibleTrays =
        props.options.scope === "focus"
          ? scopeTrays.filter((t) => Boolean(focusBunsetsuKey && t.memberKeys.has(focusBunsetsuKey)))
          : scopeTrays;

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
        });
      }
    }
  }

  // 为跨行及多段托盘分配标签显示位：使用纯文本宽度精确判定，避免窄文节出现空白托盘
  const traysByGroup = new Map<string, PendingTray[]>();
  for (const item of pendingTrays) {
    const group = traysByGroup.get(item.groupId) ?? [];
    group.push(item);
    traysByGroup.set(item.groupId, group);
  }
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
  const lastEndByGroup = new Map<string, { lineIndex: number; right: number; width: number; y: number }>();
  const lineBypassExtra = new Map<number, number>();

  for (const item of pendingTrays) {
    const lane = lanesById.get(item.id) ?? 0;
    const y = item.baseBottom + TRAY_START_GAP + lane * TRAY_STEP;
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
          item.x,
          item.width,
          y + TRAY_H,
          BYPASS_DROP,
        );
        lineBypassExtra.set(item.lineIndex, Math.max(lineBypassExtra.get(item.lineIndex) ?? 0, BYPASS_DROP + 3));
      } else {
        const midY = y + TRAY_H / 2;
        bridgePath = `M ${prevEnd.right.toFixed(1)},${midY.toFixed(1)} L ${item.x.toFixed(1)},${midY.toFixed(1)}`;
      }
    }

    nextTrays.push({
      key: item.id,
      x: item.x,
      y,
      width: item.width,
      height: TRAY_H,
      color: item.color,
      fill: item.fill,
      border: item.border,
      dashed: item.dashed,
      label: item.displayLabel,
      labelFontSize: item.labelFontSize,
      showLabel: item.showLabel,
      range: item.range,
      tooltip: item.tooltip,
      bridgePath,
    });
    lastEndByGroup.set(item.groupId, { lineIndex: item.lineIndex, right: item.x + item.width, width: item.width, y });
  }

  // 3. 上方正交圆角弧线层（统一关系边，锚定文节主辞 + 同目标中心窄带错开）
  const shouldIncludeEdge = (srcKey: string, tgtKey: string | null): boolean => {
    if (props.options.scope === "paragraph") return true;
    if (props.options.scope === "sentence") {
      return activeSentenceBunsetsu.has(srcKey) || (tgtKey ? activeSentenceBunsetsu.has(tgtKey) : false);
    }
    return Boolean(focusBunsetsuKey && (srcKey === focusBunsetsuKey || tgtKey === focusBunsetsuKey));
  };

  const activeEdges = props.options.showArcs
    ? unifiedEdges.filter((e) => shouldIncludeEdge(e.srcKey, e.tgtKey))
    : [];

  const measuredArcs = activeEdges
    .map((arc) => {
      const srcSegs = measure(arc.srcAnchorRange);
      const tgtSegs = measure(arc.targetRange);
      if (!srcSegs.length || !tgtSegs.length) return null;
      const srcSeg = srcSegs[srcSegs.length - 1];
      const tgtSeg = tgtSegs[0];
      return { arc, srcSeg, tgtSeg };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const incomingByTarget = new Map<string, typeof measuredArcs>();
  for (const item of measuredArcs) {
    const groupKey = `${item.tgtSeg.lineIndex}:${item.arc.tgtKey}`;
    const list = incomingByTarget.get(groupKey) ?? [];
    list.push(item);
    incomingByTarget.set(groupKey, list);
  }
  const assignedTargetX = new Map<string, number>();
  for (const list of incomingByTarget.values()) {
    list.sort((a, b) => b.srcSeg.midX - a.srcSeg.midX);
    const seg = list[0].tgtSeg;
    const xs = distributeCenteredOffsets(seg.midX, seg.right - seg.left, list.length, {
      stepPx: 3.8,
      maxSpanPx: 10,
      maxWidthRatio: 0.36,
    });
    list.forEach((item, i) => {
      assignedTargetX.set(item.arc.key, xs[i] ?? seg.midX);
    });
  }

  measuredArcs.sort(
    (a, b) =>
      Math.abs(a.tgtSeg.midX - a.srcSeg.midX) - Math.abs(b.tgtSeg.midX - b.srcSeg.midX),
  );

  const topLanesByLine = new Map<number, { minX: number; maxX: number; lane: number }[]>();
  const ARC_STEP = 20;

  const allocateTopLane = (lineIdx: number, x1: number, x2: number, pillW: number): number => {
    const midX = (x1 + x2) / 2;
    const minX = Math.min(x1, x2, midX - pillW / 2) - 5;
    const maxX = Math.max(x1, x2, midX + pillW / 2) + 5;
    const placed = topLanesByLine.get(lineIdx) ?? [];
    let lane = 0;
    while (placed.some((p) => p.lane === lane && p.minX < maxX && minX < p.maxX)) {
      lane += 1;
    }
    placed.push({ minX, maxX, lane });
    topLanesByLine.set(lineIdx, placed);
    return lane;
  };

  const lineTopReach = new Map<number, number>();
  const lineBottomReach = new Map<number, number>();
  const lineHasRuby = new Map<number, boolean>();
  let glyphHeight = 22;
  for (const node of partNodes) {
    const r = node.el.getClientRects()[0];
    if (!r || r.width < 0.5) continue;
    const top = r.top - containerRect.top;
    const idx = lineTops.findIndex((t) => Math.abs(t - top) < 12);
    if (idx >= 0) {
      if (node.hasRuby) lineHasRuby.set(idx, true);
      glyphHeight = Math.max(glyphHeight, Math.min(48, Math.ceil(r.height)));
    }
  }
  for (const [idx, rowCount] of rowCountByLine.entries()) {
    if (rowCount > 0) {
      const bypassExtra = lineBypassExtra.get(idx) ?? 0;
      lineBottomReach.set(idx, TRAY_START_GAP + rowCount * TRAY_STEP + bypassExtra + 2);
    }
  }

  let minTopY = 0;
  let maxBottomY = svgHeight.value;

  for (const { arc, srcSeg, tgtSeg } of measuredArcs) {
    const x1 = srcSeg.midX;
    const x2 = assignedTargetX.get(arc.key) ?? tgtSeg.midX;
    const srcClearance = srcSeg.hasRuby ? 14 : 4;
    const tgtClearance = tgtSeg.hasRuby ? 14 : 4;
    const y1 = srcSeg.top - srcClearance;
    const y2 = tgtSeg.top - tgtClearance;
    const pillW = estimateTextWidth(arc.label, 9.2);
    const sourceHighlightRects = arc.fullSourceRanges.flatMap((r) => measure(r));
    const markerHighlightRects = arc.markerRanges.flatMap((r) => measure(r));
    const targetHighlightRects = measure(arc.targetRange);

    if (srcSeg.lineIndex === tgtSeg.lineIndex) {
      const lane = allocateTopLane(srcSeg.lineIndex, x1, x2, pillW);
      const railY = Math.min(y1, y2) - 13 - lane * ARC_STEP;
      const reachAboveText = Math.min(srcSeg.top, tgtSeg.top) - (railY - 10);
      lineTopReach.set(srcSeg.lineIndex, Math.max(lineTopReach.get(srcSeg.lineIndex) ?? 0, reachAboveText));
      minTopY = Math.min(minTopY, railY - 10);
      const path = buildOrthogonalPath(x1, y1, x2, y2, railY);
      const labelX = (x1 + x2) / 2;
      nextArcs.push({
        key: arc.key,
        kind: arc.kind,
        path,
        color: arc.color,
        dashed: arc.dashed,
        crossLine: false,
        label: arc.label,
        labelX,
        labelY: railY,
        pillW,
        srcDot: { x: x1, y: y1 },
        arrowPoints: buildDownArrow(x2, y2),
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
      });
    } else {
      const lane = allocateTopLane(srcSeg.lineIndex, x1 - pillW / 2, x1 + pillW / 2, pillW);
      const srcRailY = y1 - 12 - lane * ARC_STEP;
      const tgtRailY = y2 - 12;
      lineTopReach.set(
        srcSeg.lineIndex,
        Math.max(lineTopReach.get(srcSeg.lineIndex) ?? 0, srcSeg.top - (srcRailY - 10)),
      );
      lineTopReach.set(
        tgtSeg.lineIndex,
        Math.max(lineTopReach.get(tgtSeg.lineIndex) ?? 0, tgtSeg.top - (tgtRailY - 6)),
      );
      minTopY = Math.min(minTopY, srcRailY - 10);
      const midY = (srcRailY + tgtRailY) / 2;
      const path = `M ${x1.toFixed(1)},${y1.toFixed(1)} L ${x1.toFixed(1)},${srcRailY.toFixed(1)} C ${x1.toFixed(1)},${midY.toFixed(1)} ${x2.toFixed(1)},${midY.toFixed(1)} ${x2.toFixed(1)},${tgtRailY.toFixed(1)} L ${x2.toFixed(1)},${y2.toFixed(1)}`;
      nextArcs.push({
        key: arc.key,
        kind: arc.kind,
        path,
        color: arc.color,
        dashed: true,
        crossLine: true,
        label: arc.label,
        labelX: Math.max(pillW / 2 + 4, Math.min(svgWidth.value - pillW / 2 - 4, x1)),
        labelY: srcRailY,
        pillW,
        srcDot: { x: x1, y: y1 },
        arrowPoints: buildDownArrow(x2, y2),
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
      });
    }
  }

  for (const tray of nextTrays) {
    const extra = tray.bridgePath ? BYPASS_DROP + 3 : 0;
    maxBottomY = Math.max(maxBottomY, tray.y + tray.height + extra + 4);
  }

  let minLineHeightPx = 0;
  if (lineTops.length >= 2) {
    let maxInterGap = 0;
    for (let i = 0; i < lineTops.length - 1; i++) {
      const belowPrev = lineBottomReach.get(i) ?? 0;
      const aboveNext = Math.max(
        lineTopReach.get(i + 1) ?? 0,
        lineHasRuby.get(i + 1) ? 14 : 0,
      );
      if (belowPrev > 0 || aboveNext > 14) {
        maxInterGap = Math.max(maxInterGap, belowPrev + aboveNext + 12);
      }
    }
    if (maxInterGap > 0) {
      minLineHeightPx = Math.min(280, Math.ceil(glyphHeight + maxInterGap));
    }
  }

  const needTop = minTopY < 0 ? Math.min(140, Math.ceil(-minTopY) + 6) : 0;
  const needBottom = maxBottomY > svgHeight.value ? Math.min(140, Math.ceil(maxBottomY - svgHeight.value) + 6) : 0;
  if (
    Math.abs(needTop - lastTopPad) >= 2
    || Math.abs(needBottom - lastBottomPad) >= 2
    || Math.abs(minLineHeightPx - lastMinLineHeight) >= 2
  ) {
    lastTopPad = needTop;
    lastBottomPad = needBottom;
    lastMinLineHeight = minLineHeightPx;
    emit("metrics", { topPadding: needTop, bottomPadding: needBottom, minLineHeightPx });
  }

  roleTints.value = nextRoles;
  highlights.value = nextHighlights;
  bottomTrays.value = nextTrays;
  arcs.value = nextArcs;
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
    props.focus,
    props.hoveredHighlightRange,
    props.options.scope,
    props.options.showRoles,
    props.options.showArcs,
    props.options.showBunsetsu,
    props.options.showScopes,
    props.layoutVersion,
  ],
  () => {
    hoveredArcKey.value = null;
    hoveredArcHighlights.value = [];
    recompute();
  },
  { immediate: true, flush: "post" },
);

watch(
  () => props.container,
  (el) => {
    resizeObserver?.disconnect();
    resizeObserver = null;
    if (el) {
      resizeObserver = new ResizeObserver(scheduleRecompute);
      resizeObserver.observe(el, { box: "border-box" });
      scheduleRecompute();
    }
  },
  { immediate: true },
);

onMounted(() => {
  scheduleRecompute();
  void document.fonts?.ready.then(scheduleRecompute);
});
onBeforeUnmount(() => {
  if (rafId !== null) cancelAnimationFrame(rafId);
  resizeObserver?.disconnect();
  if (lastTopPad || lastBottomPad || lastMinLineHeight) {
    emit("metrics", { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 });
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

    <!-- 2. 侧栏预览 / 弧线悬停完整三段高亮 -->
    <g class="l7-layer-highlights">
      <template v-for="hl in [...highlights, ...hoveredArcHighlights]" :key="hl.key">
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
        @click.stop="emit('focusRange', tray.range)"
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
          rx="3.5"
          :fill="tray.fill"
          :stroke="tray.border"
          :stroke-dasharray="tray.dashed ? '3 2' : undefined"
          stroke-width="0.95"
        />
        <text
          v-if="tray.showLabel"
          :x="tray.x + tray.width / 2"
          :y="tray.y + 10.4"
          text-anchor="middle"
          :fill="tray.color"
          :font-size="tray.labelFontSize"
          font-weight="600"
        >{{ tray.label }}</text>
      </g>
    </g>

    <!-- 4. 上方正交圆角统一句法弧线 -->
    <g class="l7-layer-arcs">
      <g
        v-for="arc in orderedArcs"
        :key="arc.key"
        class="l7-arc"
        :class="{
          'l7-arc--cross': arc.crossLine,
          'l7-arc--hovered': hoveredArcKey === arc.key,
          'l7-arc--dimmed': hoveredArcKey && hoveredArcKey !== arc.key,
        }"
      >
        <path
          :d="arc.path"
          fill="none"
          :stroke="arc.color"
          :stroke-width="hoveredArcKey === arc.key ? 2.1 : 1.45"
          :stroke-dasharray="arc.dashed ? '4 2.5' : undefined"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <circle :cx="arc.srcDot.x" :cy="arc.srcDot.y" r="2.1" :fill="arc.color" />
        <polyline
          :points="arc.arrowPoints"
          fill="none"
          :stroke="arc.color"
          :stroke-width="hoveredArcKey === arc.key ? 2 : 1.45"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <g
          class="l7-arc-pill"
          @mouseenter="handleArcHover(arc)"
          @mouseleave="handleArcHover(null)"
          @click.stop="emit('focusRange', arc.targetRange)"
        >
          <title>{{ arc.tooltip }}</title>
          <rect
            :x="arc.labelX - arc.pillW / 2"
            :y="arc.labelY - 7.5"
            :width="arc.pillW"
            height="15"
            rx="4.5"
            fill="#ffffff"
            fill-opacity="0.96"
            :stroke="arc.color"
            :stroke-width="hoveredArcKey === arc.key ? 1.5 : 1"
          />
          <text
            :x="arc.labelX"
            :y="arc.labelY + 3.2"
            text-anchor="middle"
            :fill="arc.color"
            font-size="9.2"
            font-weight="600"
          >{{ arc.label }}</text>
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
}

.l7-arc {
  opacity: 0.94;
  transition: opacity 120ms ease;
}

.l7-arc--cross {
  opacity: 0.65;
}

.l7-arc--hovered {
  opacity: 1 !important;
}

.l7-arc--dimmed {
  opacity: 0.22;
}

.l7-arc-pill,
.l7-tray {
  pointer-events: auto;
  cursor: pointer;
}
</style>
