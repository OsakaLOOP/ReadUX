<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  distributeCenteredOffsets,
  layoutBottomTrayLanes,
  type CharRange,
  type L7FocusContext,
  type ParagraphL7Slice,
  type TrayLayerKind,
} from "./l7Model";
import {
  BUNSETSU_DEP_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  FIXED_GROUP_LABELS,
  MODIFICATION_META,
  PHRASE_KIND_META,
  QUOTE_SCOPE_META,
  WORD_FORMATION_META,
} from "./l7Taxonomy";

export interface OverlayOptions {
  scope: "focus" | "sentence" | "paragraph";
  showRoles: boolean;
  showCaseArcs: boolean;
  showModArcs: boolean;
  showDepArcs: boolean;
  showClauses: boolean;
  showPhrases: boolean;
  showBunsetsu: boolean;
  showWordFormations: boolean;
  showQuoteScopes: boolean;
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

interface UnderlineMark {
  key: string;
  rects: LineSegment[];
  color: string;
  dashed: boolean;
  fill?: string;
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
  showLabel: boolean;
  range: CharRange;
  tooltip: string;
  bridgeFromX?: number;
  bridgeY?: number;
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
  targetRange: CharRange;
  sourceHighlightRects: LineSegment[];
  targetHighlightRects: LineSegment[];
  tooltip: string;
}

interface HighlightBox {
  key: string;
  rects: LineSegment[];
  fill: string;
  stroke: string;
  strokeDash?: string;
}

const props = defineProps<{
  container: HTMLElement | null;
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
const underlines = ref<UnderlineMark[]>([]);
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

function estimateTextWidth(text: string, fontSize = 9.5): number {
  let width = 10;
  for (const ch of text) {
    width += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.62;
  }
  return Math.max(24, Math.ceil(width));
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

/** 生成正交圆角折线路径（风格对齐清晰依存图，杜绝拱形交叉）。 */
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

function buildDownArrow(x: number, y: number): string {
  return `${(x - 3.3).toFixed(1)},${(y - 5.2).toFixed(1)} ${x.toFixed(1)},${y.toFixed(1)} ${(x + 3.3).toFixed(1)},${(y - 5.2).toFixed(1)}`;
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
      stroke: arc.color,
    });
  }
  if (arc.targetHighlightRects.length) {
    boxes.push({
      key: "arc-hover-tgt",
      rects: arc.targetHighlightRects,
      fill: "rgba(217, 119, 6, 0.14)",
      stroke: "#d97706",
    });
  }
  hoveredArcHighlights.value = boxes;
}

function recompute() {
  const container = props.container;
  if (!container) {
    roleTints.value = [];
    underlines.value = [];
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
  const activeSentenceKey = focus?.logicalSentence?.globalKey ?? null;
  const activeSentenceBunsetsu = new Set(focus?.logicalSentence?.bunsetsuGlobalKeys ?? []);
  const focusBunsetsuKey = focus?.bunsetsu?.globalKey ?? null;

  const nextRoles: RoleTint[] = [];
  const nextUnderlines: UnderlineMark[] = [];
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

  // 1. 句法成分风格着色（主语/主题/直宾/对象/斜格/引用/谓语 ROOT + 主辞/附属区分）
  if (props.options.showRoles) {
    const caseByArgKey = new Map(
      props.slice.caseRelations.map((cr) => [cr.argumentBunsetsuGlobalKey, cr]),
    );
    const modBySrcKey = new Map(
      props.slice.modifications.map((m) => [m.modifierGlobalKey, m]),
    );
    const visibleBunsetsuForRoles = props.slice.bunsetsu.filter((b) => {
      if (props.options.scope === "paragraph") return true;
      if (!focus) return false;
      return activeSentenceBunsetsu.has(b.globalKey);
    });

    for (const b of visibleBunsetsuForRoles) {
      const cr = caseByArgKey.get(b.globalKey);
      const mod = modBySrcKey.get(b.globalKey);
      const headRects = measure(b.globalHeadRange);
      if (!headRects.length) continue;

      if (b.dep_label === "ROOT" || b.is_predicate) {
        const isRoot = b.dep_label === "ROOT";
        const lastRect = headRects[headRects.length - 1];
        nextRoles.push({
          key: `role-pred:${b.globalKey}`,
          rects: headRects,
          fill: isRoot ? "rgba(15, 118, 110, 0.12)" : "rgba(15, 118, 110, 0.065)",
          bottomStroke: isRoot ? "#0f766e" : "rgba(15, 118, 110, 0.55)",
          isRoot,
          rootDot: isRoot ? { x: lastRect.midX, y: lastRect.bottom + 0.5 } : undefined,
          tooltip: isRoot ? `句根谓语：${b.surface}` : `谓语核心：${b.surface}`,
        });
      } else if (cr) {
        const meta = CASE_ROLE_META[cr.role];
        nextRoles.push({
          key: `role-case:${b.globalKey}`,
          rects: headRects,
          fill: meta.softBg,
          bottomStroke: meta.color,
          tooltip: `${meta.label}（${cr.marker_surface || "零标记"}）→ ${cr.predicateSurface}`,
        });
      } else if (mod) {
        const meta = MODIFICATION_META[mod.method];
        nextRoles.push({
          key: `role-mod:${b.globalKey}`,
          rects: headRects,
          fill: "rgba(124, 58, 237, 0.045)",
          bottomStroke: meta.border,
          dashedBottom: true,
          tooltip: `${meta.label} → ${mod.headSurface}`,
        });
      }

      // 附属助词/功能词做轻量独立区分（主辞实底色 vs 附属轻琥珀底色）
      if (b.globalRange[1] > b.globalHeadRange[1] && (cr || b.is_predicate)) {
        const attRects = measure([b.globalHeadRange[1], b.globalRange[1]]);
        if (attRects.length) {
          nextRoles.push({
            key: `role-att:${b.globalKey}`,
            rects: attRects,
            fill: "rgba(180, 83, 9, 0.07)",
            bottomStroke: "rgba(180, 83, 9, 0.42)",
            dashedBottom: true,
            tooltip: `附属成分：${b.attachmentSurface}`,
          });
        }
      }
    }
  }

  // 2. 构词 / 固定表达 / 引号域（极简贴边轻提示，不占底部托盘轨道）
  if (props.options.showWordFormations) {
    for (const wf of props.slice.wordFormations) {
      const rects = measure(wf.globalRange);
      if (!rects.length) continue;
      nextUnderlines.push({
        key: `wf:${wf.globalKey}`,
        rects,
        color: WORD_FORMATION_META[wf.kind].color,
        dashed: true,
      });
    }
    for (const fg of props.slice.fixedGroups) {
      const rects = measure(fg.globalRange);
      if (!rects.length) continue;
      const meta = FIXED_GROUP_LABELS[fg.groupKind] ?? { label: fg.groupKind, color: "#be123c" };
      nextUnderlines.push({
        key: `fg:${fg.globalKey}`,
        rects,
        color: meta.color,
        dashed: false,
        fill: "rgba(190, 18, 60, 0.06)",
      });
    }
  }

  if (props.options.showQuoteScopes) {
    for (const qs of props.slice.quoteScopes) {
      const rects = measure(qs.globalRange);
      if (!rects.length) continue;
      const meta = QUOTE_SCOPE_META[qs.kind];
      nextHighlights.push({
        key: `qs:${qs.globalKey}`,
        rects,
        fill: meta.softBg,
        stroke: meta.border,
        strokeDash: "3 2",
      });
    }
  }

  // 3. 分层底部托盘（按 文节 → 闭合词组 → 句法小句 明确顺序及显隐状态分配轨道）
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

  interface PendingTray {
    id: string;
    groupId: string;
    segIdx: number;
    rectIdx: number;
    layer: TrayLayerKind;
    lineIndex: number;
    left: number;
    right: number;
    x: number;
    width: number;
    baseBottom: number;
    color: string;
    fill: string;
    border: string;
    dashed: boolean;
    label: string;
    showLabel: boolean;
    range: CharRange;
    tooltip: string;
  }

  const pendingTrays: PendingTray[] = [];

  const collectTrayGroup = (
    layer: TrayLayerKind,
    keyPrefix: string,
    ranges: CharRange[],
    label: string,
    color: string,
    fill: string,
    border: string,
    dashed: boolean,
    tooltip: string,
    insetX = 0,
  ) => {
    ranges.forEach((rawRange, segIdx) => {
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
          id: `${keyPrefix}:${segIdx}:${rIdx}`,
          groupId: keyPrefix,
          segIdx,
          rectIdx: rIdx,
          layer,
          lineIndex: rect.lineIndex,
          left: rect.left,
          right: rect.right,
          x,
          width: w,
          baseBottom: lineBottomY.get(rect.lineIndex) ?? rect.bottom,
          color,
          fill,
          border,
          dashed,
          label,
          showLabel: false,
          range: segRange,
          tooltip,
        });
      });
    });
  };

  // 3a. 文节托盘（单行固定排布、主辞显示原型，相邻文节保留微隙）
  if (props.options.showBunsetsu) {
    const visibleB = props.slice.bunsetsu.filter((b) => {
      if (props.options.scope === "paragraph") return true;
      if (props.options.scope === "sentence") return activeSentenceBunsetsu.has(b.globalKey);
      return focusBunsetsuKey === b.globalKey;
    });
    for (const b of visibleB) {
      const isPred = b.is_predicate;
      const baseTip = b.headBaseSurface !== b.headSurface
        ? `${b.headBaseSurface}（原文：${b.headSurface}）`
        : b.headSurface;
      collectTrayGroup(
        "bunsetsu",
        `tray-nb:${b.globalKey}`,
        [b.globalRange],
        b.headBaseSurface,
        isPred ? "#0f766e" : "#475569",
        isPred ? "rgba(15, 118, 110, 0.08)" : "rgba(100, 116, 139, 0.07)",
        isPred ? "rgba(15, 118, 110, 0.36)" : "rgba(100, 116, 139, 0.30)",
        false,
        `文节：${baseTip}${b.attachmentSurface ? ` | ${b.attachmentSurface}` : ""} (${b.head_identity.ud_pos})`,
        0.75,
      );
    }
  }

  // 3b. 闭合词组托盘
  if (props.options.showPhrases) {
    const visibleP = props.slice.phrases.filter((ph) => {
      if (props.options.scope === "paragraph") return ph.memberGlobalKeys.length > 1 || ph.kind === "nominalized_phrase";
      if (props.options.scope === "sentence") return activeSentenceBunsetsu.has(ph.headGlobalKey) && ph.memberGlobalKeys.length > 1;
      return Boolean(focus?.phrases.some((fp) => fp.globalKey === ph.globalKey && fp.memberGlobalKeys.length > 1));
    });
    for (const ph of visibleP) {
      const meta = PHRASE_KIND_META[ph.kind];
      collectTrayGroup(
        "phrases",
        `tray-ph:${ph.globalKey}`,
        [ph.globalRange],
        `${meta.short}·${ph.overall_identity.ud_pos}`,
        meta.color,
        meta.softBg,
        meta.border,
        true,
        `${meta.label}「${ph.surface}」→ ${ph.overall_identity.ud_pos}`,
        0.75,
      );
    }
  }

  // 3c. 句法小句托盘（多段非连续区间同行虚线桥连）
  if (props.options.showClauses) {
    const visibleC = props.slice.clauses.filter((c) => {
      if (props.options.scope === "paragraph") return true;
      if (props.options.scope === "sentence") return Boolean(activeSentenceKey && c.logicalSentenceGlobalKey === activeSentenceKey);
      return Boolean(focus?.clauses[0]?.globalKey === c.globalKey);
    });
    for (const c of visibleC) {
      const meta = CLAUSE_KIND_META[c.kind];
      const lbl = c.globalTextRanges.length > 1 ? `${meta.short}·${c.globalTextRanges.length}段` : meta.short;
      collectTrayGroup(
        "clauses",
        `tray-cl:${c.globalKey}`,
        c.globalTextRanges,
        lbl,
        meta.color,
        meta.softBg,
        meta.border,
        c.globalTextRanges.length > 1,
        `${meta.label}：${c.segments.join(" … ")}`,
        0.75,
      );
    }
  }

  // 为跨行及多段托盘分配标签显示位：
  // - 文节层选组内宽度足够的最宽段显示一次；
  // - 词组/小句层按视觉行选每行最宽且宽度足够的段显示标签（跨行后新行也清晰可辨，同行多段只标一次）。
  const traysByGroup = new Map<string, PendingTray[]>();
  for (const item of pendingTrays) {
    const group = traysByGroup.get(item.groupId) ?? [];
    group.push(item);
    traysByGroup.set(item.groupId, group);
  }
  for (const group of traysByGroup.values()) {
    const minW = estimateTextWidth(group[0].label, 8.8) + 4;
    if (group[0].layer === "bunsetsu") {
      const best = group
        .filter((item) => item.width >= minW)
        .sort((a, b) => b.width - a.width)[0];
      if (best) best.showLabel = true;
    } else {
      const byLine = new Map<number, PendingTray[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const lineItems of byLine.values()) {
        const best = lineItems
          .filter((item) => item.width >= minW)
          .sort((a, b) => b.width - a.width)[0];
        if (best) best.showLabel = true;
      }
    }
  }

  const { lanesById, rowCountByLine } = layoutBottomTrayLanes(pendingTrays);
  const lastEndByGroup = new Map<string, { lineIndex: number; right: number; y: number }>();
  for (const item of pendingTrays) {
    const lane = lanesById.get(item.id) ?? 0;
    const y = item.baseBottom + TRAY_START_GAP + lane * TRAY_STEP;
    const prevEnd = lastEndByGroup.get(item.groupId);
    const bridgeFromX =
      item.segIdx > 0 && item.rectIdx === 0 && prevEnd && prevEnd.lineIndex === item.lineIndex && Math.abs(prevEnd.y - y) < 2
        ? prevEnd.right
        : undefined;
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
      label: item.label,
      showLabel: item.showLabel,
      range: item.range,
      tooltip: item.tooltip,
      bridgeFromX,
      bridgeY: bridgeFromX !== undefined ? y + TRAY_H / 2 : undefined,
    });
    lastEndByGroup.set(item.groupId, { lineIndex: item.lineIndex, right: item.x + item.width, y });
  }

  // 4. 上方正交圆角弧线层（锚定文节主辞 + 同目标端点错开 + 标签宽防碰撞）
  type RawArc = {
    key: string;
    kind: "case" | "mod" | "dep";
    srcKey: string;
    tgtKey: string;
    srcAnchorRange: CharRange;
    fullSourceRanges: CharRange[];
    targetRange: CharRange;
    color: string;
    dashed: boolean;
    label: string;
    tooltip: string;
  };
  const rawArcs: RawArc[] = [];
  const seenEdgePairs = new Set<string>();

  const shouldIncludeEdge = (srcKey: string, tgtKey: string | null): boolean => {
    if (props.options.scope === "paragraph") return true;
    if (props.options.scope === "sentence") {
      return activeSentenceBunsetsu.has(srcKey) || (tgtKey ? activeSentenceBunsetsu.has(tgtKey) : false);
    }
    return Boolean(focusBunsetsuKey && (srcKey === focusBunsetsuKey || tgtKey === focusBunsetsuKey));
  };

  if (props.options.showCaseArcs) {
    for (const cr of props.slice.caseRelations) {
      if (!cr.globalPredicateRange || !cr.predicateBunsetsuGlobalKey) continue;
      if (!shouldIncludeEdge(cr.argumentBunsetsuGlobalKey, cr.predicateBunsetsuGlobalKey)) continue;
      const meta = CASE_ROLE_META[cr.role];
      const marker = cr.marker_surface ? ` ${cr.marker_surface}` : "";
      rawArcs.push({
        key: `arc-case:${cr.globalKey}`,
        kind: "case",
        srcKey: cr.argumentBunsetsuGlobalKey,
        tgtKey: cr.predicateBunsetsuGlobalKey,
        srcAnchorRange: cr.globalArgumentAnchorRange,
        fullSourceRanges: cr.fullArgumentRanges,
        targetRange: cr.globalPredicateRange,
        color: meta.color,
        dashed: cr.marker_kind === "compound_case",
        label: `${meta.short}${marker}`,
        tooltip: `${cr.fullArgumentSurface} [${cr.marker_surface || "零标记"}] → ${cr.predicateSurface}（${meta.label}）`,
      });
      seenEdgePairs.add(`${cr.argumentBunsetsuGlobalKey}->${cr.predicateBunsetsuGlobalKey}`);
    }
  }

  if (props.options.showModArcs) {
    for (const m of props.slice.modifications) {
      if (!shouldIncludeEdge(m.modifierGlobalKey, m.headGlobalKey)) continue;
      if (seenEdgePairs.has(`${m.modifierGlobalKey}->${m.headGlobalKey}`)) continue;
      const meta = MODIFICATION_META[m.method];
      const marker = m.marker_surface ? ` ${m.marker_surface}` : "";
      rawArcs.push({
        key: `arc-mod:${m.globalKey}`,
        kind: "mod",
        srcKey: m.modifierGlobalKey,
        tgtKey: m.headGlobalKey,
        srcAnchorRange: m.globalModifierAnchorRange,
        fullSourceRanges: m.fullModifierRanges,
        targetRange: m.globalHeadAnchorRange,
        color: meta.color,
        dashed: true,
        label: `${meta.short}${marker}`,
        tooltip: `${m.fullModifierSurface} → ${m.headSurface}（${meta.label}）`,
      });
      seenEdgePairs.add(`${m.modifierGlobalKey}->${m.headGlobalKey}`);
    }
  }

  if (props.options.showDepArcs) {
    for (const b of props.slice.bunsetsu) {
      if (!b.targetGlobalKey || !b.dep_label || b.dep_label === "ROOT") continue;
      if (!shouldIncludeEdge(b.globalKey, b.targetGlobalKey)) continue;
      if (seenEdgePairs.has(`${b.globalKey}->${b.targetGlobalKey}`)) continue;
      const target = props.slice.bunsetsu.find((item) => item.globalKey === b.targetGlobalKey);
      if (!target) continue;
      const depMeta = BUNSETSU_DEP_LABELS[b.dep_label] ?? { name: b.dep_label, color: "#64748b" };
      rawArcs.push({
        key: `arc-dep:${b.globalKey}`,
        kind: "dep",
        srcKey: b.globalKey,
        tgtKey: b.targetGlobalKey,
        srcAnchorRange: b.globalHeadRange,
        fullSourceRanges: b.constituentRanges,
        targetRange: target.globalHeadRange,
        color: depMeta.color,
        dashed: true,
        label: b.dep_label,
        tooltip: `文节依存：${b.constituentSurface} --[${b.dep_label}]--> ${target.surface}`,
      });
    }
  }

  // 解析每条弧线的实际起止行段
  const measuredArcs = rawArcs
    .map((arc) => {
      const srcSegs = measure(arc.srcAnchorRange);
      const tgtSegs = measure(arc.targetRange);
      if (!srcSegs.length || !tgtSegs.length) return null;
      const srcSeg = srcSegs[srcSegs.length - 1];
      const tgtSeg = tgtSegs[0];
      return { arc, srcSeg, tgtSeg };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  // 为落到同一目标文节的多条入边在目标中心窄带内紧凑错开，保持中心对齐并避免粘连
  const incomingByTarget = new Map<string, typeof measuredArcs>();
  for (const item of measuredArcs) {
    const groupKey = `${item.tgtSeg.lineIndex}:${item.arc.tgtKey}`;
    const list = incomingByTarget.get(groupKey) ?? [];
    list.push(item);
    incomingByTarget.set(groupKey, list);
  }
  const assignedTargetX = new Map<string, number>();
  for (const list of incomingByTarget.values()) {
    // 左侧远端来源落在中心偏右、近端落在中心偏左，减少交叉并紧聚在语素中央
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

  // 按跨度从短到长分配上方正交轨道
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

  // 统计每个视觉行上下外伸高度，用于动态计算多行段落内部行距与段外留白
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
      lineBottomReach.set(idx, TRAY_START_GAP + rowCount * TRAY_STEP + 2);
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
        targetRange: arc.targetRange,
        sourceHighlightRects,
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
        targetRange: arc.targetRange,
        sourceHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
      });
    }
  }

  for (const tray of nextTrays) {
    maxBottomY = Math.max(maxBottomY, tray.y + tray.height + 4);
  }

  // 多行段落内部所需最小行高：取相邻行 (i 下方托盘 + i+1 上方弧线/注音 + 12px 净空) 最大值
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

  // 段首/段尾超出 .l7-paragraph__stage 边界的净外伸量（自动扣除了 CSS half-leading，无振荡）
  const needTop = minTopY < 0 ? Math.min(140, Math.ceil(-minTopY) + 6) : 0;
  const needBottom = maxBottomY > svgHeight.value ? Math.min(120, Math.ceil(maxBottomY - svgHeight.value) + 6) : 0;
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
  underlines.value = nextUnderlines;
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
    props.options.showCaseArcs,
    props.options.showModArcs,
    props.options.showDepArcs,
    props.options.showClauses,
    props.options.showPhrases,
    props.options.showBunsetsu,
    props.options.showWordFormations,
    props.options.showQuoteScopes,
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
            :stroke-width="item.isRoot ? 2.2 : 1.5"
            :stroke-dasharray="item.dashedBottom ? '3 2' : undefined"
            stroke-linecap="round"
          />
        </g>
        <!-- 句根 ROOT 极简红点角标 -->
        <circle
          v-if="item.isRoot && item.rootDot"
          :cx="item.rootDot.x"
          :cy="item.rootDot.y"
          r="3.2"
          fill="#dc2626"
          stroke="#ffffff"
          stroke-width="1"
        />
      </template>
    </g>

    <!-- 2. 构词与固定表达轻量贴边线 -->
    <g class="l7-layer-underlines">
      <template v-for="mark in underlines" :key="mark.key">
        <g v-for="(rect, idx) in mark.rects" :key="`${mark.key}:${idx}`">
          <rect
            v-if="mark.fill"
            :x="rect.left"
            :y="rect.top"
            :width="rect.right - rect.left"
            :height="rect.bottom - rect.top"
            rx="3"
            :fill="mark.fill"
          />
          <line
            :x1="rect.left + 1"
            :y1="rect.bottom + 2.2"
            :x2="rect.right - 1"
            :y2="rect.bottom + 2.2"
            :stroke="mark.color"
            stroke-width="1.35"
            :stroke-dasharray="mark.dashed ? '3 2' : undefined"
            stroke-opacity="0.72"
          />
        </g>
      </template>
    </g>

    <!-- 3. 引号域 / 侧栏预览 / 弧线悬停完整词组高亮 -->
    <g class="l7-layer-highlights">
      <template v-for="hl in [...highlights, ...hoveredArcHighlights]" :key="hl.key">
        <rect
          v-for="(rect, idx) in hl.rects"
          :key="`${hl.key}:${idx}`"
          :x="rect.left - 1"
          :y="rect.top - 1"
          :width="rect.right - rect.left + 2"
          :height="rect.bottom - rect.top + 2"
          rx="4"
          :fill="hl.fill"
          :stroke="hl.stroke"
          :stroke-dasharray="hl.strokeDash"
          stroke-width="1.15"
        />
      </template>
    </g>

    <!-- 4. 统一防碰撞底部托盘（文节 / 闭合词组 / 句法小句） -->
    <g class="l7-layer-trays">
      <g
        v-for="tray in bottomTrays"
        :key="tray.key"
        class="l7-tray"
        @click.stop="emit('focusRange', tray.range)"
      >
        <title>{{ tray.tooltip }}</title>
        <line
          v-if="tray.bridgeFromX !== undefined && tray.bridgeY !== undefined"
          :x1="tray.bridgeFromX"
          :y1="tray.bridgeY"
          :x2="tray.x"
          :y2="tray.bridgeY"
          :stroke="tray.color"
          stroke-dasharray="3 2.5"
          stroke-width="1.2"
          stroke-opacity="0.75"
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
          :y="tray.y + 10.5"
          text-anchor="middle"
          :fill="tray.color"
          font-size="8.8"
          font-weight="600"
        >{{ tray.label }}</text>
      </g>
    </g>

    <!-- 5. 上方正交圆角依存与修饰弧线 -->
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
