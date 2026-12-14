<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type { ScrubberTick } from "../../../reader/paged/navigation";

export interface ScrubberPreviewInfo {
  pageNumber: number;
  totalPages: number;
  percent: number;
  chapterTitle: string;
  deltaPages: number;
}

const props = defineProps<{
  bookPage: number;
  bookTotalPages: number;
  ticks: ScrubberTick[];
  resolvePreview: (targetPageNumber: number) => ScrubberPreviewInfo;
}>();

const emit = defineEmits<{
  seekPage: [globalPageIndex: number];
  draggingChange: [dragging: boolean];
}>();

const wrapRef = ref<HTMLElement | null>(null);
const dragging = ref(false);
const hovering = ref(false);
const draftPage = ref(props.bookPage);
const hoverPage = ref(props.bookPage);

watch(
  () => props.bookPage,
  (val) => {
    if (!dragging.value) {
      draftPage.value = val;
    }
  },
);

watch(dragging, (val) => {
  emit("draggingChange", val);
});

const activePreviewPage = computed(() => {
  if (dragging.value) return draftPage.value;
  if (hovering.value) return hoverPage.value;
  return null;
});

const preview = computed<ScrubberPreviewInfo | null>(() => {
  const page = activePreviewPage.value;
  if (page === null) return null;
  return props.resolvePreview(page);
});

const previewPercent = computed(() => {
  const page = activePreviewPage.value;
  if (page === null || props.bookTotalPages <= 1) return 0;
  return Math.max(0, Math.min(100, ((page - 1) / (props.bookTotalPages - 1)) * 100));
});

const deltaLabel = computed(() => {
  const d = preview.value?.deltaPages ?? 0;
  if (d === 0) return "当前页";
  return d > 0 ? `前进 ${d} 页` : `后退 ${Math.abs(d)} 页`;
});

function onSliderInput(event: Event) {
  dragging.value = true;
  draftPage.value = Number((event.target as HTMLInputElement).value);
}

function onSliderCommit() {
  if (!dragging.value) return;
  dragging.value = false;
  emit("seekPage", Math.max(0, draftPage.value - 1));
}

function onPointerMove(event: PointerEvent) {
  const el = wrapRef.value;
  if (!el || props.bookTotalPages <= 1) return;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0) return;
  const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
  hoverPage.value = 1 + Math.round(ratio * (props.bookTotalPages - 1));
  hovering.value = true;
}

function onPointerLeave() {
  hovering.value = false;
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && dragging.value) {
    event.preventDefault();
    event.stopPropagation();
    dragging.value = false;
    draftPage.value = props.bookPage;
  }
}

onBeforeUnmount(() => {
  if (dragging.value) emit("draggingChange", false);
});
</script>

<template>
  <div
    ref="wrapRef"
    class="chapter-scrubber"
    @pointermove="onPointerMove"
    @pointerleave="onPointerLeave"
  >
    <div
      v-if="preview"
      class="chapter-scrubber__tooltip"
      :style="{ left: `${Math.max(8, Math.min(92, previewPercent))}%` }"
      role="status"
    >
      <strong class="chapter-scrubber__chapter">{{ preview.chapterTitle }}</strong>
      <div class="chapter-scrubber__meta">
        <span>第 {{ preview.pageNumber }}/{{ preview.totalPages }} 页 ({{ Math.round(preview.percent * 100) }}%)</span>
        <span>·</span>
        <span>{{ deltaLabel }}</span>
      </div>
    </div>

    <div class="chapter-scrubber__track-wrap">
      <div class="chapter-scrubber__ticks" aria-hidden="true">
        <span
          v-for="tick in ticks"
          :key="tick.id"
          class="chapter-scrubber__tick"
          :style="{ left: `${tick.percent}%` }"
        />
      </div>
      <input
        class="chapter-scrubber__input"
        type="range"
        min="1"
        :max="Math.max(1, bookTotalPages)"
        :value="dragging ? draftPage : bookPage"
        aria-label="拖动寻页"
        @input="onSliderInput"
        @change="onSliderCommit"
        @keydown="onKeydown"
      />
    </div>
  </div>
</template>

<style scoped>
.chapter-scrubber {
  position: relative;
  flex: 1 1 auto;
  min-width: 100px;
}

.chapter-scrubber__tooltip {
  position: absolute;
  bottom: calc(100% + 12px);
  z-index: 10;
  transform: translateX(-50%);
  max-width: min(280px, 76vw);
  padding: 6px 10px;
  border: 1px solid var(--border-color);
  border-radius: 7px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  pointer-events: none;
  white-space: nowrap;
}

.chapter-scrubber__chapter {
  display: block;
  overflow: hidden;
  color: var(--text-primary);
  font-size: 0.74rem;
  font-weight: 600;
  text-overflow: ellipsis;
}

.chapter-scrubber__meta {
  display: flex;
  align-items: center;
  gap: 5px;
  margin-top: 2px;
  color: var(--text-muted);
  font-size: 0.68rem;
  font-variant-numeric: tabular-nums;
}

.chapter-scrubber__track-wrap {
  position: relative;
  display: flex;
  height: 18px;
  align-items: center;
}

.chapter-scrubber__ticks {
  position: absolute;
  right: 7px;
  left: 7px;
  top: 50%;
  height: 6px;
  transform: translateY(-50%);
  pointer-events: none;
}

.chapter-scrubber__tick {
  position: absolute;
  top: 0;
  width: 2px;
  height: 6px;
  transform: translateX(-50%);
  border-radius: 1px;
  background: color-mix(in srgb, var(--text-muted) 55%, transparent);
}

.chapter-scrubber__input {
  position: relative;
  z-index: 2;
  display: block;
  width: 100%;
  height: 16px;
  margin: 0;
  accent-color: var(--accent-color);
  cursor: pointer;
}
</style>
