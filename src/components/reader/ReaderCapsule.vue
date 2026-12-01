<script setup lang="ts" generic="T extends { key: string; text: string }">
import { computed } from "vue";
import type { CapsuleActiveRange } from "../../reader/capsuleRuns";
import { capsuleRenderBlocks } from "../../reader/capsuleRuns";

const EMPTY_RANGES: CapsuleActiveRange[] = [];

const props = defineProps<{
  grouped?: boolean;
  merged?: boolean;
  writingMode?: "horizontal-tb" | "vertical-rl";
  activeRanges?: CapsuleActiveRange[];
  runs: { key: string; reading?: string; rubySource?: "author" | "analysis"; parts: T[] }[];
}>();
const renderBlocks = computed(() =>
  capsuleRenderBlocks(props.runs, props.activeRanges ?? EMPTY_RANGES),
);
function highlightStyle(group?: string, spanRange?: [number, number]) {
  const active = (props.activeRanges?.filter((item) => {
    const sameGroup = group ? (item.group ?? `${item.range[0]}:${item.range[1]}`) === group : true;
    const inSpan = spanRange ? item.range[0] < spanRange[1] && item.range[1] > spanRange[0] : true;
    return sameGroup && inSpan;
  }) ?? [])
    .slice()
    .sort((left, right) => left.range[0] - right.range[0] || left.range[1] - right.range[1]);
  const blue = active.filter((item) => item.tone === "blue");
  const grammar = active.filter((item) => item.tone === "grammar");
  if (!blue.length) return {
    background: "color-mix(in srgb, #e2bb38 26%, transparent)",
  };
  if (!grammar.length) return {
    background: "color-mix(in srgb, #378bc4 18%, transparent)",
  };
  const bounds = active.reduce<[number, number]>((range, item) => [Math.min(range[0], item.range[0]), Math.max(range[1], item.range[1])], [Infinity, -Infinity]);
  if (bounds[1] <= bounds[0]) return {
    background: "color-mix(in srgb, #378bc4 18%, transparent)",
  };
  const percent = (offset: number) => Math.max(0, Math.min(100, (offset - bounds[0]) / (bounds[1] - bounds[0]) * 100));
  const toneColor = (tone: "blue" | "grammar") => tone === "blue"
    ? "color-mix(in srgb, #378bc4 18%, transparent)"
    : "color-mix(in srgb, #e2bb38 26%, transparent)";
  const stops: string[] = [];
  for (let index = 0; index < active.length; index += 1) {
    const item = active[index];
    const prev = active[index - 1];
    const next = active[index + 1];
    const color = toneColor(item.tone);
    const startPct = percent(item.range[0]);
    const endPct = percent(item.range[1]);
    const width = endPct - startPct;
    const prevFeather = prev && prev.tone !== item.tone && prev.range[1] === item.range[0]
      ? Math.min(2.2, width * 0.14, (percent(prev.range[1]) - percent(prev.range[0])) * 0.14)
      : 0;
    const nextFeather = next && next.tone !== item.tone && item.range[1] === next.range[0]
      ? Math.min(2.2, width * 0.14, (percent(next.range[1]) - percent(next.range[0])) * 0.14)
      : 0;
    stops.push(`${color} ${+(startPct + prevFeather).toFixed(2)}%`, `${color} ${+(endPct - nextFeather).toFixed(2)}%`);
  }
  return {
    background: `linear-gradient(${props.writingMode === "vertical-rl" ? "180deg" : "90deg"}, ${stops.join(", ")})`,
  };
}
</script>

<template>
  <span class="reader-capsule" :class="{ 'reader-capsule--group': grouped, 'reader-capsule--merged': merged, 'reader-capsule--active': activeRanges?.length, 'reader-capsule--vertical': writingMode === 'vertical-rl' }">
    <template v-for="block in renderBlocks" :key="`${block.kind}:${block.key}`">
      <span
        v-if="block.kind === 'group'"
        class="reader-capsule__query-object"
        :style="block.active ? highlightStyle(block.activeGroup, block.spanRange) : undefined"
      >
        <template v-for="run in block.runs" :key="run.key">
          <component :is="run.reading ? 'ruby' : 'span'">
            <span v-for="part in run.parts" :key="part.key"><slot :part="part">{{ part.text }}</slot></span>
            <rt v-if="run.reading" :data-ruby-source="run.rubySource || 'analysis'">{{ run.reading }}</rt>
          </component>
        </template>
      </span>
      <ruby v-else>
        <span
          v-for="slice in block.slices"
          :key="slice.key"
          class="reader-capsule__query-object"
          :style="slice.active ? highlightStyle(slice.activeGroup, slice.spanRange) : undefined"
        >
          <span v-for="part in slice.parts" :key="part.key"><slot :part="part">{{ part.text }}</slot></span>
        </span>
        <rt :data-ruby-source="block.rubySource || 'analysis'">{{ block.reading }}</rt>
      </ruby>
    </template>
  </span>
</template>

<style scoped>
.reader-capsule { display: inline; }
.reader-capsule--group,
.reader-capsule--active { border-radius: var(--radius-sm); box-decoration-break: clone; -webkit-box-decoration-break: clone; }
.reader-capsule--group:not(.reader-capsule--active):hover { outline: 1px solid var(--border-color); }
.reader-capsule--group.reader-capsule--active,
.reader-capsule--active {
  outline: 1.5px solid color-mix(in srgb, var(--accent-color) 42%, var(--border-color));
}
.reader-capsule--merged {
  outline: 1.5px solid var(--accent-color);
}
.reader-capsule__query-object { border-radius: 3px; box-decoration-break: clone; -webkit-box-decoration-break: clone; }
.reader-capsule--vertical.reader-capsule--active {
  outline-offset: 1px;
}
rt { user-select: none; line-height: 1; }
</style>
