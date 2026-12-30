<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { X } from "@lucide/vue";
import {
  assignArcEndpointAnchors,
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
  fitArcPillLabel,
  layoutTopArcLanes,
  resolveBunsetsuVisualRole,
  type CharRange,
  type GlobalBunsetsu,
  type GlobalLogicalSentence,
  type L7CorpusIndex,
} from "../../../reader/syntax/model";
import { DIAGNOSTIC_LABELS, ROOT_ROLE_META, formatPosChinese } from "../../../reader/syntax/taxonomy";

const props = defineProps<{
  show: boolean;
  corpus: L7CorpusIndex;
  sentence: GlobalLogicalSentence | null;
  activeBunsetsuKey: string | null;
  /** 来自正文叠加层的悬停关系边 key，双向同步高亮。 */
  externalHoveredEdgeKey?: string | null;
  /** 来自正文/侧栏的悬停字符区间，双向同步高亮对应文节。 */
  externalHoveredRanges?: CharRange[] | null;
}>();

const emit = defineEmits<{
  close: [];
  focusRange: [range: CharRange];
  hoverEdge: [edgeKey: string | null];
  hoverRanges: [ranges: CharRange[] | null];
  resized: [];
}>();

const HOVER_RELEASE_DELAY_MS = 180;

const rootRef = ref<HTMLElement | null>(null);
const canvasRef = ref<HTMLElement | null>(null);
const localHoveredEdgeKey = ref<string | null>(null);
const localHoveredBunsetsuKey = ref<string | null>(null);
const localHoveredBandKey = ref<string | null>(null);
let resizeObserver: ResizeObserver | null = null;
let resizeRafId: number | null = null;
let lastEmittedHeight = -1;
let rangeLeaveTimer: ReturnType<typeof setTimeout> | null = null;
let edgeLeaveTimer: ReturnType<typeof setTimeout> | null = null;
let lastEmittedRanges: CharRange[] | null = null;
let lastEmittedEdgeKey: string | null = null;

function emitResizedIfChanged() {
  const height = rootRef.value ? rootRef.value.getBoundingClientRect().height : 0;
  if (height > 0 && Math.abs(height - lastEmittedHeight) < 0.5) return;
  lastEmittedHeight = height;
  emit("resized");
}

const activeHoveredEdgeKey = computed(() => localHoveredEdgeKey.value ?? props.externalHoveredEdgeKey ?? null);

function overlaps(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

function isBunsetsuHovered(b: GlobalBunsetsu): boolean {
  if (localHoveredBunsetsuKey.value === b.globalKey) return true;
  if (!props.externalHoveredRanges?.length) return false;
  return props.externalHoveredRanges.some((r) => overlaps(r, b.globalRange));
}

const bunsetsuList = computed<GlobalBunsetsu[]>(() => {
  if (!props.sentence) return [];
  return props.sentence.bunsetsuGlobalKeys
    .map((key) => props.corpus.bunsetsuByKey.get(key))
    .filter((item): item is GlobalBunsetsu => Boolean(item))
    .sort((a, b) => a.globalRange[0] - b.globalRange[0]);
});

const bunsetsuIndexMap = computed(() => {
  const map = new Map<string, number>();
  bunsetsuList.value.forEach((b, idx) => map.set(b.globalKey, idx));
  return map;
});

const sentenceScopeTrays = computed(() => {
  if (!props.sentence || !bunsetsuList.value.length) return [];
  return buildSentenceScopeTrays({
    sentence: props.sentence,
    bunsetsu: bunsetsuList.value,
    clauses: props.corpus.clauses,
    phrases: props.corpus.phrases,
    modifications: props.corpus.modifications,
    caseRelations: props.corpus.caseRelations,
    constructions: props.corpus.constructions,
  });
});

function estimateTextWidth(text: string, fontSize: number): number {
  let w = 0;
  for (const ch of text) {
    w += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.58;
  }
  return Math.ceil(w);
}

function buildOrthogonalPath(x1: number, y1: number, x2: number, y2: number, railY: number): string {
  const dx = x2 - x1;
  const dir = dx >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(7, Math.abs(dx) / 2, y1 - railY - 2, y2 - railY - 2));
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

/** 分段主句下方绕行虚线（与正文叠加层几何规则一致）。 */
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

const layout = computed(() => {
  const items = bunsetsuList.value;
  const idxMap = bunsetsuIndexMap.value;
  const keys = new Set(items.map((b) => b.globalKey));

  const sentCase = props.corpus.caseRelations.filter(
    (cr) => keys.has(cr.argumentBunsetsuGlobalKey) && Boolean(cr.predicateBunsetsuGlobalKey && keys.has(cr.predicateBunsetsuGlobalKey)),
  );
  const sentMods = props.corpus.modifications.filter(
    (m) => keys.has(m.modifierGlobalKey) && keys.has(m.headGlobalKey),
  );
  const sentCoords = (props.corpus.coordinations ?? []).filter(
    (c) => keys.has(c.leftGlobalKey) && keys.has(c.rightGlobalKey),
  );
  const {
    edges: unifiedEdges,
    primaryEdgeBySrc,
    independentMarkers,
    independentByKey,
  } = buildUnifiedSyntaxEdges({
    bunsetsu: items,
    caseRelations: sentCase,
    modifications: sentMods,
    coordinations: sentCoords,
    bunsetsuByKey: props.corpus.bunsetsuByKey,
    quoteScopes: props.corpus.quoteScopes,
    logicalSentences: props.sentence ? [props.sentence] : undefined,
    constructions: props.corpus.constructions,
    clauseRelations: props.corpus.clauseRelations,
    relationExplanations: props.corpus.relationExplanations,
    suppressedRelations: props.corpus.suppressedRelations,
  });

  const gap = 7;
  const padX = 14;
  let x = padX;
  const nodes = items.map((b, index) => {
    const role = resolveBunsetsuVisualRole(
      b,
      primaryEdgeBySrc.get(b.globalKey),
      independentByKey.get(b.globalKey),
    );
    const posLabel = formatPosChinese(b.head_identity.ud_pos, b.head_identity.subkind);
    const surfaceW = estimateTextWidth(b.surface, 13);
    const titleW = estimateTextWidth(posLabel, 9);
    const width = Math.max(40, Math.min(180, Math.max(surfaceW, titleW) + 12));
    const node = {
      bunsetsu: b,
      index,
      x,
      width,
      centerX: x + width / 2,
      posLabel,
      accentColor: role.color,
      softBg: role.softBg,
      isRoot: role.isRoot,
    };
    x += width + gap;
    return node;
  });
  const totalWidth = Math.max(360, x - gap + padX);

  const rawEdges = unifiedEdges
    .map((e) => {
      const srcIdx = idxMap.get(e.srcKey);
      const tgtIdx = idxMap.get(e.tgtKey);
      if (srcIdx === undefined || tgtIdx === undefined || srcIdx === tgtIdx) return null;
      return { ...e, srcIdx, tgtIdx };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const portAnchors = assignArcEndpointAnchors(
    rawEdges.map((e) => ({
      key: e.key,
      srcNodeKey: String(e.srcIdx),
      tgtNodeKey: String(e.tgtIdx),
      srcCenterX: nodes[e.srcIdx].centerX,
      srcWidth: nodes[e.srcIdx].width,
      tgtCenterX: nodes[e.tgtIdx].centerX,
      tgtWidth: nodes[e.tgtIdx].width,
    })),
    { stepPx: 4.8, maxSpanPx: 14, maxWidthRatio: 0.34 },
  );

  const preparedEdges = rawEdges.map((edge) => {
    const anchor = portAnchors.get(edge.key);
    const x1 = anchor?.x1 ?? nodes[edge.srcIdx].centerX;
    const x2 = anchor?.x2 ?? nodes[edge.tgtIdx].centerX;
    const midX = (x1 + x2) / 2;
    const pillSpec = fitArcPillLabel({
      fullLabel: edge.label,
      roleShort: edge.roleShort,
      spanPx: Math.abs(x2 - x1),
      baseFontSize: 9,
    });
    return { ...edge, x1, x2, midX, pillSpec };
  });

  const preparedIndependents = independentMarkers
    .map((marker) => {
      const nodeIdx = idxMap.get(marker.bunsetsuKey);
      if (nodeIdx === undefined) return null;
      const pillSpec = fitArcPillLabel({
        fullLabel: marker.label,
        roleShort: marker.label,
        spanPx: Number.POSITIVE_INFINITY,
        baseFontSize: 9,
      });
      const centerX = nodes[nodeIdx].centerX;
      return { marker, nodeIdx, centerX, pillSpec };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const lanesByKey = layoutTopArcLanes([
    ...preparedEdges.map((edge) => ({
      key: edge.key,
      lineIndex: 0,
      x1: edge.x1,
      x2: edge.x2,
      pillW: edge.pillSpec.pillW,
    })),
    ...preparedIndependents.map(({ marker, centerX, pillSpec }) => ({
      key: marker.key,
      lineIndex: 0,
      x1: centerX - pillSpec.pillW / 2,
      x2: centerX + pillSpec.pillW / 2,
      pillW: pillSpec.pillW,
    })),
  ]);

  let maxLane = -1;
  const edgesWithLane = preparedEdges.map((edge) => {
    const lane = lanesByKey.get(edge.key) ?? 0;
    maxLane = Math.max(maxLane, lane);
    return {
      ...edge,
      lane,
      displayLabel: edge.pillSpec.label,
      pillW: edge.pillSpec.pillW,
      pillH: edge.pillSpec.pillH,
      pillFontSize: edge.pillSpec.fontSize,
    };
  });
  for (const { marker } of preparedIndependents) {
    maxLane = Math.max(maxLane, lanesByKey.get(marker.key) ?? 0);
  }

  const hasRoot = nodes.some((n) => n.isRoot);
  const LANE_STEP = 19;
  const arcAreaHeight = Math.max(38, (maxLane + 1) * LANE_STEP + (hasRoot ? 28 : 14));
  const nodeY = arcAreaHeight;
  const nodeHeight = 40;

  const edges = edgesWithLane.map((e) => {
    const railY = nodeY - 14 - e.lane * LANE_STEP;
    return {
      ...e,
      railY,
      path: buildOrthogonalPath(e.x1, nodeY, e.x2, nodeY, railY),
    };
  });

  const independents = preparedIndependents.map(({ marker, centerX, pillSpec }) => {
    const lane = lanesByKey.get(marker.key) ?? 0;
    const railY = nodeY - 14 - lane * LANE_STEP;
    return {
      ...marker,
      centerX,
      railY,
      pillW: pillSpec.pillW,
      pillH: pillSpec.pillH,
      pillFontSize: pillSpec.fontSize,
      displayLabel: pillSpec.label,
    };
  });

  const TRAY_H = 15;
  const TRAY_STEP = 18.5;
  const WRAP_TOP_PAD = 1.5;
  const WRAP_BOTTOM_PAD = 2.0;
  const BYPASS_DROP = 5.5;
  const scopeBaseY = nodeY + nodeHeight + 8;

  const traysByKey = new Map(sentenceScopeTrays.value.map((t) => [t.key, t]));
  const wrappedLanes = [...new Set(
    sentenceScopeTrays.value
      .filter((t) => Boolean(t.wrappedClauseKey || t.wrappedByPhraseKey))
      .map((t) => t.lane),
  )].sort((a, b) => a - b);

  let maxTrayBottom = nodeY + nodeHeight + 8;
  const scopeBands = sentenceScopeTrays.value
    .map((tray) => {
      const wrappedBefore = wrappedLanes.filter((l) => l < tray.lane).length;
      const isWrappedRow = wrappedLanes.includes(tray.lane);
      const y =
        scopeBaseY
        + tray.lane * TRAY_STEP
        + wrappedBefore * (WRAP_TOP_PAD + WRAP_BOTTOM_PAD)
        + (isWrappedRow ? WRAP_TOP_PAD : 0);

      const wrappedRole: "outer" | "inner" | undefined = tray.wrappedClauseKey
        ? "outer"
        : tray.wrappedByPhraseKey
          ? "inner"
          : undefined;
      const boxY = wrappedRole === "outer" ? y - 1.5 : wrappedRole === "inner" ? y + 0.5 : y;
      const boxH = wrappedRole === "outer" ? TRAY_H + 3 : wrappedRole === "inner" ? TRAY_H - 1 : TRAY_H;
      const boxRx = wrappedRole === "outer" ? 4.5 : wrappedRole === "inner" ? 3 : 3.5;

      const segments = tray.bunsetsuSpans.map(([startIdx, endIdx], sIdx) => {
        const rawX = nodes[startIdx].x;
        const rawRight = nodes[endIdx].x + nodes[endIdx].width;
        const segX = wrappedRole === "inner" ? rawX + 2 : rawX;
        const segRight = wrappedRole === "inner" ? Math.max(segX + 8, rawRight - 2) : rawRight;
        const segW = Math.max(10, segRight - segX);
        return { startIdx, endIdx, sIdx, x: segX, right: segRight, width: segW };
      });
      if (!segments.length) return null;

      const fullW = estimateTextWidth(tray.fullLabel, 9) + 10;
      const shortW = estimateTextWidth(tray.shortLabel, 9) + 6;
      let labelSegIdx = -1;
      let displayLabel = tray.shortLabel;
      let labelX = segments[0].x + segments[0].width / 2;
      let labelFontSize = 8.8;

      if (wrappedRole === "outer" && tray.wrappedClauseKey) {
        const innerTray = traysByKey.get(tray.wrappedClauseKey);
        const innerRanges = (innerTray?.bunsetsuSpans ?? []).map(([s, e]) => [
          nodes[s].x,
          nodes[e].x + nodes[e].width,
        ]);
        const inMin = innerRanges.length ? Math.min(...innerRanges.map((r) => r[0])) : Infinity;
        const inMax = innerRanges.length ? Math.max(...innerRanges.map((r) => r[1])) : -Infinity;
        let bestGap: { sIdx: number; width: number; midX: number } | null = null;
        for (const seg of segments) {
          const leftGapW = Number.isFinite(inMin) ? Math.max(0, Math.min(seg.right, inMin) - seg.x) : seg.width;
          const rightGapW = Number.isFinite(inMax) ? Math.max(0, seg.right - Math.max(seg.x, inMax)) : seg.width;
          const candW = rightGapW >= leftGapW ? rightGapW : leftGapW;
          const candMidX = !Number.isFinite(inMin)
            ? seg.x + seg.width / 2
            : rightGapW >= leftGapW
              ? (Math.max(seg.x, inMax) + seg.right) / 2
              : (seg.x + Math.min(seg.right, inMin)) / 2;
          if (!bestGap || candW > bestGap.width) {
            bestGap = { sIdx: seg.sIdx, width: candW, midX: candMidX };
          }
        }
        const minCharW = estimateTextWidth("名", 7.6) + 2;
        if (bestGap) {
          labelX = bestGap.midX;
          if (bestGap.width >= fullW) {
            labelSegIdx = bestGap.sIdx;
            displayLabel = tray.fullLabel;
            labelFontSize = 8.8;
          } else if (bestGap.width >= shortW) {
            labelSegIdx = bestGap.sIdx;
            displayLabel = tray.shortLabel;
            labelFontSize = 8.4;
          } else if (bestGap.width >= minCharW) {
            labelSegIdx = bestGap.sIdx;
            displayLabel = Array.from(tray.shortLabel)[0] ?? "名";
            labelFontSize = 7.6;
          }
        }
      } else {
        const widestSeg = [...segments].sort((a, b) => b.width - a.width)[0];
        labelSegIdx = widestSeg && widestSeg.width >= shortW ? widestSeg.sIdx : -1;
        displayLabel = widestSeg && widestSeg.width >= fullW ? tray.fullLabel : tray.shortLabel;
        if (widestSeg) labelX = widestSeg.x + widestSeg.width / 2;
      }

      const bridges: string[] = [];
      let hasBypass = false;
      for (let k = 1; k < segments.length; k += 1) {
        const prev = segments[k - 1];
        const cur = segments[k];
        const useBypass = tray.isMain && Boolean(tray.gapHasEmbeddedClause[k - 1]);
        if (useBypass) {
          hasBypass = true;
          bridges.push(buildBottomBypassPath(prev.right, prev.width, cur.x, cur.width, boxY + boxH, BYPASS_DROP));
        } else {
          const midY = boxY + boxH / 2;
          bridges.push(`M ${prev.right.toFixed(1)},${midY.toFixed(1)} L ${cur.x.toFixed(1)},${midY.toFixed(1)}`);
        }
      }

      maxTrayBottom = Math.max(maxTrayBottom, boxY + boxH + (hasBypass ? BYPASS_DROP + 4 : 2));
      return {
        tray,
        y: boxY,
        height: boxH,
        rx: boxRx,
        wrappedRole,
        segments,
        labelSegIdx,
        labelX,
        labelY: boxY + boxH / 2 + 3.1,
        labelFontSize,
        displayLabel,
        bridges,
      };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item))
    .sort((a, b) => (a.wrappedRole === "outer" ? 0 : 1) - (b.wrappedRole === "outer" ? 0 : 1));

  const totalHeight = Math.ceil(maxTrayBottom + 8);

  return {
    nodes,
    edges,
    independents,
    totalWidth,
    totalHeight,
    nodeY,
    nodeHeight,
    scopeBands,
  };
});

const orderedEdges = computed(() => {
  const edges = layout.value.edges;
  const key = activeHoveredEdgeKey.value;
  if (!key) return edges;
  const rest: typeof edges = [];
  let hovered: (typeof edges)[number] | null = null;
  for (const edge of edges) {
    if (edge.key === key) hovered = edge;
    else rest.push(edge);
  }
  return hovered ? [...rest, hovered] : edges;
});

function cancelRangeLeaveTimer() {
  if (rangeLeaveTimer !== null) {
    clearTimeout(rangeLeaveTimer);
    rangeLeaveTimer = null;
  }
}

function cancelEdgeLeaveTimer() {
  if (edgeLeaveTimer !== null) {
    clearTimeout(edgeLeaveTimer);
    edgeLeaveTimer = null;
  }
}

function clearRangeHoverNow() {
  cancelRangeLeaveTimer();
  const hadLocal = Boolean(localHoveredBunsetsuKey.value || localHoveredBandKey.value);
  localHoveredBunsetsuKey.value = null;
  localHoveredBandKey.value = null;
  if (
    hadLocal
    && lastEmittedRanges
    && (props.externalHoveredRanges === undefined || props.externalHoveredRanges === lastEmittedRanges)
  ) {
    lastEmittedRanges = null;
    emit("hoverRanges", null);
    return;
  }
  lastEmittedRanges = null;
}

function clearEdgeHoverNow() {
  cancelEdgeLeaveTimer();
  const hadLocal = Boolean(localHoveredEdgeKey.value);
  localHoveredEdgeKey.value = null;
  if (
    hadLocal
    && (props.externalHoveredEdgeKey === undefined || props.externalHoveredEdgeKey === lastEmittedEdgeKey)
  ) {
    lastEmittedEdgeKey = null;
    emit("hoverEdge", null);
    return;
  }
  lastEmittedEdgeKey = null;
}

function clearAllDiagramHoversNow() {
  clearEdgeHoverNow();
  clearRangeHoverNow();
}

function scheduleRangeHoverClear() {
  cancelRangeLeaveTimer();
  if (!localHoveredBunsetsuKey.value && !localHoveredBandKey.value) return;
  rangeLeaveTimer = setTimeout(() => {
    rangeLeaveTimer = null;
    clearRangeHoverNow();
  }, HOVER_RELEASE_DELAY_MS);
}

function handleEdgeHover(edgeKey: string | null) {
  if (!edgeKey) {
    cancelEdgeLeaveTimer();
    if (!localHoveredEdgeKey.value) return;
    edgeLeaveTimer = setTimeout(() => {
      edgeLeaveTimer = null;
      clearEdgeHoverNow();
    }, HOVER_RELEASE_DELAY_MS);
    return;
  }
  cancelEdgeLeaveTimer();
  clearRangeHoverNow();
  localHoveredEdgeKey.value = edgeKey;
  lastEmittedEdgeKey = edgeKey;
  emit("hoverEdge", edgeKey);
}

function handleNodeHover(b: GlobalBunsetsu | null) {
  if (!b) {
    scheduleRangeHoverClear();
    return;
  }
  cancelRangeLeaveTimer();
  clearEdgeHoverNow();
  localHoveredBunsetsuKey.value = b.globalKey;
  localHoveredBandKey.value = null;
  const ranges: CharRange[] = [b.globalRange];
  lastEmittedRanges = ranges;
  emit("hoverRanges", ranges);
}

function handleBandHover(bandKey: string | null, ranges: CharRange[] | null) {
  if (!bandKey || !ranges) {
    scheduleRangeHoverClear();
    return;
  }
  cancelRangeLeaveTimer();
  clearEdgeHoverNow();
  localHoveredBandKey.value = bandKey;
  localHoveredBunsetsuKey.value = null;
  lastEmittedRanges = ranges;
  emit("hoverRanges", ranges);
}

/** 将激活文节水平滚动至画布可视区域内。 */
function ensureActiveNodeVisible(behavior: ScrollBehavior = "smooth") {
  const canvas = canvasRef.value;
  const activeKey = props.activeBunsetsuKey;
  if (!canvas || !activeKey) return;
  if (canvas.scrollWidth <= canvas.clientWidth + 2) return;
  const node = layout.value.nodes.find((n) => n.bunsetsu.globalKey === activeKey);
  if (!node) return;
  const nodeLeft = node.x;
  const nodeRight = node.x + node.width;
  const viewLeft = canvas.scrollLeft;
  const viewRight = viewLeft + canvas.clientWidth;
  if (nodeLeft >= viewLeft + 20 && nodeRight <= viewRight - 20) return;
  const targetLeft = Math.max(0, node.centerX - canvas.clientWidth / 2);
  canvas.scrollTo({ left: targetLeft, behavior });
}

watch(
  () => [props.show, props.sentence?.globalKey],
  () => {
    clearAllDiagramHoversNow();
  },
);

watch(
  () => [props.show, props.sentence?.globalKey, props.activeBunsetsuKey],
  () => {
    void nextTick(() => {
      ensureActiveNodeVisible("smooth");
    });
  },
  { flush: "post" },
);

watch(
  () => layout.value.totalHeight,
  () => {
    void nextTick(() => emitResizedIfChanged());
  },
  { flush: "post" },
);

onMounted(() => {
  if (rootRef.value) {
    lastEmittedHeight = rootRef.value.getBoundingClientRect().height;
    resizeObserver = new ResizeObserver(() => {
      if (resizeRafId !== null) return;
      resizeRafId = requestAnimationFrame(() => {
        resizeRafId = null;
        emitResizedIfChanged();
      });
    });
    resizeObserver.observe(rootRef.value);
  }
  void nextTick(() => {
    ensureActiveNodeVisible("auto");
    emitResizedIfChanged();
  });
});

onBeforeUnmount(() => {
  if (resizeRafId !== null) {
    cancelAnimationFrame(resizeRafId);
    resizeRafId = null;
  }
  resizeObserver?.disconnect();
  clearAllDiagramHoversNow();
});
</script>

<template>
  <section
    v-if="show && sentence"
    ref="rootRef"
    class="syntax-diagram"
    data-syntax-diagram="true"
    role="region"
    aria-label="语法结构图"
    @pointerdown.stop
    @click.stop
  >
    <header class="syntax-diagram__header">
      <div class="syntax-diagram__title">
        <strong>语法结构图</strong>
        <span class="syntax-diagram__meta">
          {{ bunsetsuList.length }} 文节 · {{ sentenceScopeTrays.length }} 范围
        </span>
        <span v-if="sentence.reconstructed" class="syntax-diagram__badge">
          {{ sentence.diagnostics.map((d) => DIAGNOSTIC_LABELS[d] ?? d).join(" / ") || "跨界重整" }}
        </span>
      </div>
      <div class="syntax-diagram__controls">
        <button
          type="button"
          class="syntax-diagram__close"
          title="关闭语法结构图 (Esc)"
          aria-label="关闭语法结构图"
          @click="emit('close')"
        >
          <X :size="14" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div ref="canvasRef" class="syntax-diagram__canvas" @mouseleave="clearAllDiagramHoversNow">
      <svg
        class="syntax-diagram__svg"
        :width="layout.totalWidth"
        :height="layout.totalHeight"
        :viewBox="`0 0 ${layout.totalWidth} ${layout.totalHeight}`"
      >
        <!-- 句根柔和红色胶囊顶标 -->
        <g v-for="node in layout.nodes.filter((n) => n.isRoot)" :key="`root:${node.bunsetsu.globalKey}`">
          <line
            :x1="node.centerX"
            :y1="21"
            :x2="node.centerX"
            :y2="layout.nodeY"
            :stroke="ROOT_ROLE_META.color"
            stroke-width="1.35"
            stroke-dasharray="3.5 2.5"
          />
          <polyline
            :points="`${node.centerX - 3},27 ${node.centerX},21 ${node.centerX + 3},27`"
            fill="none"
            :stroke="ROOT_ROLE_META.color"
            stroke-width="1.45"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="node.centerX - 17"
            y="4"
            width="34"
            height="16"
            rx="8"
            :fill="ROOT_ROLE_META.color"
          />
          <text
            :x="node.centerX"
            y="15"
            text-anchor="middle"
            fill="#ffffff"
            font-size="9"
            font-weight="700"
          >句根</text>
        </g>

        <!-- 正交圆角统一句法弧线 -->
        <g
          v-for="edge in orderedEdges"
          :key="edge.key"
          class="syntax-diag-edge"
          :class="{
            'syntax-diag-edge--active': activeHoveredEdgeKey === edge.key,
            'syntax-diag-edge--dim': activeHoveredEdgeKey && activeHoveredEdgeKey !== edge.key,
          }"
          @mouseenter="handleEdgeHover(edge.key)"
          @mouseleave="handleEdgeHover(null)"
          @click.stop="emit('focusRange', edge.targetRange)"
        >
          <title>{{ edge.tooltip }}</title>
          <path
            :d="edge.path"
            fill="none"
            :stroke="edge.color"
            :stroke-width="activeHoveredEdgeKey === edge.key ? 2 : 1.4"
            :stroke-dasharray="edge.dashed ? '4 2.5' : undefined"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <circle :cx="edge.x1" :cy="layout.nodeY" r="2" :fill="edge.color" />
          <polyline
            :points="`${edge.x2 - 3.2},${layout.nodeY - 5.2} ${edge.x2},${layout.nodeY} ${edge.x2 + 3.2},${layout.nodeY - 5.2}`"
            fill="none"
            :stroke="edge.color"
            :stroke-width="activeHoveredEdgeKey === edge.key ? 1.9 : 1.4"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="edge.midX - edge.pillW / 2"
            :y="edge.railY - edge.pillH / 2"
            :width="edge.pillW"
            :height="edge.pillH"
            rx="4"
            fill="#ffffff"
            :stroke="edge.color"
            :stroke-width="activeHoveredEdgeKey === edge.key ? 1.5 : 1"
          />
          <text
            :x="edge.midX"
            :y="edge.railY + edge.pillFontSize * 0.35"
            text-anchor="middle"
            :fill="edge.color"
            :font-size="edge.pillFontSize"
            font-weight="600"
          >{{ edge.displayLabel }}</text>
        </g>

        <!-- 独立语插入标注（仅标签与指向自身的插入箭头，无其他语素连线） -->
        <g
          v-for="ind in layout.independents"
          :key="ind.key"
          class="syntax-diag-ind"
          @click.stop="emit('focusRange', ind.anchorRange)"
        >
          <title>{{ ind.tooltip }}</title>
          <line
            :x1="ind.centerX"
            :y1="ind.railY + ind.pillH / 2"
            :x2="ind.centerX"
            :y2="layout.nodeY"
            :stroke="ind.color"
            stroke-width="1.35"
            stroke-dasharray="3 2"
            stroke-linecap="round"
          />
          <polyline
            :points="`${ind.centerX - 3.2},${layout.nodeY - 5.2} ${ind.centerX},${layout.nodeY} ${ind.centerX + 3.2},${layout.nodeY - 5.2}`"
            fill="none"
            :stroke="ind.color"
            stroke-width="1.4"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="ind.centerX - ind.pillW / 2"
            :y="ind.railY - ind.pillH / 2"
            :width="ind.pillW"
            :height="ind.pillH"
            rx="4"
            fill="#ffffff"
            :stroke="ind.color"
            stroke-width="1"
          />
          <text
            :x="ind.centerX"
            :y="ind.railY + ind.pillFontSize * 0.35"
            text-anchor="middle"
            :fill="ind.color"
            :font-size="ind.pillFontSize"
            font-weight="600"
          >{{ ind.displayLabel }}</text>
        </g>

        <!-- 中层：紧凑文节卡片 -->
        <g
          v-for="node in layout.nodes"
          :key="node.bunsetsu.globalKey"
          class="syntax-diag-node"
          @mouseenter="handleNodeHover(node.bunsetsu)"
          @mouseleave="handleNodeHover(null)"
          @click.stop="emit('focusRange', node.bunsetsu.globalHeadRange)"
        >
          <rect
            :x="node.x"
            :y="layout.nodeY"
            :width="node.width"
            :height="layout.nodeHeight"
            rx="6"
            :fill="node.bunsetsu.globalKey === activeBunsetsuKey || isBunsetsuHovered(node.bunsetsu) ? node.softBg : '#ffffff'"
            :stroke="node.bunsetsu.globalKey === activeBunsetsuKey ? node.accentColor : isBunsetsuHovered(node.bunsetsu) ? node.accentColor : '#dcd6cd'"
            :stroke-width="node.bunsetsu.globalKey === activeBunsetsuKey ? 1.7 : isBunsetsuHovered(node.bunsetsu) ? 1.35 : 1"
          />
          <rect
            :x="node.x + 1"
            :y="layout.nodeY + 0.5"
            :width="node.width - 2"
            height="3"
            rx="1.5"
            :fill="node.accentColor"
          />
          <text
            :x="node.centerX"
            :y="layout.nodeY + 14.5"
            text-anchor="middle"
            fill="#64748b"
            font-size="8.8"
            font-weight="600"
          >{{ node.posLabel }}</text>
          <text
            :x="node.centerX"
            :y="layout.nodeY + 32.5"
            text-anchor="middle"
            fill="#1c2438"
            font-size="13"
            font-weight="600"
            class="syntax-diag-ja"
          >
            <title v-if="node.bunsetsu.headBaseSurface !== node.bunsetsu.headSurface">原型：{{ node.bunsetsu.headBaseSurface }}</title>
            {{ node.bunsetsu.headSurface }}<tspan v-if="node.bunsetsu.attachmentSurface" fill="#b45309" font-weight="500">{{ node.bunsetsu.attachmentSurface }}</tspan>
          </text>
        </g>

        <!-- 下层：统一范围托盘 -->
        <g
          v-for="band in layout.scopeBands"
          :key="band.tray.key"
          class="syntax-diag-band"
          @mouseenter="handleBandHover(band.tray.key, band.tray.charRanges)"
          @mouseleave="handleBandHover(null, null)"
          @click.stop="emit('focusRange', band.tray.charRanges[0])"
        >
          <title>{{ band.tray.tooltip }}</title>
          <path
            v-for="(d, bIdx) in band.bridges"
            :key="`br:${bIdx}`"
            :d="d"
            fill="none"
            :stroke="band.tray.color"
            stroke-dasharray="3.5 2.5"
            stroke-width="1.25"
            stroke-opacity="0.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <template v-for="seg in band.segments" :key="seg.sIdx">
            <rect
              :x="seg.x"
              :y="band.y"
              :width="seg.width"
              :height="band.height"
              :rx="band.rx"
              :fill="band.tray.softBg"
              :stroke="band.tray.border"
              :stroke-dasharray="band.tray.dashed ? '3 2' : undefined"
              :stroke-width="localHoveredBandKey === band.tray.key ? 1.4 : 0.95"
            />
            <text
              v-if="seg.sIdx === band.labelSegIdx"
              :x="band.labelX"
              :y="band.labelY"
              text-anchor="middle"
              :fill="band.tray.color"
              :font-size="band.labelFontSize"
              font-weight="600"
            >{{ band.displayLabel }}</text>
          </template>
        </g>
      </svg>
    </div>
  </section>
</template>

<style scoped>
.syntax-diagram {
  box-sizing: border-box;
  width: 100%;
  max-width: 100%;
  margin: 8px 0 18px;
  border: 1px solid #dfd9cf;
  border-radius: 10px;
  background: #faf9f6;
  box-shadow: 0 2px 10px rgba(28, 36, 56, 0.05);
  overflow: hidden;
  font-family: var(--font-ui);
  transform-origin: top center;
  animation: syntax-diagram-enter 180ms cubic-bezier(0.2, 0, 0, 1);
}

@keyframes syntax-diagram-enter {
  from {
    opacity: 0;
    transform: translateY(-6px) scale(0.992);
  }
  to {
    opacity: 1;
    transform: translateY(0) scale(1);
  }
}

.syntax-diagram__header {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 10px;
  min-height: 36px;
  padding: 6px 12px;
  background: #ffffff;
  border-bottom: 1px solid #ebe6de;
}

.syntax-diagram__title {
  display: flex;
  flex: 1 1 auto;
  min-width: 0;
  flex-wrap: nowrap;
  align-items: center;
  gap: 8px;
  overflow: hidden;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-primary);
}

.syntax-diagram__meta {
  color: var(--text-muted);
  font-size: 11px;
}

.syntax-diagram__badge {
  padding: 1px 6px;
  border-radius: 999px;
  background: rgba(217, 119, 6, 0.12);
  color: #b45309;
  font-size: 10.5px;
  font-weight: 600;
}

.syntax-diagram__controls {
  display: flex;
  align-items: center;
  gap: 6px;
}

.syntax-diagram__close {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
}

.syntax-diagram__close:hover {
  color: var(--text-primary);
  border-color: var(--accent-color);
}

.syntax-diagram__canvas {
  display: flex;
  justify-content: safe center;
  overflow-x: auto;
  overflow-y: hidden;
  padding: 8px 10px 10px;
  background: #faf9f6;
  scrollbar-width: thin;
}

.syntax-diagram__svg {
  flex: 0 0 auto;
  display: block;
}

.syntax-diag-node,
.syntax-diag-band,
.syntax-diag-edge {
  cursor: pointer;
}

.syntax-diag-edge {
  transition: opacity 120ms ease;
}

.syntax-diag-edge--dim {
  opacity: 0.24;
}

.syntax-diag-ja {
  font-family: var(--font-ja);
}

@media (prefers-reduced-motion: reduce) {
  .syntax-diagram {
    animation: none;
  }
  .syntax-diag-edge {
    transition: none;
  }
}
</style>
