<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { BookWritingMode } from "../../../reader/ast/types";
import { logicalToPhysicalPoint, rectToLogical } from "../../../reader/paged/axis";
import type { GlobalLogicalSentence, L7CorpusIndex } from "../../../reader/syntax/model";
import {
  buildUnifiedSyntaxEdges,
  resolveBunsetsuVisualRole,
} from "../../../reader/syntax/model";

interface RenderedArc {
  id: string;
  path: string;
  color: string;
  label: string;
  labelX: number;
  labelY: number;
  crossProxy?: {
    x: number;
    y: number;
    targetCharOffset: number;
    text: string;
  };
}

interface RenderedTray {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  color: string;
}

const props = defineProps<{
  stageViewportEl: HTMLElement | null;
  writingMode: BookWritingMode;
  corpus: L7CorpusIndex | null;
  sentence: GlobalLogicalSentence | null;
  visible: boolean;
  layoutEpoch: number;
}>();

const emit = defineEmits<{
  jumpToOffset: [offset: number];
}>();

const svgWidth = ref(0);
const svgHeight = ref(0);
const arcs = ref<RenderedArc[]>([]);
const trays = ref<RenderedTray[]>([]);

function findRangeRectInViewport(
  viewport: HTMLElement,
  absStart: number,
  absEnd: number,
): DOMRect | null {
  const vpRect = viewport.getBoundingClientRect();
  const spans = Array.from(viewport.querySelectorAll<HTMLElement>("[data-char-start][data-char-end]"));
  let left = Infinity;
  let top = Infinity;
  let right = -Infinity;
  let bottom = -Infinity;
  let found = false;

  for (const el of spans) {
    const s = Number(el.dataset.charStart);
    const e = Number(el.dataset.charEnd);
    if (!Number.isFinite(s) || !Number.isFinite(e) || e <= absStart || s >= absEnd) continue;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    if (r.right < vpRect.left + 1 || r.left > vpRect.right - 1) continue;
    if (r.bottom < vpRect.top + 1 || r.top > vpRect.bottom - 1) continue;
    left = Math.min(left, r.left - vpRect.left);
    top = Math.min(top, r.top - vpRect.top);
    right = Math.max(right, r.right - vpRect.left);
    bottom = Math.max(bottom, r.bottom - vpRect.top);
    found = true;
  }

  if (!found || right <= left || bottom <= top) return null;
  return new DOMRect(left, top, right - left, bottom - top);
}

function recompute() {
  const vp = props.stageViewportEl;
  const corpus = props.corpus;
  const sentence = props.sentence;
  if (!props.visible || !vp || !corpus || !sentence) {
    arcs.value = [];
    trays.value = [];
    return;
  }

  const vpRect = vp.getBoundingClientRect();
  svgWidth.value = Math.max(0, Math.round(vpRect.width));
  svgHeight.value = Math.max(0, Math.round(vpRect.height));

  const nextTrays: RenderedTray[] = [];
  const nextArcs: RenderedArc[] = [];
  const wm = props.writingMode;

  const [sentStart, sentEnd] = sentence.globalRange;
  const sentBunsetsu = corpus.bunsetsu.filter(
    (b) => b.globalRange[0] >= sentStart && b.globalRange[1] <= sentEnd,
  );
  const sentKeys = new Set(sentBunsetsu.map((b) => b.globalKey));
  const sentMods = corpus.modifications.filter(
    (m) => sentKeys.has(m.modifierGlobalKey) || sentKeys.has(m.headGlobalKey),
  );
  const sentCases = corpus.caseRelations.filter(
    (c) => sentKeys.has(c.argumentBunsetsuGlobalKey) || (c.predicateBunsetsuGlobalKey !== null && sentKeys.has(c.predicateBunsetsuGlobalKey)),
  );
  const sentCoords = (corpus.coordinations ?? []).filter(
    (c) => sentKeys.has(c.leftGlobalKey) || sentKeys.has(c.rightGlobalKey),
  );

  const unified = buildUnifiedSyntaxEdges({
    bunsetsu: sentBunsetsu,
    modifications: sentMods,
    caseRelations: sentCases,
    coordinations: sentCoords,
    bunsetsuByKey: corpus.bunsetsuByKey,
    quoteScopes: corpus.quoteScopes,
    logicalSentences: corpus.logicalSentences,
  });

  // 1. 渲染文节托盘（横排位于行下方，竖排位于列左侧）
  for (const b of sentBunsetsu) {
    const rect = findRangeRectInViewport(vp, b.globalRange[0], b.globalRange[1]);
    if (!rect) continue;
    const role = resolveBunsetsuVisualRole(
      b,
      unified.primaryEdgeBySrc.get(b.globalKey),
      unified.independentByKey.get(b.globalKey),
    );
    const logical = rectToLogical(rect, wm);
    const trayThickness = 3;
    const trayBlock = logical.blockEnd + 3;

    if (wm === "vertical-rl") {
      const p1 = logicalToPhysicalPoint(logical.inlineStart, trayBlock, wm);
      nextTrays.push({
        id: `tray-${b.globalKey}`,
        x: p1.x - trayThickness,
        y: p1.y,
        width: trayThickness,
        height: Math.max(4, logical.inlineEnd - logical.inlineStart),
        color: role.color,
      });
    } else {
      nextTrays.push({
        id: `tray-${b.globalKey}`,
        x: rect.left,
        y: rect.bottom + 2,
        width: Math.max(4, rect.width),
        height: trayThickness,
        color: role.color,
      });
    }
  }

  // 2. 渲染统一句法弧线（横排位于行上方，竖排位于列右侧；跨栏/跨页边转为代理芯片）
  let laneIndex = 0;
  for (const edge of unified.edges) {
    const srcRect = findRangeRectInViewport(vp, edge.srcAnchorRange[0], edge.srcAnchorRange[1]);
    const tgtRect = findRangeRectInViewport(vp, edge.targetRange[0], edge.targetRange[1]);
    if (!srcRect && !tgtRect) continue;

    const color = edge.color || "var(--accent-color)";
    const lane = (laneIndex++ % 2) + 1;
    const arcDepth = 10 + lane * 10;

    if (srcRect && tgtRect) {
      const sLog = rectToLogical(srcRect, wm);
      const tLog = rectToLogical(tgtRect, wm);
      const sameVisualLine = Math.abs(sLog.blockStart - tLog.blockStart) < 28;
      if (sameVisualLine) {
        const sInline = (sLog.inlineStart + sLog.inlineEnd) / 2;
        const tInline = (tLog.inlineStart + tLog.inlineEnd) / 2;
        const baseBlock = Math.min(sLog.blockStart, tLog.blockStart) - 2;
        const peakBlock = baseBlock - arcDepth;
        const pStart = logicalToPhysicalPoint(sInline, baseBlock, wm);
        const pEnd = logicalToPhysicalPoint(tInline, baseBlock, wm);
        const pMid = logicalToPhysicalPoint((sInline + tInline) / 2, peakBlock, wm);
        nextArcs.push({
          id: edge.key,
          path: `M ${pStart.x.toFixed(1)} ${pStart.y.toFixed(1)} Q ${pMid.x.toFixed(1)} ${pMid.y.toFixed(1)} ${pEnd.x.toFixed(1)} ${pEnd.y.toFixed(1)}`,
          color,
          label: edge.label,
          labelX: pMid.x,
          labelY: pMid.y - 2,
        });
        continue;
      }
    }

    const visibleRect = srcRect ?? tgtRect!;
    const targetOffset = srcRect ? edge.targetRange[0] : edge.srcAnchorRange[0];
    const vLog = rectToLogical(visibleRect, wm);
    const anchor = logicalToPhysicalPoint(
      (vLog.inlineStart + vLog.inlineEnd) / 2,
      vLog.blockStart - 14,
      wm,
    );
    nextArcs.push({
      id: `${edge.key}-proxy`,
      path: "",
      color,
      label: edge.label,
      labelX: anchor.x,
      labelY: anchor.y,
      crossProxy: {
        x: Math.max(8, Math.min(svgWidth.value - 64, anchor.x - 24)),
        y: Math.max(8, Math.min(svgHeight.value - 22, anchor.y - 10)),
        targetCharOffset: targetOffset,
        text: `${srcRect ? "→" : "←"} ${edge.label || "关联"}`,
      },
    });
  }

  trays.value = nextTrays;
  arcs.value = nextArcs;
}

watch(
  () => [props.visible, props.corpus, props.sentence, props.writingMode, props.layoutEpoch, props.stageViewportEl],
  () => {
    requestAnimationFrame(recompute);
  },
  { immediate: true },
);

onMounted(() => requestAnimationFrame(recompute));
onBeforeUnmount(() => {
  arcs.value = [];
  trays.value = [];
});
</script>

<template>
  <svg
    v-if="visible && svgWidth > 0 && svgHeight > 0"
    class="paged-syntax-overlay"
    :width="svgWidth"
    :height="svgHeight"
    :viewBox="`0 0 ${svgWidth} ${svgHeight}`"
    aria-hidden="true"
  >
    <g class="paged-syntax-overlay__trays">
      <rect
        v-for="tray in trays"
        :key="tray.id"
        :x="tray.x"
        :y="tray.y"
        :width="tray.width"
        :height="tray.height"
        :fill="tray.color"
        rx="1.5"
        opacity="0.82"
      />
    </g>
    <g class="paged-syntax-overlay__arcs">
      <template v-for="arc in arcs" :key="arc.id">
        <path
          v-if="arc.path"
          :d="arc.path"
          fill="none"
          :stroke="arc.color"
          stroke-width="1.5"
          stroke-linecap="round"
          opacity="0.85"
        />
        <text
          v-if="arc.path && arc.label"
          :x="arc.labelX"
          :y="arc.labelY"
          text-anchor="middle"
          class="paged-syntax-overlay__label"
          :fill="arc.color"
        >{{ arc.label }}</text>
        <g
          v-if="arc.crossProxy"
          class="paged-syntax-overlay__proxy"
          @click.stop="emit('jumpToOffset', arc.crossProxy.targetCharOffset)"
        >
          <rect
            :x="arc.crossProxy.x"
            :y="arc.crossProxy.y"
            width="56"
            height="18"
            rx="9"
            :fill="arc.color"
            opacity="0.16"
            :stroke="arc.color"
            stroke-width="1"
          />
          <text
            :x="arc.crossProxy.x + 28"
            :y="arc.crossProxy.y + 12.5"
            text-anchor="middle"
            class="paged-syntax-overlay__label"
            :fill="arc.color"
          >{{ arc.crossProxy.text }}</text>
        </g>
      </template>
    </g>
  </svg>
</template>

<style scoped>
.paged-syntax-overlay {
  position: absolute;
  inset: 0;
  z-index: 12;
  pointer-events: none;
  overflow: visible;
}

.paged-syntax-overlay__label {
  font-size: 10px;
  font-weight: 600;
  user-select: none;
}

.paged-syntax-overlay__proxy {
  pointer-events: auto;
  cursor: pointer;
}
</style>
