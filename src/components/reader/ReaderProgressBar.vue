<script setup lang="ts">
import { ref, watch } from "vue";
import { Undo2 } from "@lucide/vue";

const props = defineProps<{
  percent: number;
  currentChapter: string;
  remainingLabel: string;
  completionLabel: string;
  sectionPage?: number;
  sectionTotalPages?: number;
  bookPage?: number;
  bookTotalPages?: number;
  canReturnHistory?: boolean;
  historyLabel?: string;
}>();

const emit = defineEmits<{
  seekPage: [globalPageIndex: number];
  returnHistory: [];
}>();

const dragging = ref(false);
const draftPage = ref(0);

watch(
  () => props.bookPage,
  (val) => {
    if (!dragging.value && val !== undefined) {
      draftPage.value = val;
    }
  },
  { immediate: true },
);

function onSliderInput(event: Event) {
  dragging.value = true;
  draftPage.value = Number((event.target as HTMLInputElement).value);
}

function onSliderCommit() {
  if (!dragging.value) return;
  dragging.value = false;
  emit("seekPage", Math.max(0, draftPage.value - 1));
}
</script>

<template>
  <footer class="reading-progress" aria-label="阅读进度">
    <div v-if="bookTotalPages && bookTotalPages > 1" class="scrubber-wrap">
      <input
        class="progress-slider"
        type="range"
        min="1"
        :max="bookTotalPages"
        :value="dragging ? draftPage : (bookPage || 1)"
        aria-label="拖动寻页"
        @input="onSliderInput"
        @change="onSliderCommit"
      />
    </div>
    <div v-else class="progress-track">
      <i :style="{ width: `${Math.min(100, Math.max(0, percent * 100))}%` }"></i>
    </div>

    <div class="progress-copy">
      <button
        v-if="canReturnHistory"
        type="button"
        class="history-back-btn"
        :title="historyLabel ? `返回：${historyLabel}` : '返回原处 (Alt+←)'"
        @click="emit('returnHistory')"
      >
        <Undo2 :size="13" />
        <span>返回原处</span>
      </button>
      <strong>{{ currentChapter || '正文' }}</strong>
      <span v-if="sectionPage && sectionTotalPages">本章 {{ sectionPage }}/{{ sectionTotalPages }} 页</span>
      <span v-if="bookPage && bookTotalPages">全书 {{ dragging ? draftPage : bookPage }}/{{ bookTotalPages }} 页</span>
      <span>{{ Math.round(percent * 100) }}%</span>
      <span>{{ remainingLabel }}</span>
      <span>预计 {{ completionLabel }} 完成</span>
    </div>
  </footer>
</template>

<style scoped>
.reading-progress {
  position: absolute;
  z-index: 35;
  right: 0;
  bottom: 0;
  left: 0;
  background: color-mix(in srgb, var(--bg-primary) 94%, transparent);
  backdrop-filter: blur(10px);
}

.progress-track {
  height: 2px;
  background: var(--border-color);
}

.progress-track i {
  display: block;
  height: 100%;
  background: var(--accent-color);
}

.scrubber-wrap {
  padding: 2px 16px 0;
}

.progress-slider {
  display: block;
  width: 100%;
  height: 12px;
  margin: 0;
  accent-color: var(--accent-color);
  cursor: pointer;
}

.progress-copy {
  display: flex;
  min-height: 30px;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 4px 16px;
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
}

.history-back-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.68rem;
  cursor: pointer;
}

.history-back-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.progress-copy strong {
  max-width: min(320px, 28vw);
  overflow: hidden;
  color: var(--text-secondary);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.progress-copy span + span::before {
  content: "·";
  margin-right: 10px;
}

@media (max-width: 640px) {
  .progress-copy span:last-child {
    display: none;
  }
}
</style>
