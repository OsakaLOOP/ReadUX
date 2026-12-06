<script setup lang="ts">
import { computed, nextTick, shallowRef, watch } from "vue";
import { ChevronLeft, ChevronRight, Crosshair, Maximize2, Minimize2 } from "@lucide/vue";
import type { ConnectionDiagram } from "../../reader/morphologyBubble";
import { layoutConnectionRules, layoutSentenceChain } from "../../reader/morphologyGraph";
import ReaderMorphologyGraph from "./ReaderMorphologyGraph.vue";

const props = defineProps<{ diagram: ConnectionDiagram; maxHeight: number; scrollMode?: "split" | "flow" }>();
const emit = defineEmits<{
  resize: [];
  select: [id: string];
  selectGroup: [groupId: string];
  hoverRange: [range: [number, number] | null];
}>();

const expanded = shallowRef<string | null>(null);
const fitSentence = shallowRef(false);
const selectedGroupId = shallowRef<string | null>(null);
const linkedHoverKey = shallowRef<string | null>(null);
const sentenceViewportState = shallowRef({ overflowingX: false, offCenter: false });
const rulesViewportState = shallowRef({ overflowingX: false, offCenter: false });
const sentenceGraphRef = shallowRef<InstanceType<typeof ReaderMorphologyGraph> | null>(null);
const rulesGraphRef = shallowRef<InstanceType<typeof ReaderMorphologyGraph> | null>(null);

const rules = computed(() => layoutConnectionRules(props.diagram, expanded.value));
const sentence = computed(() => layoutSentenceChain(props.diagram.sentence));
const sentenceHeight = shallowRef<number>();
const rulesHeight = shallowRef<number>();

const canonicalToPart = computed(() => {
  const map = new Map<string, (typeof props.diagram.sentence)[number]>();
  for (const part of props.diagram.sentence) {
    const key = part.range ? `sentence:${part.range[0]}:${part.range[1]}` : part.id;
    map.set(key, part);
  }
  return map;
});

const clickableRuleIds = computed(() => {
  const ids = new Set<string>();
  const map = canonicalToPart.value;
  if (props.diagram.predecessor && map.has(props.diagram.predecessor.id)) {
    ids.add(props.diagram.predecessor.id);
  }
  for (const branch of props.diagram.branches) {
    if (branch.nodeId && branch.nodeId !== props.diagram.targetNodeId && map.has(branch.nodeId)) {
      ids.add(branch.nodeId);
    }
  }
  return ids;
});

const selectableParts = computed(() => props.diagram.sentence.filter((part) => Boolean(part.range)));
const activeStepIndex = computed(() => selectableParts.value.findIndex((part) => part.selected));
const rowGroups = computed(() => props.diagram.morphologyGroups ?? []);
const focusedRowGroup = computed(() => {
  const list = rowGroups.value;
  if (!list.length) return null;
  if (selectedGroupId.value) {
    const picked = list.find((item) => item.id === selectedGroupId.value);
    if (picked) return picked;
  }
  return list.find((item) => item.active) ?? list[0];
});

watch(() => props.diagram.id, () => {
  expanded.value = null;
  linkedHoverKey.value = null;
  selectedGroupId.value = null;
});

function handleSelectGroup(groupId: string) {
  selectedGroupId.value = groupId;
  emit("selectGroup", groupId);
}

watch(() => props.diagram.sentence[0]?.id, () => {
  fitSentence.value = false;
});

watch(() => sentence.value.nodes.length, (len) => {
  if (!len) sentenceHeight.value = undefined;
});

watch(() => rules.value.nodes.length, async (len, prev) => {
  if (!len) rulesHeight.value = undefined;
  if (Boolean(len) !== Boolean(prev)) {
    await nextTick();
    emit("resize");
  }
});

const contentHeights = computed(() => ({
  sentence: sentence.value.nodes.length ? sentenceHeight.value ?? sentence.value.height : 0,
  rules: rules.value.nodes.length ? rulesHeight.value ?? rules.value.height : 0,
}));
// 标题占 21 px；两栏之间的间隔、上内边距及边框共占 16 px。
const chromeHeight = computed(() => (Number(Boolean(sentence.value.nodes.length)) + Number(Boolean(rules.value.nodes.length))) * 21
  + (sentence.value.nodes.length && rules.value.nodes.length ? 16 : 0));
const naturalHeight = computed(() => contentHeights.value.sentence + contentHeights.value.rules + chromeHeight.value);
const viewportHeights = computed(() => {
  const heights = contentHeights.value;
  if (props.scrollMode === "flow") return heights;
  const available = Math.max(0, props.maxHeight - chromeHeight.value);
  if (heights.sentence + heights.rules <= available) return heights;
  if (!sentence.value.nodes.length) return { sentence: 0, rules: available };
  if (!rules.value.nodes.length) return { sentence: available, rules: 0 };
  // 优先完整显示较短的一栏，另一栏至少保留可用图示高度的三分之一。
  const shorter = Math.min(heights.sentence, heights.rules, available * 2 / 3);
  return heights.sentence <= heights.rules
    ? { sentence: shorter, rules: available - shorter }
    : { sentence: available - shorter, rules: shorter };
});

async function resizeGraph(section: "sentence" | "rules", height: number, zoomOnly = false) {
  if (section === "sentence") sentenceHeight.value = height;
  else rulesHeight.value = height;
  await nextTick();
  if (props.scrollMode === "flow" || !zoomOnly) emit("resize");
}

function toggle(key: string) {
  expanded.value = expanded.value === key ? null : key;
}

function stepChain(delta: -1 | 1) {
  const list = selectableParts.value;
  if (list.length <= 1) return;
  const currentIdx = activeStepIndex.value;
  const nextIdx = currentIdx < 0
    ? (delta > 0 ? 0 : list.length - 1)
    : Math.max(0, Math.min(list.length - 1, currentIdx + delta));
  if (nextIdx === currentIdx) return;
  emit("select", list[nextIdx].id);
}

function selectFromRules(nodeId: string) {
  const part = canonicalToPart.value.get(nodeId);
  if (part) emit("select", part.id);
}

function onRulesHoverKey(key: string | null) {
  linkedHoverKey.value = key;
  if (!key) {
    emit("hoverRange", null);
    return;
  }
  const part = canonicalToPart.value.get(key);
  emit("hoverRange", part?.range ?? null);
}
</script>

<template>
  <div class="connection-diagrams" :class="{ 'connection-diagrams--flow': scrollMode === 'flow' }" :data-natural-width="Math.ceil(Math.max(sentence.width, rules.width))" :data-natural-height="Math.ceil(naturalHeight)">
    <section v-if="sentence.nodes.length" aria-label="接续方式">
      <div class="connection-diagrams__head">
        <h3>接续方式</h3>
        <div v-if="selectableParts.length > 1 || sentenceViewportState.overflowingX || fitSentence || sentenceViewportState.offCenter" class="connection-diagrams__tools">
          <template v-if="selectableParts.length > 1">
            <button
              type="button"
              class="connection-diagrams__tool"
              title="上一成分 (←)"
              aria-label="上一成分"
              :disabled="activeStepIndex <= 0"
              @click="stepChain(-1)"
            >
              <ChevronLeft :size="13" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="connection-diagrams__tool"
              title="下一成分 (→)"
              aria-label="下一成分"
              :disabled="activeStepIndex >= selectableParts.length - 1"
              @click="stepChain(1)"
            >
              <ChevronRight :size="13" aria-hidden="true" />
            </button>
          </template>
          <button
            v-if="!fitSentence && sentenceViewportState.offCenter"
            type="button"
            class="connection-diagrams__tool"
            title="定位当前选中成分"
            aria-label="定位当前选中成分"
            @click="sentenceGraphRef?.recenter()"
          >
            <Crosshair :size="12" aria-hidden="true" />
          </button>
          <button
            v-if="sentenceViewportState.overflowingX || fitSentence"
            type="button"
            class="connection-diagrams__tool"
            :class="{ 'is-active': fitSentence }"
            :title="fitSentence ? '恢复清晰比例' : '全览缩略图'"
            :aria-label="fitSentence ? '恢复清晰比例' : '全览缩略图'"
            :aria-pressed="fitSentence"
            @click="fitSentence = !fitSentence"
          >
            <Minimize2 v-if="fitSentence" :size="12" aria-hidden="true" />
            <Maximize2 v-else :size="12" aria-hidden="true" />
          </button>
        </div>
      </div>
      <ReaderMorphologyGraph
        ref="sentenceGraphRef"
        :layout="sentence"
        :height="viewportHeights.sentence"
        :flow="scrollMode === 'flow'"
        :fit-all="fitSentence"
        :linked-hover-key="linkedHoverKey"
        label="完整活用链"
        @resize="(h, zoomOnly) => resizeGraph('sentence', h, zoomOnly)"
        @select="emit('select', $event)"
        @select-group="handleSelectGroup"
        @hover-range="emit('hoverRange', $event)"
        @hover-node-key="linkedHoverKey = $event"
        @step="stepChain"
        @viewport-state="sentenceViewportState = $event"
      />
      <div v-if="rowGroups.length" class="connection-row-groups" aria-label="连续活用整体说明">
        <div class="connection-row-groups__tabs">
          <button
            v-for="group in rowGroups"
            :key="group.id"
            type="button"
            class="connection-row-groups__tab"
            :class="{ 'is-active': focusedRowGroup?.id === group.id }"
            @mouseenter="emit('hoverRange', group.range)"
            @mouseleave="emit('hoverRange', null)"
            @click="handleSelectGroup(group.id)"
          >
            <span class="connection-row-groups__badge">{{ group.rowLabel }}</span>
            <span class="connection-row-groups__surface" lang="ja">{{ group.surface }}</span>
          </button>
        </div>
        <p v-if="focusedRowGroup?.summaryText" class="connection-row-groups__summary">
          {{ focusedRowGroup.summaryText }}
        </p>
      </div>
    </section>
    <section v-if="rules.nodes.length" aria-label="接续规则">
      <div class="connection-diagrams__head">
        <h3>接续规则 <span v-if="diagram.status === 'candidate'">候选</span></h3>
        <div v-if="rulesViewportState.offCenter" class="connection-diagrams__tools">
          <button
            type="button"
            class="connection-diagrams__tool"
            title="定位当前命中路径"
            aria-label="定位当前命中路径"
            @click="rulesGraphRef?.recenter()"
          >
            <Crosshair :size="12" aria-hidden="true" />
          </button>
        </div>
      </div>
      <ReaderMorphologyGraph
        ref="rulesGraphRef"
        :layout="rules"
        :height="viewportHeights.rules"
        :flow="scrollMode === 'flow'"
        :fit-all="true"
        :clickable-ids="clickableRuleIds"
        :linked-hover-key="linkedHoverKey"
        label="接续规则树"
        @toggle="toggle"
        @select="selectFromRules"
        @hover-node-key="onRulesHoverKey"
        @collapse="expanded = null"
        @resize="(h, zoomOnly) => resizeGraph('rules', h, zoomOnly)"
        @viewport-state="rulesViewportState = $event"
      />
    </section>
  </div>
</template>

<style scoped>
.connection-diagrams { display: grid; gap: 8px; min-height: 0; overflow: hidden; }
.connection-diagrams--flow { overflow: visible; }
.connection-diagrams > section { min-width: 0; min-height: 0; }
.connection-diagrams > section + section { padding-top: 7px; border-top: 1px solid var(--glass-border); }
.connection-diagrams__head { display: flex; align-items: center; justify-content: space-between; gap: 6px; margin: 0 0 3px; min-height: 18px; }
h3 { display: flex; gap: 8px; margin: 0; color: var(--text-secondary); font: 600 12px/1.5 var(--font-ui); }
h3 span { color: var(--text-muted); font-weight: 400; }
.connection-diagrams__tools { display: flex; align-items: center; gap: 2px; flex: 0 0 auto; }
.connection-diagrams__tool { display: grid; width: 18px; height: 18px; place-items: center; padding: 0; border: 1px solid transparent; border-radius: 4px; background: transparent; color: var(--text-muted); cursor: pointer; transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease; }
.connection-diagrams__tool:hover:not(:disabled) { background: var(--accent-light); color: var(--accent-color); }
.connection-diagrams__tool.is-active { border-color: var(--accent-color); background: var(--accent-light); color: var(--accent-color); }
.connection-diagrams__tool:disabled { opacity: 0.35; cursor: default; }
.connection-diagrams__tool:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 1px; }
.connection-row-groups { display: grid; gap: 5px; margin-top: 6px; padding-top: 6px; border-top: 1px dashed var(--border-color); }
.connection-row-groups__tabs { display: flex; flex-wrap: wrap; gap: 4px; }
.connection-row-groups__tab { display: inline-flex; align-items: center; gap: 5px; max-width: 100%; padding: 2px 7px; border: 1px solid var(--border-color); border-radius: 5px; background: var(--bg-subtle, #f7f9fc); color: var(--text-secondary); font: 500 11.5px/1.4 var(--font-ui); cursor: pointer; transition: border-color 140ms ease, background-color 140ms ease, color 140ms ease; }
.connection-row-groups__tab:hover,
.connection-row-groups__tab.is-active { border-color: var(--accent-color); background: color-mix(in srgb, var(--accent-color) 8%, #fff); color: var(--accent-color); }
.connection-row-groups__badge { white-space: nowrap; }
.connection-row-groups__surface { font-family: var(--font-ja); overflow-wrap: anywhere; }
.connection-row-groups__summary { margin: 0; color: var(--text-secondary); font: 12px/1.55 var(--font-ui); }
@media (prefers-reduced-motion: reduce) {
  .connection-diagrams__tool { transition: none; }
}
</style>
