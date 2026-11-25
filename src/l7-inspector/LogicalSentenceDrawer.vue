<script setup lang="ts">
import { computed, ref } from "vue";
import { X } from "@lucide/vue";
import {
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
  distributeCenteredOffsets,
  resolveBunsetsuVisualRole,
  type CharRange,
  type GlobalBunsetsu,
  type GlobalLogicalSentence,
  type L7CorpusIndex,
} from "./l7Model";
import { DIAGNOSTIC_LABELS, ROOT_ROLE_META, formatPosChinese } from "./l7Taxonomy";

const props = defineProps<{
  show: boolean;
  corpus: L7CorpusIndex;
  sentence: GlobalLogicalSentence | null;
  activeBunsetsuKey: string | null;
  variant?: "inline" | "drawer";
}>();

const emit = defineEmits<{
  close: [];
  focusRange: [range: CharRange];
}>();

const hoveredEdgeKey = ref<string | null>(null);

const orderedEdges = computed(() => {
  const edges = layout.value.edges;
  if (!hoveredEdgeKey.value) return edges;
  const rest: typeof edges = [];
  let hovered: (typeof edges)[number] | null = null;
  for (const edge of edges) {
    if (edge.key === hoveredEdgeKey.value) hovered = edge;
    else rest.push(edge);
  }
  return hovered ? [...rest, hovered] : edges;
});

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
  });
});

function estimateTextWidth(text: string, fontSize: number): number {
  let w = 0;
  for (const ch of text) {
    w += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.58;
  }
  return Math.ceil(w);
}

function estimatePillWidth(text: string, fontSize = 9): number {
  return Math.max(24, estimateTextWidth(text, fontSize) + 10);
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

  // 与句中叠加层共用统一关系边与主视觉角色
  const sentCase = props.corpus.caseRelations.filter(
    (cr) => keys.has(cr.argumentBunsetsuGlobalKey) && Boolean(cr.predicateBunsetsuGlobalKey && keys.has(cr.predicateBunsetsuGlobalKey)),
  );
  const sentMods = props.corpus.modifications.filter(
    (m) => keys.has(m.modifierGlobalKey) && keys.has(m.headGlobalKey),
  );
  const { edges: unifiedEdges, primaryEdgeBySrc } = buildUnifiedSyntaxEdges({
    bunsetsu: items,
    caseRelations: sentCase,
    modifications: sentMods,
    bunsetsuByKey: props.corpus.bunsetsuByKey,
  });

  const gap = 7;
  const padX = 12;
  let x = padX;
  const nodes = items.map((b, index) => {
    const role = resolveBunsetsuVisualRole(b, primaryEdgeBySrc.get(b.globalKey));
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

  // 同目标入边在卡片中央窄带内紧凑错开
  const incomingMap = new Map<number, typeof rawEdges>();
  for (const e of rawEdges) {
    const arr = incomingMap.get(e.tgtIdx) ?? [];
    arr.push(e);
    incomingMap.set(e.tgtIdx, arr);
  }
  const targetXMap = new Map<string, number>();
  for (const [tgtIdx, list] of incomingMap.entries()) {
    const node = nodes[tgtIdx];
    list.sort((a, b) => b.srcIdx - a.srcIdx);
    const xs = distributeCenteredOffsets(node.centerX, node.width, list.length, {
      stepPx: 4.8,
      maxSpanPx: 14,
      maxWidthRatio: 0.28,
    });
    list.forEach((e, i) => targetXMap.set(e.key, xs[i] ?? node.centerX));
  }

  rawEdges.sort((a, b) => Math.abs(a.tgtIdx - a.srcIdx) - Math.abs(b.tgtIdx - b.srcIdx));
  const placedLanes: { minX: number; maxX: number; lane: number }[] = [];
  let maxLane = -1;

  const edgesWithLane = rawEdges.map((edge) => {
    const x1 = nodes[edge.srcIdx].centerX;
    const x2 = targetXMap.get(edge.key) ?? nodes[edge.tgtIdx].centerX;
    const pillW = estimatePillWidth(edge.label, 9);
    const midX = (x1 + x2) / 2;
    const minX = Math.min(x1, x2, midX - pillW / 2) - 4;
    const maxX = Math.max(x1, x2, midX + pillW / 2) + 4;
    let lane = 0;
    while (placedLanes.some((p) => p.lane === lane && p.minX < maxX && minX < p.maxX)) {
      lane += 1;
    }
    placedLanes.push({ minX, maxX, lane });
    maxLane = Math.max(maxLane, lane);
    return { ...edge, x1, x2, midX, pillW, lane };
  });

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

  // 下方统一范围托盘（完全复用 buildSentenceScopeTrays，按真实嵌套层级排布）
  const TRAY_H = 15;
  const TRAY_STEP = 18.5;
  const BYPASS_DROP = 5.5;
  const scopeBaseY = nodeY + nodeHeight + 8;

  let maxTrayBottom = nodeY + nodeHeight + 8;
  const scopeBands = sentenceScopeTrays.value
    .map((tray) => {
      const y = scopeBaseY + tray.lane * TRAY_STEP;
      const segments = tray.bunsetsuSpans.map(([startIdx, endIdx], sIdx) => {
        const segX = nodes[startIdx].x;
        const segRight = nodes[endIdx].x + nodes[endIdx].width;
        const segW = Math.max(12, segRight - segX);
        return { startIdx, endIdx, sIdx, x: segX, right: segRight, width: segW };
      });
      if (!segments.length) return null;

      // 在最宽分段中展示纯中文标签（宽段优先完整名，窄段用短名）
      const fullW = estimateTextWidth(tray.fullLabel, 9) + 10;
      const shortW = estimateTextWidth(tray.shortLabel, 9) + 6;
      const widestSeg = [...segments].sort((a, b) => b.width - a.width)[0];
      const labelSegIdx = widestSeg && widestSeg.width >= shortW ? widestSeg.sIdx : -1;
      const displayLabel = widestSeg && widestSeg.width >= fullW ? tray.fullLabel : tray.shortLabel;

      const bridges: string[] = [];
      let hasBypass = false;
      for (let k = 1; k < segments.length; k += 1) {
        const prev = segments[k - 1];
        const cur = segments[k];
        const useBypass = tray.isMain && Boolean(tray.gapHasEmbeddedClause[k - 1]);
        if (useBypass) {
          hasBypass = true;
          bridges.push(buildBottomBypassPath(prev.right, prev.width, cur.x, cur.width, y + TRAY_H, BYPASS_DROP));
        } else {
          const midY = y + TRAY_H / 2;
          bridges.push(`M ${prev.right.toFixed(1)},${midY.toFixed(1)} L ${cur.x.toFixed(1)},${midY.toFixed(1)}`);
        }
      }

      maxTrayBottom = Math.max(maxTrayBottom, y + TRAY_H + (hasBypass ? BYPASS_DROP + 4 : 2));
      return {
        tray,
        y,
        height: TRAY_H,
        segments,
        labelSegIdx,
        displayLabel,
        bridges,
      };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const totalHeight = Math.ceil(maxTrayBottom + 8);

  return {
    nodes,
    edges,
    totalWidth,
    totalHeight,
    nodeY,
    nodeHeight,
    scopeBands,
  };
});
</script>

<template>
  <section
    v-if="show && sentence"
    class="l7-diagram"
    :class="variant === 'inline' ? 'l7-diagram--inline' : 'l7-diagram--drawer'"
    :role="variant === 'inline' ? 'region' : 'dialog'"
    aria-label="当前句结构图"
  >
    <header class="l7-diagram__header">
      <div class="l7-diagram__title">
        <strong>当前句结构图</strong>
        <span class="l7-diagram__meta">
          {{ bunsetsuList.length }} 文节 · {{ sentenceScopeTrays.length }} 范围
        </span>
        <span v-if="sentence.reconstructed" class="l7-diagram__badge">
          跨界重整：{{ sentence.diagnostics.map((d) => DIAGNOSTIC_LABELS[d] ?? d).join(" / ") }}
        </span>
      </div>
      <div class="l7-diagram__controls">
        <button type="button" class="l7-diagram__close" aria-label="收起当前句结构图" @click="emit('close')">
          <X :size="14" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div class="l7-diagram__canvas">
      <svg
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
          class="l7-diag-edge"
          :class="{
            'l7-diag-edge--active': hoveredEdgeKey === edge.key,
            'l7-diag-edge--dim': hoveredEdgeKey && hoveredEdgeKey !== edge.key,
          }"
          @mouseenter="hoveredEdgeKey = edge.key"
          @mouseleave="hoveredEdgeKey = null"
        >
          <title>{{ edge.tooltip }}</title>
          <path
            :d="edge.path"
            fill="none"
            :stroke="edge.color"
            :stroke-width="hoveredEdgeKey === edge.key ? 2 : 1.4"
            :stroke-dasharray="edge.dashed ? '4 2.5' : undefined"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <circle :cx="edge.x1" :cy="layout.nodeY" r="2" :fill="edge.color" />
          <polyline
            :points="`${edge.x2 - 3.2},${layout.nodeY - 5.2} ${edge.x2},${layout.nodeY} ${edge.x2 + 3.2},${layout.nodeY - 5.2}`"
            fill="none"
            :stroke="edge.color"
            :stroke-width="hoveredEdgeKey === edge.key ? 1.9 : 1.4"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="edge.midX - edge.pillW / 2"
            :y="edge.railY - 7.25"
            :width="edge.pillW"
            height="14.5"
            rx="4"
            fill="#ffffff"
            :stroke="edge.color"
            :stroke-width="hoveredEdgeKey === edge.key ? 1.5 : 1"
          />
          <text
            :x="edge.midX"
            :y="edge.railY + 3.1"
            text-anchor="middle"
            :fill="edge.color"
            font-size="9"
            font-weight="600"
          >{{ edge.label }}</text>
        </g>

        <!-- 中层：紧凑文节卡片（顶部色条 + 中文词性标题在上 + 日文内容在下） -->
        <g
          v-for="node in layout.nodes"
          :key="node.bunsetsu.globalKey"
          class="l7-diag-node"
          @click.stop="emit('focusRange', node.bunsetsu.globalRange)"
        >
          <rect
            :x="node.x"
            :y="layout.nodeY"
            :width="node.width"
            :height="layout.nodeHeight"
            rx="6"
            :fill="node.bunsetsu.globalKey === activeBunsetsuKey ? node.softBg : '#ffffff'"
            :stroke="node.bunsetsu.globalKey === activeBunsetsuKey ? node.accentColor : '#dcd6cd'"
            :stroke-width="node.bunsetsu.globalKey === activeBunsetsuKey ? 1.6 : 1"
          />
          <!-- 顶部 3px 关系色条（与句中主辞配色严格一致） -->
          <rect
            :x="node.x + 1"
            :y="layout.nodeY + 0.5"
            :width="node.width - 2"
            height="3"
            rx="1.5"
            :fill="node.accentColor"
          />
          <!-- 第 1 行（标题）：中文词性 -->
          <text
            :x="node.centerX"
            :y="layout.nodeY + 14.5"
            text-anchor="middle"
            fill="#64748b"
            font-size="8.8"
            font-weight="600"
          >{{ node.posLabel }}</text>
          <!-- 第 2 行（内容）：主辞 + 附属成分 -->
          <text
            :x="node.centerX"
            :y="layout.nodeY + 32.5"
            text-anchor="middle"
            fill="#1c2438"
            font-size="13"
            font-weight="600"
            class="l7-diag-ja"
          >
            <title v-if="node.bunsetsu.headBaseSurface !== node.bunsetsu.headSurface">原型：{{ node.bunsetsu.headBaseSurface }}</title>
            {{ node.bunsetsu.headSurface }}<tspan v-if="node.bunsetsu.attachmentSurface" fill="#b45309" font-weight="500">{{ node.bunsetsu.attachmentSurface }}</tspan>
          </text>
        </g>

        <!-- 下层：统一范围托盘（词组、从句、主句按真实嵌套关系排布 + 分段主句下方绕行虚线） -->
        <g
          v-for="band in layout.scopeBands"
          :key="band.tray.key"
          class="l7-diag-band"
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
              rx="3.5"
              :fill="band.tray.softBg"
              :stroke="band.tray.border"
              :stroke-dasharray="band.tray.dashed ? '3 2' : undefined"
              stroke-width="0.95"
            />
            <text
              v-if="seg.sIdx === band.labelSegIdx"
              :x="seg.x + seg.width / 2"
              :y="band.y + 10.8"
              text-anchor="middle"
              :fill="band.tray.color"
              font-size="9"
              font-weight="600"
            >{{ band.displayLabel }}</text>
          </template>
        </g>
      </svg>
    </div>
  </section>
</template>

<style scoped>
.l7-diagram--inline {
  margin: 6px 0 20px;
  border: 1px solid #dfd9cf;
  border-radius: 10px;
  background: #faf9f6;
  box-shadow: 0 2px 8px rgba(28, 36, 56, 0.045);
  overflow: hidden;
  font-family: var(--font-ui);
}
.l7-diagram--drawer {
  position: fixed;
  left: 16px;
  right: 16px;
  bottom: 14px;
  z-index: 60;
  max-height: 46vh;
  display: flex;
  flex-direction: column;
  border: 1px solid #d7d1c7;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.98);
  box-shadow: 0 12px 32px rgba(28, 36, 56, 0.16);
  backdrop-filter: blur(12px);
  font-family: var(--font-ui);
}
.l7-diagram__header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 10px;
  padding: 6px 10px;
  background: #ffffff;
  border-bottom: 1px solid #ebe6de;
}
.l7-diagram__title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 12px;
}
.l7-diagram__meta {
  color: var(--text-muted);
  font-size: 11px;
}
.l7-diagram__badge {
  padding: 1px 6px;
  border-radius: 999px;
  background: rgba(217, 119, 6, 0.12);
  color: #b45309;
  font-size: 10.5px;
  font-weight: 600;
}
.l7-diagram__controls {
  display: flex;
  align-items: center;
  gap: 6px;
}
.l7-diagram__close {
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
.l7-diagram__close:hover {
  color: var(--text-primary);
  border-color: var(--accent-color);
}
.l7-diagram__canvas {
  overflow-x: auto;
  overflow-y: auto;
  padding: 6px 8px 8px;
  background: #faf9f6;
}
.l7-diag-node,
.l7-diag-band,
.l7-diag-edge {
  cursor: pointer;
}
.l7-diag-edge {
  transition: opacity 120ms ease;
}
.l7-diag-edge--dim {
  opacity: 0.24;
}
.l7-diag-ja {
  font-family: var(--font-ja);
}
</style>
