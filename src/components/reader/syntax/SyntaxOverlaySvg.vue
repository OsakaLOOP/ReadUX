<script setup lang="ts">
import type { CharRange } from "../../../reader/syntax/model";
import type {
  OverlayArcItem,
  OverlayBottomTray,
  OverlayHighlightGroup,
  OverlayIndependentAnnotation,
  OverlayRoleTint,
  OverlaySimplifiedDecoration,
} from "../../../reader/syntax/overlayLayout";

withDefaults(
  defineProps<{
    visible?: boolean;
    width: number;
    height: number;
    svgClass?: string;
    dimStackedLanes?: boolean;
    roleTints: OverlayRoleTint[];
    bottomTrays: OverlayBottomTray[];
    orderedArcs: OverlayArcItem[];
    independentAnnotations: OverlayIndependentAnnotation[];
    simplifiedDecorations: OverlaySimplifiedDecoration[];
    externalEdgeHighlights: OverlayHighlightGroup[];
    hoveredArcHighlights: OverlayHighlightGroup[];
    activeHoveredEdgeKey: string | null;
  }>(),
  {
    visible: true,
    svgClass: "l7-overlay-svg",
    dimStackedLanes: false,
  },
);

const emit = defineEmits<{
  hoverRanges: [ranges: CharRange[] | null];
  trayHover: [tray: OverlayBottomTray | null];
  trayClick: [tray: OverlayBottomTray];
  arcHover: [arc: OverlayArcItem];
  arcLeave: [ev: MouseEvent];
  arcPillClick: [arc: OverlayArcItem];
  proxyClick: [arc: OverlayArcItem];
  independentHover: [ind: OverlayIndependentAnnotation | null];
  independentClick: [ind: OverlayIndependentAnnotation];
  simplifiedClick: [dec: OverlaySimplifiedDecoration];
}>();
</script>

<template>
  <svg
    v-if="visible && width > 0 && height > 0"
    :class="svgClass"
    :width="width"
    :height="height"
    :viewBox="`0 0 ${width} ${height}`"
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
        @click.stop="emit('simplifiedClick', dec)"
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
        @mouseenter="emit('trayHover', tray)"
        @mouseleave="emit('trayHover', null)"
        @click.stop="emit('trayClick', tray)"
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
          'l7-arc--stacked': dimStackedLanes && arc.lane > 1 && activeHoveredEdgeKey !== arc.edgeKey,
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
          @mouseenter="emit('arcHover', arc)"
          @mouseleave="emit('arcLeave', $event)"
          @click.stop="emit('proxyClick', arc)"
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
          @mouseenter="emit('arcHover', arc)"
          @mouseleave="emit('arcLeave', $event)"
          @click.stop="emit('arcPillClick', arc)"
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
        @mouseenter="emit('independentHover', ind)"
        @mouseleave="emit('independentHover', null)"
        @click.stop="emit('independentClick', ind)"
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

.paged-syntax-overlay {
  z-index: 12;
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

.l7-simplified-dec:hover line {
  stroke-width: 2;
}

.l7-arc-proxy-chip__text {
  font-family: var(--font-ja);
}

.l7-tray__vertical-text {
  writing-mode: vertical-rl;
  text-orientation: upright;
}
</style>
