<script setup lang="ts">
import { ref } from "vue";
import { ChevronDown, ChevronUp, Search, X } from "@lucide/vue";
import ReaderSurface from "./ReaderSurface.vue";

defineProps<{
  show: boolean;
  query: string;
  statusLabel: string;
  hasMatches: boolean;
}>();

const emit = defineEmits<{
  close: [];
  "update:query": [value: string];
  clear: [];
  navigate: [delta: -1 | 1];
}>();

const inputRef = ref<HTMLInputElement | null>(null);

defineExpose({
  focusInput: () => inputRef.value?.focus(),
  selectInput: () => inputRef.value?.select(),
});
</script>

<template>
  <ReaderSurface
    :show="show"
    variant="modal"
    title="全文查找"
    label="全文查找"
    @close="emit('close')"
  >
    <div class="reader-find">
      <div class="reader-find__form">
        <Search :size="17" aria-hidden="true" />
        <input
          ref="inputRef"
          :value="query"
          type="search"
          autocomplete="off"
          spellcheck="false"
          aria-label="全文查找"
          placeholder="全文查找"
          @input="emit('update:query', ($event.target as HTMLInputElement).value)"
          @keydown.enter.prevent="emit('navigate', $event.shiftKey ? -1 : 1)"
        />
        <button
          v-if="query"
          type="button"
          title="清除查找"
          aria-label="清除查找"
          @click="emit('clear')"
        >
          <X :size="16" aria-hidden="true" />
        </button>
      </div>
      <div class="reader-find__footer">
        <span aria-live="polite">{{ statusLabel }}</span>
        <div class="reader-find__navigation">
          <button
            type="button"
            title="上一个匹配项"
            aria-label="上一个匹配项"
            :disabled="!hasMatches"
            @click="emit('navigate', -1)"
          >
            <ChevronUp :size="17" aria-hidden="true" />
          </button>
          <button
            type="button"
            title="下一个匹配项"
            aria-label="下一个匹配项"
            :disabled="!hasMatches"
            @click="emit('navigate', 1)"
          >
            <ChevronDown :size="17" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.reader-find {
  display: grid;
  gap: 10px;
  padding: 8px 18px 16px;
}
.reader-find__form {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 7px;
  padding: 3px 7px;
  border: 1px solid var(--border-color);
  border-radius: var(--radius-sm);
  background: var(--bg-secondary);
  color: var(--text-muted);
}
.reader-find__form:focus-within {
  border-color: var(--accent-color);
  box-shadow: 0 0 0 2px var(--accent-light);
}
.reader-find__form input {
  min-width: 0;
  flex: 1;
  padding: 6px 2px;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text-primary);
  font: 0.92rem/1.4 var(--font-ja);
}
.reader-find__form input::-webkit-search-cancel-button {
  display: none;
}
.reader-find__form button,
.reader-find__navigation button {
  display: grid;
  width: 28px;
  height: 28px;
  flex: 0 0 auto;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.reader-find__form button:hover,
.reader-find__navigation button:hover:not(:disabled) {
  background: var(--accent-light);
  color: var(--accent-color);
}
.reader-find__navigation button:disabled {
  cursor: default;
  opacity: 0.38;
}
.reader-find__footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--text-muted);
  font-size: 0.76rem;
}
.reader-find__navigation {
  display: flex;
  gap: 2px;
}
</style>
