<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Search,
  X,
} from "@lucide/vue";
import type { SearchViewMode } from "../../../composables/reader/useReaderSearch";
import type { SearchHitPreview } from "../../../reader/find";

const props = defineProps<{
  viewMode: SearchViewMode;
  query: string;
  caseInsensitive: boolean;
  totalMatches: number;
  truncated: boolean;
  activeIndex: number;
  previews: SearchHitPreview[];
  recentQueries: string[];
  listScrollTop: number;
}>();

const emit = defineEmits<{
  "update:query": [value: string];
  "update:caseInsensitive": [value: boolean];
  "update:listScrollTop": [value: number];
  step: [delta: -1 | 1];
  selectHit: [index: number];
  applyRecent: [query: string];
  clearRecent: [];
  setViewMode: [mode: SearchViewMode];
  close: [];
}>();

const inputRef = ref<HTMLInputElement | null>(null);
const listRef = ref<HTMLElement | null>(null);

watch(
  () => props.viewMode,
  (mode) => {
    if (mode === "expanded") {
      void nextTick(() => {
        inputRef.value?.focus();
        inputRef.value?.select();
        if (listRef.value && props.listScrollTop > 0) {
          listRef.value.scrollTop = props.listScrollTop;
        }
      });
    }
  },
);

watch(
  () => props.activeIndex,
  (idx) => {
    if (props.viewMode !== "expanded") return;
    void nextTick(() => {
      const activeEl = listRef.value?.querySelector<HTMLElement>(`[data-hit-index="${idx}"]`);
      activeEl?.scrollIntoView({ block: "nearest" });
    });
  },
);

function onListScroll(event: Event) {
  emit("update:listScrollTop", (event.target as HTMLElement).scrollTop);
}

function onInputKeydown(event: KeyboardEvent) {
  if (event.key === "Enter") {
    event.preventDefault();
    emit("step", event.shiftKey ? -1 : 1);
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("close");
  }
}
</script>

<template>
  <!-- 紧凑胶囊态：翻页时不遮挡正文，同时保持检索状态与快速上下跳 -->
  <div
    v-if="viewMode === 'compact'"
    class="paged-search-pill"
    role="search"
    @pointerdown.stop
    @wheel.stop
  >
    <button
      type="button"
      class="paged-search-pill__expand"
      title="展开搜索结果列表"
      @click="emit('setViewMode', 'expanded')"
    >
      <Search :size="13" />
      <span class="paged-search-pill__q">{{ query || "搜索" }}</span>
      <span class="paged-search-pill__count">
        {{ totalMatches ? `${(activeIndex % totalMatches) + 1}/${totalMatches}${truncated ? '+' : ''}` : "0" }}
      </span>
      <ChevronDown :size="13" />
    </button>
    <button type="button" class="icon-btn" :disabled="!totalMatches" title="上一个" @click="emit('step', -1)">
      <ChevronLeft :size="14" />
    </button>
    <button type="button" class="icon-btn" :disabled="!totalMatches" title="下一个" @click="emit('step', 1)">
      <ChevronRight :size="14" />
    </button>
    <button type="button" class="icon-btn" title="关闭搜索" aria-label="关闭搜索" @click="emit('close')">
      <X :size="14" />
    </button>
  </div>

  <!-- 展开结果列表面板（非全屏遮挡浮窗） -->
  <section
    v-else-if="viewMode === 'expanded'"
    class="paged-search-panel"
    role="search"
    aria-label="全文搜索结果"
    @pointerdown.stop
    @wheel.stop
  >
    <div class="paged-search-panel__bar">
      <div class="paged-search-panel__input-wrap">
        <Search :size="14" class="paged-search-panel__icon" />
        <input
          ref="inputRef"
          :value="query"
          type="search"
          placeholder="搜索全书正文..."
          @input="emit('update:query', ($event.target as HTMLInputElement).value)"
          @keydown="onInputKeydown"
        />
        <button
          type="button"
          class="case-btn"
          :class="{ active: !caseInsensitive }"
          :title="caseInsensitive ? '当前忽略大小写，点击区分大小写' : '当前区分大小写，点击忽略大小写'"
          @click="emit('update:caseInsensitive', !caseInsensitive)"
        >Aa</button>
      </div>
      <div class="paged-search-panel__nav">
        <button type="button" class="icon-btn" :disabled="!totalMatches" title="上一个 (Shift+Enter)" @click="emit('step', -1)">
          <ChevronLeft :size="15" />
        </button>
        <button type="button" class="icon-btn" :disabled="!totalMatches" title="下一个 (Enter)" @click="emit('step', 1)">
          <ChevronRight :size="15" />
        </button>
        <button type="button" class="icon-btn" title="收起为紧凑条" aria-label="收起列表" @click="emit('setViewMode', 'compact')">
          <ChevronUp :size="15" />
        </button>
        <button type="button" class="icon-btn" title="关闭搜索 (Esc)" aria-label="关闭搜索" @click="emit('close')">
          <X :size="15" />
        </button>
      </div>
    </div>

    <div v-if="query.trim()" class="paged-search-panel__status">
      <span>
        {{ totalMatches ? `第 ${(activeIndex % totalMatches) + 1} / ${totalMatches} 条` : "无匹配结果" }}
      </span>
      <span v-if="truncated" class="paged-search-panel__trunc">仅展示前 500 条</span>
    </div>

    <!-- 最近搜索词 -->
    <div v-if="!query.trim() && recentQueries.length" class="paged-search-panel__recent">
      <div class="paged-search-panel__recent-head">
        <span>最近搜索</span>
        <button type="button" class="link-btn" @click="emit('clearRecent')">清空</button>
      </div>
      <div class="paged-search-panel__chips">
        <button
          v-for="item in recentQueries"
          :key="item"
          type="button"
          class="recent-chip"
          @click="emit('applyRecent', item)"
        >{{ item }}</button>
      </div>
    </div>

    <!-- 命中结果列表 -->
    <div
      v-else-if="query.trim()"
      ref="listRef"
      class="paged-search-panel__list"
      @scroll="onListScroll"
    >
      <p v-if="!previews.length" class="paged-search-panel__empty">未找到包含“{{ query.trim() }}”的段落。</p>
      <button
        v-for="hit in previews"
        :key="hit.index"
        type="button"
        class="search-hit-item"
        :class="{ active: hit.index === activeIndex % Math.max(1, totalMatches) }"
        :data-hit-index="hit.index"
        @click="emit('selectHit', hit.index)"
      >
        <div class="search-hit-item__meta">
          <span class="search-hit-item__chapter">{{ hit.chapterTitle }}</span>
          <span v-if="hit.pageNumber !== undefined" class="search-hit-item__page">P.{{ hit.pageNumber }}</span>
        </div>
        <div class="search-hit-item__snippet">
          <span>{{ hit.before }}</span><mark>{{ hit.match }}</mark><span>{{ hit.after }}</span>
        </div>
      </button>
    </div>
  </section>
</template>

<style scoped>
.paged-search-pill {
  position: absolute;
  top: 10px;
  right: 14px;
  z-index: 42;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  max-width: min(300px, calc(100% - 28px));
  padding: 4px 6px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
}

.paged-search-pill__expand {
  display: inline-flex;
  min-width: 0;
  align-items: center;
  gap: 5px;
  padding: 2px 6px;
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--text-primary);
  font-size: 0.74rem;
  cursor: pointer;
}

.paged-search-pill__expand:hover {
  background: var(--bg-secondary);
}

.paged-search-pill__q {
  max-width: 110px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.paged-search-pill__count {
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
}

.paged-search-panel {
  position: absolute;
  top: 10px;
  right: 14px;
  z-index: 42;
  display: flex;
  width: min(360px, calc(100% - 28px));
  max-height: min(68vh, 520px);
  flex-direction: column;
  border: 1px solid var(--border-color);
  border-radius: 10px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  overflow: hidden;
}

.paged-search-panel__bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 8px 8px 8px 10px;
  border-bottom: 1px solid var(--border-color);
}

.paged-search-panel__input-wrap {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  gap: 6px;
  padding: 0 6px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-secondary);
}

.paged-search-panel__icon {
  flex-shrink: 0;
  color: var(--text-muted);
}

.paged-search-panel__input-wrap input {
  width: 100%;
  min-width: 0;
  padding: 5px 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  font-size: 0.8rem;
  outline: none;
}

.case-btn {
  flex-shrink: 0;
  padding: 1px 5px;
  border: 1px solid transparent;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.68rem;
  font-weight: 600;
  cursor: pointer;
}

.case-btn.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
}

.paged-search-panel__nav {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 1px;
}

.icon-btn {
  display: grid;
  width: 26px;
  height: 26px;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}

.icon-btn:hover:not(:disabled) {
  background: var(--bg-secondary);
  color: var(--text-primary);
}

.icon-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.paged-search-panel__status {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 5px 12px;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-secondary);
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
}

.paged-search-panel__trunc {
  color: var(--accent-color);
}

.paged-search-panel__recent {
  padding: 10px 12px;
}

.paged-search-panel__recent-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
  color: var(--text-muted);
  font-size: 0.72rem;
}

.link-btn {
  border: 0;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.7rem;
  cursor: pointer;
}

.link-btn:hover {
  color: var(--accent-color);
}

.paged-search-panel__chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.recent-chip {
  max-width: 150px;
  overflow: hidden;
  padding: 3px 9px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.74rem;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}

.recent-chip:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.paged-search-panel__list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 6px;
}

.paged-search-panel__empty {
  margin: 0;
  padding: 24px 12px;
  color: var(--text-muted);
  font-size: 0.78rem;
  text-align: center;
}

.search-hit-item {
  display: block;
  width: 100%;
  padding: 7px 9px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.search-hit-item:hover {
  background: var(--bg-secondary);
}

.search-hit-item.active {
  border-color: color-mix(in srgb, var(--accent-color) 45%, transparent);
  background: var(--accent-light);
}

.search-hit-item__meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 3px;
  font-size: 0.7rem;
  color: var(--text-muted);
}

.search-hit-item__chapter {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.search-hit-item__page {
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
}

.search-hit-item__snippet {
  font-size: 0.78rem;
  line-height: 1.48;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}

.search-hit-item__snippet mark {
  padding: 0 2px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--accent-color) 24%, transparent);
  color: var(--text-primary);
  font-weight: 600;
}
</style>
