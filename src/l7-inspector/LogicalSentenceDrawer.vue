<script setup lang="ts">
import { computed, ref } from "vue";
import { X } from "@lucide/vue";
import {
  distributeCenteredOffsets,
  type CharRange,
  type GlobalBunsetsu,
  type GlobalLogicalSentence,
  type L7CorpusIndex,
} from "./l7Model";
import {
  BUNSETSU_DEP_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  DIAGNOSTIC_LABELS,
  MODIFICATION_META,
  PHRASE_KIND_META,
  QUOTE_SCOPE_META,
  SUBKIND_LABELS,
  UD_POS_META,
} from "./l7Taxonomy";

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

const edgeMode = ref<"semantic" | "case" | "mod" | "bunsetsu">("semantic");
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

const sentenceClauses = computed(() => {
  if (!props.sentence) return [];
  return props.corpus.clauses.filter(
    (c) => c.logicalSentenceGlobalKey === props.sentence!.globalKey,
  );
});

const sentencePhrases = computed(() => {
  const keys = new Set(props.sentence?.bunsetsuGlobalKeys ?? []);
  return props.corpus.phrases.filter(
    (ph) => keys.has(ph.headGlobalKey) && ph.memberGlobalKeys.length > 1,
  );
});

const sentenceScopes = computed(() => {
  if (!props.sentence) return [];
  const [s, e] = props.sentence.globalRange;
  return props.corpus.quoteScopes.filter(
    (q) => q.globalRange[0] < e && s < q.globalRange[1],
  );
});

function estimateWidth(text: string, fontSize = 10): number {
  let w = 14;
  for (const ch of text) w += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.62;
  return Math.max(30, Math.ceil(w));
}

function buildOrthogonalPath(x1: number, y1: number, x2: number, y2: number, railY: number): string {
  const dx = x2 - x1;
  const dir = dx >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(8, Math.abs(dx) / 2, y1 - railY - 2, y2 - railY - 2));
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

const layout = computed(() => {
  const items = bunsetsuList.value;
  const idxMap = bunsetsuIndexMap.value;
  const keys = new Set(items.map((b) => b.globalKey));

  // 为每个文节解析其在当前句中的核心角色（用于顶部色条与角色徽标）
  const caseByArg = new Map(
    props.corpus.caseRelations
      .filter((cr) => keys.has(cr.argumentBunsetsuGlobalKey))
      .map((cr) => [cr.argumentBunsetsuGlobalKey, cr]),
  );
  const modBySrc = new Map(
    props.corpus.modifications
      .filter((m) => keys.has(m.modifierGlobalKey))
      .map((m) => [m.modifierGlobalKey, m]),
  );

  const gap = 12;
  const padX = 20;
  let x = padX;
  const nodes = items.map((b, index) => {
    const surfaceLen = Array.from(b.surface).length;
    const width = Math.max(82, Math.min(200, surfaceLen * 15 + 26));
    const cr = caseByArg.get(b.globalKey);
    const mod = modBySrc.get(b.globalKey);
    let roleLabel = "";
    let accentColor = UD_POS_META[b.head_identity.ud_pos].color;
    if (b.dep_label === "ROOT") {
      roleLabel = "句根谓语";
      accentColor = "#dc2626";
    } else if (b.is_predicate) {
      roleLabel = "谓语";
      accentColor = "#0f766e";
    } else if (cr) {
      roleLabel = CASE_ROLE_META[cr.role].short;
      accentColor = CASE_ROLE_META[cr.role].color;
    } else if (mod) {
      roleLabel = MODIFICATION_META[mod.method].short;
      accentColor = MODIFICATION_META[mod.method].color;
    }
    const subLabel = b.head_identity.subkind
      ? `${b.head_identity.ud_pos} · ${SUBKIND_LABELS[b.head_identity.subkind] ?? b.head_identity.subkind}`
      : `${b.head_identity.ud_pos} · ${UD_POS_META[b.head_identity.ud_pos].label}`;
    const node = {
      bunsetsu: b,
      index,
      x,
      width,
      centerX: x + width / 2,
      roleLabel,
      accentColor,
      subLabel,
      isRoot: b.dep_label === "ROOT",
    };
    x += width + gap;
    return node;
  });
  const totalWidth = Math.max(520, x + padX);

  type RawEdge = {
    key: string;
    srcIdx: number;
    tgtIdx: number;
    label: string;
    color: string;
    dashed: boolean;
    tooltip: string;
  };
  const rawEdges: RawEdge[] = [];
  const seenPairs = new Set<string>();

  if (edgeMode.value === "semantic" || edgeMode.value === "case") {
    for (const cr of props.corpus.caseRelations) {
      if (!cr.predicateBunsetsuGlobalKey) continue;
      if (!keys.has(cr.argumentBunsetsuGlobalKey) || !keys.has(cr.predicateBunsetsuGlobalKey)) continue;
      const srcIdx = idxMap.get(cr.argumentBunsetsuGlobalKey);
      const tgtIdx = idxMap.get(cr.predicateBunsetsuGlobalKey);
      if (srcIdx === undefined || tgtIdx === undefined || srcIdx === tgtIdx) continue;
      const meta = CASE_ROLE_META[cr.role];
      rawEdges.push({
        key: `cr:${cr.globalKey}`,
        srcIdx,
        tgtIdx,
        label: `${meta.short}${cr.marker_surface ? ` ${cr.marker_surface}` : ""}`,
        color: meta.color,
        dashed: cr.marker_kind === "compound_case",
        tooltip: `${cr.fullArgumentSurface} [${cr.marker_surface || "零标记"}] → ${cr.predicateSurface}（${meta.label}）`,
      });
      seenPairs.add(`${srcIdx}->${tgtIdx}`);
    }
  }
  if (edgeMode.value === "semantic" || edgeMode.value === "mod") {
    for (const m of props.corpus.modifications) {
      if (!keys.has(m.modifierGlobalKey) || !keys.has(m.headGlobalKey)) continue;
      const srcIdx = idxMap.get(m.modifierGlobalKey);
      const tgtIdx = idxMap.get(m.headGlobalKey);
      if (srcIdx === undefined || tgtIdx === undefined || srcIdx === tgtIdx) continue;
      if (seenPairs.has(`${srcIdx}->${tgtIdx}`)) continue;
      const meta = MODIFICATION_META[m.method];
      rawEdges.push({
        key: `mod:${m.globalKey}`,
        srcIdx,
        tgtIdx,
        label: `${meta.short}${m.marker_surface ? ` ${m.marker_surface}` : ""}`,
        color: meta.color,
        dashed: true,
        tooltip: `${m.fullModifierSurface} → ${m.headSurface}（${meta.label}）`,
      });
      seenPairs.add(`${srcIdx}->${tgtIdx}`);
    }
  }
  if (edgeMode.value === "bunsetsu") {
    for (const b of items) {
      if (!b.targetGlobalKey || !b.dep_label || b.dep_label === "ROOT") continue;
      const srcIdx = idxMap.get(b.globalKey);
      const tgtIdx = idxMap.get(b.targetGlobalKey);
      if (srcIdx === undefined || tgtIdx === undefined || srcIdx === tgtIdx) continue;
      const meta = BUNSETSU_DEP_LABELS[b.dep_label] ?? { name: b.dep_label, color: "#64748b" };
      rawEdges.push({
        key: `dep:${b.globalKey}`,
        srcIdx,
        tgtIdx,
        label: `${b.dep_label} · ${meta.name}`,
        color: meta.color,
        dashed: false,
        tooltip: `${b.surface} --[${b.dep_label}]--> ${items[tgtIdx].surface}`,
      });
    }
  }

  // 同目标入边在卡片中央窄带内紧凑错开，既可区分又不偏离中心
  const incomingMap = new Map<number, RawEdge[]>();
  for (const e of rawEdges) {
    const arr = incomingMap.get(e.tgtIdx) ?? [];
    arr.push(e);
    incomingMap.set(e.tgtIdx, arr);
  }
  const targetXMap = new Map<string, number>();
  for (const [tgtIdx, list] of incomingMap.entries()) {
    const node = nodes[tgtIdx];
    // 远端来源靠中心偏右、近端来源靠中心偏左，使正交折线呈整齐阶梯嵌套
    list.sort((a, b) => b.srcIdx - a.srcIdx);
    const xs = distributeCenteredOffsets(node.centerX, node.width, list.length, {
      stepPx: 5.5,
      maxSpanPx: 18,
      maxWidthRatio: 0.24,
    });
    list.forEach((e, i) => targetXMap.set(e.key, xs[i] ?? node.centerX));
  }

  // 严格按跨度由短到长分配轨道，并同时考虑标签胶囊宽度
  rawEdges.sort((a, b) => Math.abs(a.tgtIdx - a.srcIdx) - Math.abs(b.tgtIdx - b.srcIdx));
  const placedLanes: { minX: number; maxX: number; lane: number }[] = [];
  let maxLane = -1;

  const edgesWithLane = rawEdges.map((edge) => {
    const x1 = nodes[edge.srcIdx].centerX;
    const x2 = targetXMap.get(edge.key) ?? nodes[edge.tgtIdx].centerX;
    const pillW = estimateWidth(edge.label, 9.5);
    const midX = (x1 + x2) / 2;
    const minX = Math.min(x1, x2, midX - pillW / 2) - 6;
    const maxX = Math.max(x1, x2, midX + pillW / 2) + 6;
    let lane = 0;
    while (placedLanes.some((p) => p.lane === lane && p.minX < maxX && minX < p.maxX)) {
      lane += 1;
    }
    placedLanes.push({ minX, maxX, lane });
    maxLane = Math.max(maxLane, lane);
    return { ...edge, x1, x2, midX, pillW, lane };
  });

  const hasRoot = nodes.some((n) => n.isRoot);
  const LANE_STEP = 25;
  const arcAreaHeight = Math.max(52, (maxLane + 1) * LANE_STEP + (hasRoot ? 38 : 22));
  const nodeY = arcAreaHeight;
  const nodeHeight = 68;

  const edges = edgesWithLane.map((e) => {
    const railY = nodeY - 18 - e.lane * LANE_STEP;
    return {
      ...e,
      railY,
      path: buildOrthogonalPath(e.x1, nodeY, e.x2, nodeY, railY),
    };
  });

  // 下层：严格分层防碰撞的词组带、小句带、引号带
  const phraseTracks: { min: number; max: number; row: number }[] = [];
  const phraseBands = sentencePhrases.value
    .map((ph) => {
      const indices = ph.memberGlobalKeys
        .map((k) => idxMap.get(k))
        .filter((i): i is number => i !== undefined)
        .sort((a, b) => a - b);
      if (!indices.length) return null;
      const startIdx = indices[0];
      const endIdx = indices[indices.length - 1];
      let row = 0;
      while (phraseTracks.some((t) => t.row === row && t.min <= endIdx && startIdx <= t.max)) {
        row += 1;
      }
      phraseTracks.push({ min: startIdx, max: endIdx, row });
      return { phrase: ph, startIdx, endIdx, row };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));
  const phraseRowCount = phraseTracks.length ? Math.max(...phraseTracks.map((t) => t.row)) + 1 : 0;

  const clauseTracks: { min: number; max: number; row: number }[] = [];
  const clauseBands = sentenceClauses.value
    .map((cl) => {
      const memberIndices = cl.memberGlobalKeys
        .map((k) => idxMap.get(k))
        .filter((i): i is number => i !== undefined)
        .sort((a, b) => a - b);
      if (!memberIndices.length) return null;
      const spans: [number, number][] = [];
      for (const idx of memberIndices) {
        const last = spans[spans.length - 1];
        if (last && idx === last[1] + 1) last[1] = idx;
        else spans.push([idx, idx]);
      }
      const minIdx = memberIndices[0];
      const maxIdx = memberIndices[memberIndices.length - 1];
      let row = 0;
      while (clauseTracks.some((t) => t.row === row && t.min <= maxIdx && minIdx <= t.max)) {
        row += 1;
      }
      clauseTracks.push({ min: minIdx, max: maxIdx, row });
      return { clause: cl, spans, row };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));
  const clauseRowCount = clauseTracks.length ? Math.max(...clauseTracks.map((t) => t.row)) + 1 : 0;

  const scopeBands = sentenceScopes.value
    .map((qs, row) => {
      const indices = nodes
        .filter((n) => n.bunsetsu.globalRange[0] < qs.globalRange[1] && qs.globalRange[0] < n.bunsetsu.globalRange[1])
        .map((n) => n.index);
      if (!indices.length) return null;
      return { scope: qs, startIdx: indices[0], endIdx: indices[indices.length - 1], row };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const phraseBaseY = nodeY + nodeHeight + 14;
  const clauseBaseY = phraseBaseY + phraseRowCount * 22 + (phraseRowCount ? 8 : 0);
  const scopeBaseY = clauseBaseY + clauseRowCount * 23 + (clauseRowCount ? 8 : 0);
  const totalHeight = scopeBaseY + scopeBands.length * 20 + 18;

  return {
    nodes,
    edges,
    totalWidth,
    totalHeight,
    nodeY,
    nodeHeight,
    phraseBands,
    clauseBands,
    scopeBands,
    phraseBaseY,
    clauseBaseY,
    scopeBaseY,
  };
});
</script>

<template>
  <section
    v-if="show && sentence"
    class="l7-diagram"
    :class="variant === 'inline' ? 'l7-diagram--inline' : 'l7-diagram--drawer'"
    :role="variant === 'inline' ? 'region' : 'dialog'"
    aria-label="L7 逻辑句正交结构图"
  >
    <header class="l7-diagram__header">
      <div class="l7-diagram__title">
        <strong>逻辑句结构</strong>
        <span class="l7-diagram__meta">
          {{ bunsetsuList.length }} 文节 · {{ sentenceClauses.length }} 小句 · {{ sentencePhrases.length }} 复合词组
        </span>
        <span v-if="sentence.reconstructed" class="l7-diagram__badge">
          跨界重整：{{ sentence.diagnostics.map((d) => DIAGNOSTIC_LABELS[d] ?? d).join(" / ") }}
        </span>
      </div>
      <div class="l7-diagram__controls">
        <div class="l7-seg-switch" role="tablist" aria-label="边层筛选">
          <button type="button" :class="{ active: edgeMode === 'semantic' }" @click="edgeMode = 'semantic'">格 + 修饰</button>
          <button type="button" :class="{ active: edgeMode === 'case' }" @click="edgeMode = 'case'">仅格依存</button>
          <button type="button" :class="{ active: edgeMode === 'mod' }" @click="edgeMode = 'mod'">仅修饰</button>
          <button type="button" :class="{ active: edgeMode === 'bunsetsu' }" @click="edgeMode = 'bunsetsu'">文节依存</button>
        </div>
        <button type="button" class="l7-diagram__close" aria-label="收起逻辑句结构图" @click="emit('close')">
          <X :size="15" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div class="l7-diagram__canvas">
      <svg
        :width="layout.totalWidth"
        :height="layout.totalHeight"
        :viewBox="`0 0 ${layout.totalWidth} ${layout.totalHeight}`"
      >
        <!-- ROOT 红色胶囊顶标 -->
        <g v-for="node in layout.nodes.filter((n) => n.isRoot)" :key="`root:${node.bunsetsu.globalKey}`">
          <line
            :x1="node.centerX"
            :y1="26"
            :x2="node.centerX"
            :y2="layout.nodeY"
            stroke="#dc2626"
            stroke-width="1.5"
            stroke-dasharray="4 3"
          />
          <polyline
            :points="`${node.centerX - 3.5},33 ${node.centerX},26 ${node.centerX + 3.5},33`"
            fill="none"
            stroke="#dc2626"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="node.centerX - 24"
            y="6"
            width="48"
            height="19"
            rx="9.5"
            fill="#dc2626"
          />
          <text
            :x="node.centerX"
            y="19"
            text-anchor="middle"
            fill="#ffffff"
            font-size="10"
            font-weight="700"
          >ROOT</text>
        </g>

        <!-- 正交圆角依存与修饰弧线 -->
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
            :stroke-width="hoveredEdgeKey === edge.key ? 2.2 : 1.55"
            :stroke-dasharray="edge.dashed ? '4 3' : undefined"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <circle :cx="edge.x1" :cy="layout.nodeY" r="2.2" :fill="edge.color" />
          <polyline
            :points="`${edge.x2 - 3.5},${layout.nodeY - 6} ${edge.x2},${layout.nodeY} ${edge.x2 + 3.5},${layout.nodeY - 6}`"
            fill="none"
            :stroke="edge.color"
            :stroke-width="hoveredEdgeKey === edge.key ? 2.1 : 1.55"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <rect
            :x="edge.midX - edge.pillW / 2"
            :y="edge.railY - 8.5"
            :width="edge.pillW"
            height="17"
            rx="4.5"
            fill="#ffffff"
            :stroke="edge.color"
            :stroke-width="hoveredEdgeKey === edge.key ? 1.6 : 1.05"
          />
          <text
            :x="edge.midX"
            :y="edge.railY + 3.4"
            text-anchor="middle"
            :fill="edge.color"
            font-size="9.8"
            font-weight="600"
          >{{ edge.label }}</text>
        </g>

        <!-- 中层：规范化文节卡片（顶部角色色条 + 主辞/附属分离 + UD 词类） -->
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
            rx="7"
            :fill="node.bunsetsu.globalKey === activeBunsetsuKey ? 'rgba(43, 76, 126, 0.09)' : '#ffffff'"
            :stroke="node.bunsetsu.globalKey === activeBunsetsuKey ? '#2b4c7e' : '#dcd6cd'"
            :stroke-width="node.bunsetsu.globalKey === activeBunsetsuKey ? 1.8 : 1.05"
          />
          <!-- 顶部 3px 角色/词类色条 -->
          <rect
            :x="node.x + 1"
            :y="layout.nodeY + 0.5"
            :width="node.width - 2"
            height="3.5"
            rx="2"
            :fill="node.accentColor"
          />
          <!-- 顶部成分角色小标 -->
          <text
            v-if="node.roleLabel"
            :x="node.x + 7"
            :y="layout.nodeY + 15.5"
            :fill="node.accentColor"
            font-size="9"
            font-weight="700"
          >{{ node.roleLabel }}</text>
          <!-- 主辞 + 附属成分 -->
          <text
            :x="node.centerX"
            :y="layout.nodeY + 37"
            text-anchor="middle"
            fill="#1c2438"
            font-size="14"
            font-weight="600"
            class="l7-diag-ja"
          >
            <title v-if="node.bunsetsu.headBaseSurface !== node.bunsetsu.headSurface">原型：{{ node.bunsetsu.headBaseSurface }}</title>
            {{ node.bunsetsu.headSurface }}<tspan v-if="node.bunsetsu.attachmentSurface" fill="#b45309" font-weight="500">{{ node.bunsetsu.attachmentSurface }}</tspan>
          </text>
          <!-- 词类与子类 -->
          <text
            :x="node.centerX"
            :y="layout.nodeY + 56"
            text-anchor="middle"
            fill="#64748b"
            font-size="9.5"
            font-weight="500"
          >{{ node.subLabel }}</text>
        </g>

        <!-- 下层 1：闭合词组托盘 -->
        <g
          v-for="pb in layout.phraseBands"
          :key="pb.phrase.globalKey"
          class="l7-diag-band"
          @click.stop="emit('focusRange', pb.phrase.globalRange)"
        >
          <rect
            :x="layout.nodes[pb.startIdx].x"
            :y="layout.phraseBaseY + pb.row * 22"
            :width="layout.nodes[pb.endIdx].x + layout.nodes[pb.endIdx].width - layout.nodes[pb.startIdx].x"
            height="17"
            rx="4"
            :fill="PHRASE_KIND_META[pb.phrase.kind].softBg"
            :stroke="PHRASE_KIND_META[pb.phrase.kind].border"
            stroke-dasharray="3 2"
            stroke-width="1"
          />
          <text
            :x="layout.nodes[pb.startIdx].x + 7"
            :y="layout.phraseBaseY + pb.row * 22 + 12"
            :fill="PHRASE_KIND_META[pb.phrase.kind].color"
            font-size="9.5"
            font-weight="600"
          >{{ PHRASE_KIND_META[pb.phrase.kind].label }} → {{ pb.phrase.overall_identity.ud_pos }}</text>
        </g>

        <!-- 下层 2：句法小句托盘（多段非连续区间同行虚线桥连） -->
        <g
          v-for="band in layout.clauseBands"
          :key="band.clause.globalKey"
          class="l7-diag-band"
          @click.stop="emit('focusRange', band.clause.globalTextRanges[0] ?? band.clause.globalRange)"
        >
          <template v-for="(span, sIdx) in band.spans" :key="sIdx">
            <line
              v-if="sIdx > 0"
              :x1="layout.nodes[band.spans[sIdx - 1][1]].x + layout.nodes[band.spans[sIdx - 1][1]].width"
              :y1="layout.clauseBaseY + band.row * 23 + 9"
              :x2="layout.nodes[span[0]].x"
              :y2="layout.clauseBaseY + band.row * 23 + 9"
              :stroke="CLAUSE_KIND_META[band.clause.kind].color"
              stroke-dasharray="4 3"
              stroke-width="1.35"
            />
            <rect
              :x="layout.nodes[span[0]].x"
              :y="layout.clauseBaseY + band.row * 23"
              :width="layout.nodes[span[1]].x + layout.nodes[span[1]].width - layout.nodes[span[0]].x"
              height="18"
              rx="4"
              :fill="CLAUSE_KIND_META[band.clause.kind].softBg"
              :stroke="CLAUSE_KIND_META[band.clause.kind].border"
              stroke-width="1"
            />
            <text
              v-if="sIdx === 0"
              :x="layout.nodes[span[0]].x + 7"
              :y="layout.clauseBaseY + band.row * 23 + 12.5"
              :fill="CLAUSE_KIND_META[band.clause.kind].color"
              font-size="9.8"
              font-weight="600"
            >{{ CLAUSE_KIND_META[band.clause.kind].label }}<tspan v-if="band.spans.length > 1">（非连续 {{ band.spans.length }} 段）</tspan></text>
          </template>
        </g>

        <!-- 下层 3：引号/括号嵌套域 -->
        <g
          v-for="sb in layout.scopeBands"
          :key="sb.scope.globalKey"
          class="l7-diag-band"
          @click.stop="emit('focusRange', sb.scope.globalRange)"
        >
          <rect
            :x="layout.nodes[sb.startIdx].x"
            :y="layout.scopeBaseY + sb.row * 20"
            :width="layout.nodes[sb.endIdx].x + layout.nodes[sb.endIdx].width - layout.nodes[sb.startIdx].x"
            height="15"
            rx="3.5"
            :fill="QUOTE_SCOPE_META[sb.scope.kind].softBg"
            :stroke="QUOTE_SCOPE_META[sb.scope.kind].border"
            stroke-dasharray="3 2"
            stroke-width="1"
          />
          <text
            :x="layout.nodes[sb.startIdx].x + 6"
            :y="layout.scopeBaseY + sb.row * 20 + 10.8"
            :fill="QUOTE_SCOPE_META[sb.scope.kind].color"
            font-size="9"
            font-weight="600"
          >{{ QUOTE_SCOPE_META[sb.scope.kind].label }}</text>
        </g>
      </svg>
    </div>
  </section>
</template>

<style scoped>
.l7-diagram--inline {
  margin: 8px 0 24px;
  border: 1px solid #dfd9cf;
  border-radius: 10px;
  background: #faf9f6;
  box-shadow: 0 2px 10px rgba(28, 36, 56, 0.05);
  overflow: hidden;
  font-family: var(--font-ui);
}
.l7-diagram--drawer {
  position: fixed;
  left: 16px;
  right: 16px;
  bottom: 14px;
  z-index: 60;
  max-height: 48vh;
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
  gap: 8px 12px;
  padding: 8px 12px;
  background: #ffffff;
  border-bottom: 1px solid #ebe6de;
}
.l7-diagram__title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
}
.l7-diagram__meta {
  color: var(--text-muted);
  font-size: 11.5px;
}
.l7-diagram__badge {
  padding: 1px 7px;
  border-radius: 999px;
  background: rgba(217, 119, 6, 0.12);
  color: #b45309;
  font-size: 11px;
  font-weight: 600;
}
.l7-diagram__controls {
  display: flex;
  align-items: center;
  gap: 6px;
}
.l7-seg-switch {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border-color);
  border-radius: 7px;
  background: var(--bg-secondary);
}
.l7-seg-switch button {
  padding: 2px 8px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-seg-switch button.active {
  background: #ffffff;
  color: var(--accent-color);
  font-weight: 600;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06);
}
.l7-diagram__close {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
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
  padding: 10px 10px 12px;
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
