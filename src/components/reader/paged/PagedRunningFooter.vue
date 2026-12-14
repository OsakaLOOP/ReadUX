<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { ReaderStatusBarMode } from "../../../reader/reading";

const props = defineProps<{
  mode: ReaderStatusBarMode;
  showClock: boolean;
  sectionPage: number;
  sectionTotalPages: number;
  bookPage: number;
  bookTotalPages: number;
  percent: number;
  remainingLabel: string;
}>();

const emit = defineEmits<{
  openJump: [];
  revealChrome: [];
}>();

const clockText = ref("");
let clockTimer: number | null = null;

function updateClock() {
  const now = new Date();
  clockText.value = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

onMounted(() => {
  updateClock();
  clockTimer = window.setInterval(updateClock, 30_000);
});

onBeforeUnmount(() => {
  if (clockTimer !== null) window.clearInterval(clockTimer);
});

const percentText = computed(() => `${Math.round(props.percent * 100)}%`);
</script>

<template>
  <div v-if="mode !== 'off'" class="paged-running-footer" :class="`is-${mode}`">
    <div class="paged-running-footer__left">
      <button
        type="button"
        class="paged-running-footer__btn"
        title="点击直达页码或百分比 (Ctrl+G)"
        @pointerdown.stop
        @pointerup.stop
        @click.stop="emit('openJump')"
      >
        <template v-if="mode === 'full'">
          <span>本章 {{ sectionPage }}/{{ sectionTotalPages }}</span>
          <span class="sep">·</span>
          <span>全书 {{ bookPage }}/{{ bookTotalPages }} ({{ percentText }})</span>
        </template>
        <template v-else>
          <span>{{ bookPage }}/{{ bookTotalPages }} ({{ percentText }})</span>
        </template>
      </button>
    </div>

    <div class="paged-running-footer__right">
      <span v-if="mode === 'full'" class="paged-running-footer__remain">剩余 {{ remainingLabel }}</span>
      <span v-if="mode === 'full' && showClock && clockText" class="sep">·</span>
      <button
        v-if="showClock && clockText"
        type="button"
        class="paged-running-footer__clock"
        title="呼出阅读控制栏 (M)"
        @pointerdown.stop
        @pointerup.stop
        @click.stop="emit('revealChrome')"
      >{{ clockText }}</button>
    </div>
  </div>
</template>

<style scoped>
.paged-running-footer {
  position: absolute;
  right: var(--page-pad-x, 36px);
  bottom: 0;
  left: var(--page-pad-x, 36px);
  z-index: 4;
  display: flex;
  height: 24px;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  color: var(--text-muted);
  font-size: 0.69rem;
  font-variant-numeric: tabular-nums;
  opacity: 0.82;
  pointer-events: none;
  user-select: none;
  contain: layout style;
}

.paged-running-footer__left,
.paged-running-footer__right {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 6px;
}

.paged-running-footer__btn,
.paged-running-footer__clock {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 1px 4px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
  pointer-events: auto;
}

.paged-running-footer__btn:hover,
.paged-running-footer__clock:hover {
  background: var(--bg-secondary);
  color: var(--text-primary);
}

.paged-running-footer__remain {
  white-space: nowrap;
}

.sep {
  opacity: 0.55;
}

@media (max-width: 640px) {
  .paged-running-footer__remain,
  .paged-running-footer__right .sep {
    display: none;
  }
}
</style>
