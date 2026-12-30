<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  BookOpenText,
  Check,
  Copy,
  MoveHorizontal,
  Search,
  StickyNote,
  X,
} from "@lucide/vue";
import type { BookWritingMode } from "../../../reader/ast/types";
import { copyTextToClipboard } from "../../../reader/exportNotes";
import type { HighlightColor } from "../../../types/reader";

const HIGHLIGHT_COLORS: Array<{ id: HighlightColor; label: string; hex: string }> = [
  { id: "yellow", label: "黄色", hex: "#eab308" },
  { id: "green", label: "绿色", hex: "#22c55e" },
  { id: "blue", label: "蓝色", hex: "#3b82f6" },
  { id: "pink", label: "粉色", hex: "#ec4899" },
];

const props = defineProps<{
  surface: string;
  anchorRect?: { left: number; top: number; right: number; bottom: number } | null;
  writingMode: BookWritingMode;
  canExtendCrossPage?: boolean;
}>();

const emit = defineEmits<{
  lookup: [];
  highlight: [color: HighlightColor];
  addNote: [];
  searchInBook: [];
  extendCrossPage: [];
  cancel: [];
}>();

const copied = ref(false);
let copiedTimer: number | null = null;

watch(
  () => props.surface,
  () => {
    copied.value = false;
  },
);

const charCount = computed(() => Array.from(props.surface).length);

const positionStyle = computed((): Record<string, string> => {
  const rect = props.anchorRect;
  const vw = typeof window !== "undefined" ? window.innerWidth : 1024;
  const vh = typeof window !== "undefined" ? window.innerHeight : 768;
  if (!rect) {
    return { top: "auto", bottom: "62px", left: "50%", transform: "translateX(-50%)" };
  }
  const estWidth = Math.min(440, vw - 24);
  const centerX = (rect.left + rect.right) / 2;
  const clampedLeft = Math.max(12 + estWidth / 2, Math.min(vw - 12 - estWidth / 2, centerX));
  const barHeight = 42;
  const topCandidate = rect.top - barHeight - 10;
  const top = topCandidate >= 58
    ? topCandidate
    : Math.min(vh - 76, rect.bottom + 10);
  return {
    left: `${Math.round(clampedLeft)}px`,
    top: `${Math.max(54, Math.round(top))}px`,
    bottom: "auto",
    transform: "translateX(-50%)",
  };
});

async function handleCopy() {
  const ok = await copyTextToClipboard(props.surface);
  if (!ok) return;
  copied.value = true;
  if (copiedTimer !== null) window.clearTimeout(copiedTimer);
  copiedTimer = window.setTimeout(() => {
    copied.value = false;
    copiedTimer = null;
  }, 1200);
}
</script>

<template>
  <div
    class="paged-selection-bar"
    :style="positionStyle"
    role="toolbar"
    aria-label="选区操作"
    @pointerdown.stop
    @wheel.stop
  >
    <span class="paged-selection-bar__count">{{ charCount }} 字</span>
    <span class="divider" aria-hidden="true" />

    <button type="button" class="sel-btn" title="词典与语法查询" @click="emit('lookup')">
      <BookOpenText :size="13" />
      <span>查词</span>
    </button>

    <button type="button" class="sel-btn" :title="copied ? '已复制到剪贴板' : '复制纯正文'" @click="void handleCopy()">
      <Check v-if="copied" :size="13" />
      <Copy v-else :size="13" />
      <span>{{ copied ? "已复制" : "复制" }}</span>
    </button>

    <button type="button" class="sel-btn" title="高亮并直接写笔记" @click="emit('addNote')">
      <StickyNote :size="13" />
      <span>笔记</span>
    </button>

    <button type="button" class="sel-btn" title="在全书中搜索选中内容" @click="emit('searchInBook')">
      <Search :size="13" />
      <span>搜索</span>
    </button>

    <button
      v-if="canExtendCrossPage"
      type="button"
      class="sel-btn"
      title="锁定起点，翻页后选择终点"
      @click="emit('extendCrossPage')"
    >
      <MoveHorizontal :size="13" />
      <span>跨页</span>
    </button>

    <span class="divider" aria-hidden="true" />

    <div class="color-swatches" role="group" aria-label="高亮颜色">
      <button
        v-for="c in HIGHLIGHT_COLORS"
        :key="c.id"
        type="button"
        class="swatch-btn"
        :style="{ background: c.hex }"
        :title="`高亮：${c.label}`"
        :aria-label="`高亮：${c.label}`"
        @click="emit('highlight', c.id)"
      />
    </div>

    <button type="button" class="sel-close" title="取消选区 (Esc)" aria-label="取消选区" @click="emit('cancel')">
      <X :size="14" />
    </button>
  </div>
</template>

<style scoped>
.paged-selection-bar {
  position: fixed;
  z-index: 78;
  display: inline-flex;
  max-width: calc(100vw - 24px);
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 5px 9px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  font-size: 0.74rem;
}

.paged-selection-bar__count {
  padding: 0 3px;
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.divider {
  width: 1px;
  height: 14px;
  background: var(--border-color);
}

.sel-btn {
  display: inline-flex;
  height: 24px;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--text-primary);
  font-size: 0.73rem;
  white-space: nowrap;
  cursor: pointer;
}

.sel-btn:hover {
  background: var(--bg-secondary);
  color: var(--accent-color);
}

.color-swatches {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 0 2px;
}

.swatch-btn {
  width: 15px;
  height: 15px;
  padding: 0;
  border: 1.5px solid rgba(0, 0, 0, 0.16);
  border-radius: 50%;
  cursor: pointer;
}

.swatch-btn:hover {
  transform: scale(1.12);
}

.sel-close {
  display: inline-grid;
  width: 24px;
  height: 24px;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.sel-close:hover {
  background: var(--bg-secondary);
  color: var(--text-primary);
}
</style>
