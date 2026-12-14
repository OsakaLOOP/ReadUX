<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { X } from "@lucide/vue";
import { parseJumpInput } from "../../../reader/paged/navigation";

const props = defineProps<{
  show: boolean;
  currentPage: number;
  totalPages: number;
  totalChars: number;
  currentPercent: number;
  resolveChapterByPage: (pageNumber: number) => string;
  resolveChapterByOffset: (charOffset: number) => string;
}>();

const emit = defineEmits<{
  close: [];
  jumpPage: [globalPageIndex: number];
  jumpOffset: [charOffset: number];
}>();

const mode = ref<"page" | "percent">("page");
const draft = ref("");
const inputRef = ref<HTMLInputElement | null>(null);

watch(
  () => props.show,
  (open) => {
    if (open) {
      mode.value = "page";
      draft.value = String(props.currentPage);
      void nextTick(() => {
        inputRef.value?.focus();
        inputRef.value?.select();
      });
    }
  },
);

watch(mode, (nextMode) => {
  draft.value = nextMode === "page"
    ? String(props.currentPage)
    : String(Math.round(props.currentPercent * 100));
  void nextTick(() => {
    inputRef.value?.focus();
    inputRef.value?.select();
  });
});

const parsed = computed(() =>
  parseJumpInput(draft.value, mode.value, props.totalPages, props.totalChars),
);

const previewLabel = computed(() => {
  const res = parsed.value;
  if (res.kind === "invalid") return res.reason;
  if (res.kind === "page") {
    const chapter = props.resolveChapterByPage(res.pageNumber);
    return `第 ${res.pageNumber} 页 · ${chapter}`;
  }
  const chapter = props.resolveChapterByOffset(res.charOffset);
  return `${res.percent.toFixed(res.percent % 1 === 0 ? 0 : 1)}% · ${chapter}`;
});

function submit() {
  const res = parsed.value;
  if (res.kind === "invalid") return;
  if (res.kind === "page") {
    emit("jumpPage", res.globalPageIndex);
  } else {
    emit("jumpOffset", res.charOffset);
  }
  emit("close");
}
</script>

<template>
  <div
    v-if="show"
    class="page-jump-popover"
    role="dialog"
    aria-label="跳转到指定位置"
    @pointerdown.stop
    @wheel.stop
  >
    <div class="page-jump-popover__head">
      <div class="page-jump-popover__tabs" role="tablist">
        <button
          type="button"
          role="tab"
          :aria-selected="mode === 'page'"
          :class="{ active: mode === 'page' }"
          @click="mode = 'page'"
        >页码</button>
        <button
          type="button"
          role="tab"
          :aria-selected="mode === 'percent'"
          :class="{ active: mode === 'percent' }"
          @click="mode = 'percent'"
        >百分比</button>
      </div>
      <button type="button" class="page-jump-popover__close" aria-label="关闭" @click="emit('close')">
        <X :size="14" />
      </button>
    </div>

    <form class="page-jump-popover__form" @submit.prevent="submit">
      <div class="page-jump-popover__field">
        <input
          ref="inputRef"
          v-model="draft"
          type="text"
          inputmode="decimal"
          :placeholder="mode === 'page' ? `1–${totalPages}` : '0–100'"
          @keydown.esc.stop.prevent="emit('close')"
        />
        <span class="page-jump-popover__unit">{{ mode === 'page' ? `/ ${totalPages}` : '%' }}</span>
      </div>
      <button type="submit" class="page-jump-popover__submit" :disabled="parsed.kind === 'invalid'">
        跳转
      </button>
    </form>

    <p class="page-jump-popover__hint" :class="{ 'is-error': parsed.kind === 'invalid' }">
      {{ previewLabel }}
    </p>
  </div>
</template>

<style scoped>
.page-jump-popover {
  position: absolute;
  bottom: 58px;
  left: 50%;
  z-index: 65;
  transform: translateX(-50%);
  width: min(296px, calc(100% - 24px));
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 10px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
}

.page-jump-popover__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
}

.page-jump-popover__tabs {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: 6px;
  background: var(--bg-secondary);
}

.page-jump-popover__tabs button {
  padding: 3px 10px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.72rem;
  cursor: pointer;
}

.page-jump-popover__tabs button.active {
  background: var(--bg-primary);
  color: var(--accent-color);
  font-weight: 600;
}

.page-jump-popover__close {
  display: grid;
  width: 24px;
  height: 24px;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.page-jump-popover__close:hover {
  background: var(--bg-secondary);
  color: var(--text-primary);
}

.page-jump-popover__form {
  display: flex;
  align-items: center;
  gap: 6px;
}

.page-jump-popover__field {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  padding: 0 8px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-secondary);
}

.page-jump-popover__field input {
  width: 100%;
  min-width: 0;
  padding: 5px 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  font-size: 0.82rem;
  font-variant-numeric: tabular-nums;
  outline: none;
}

.page-jump-popover__unit {
  flex-shrink: 0;
  color: var(--text-muted);
  font-size: 0.74rem;
  font-variant-numeric: tabular-nums;
}

.page-jump-popover__submit {
  flex-shrink: 0;
  padding: 5px 12px;
  border: 0;
  border-radius: 6px;
  background: var(--accent-color);
  color: #fff;
  font-size: 0.76rem;
  cursor: pointer;
}

.page-jump-popover__submit:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.page-jump-popover__hint {
  margin: 6px 0 0;
  overflow: hidden;
  color: var(--text-muted);
  font-size: 0.72rem;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.page-jump-popover__hint.is-error {
  color: #dc2626;
}
</style>
