<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp } from "@lucide/vue";
import type { DictionaryExample } from "../../types";

const props = defineProps<{
  examples: DictionaryExample[];
}>();

const pageSize = 2;
const expanded = ref(false);
const page = ref(0);
const direction = ref<"next" | "previous">("next");
const navigationSide = ref<"previous" | "next" | null>(null);
const totalPages = computed(() => Math.max(1, Math.ceil(props.examples.length / pageSize)));
const visibleExamples = computed(() => {
  if (expanded.value) return props.examples;
  const start = page.value * pageSize;
  return props.examples.slice(start, start + pageSize);
});
const transitionName = computed(() => {
  if (expanded.value) return "example-expand";
  return direction.value === "next" ? "example-page-next" : "example-page-previous";
});

watch(() => props.examples.length, () => {
  page.value = Math.min(page.value, totalPages.value - 1);
  if (props.examples.length <= pageSize) expanded.value = false;
});

function showPrevious() {
  if (page.value <= 0) return;
  direction.value = "previous";
  page.value -= 1;
}

function showNext() {
  if (page.value >= totalPages.value - 1) return;
  direction.value = "next";
  page.value += 1;
}

function toggleExpanded() {
  expanded.value = !expanded.value;
  navigationSide.value = null;
}

function updateNavigationSide(event: PointerEvent) {
  if (expanded.value || props.examples.length <= pageSize || event.pointerType === "touch") {
    navigationSide.value = null;
    return;
  }
  const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
  const activationWidth = Math.min(72, Math.max(48, bounds.width * 0.16));
  const offset = event.clientX - bounds.left;
  if (offset <= activationWidth && page.value > 0) {
    navigationSide.value = "previous";
  } else if (offset >= bounds.width - activationWidth && page.value < totalPages.value - 1) {
    navigationSide.value = "next";
  } else {
    navigationSide.value = null;
  }
}
</script>

<template>
  <section class="example-browser" :class="{ 'is-expanded': expanded }" :aria-label="`例句，共 ${examples.length} 条`">
    <div v-if="examples.length > pageSize" class="example-browser__status" aria-live="polite">
      {{ expanded ? `共 ${examples.length} 条` : `${page + 1}/${totalPages}` }}
    </div>

    <div class="example-browser__viewport" @pointermove="updateNavigationSide" @pointerleave="navigationSide = null">
      <Transition :name="transitionName" mode="out-in">
        <div :key="expanded ? 'expanded' : `page-${page}`" class="example-browser__page">
          <blockquote v-for="(example, index) in visibleExamples" :key="`${expanded ? index : page * pageSize + index}:${example.source.html}`" class="example-pair">
            <div class="example-source" :lang="example.source.lang || 'ja'" v-html="example.source.html"></div>
            <div v-if="example.translation" class="example-translation" :lang="example.translation.lang || 'zh-CN'" v-html="example.translation.html"></div>
            <div v-if="example.note" class="example-note" :lang="example.note.lang || undefined" v-html="example.note.html"></div>
          </blockquote>
        </div>
      </Transition>

      <template v-if="examples.length > pageSize && !expanded">
        <button type="button" class="example-browser__nav example-browser__nav--previous" :class="{ 'is-visible': navigationSide === 'previous' }" :disabled="page === 0" aria-label="上一页例句" @click="showPrevious">
          <ChevronLeft :size="21" aria-hidden="true" />
        </button>
        <button type="button" class="example-browser__nav example-browser__nav--next" :class="{ 'is-visible': navigationSide === 'next' }" :disabled="page === totalPages - 1" aria-label="下一页例句" @click="showNext">
          <ChevronRight :size="21" aria-hidden="true" />
        </button>
      </template>
    </div>

    <footer v-if="examples.length > pageSize" class="example-browser__controls">
      <button type="button" class="example-browser__toggle" :aria-expanded="expanded" @click="toggleExpanded">
        <ChevronUp v-if="expanded" :size="14" aria-hidden="true" />
        <ChevronDown v-else :size="14" aria-hidden="true" />
        {{ expanded ? "折叠" : "展开" }}
      </button>
    </footer>
  </section>
</template>

<style scoped>
.example-browser {
  --example-nav-width: clamp(42px, 12%, 68px);
  min-width: 0;
  margin-top: 7px;
  overflow: hidden;
}

.example-browser__status {
  min-height: 1.25rem;
  margin-bottom: 3px;
  color: var(--dictionary-muted, var(--text-secondary));
  font: 0.68rem/1.25rem var(--font-ui);
  text-align: center;
  font-variant-numeric: tabular-nums;
}

.example-browser__viewport {
  position: relative;
  min-width: 0;
  overflow: hidden;
}

.example-browser__page {
  display: grid;
  gap: 6px;
}

.example-pair {
  margin: 0;
  padding: 6px 8px;
  border-left: 2px solid var(--border-color);
  background: color-mix(in srgb, var(--bg-secondary) 55%, transparent);
}

.example-source {
  color: var(--dictionary-secondary, var(--text-primary));
  font-family: var(--font-ja);
}

.example-translation {
  margin-top: 2px;
  color: var(--dictionary-muted, var(--text-secondary));
  font-family: var(--font-zh);
}

.example-note {
  margin-top: 5px;
  color: var(--dictionary-muted, var(--text-secondary));
  font-size: 0.78rem;
  font-family: var(--font-zh);
}

.example-browser__nav {
  position: absolute;
  z-index: 2;
  inset-block: 0;
  display: flex;
  align-items: center;
  width: var(--example-nav-width);
  border: 0;
  padding: 0 7px;
  color: color-mix(in srgb, #9a742c 78%, var(--dictionary-muted, var(--text-secondary)));
  opacity: 0.62;
  pointer-events: auto;
  background: transparent;
  cursor: pointer;
  transition: color 140ms ease, opacity 140ms ease, background 160ms ease;
}

.example-browser__nav--previous {
  left: 0;
  justify-content: flex-start;
}

.example-browser__nav--next {
  right: 0;
  justify-content: flex-end;
}

.example-browser__nav.is-visible:not(:disabled),
.example-browser__nav:hover:not(:disabled),
.example-browser__nav:focus-visible {
  opacity: 1;
  color: var(--accent-color);
}

.example-browser__nav:disabled {
  opacity: 0;
  pointer-events: none;
}

.example-browser__controls {
  display: flex;
  justify-content: flex-end;
  align-items: center;
  margin-top: 6px;
  color: var(--dictionary-muted, var(--text-secondary));
  font: 0.68rem/1.3 var(--font-ui);
}

.example-browser__controls button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 24px;
  border: 1px solid color-mix(in srgb, var(--border-color) 84%, transparent);
  border-radius: 999px;
  padding: 2px 8px;
  background: color-mix(in srgb, var(--bg-card) 78%, transparent);
  color: var(--dictionary-secondary, var(--text-primary));
  cursor: pointer;
}

.example-browser__controls button:hover {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
}

.example-browser__toggle {
  gap: 3px;
  margin-left: auto;
}
</style>
