<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronRight, Trash2 } from "@lucide/vue";
import type { RichTocNode } from "../../reader/ast/types";
import type { ReaderChapter } from "../../reader/document";
import type { ReaderBookmark, SavedSelection } from "../../types/reader";
import ReaderSurface from "./ReaderSurface.vue";

const props = defineProps<{
  show: boolean;
  chapters: ReaderChapter[];
  toc?: RichTocNode[];
  currentId?: string;
  currentOffset?: number;
  pageNumberForOffset?: (offset: number) => number | undefined;
  bookmarks?: ReaderBookmark[];
  selections?: SavedSelection[];
  requestedTab?: "toc" | "bookmarks" | "notes";
}>();

const emit = defineEmits<{
  close: [];
  navigate: [chapter: ReaderChapter];
  jumpToOffset: [offset: number];
  removeBookmark: [id: string];
  removeSelection: [selection: SavedSelection];
}>();

const activeTab = ref<"toc" | "bookmarks" | "notes">("toc");
const collapsedIds = ref<Set<string>>(new Set());

watch(
  () => props.requestedTab,
  (tab) => {
    if (tab) activeTab.value = tab;
  },
);

interface FlatTocItem {
  id: string;
  title: string;
  level: number;
  charOffset: number;
  hasChildren: boolean;
  collapsed: boolean;
  pageNumber?: number;
  rawChapter?: ReaderChapter;
}

const flatTocItems = computed<FlatTocItem[]>(() => {
  if (props.toc && props.toc.length > 0) {
    const out: FlatTocItem[] = [];
    const walk = (nodes: RichTocNode[], depth: number) => {
      for (const node of nodes) {
        const hasChildren = node.children.length > 0;
        const collapsed = collapsedIds.value.has(node.id);
        out.push({
          id: node.id,
          title: node.title,
          level: Math.max(1, node.level || depth + 1),
          charOffset: node.charOffset,
          hasChildren,
          collapsed,
          pageNumber: props.pageNumberForOffset?.(node.charOffset),
        });
        if (hasChildren && !collapsed) {
          walk(node.children, depth + 1);
        }
      }
    };
    walk(props.toc, 0);
    return out;
  }

  return props.chapters.map((chapter) => ({
    id: chapter.id,
    title: chapter.title,
    level: chapter.level,
    charOffset: chapter.charOffset,
    hasChildren: false,
    collapsed: false,
    pageNumber: props.pageNumberForOffset?.(chapter.charOffset),
    rawChapter: chapter,
  }));
});

const activeTocId = computed(() => {
  if (props.currentOffset === undefined || flatTocItems.value.length === 0) {
    return props.currentId;
  }
  let bestId = props.currentId;
  let bestOffset = -1;
  for (const item of flatTocItems.value) {
    if (item.charOffset <= props.currentOffset && item.charOffset >= bestOffset) {
      bestOffset = item.charOffset;
      bestId = item.id;
    }
  }
  return bestId;
});

function toggleCollapse(id: string) {
  const next = new Set(collapsedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  collapsedIds.value = next;
}

function handleTocClick(item: FlatTocItem) {
  if (item.rawChapter) {
    emit("navigate", item.rawChapter);
  } else {
    emit("jumpToOffset", item.charOffset);
  }
}
</script>

<template>
  <ReaderSurface :show="show" variant="side" side="left" title="导航" label="章节目录与书签笔记" @close="emit('close')">
    <div v-if="bookmarks !== undefined || selections !== undefined" class="nav-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        :aria-selected="activeTab === 'toc'"
        :class="{ active: activeTab === 'toc' }"
        @click="activeTab = 'toc'"
      >目录</button>
      <button
        type="button"
        role="tab"
        :aria-selected="activeTab === 'bookmarks'"
        :class="{ active: activeTab === 'bookmarks' }"
        @click="activeTab = 'bookmarks'"
      >书签 ({{ bookmarks?.length ?? 0 }})</button>
      <button
        type="button"
        role="tab"
        :aria-selected="activeTab === 'notes'"
        :class="{ active: activeTab === 'notes' }"
        @click="activeTab = 'notes'"
      >笔记 ({{ selections?.length ?? 0 }})</button>
    </div>

    <nav v-if="activeTab === 'toc'" class="nav-toc">
      <div
        v-for="(item, index) in flatTocItems"
        :key="item.id"
        class="nav-toc__row"
        :class="{ active: item.id === activeTocId }"
        :style="{ paddingLeft: `${8 + Math.max(0, item.level - 1) * 12}px` }"
      >
        <button
          v-if="item.hasChildren"
          type="button"
          class="nav-toc__toggle"
          :aria-label="item.collapsed ? '展开子章节' : '折叠子章节'"
          @click.stop="toggleCollapse(item.id)"
        >
          <ChevronRight v-if="item.collapsed" :size="13" />
          <ChevronDown v-else :size="13" />
        </button>
        <span v-else class="nav-toc__spacer"></span>
        <button type="button" class="nav-toc__btn" @click="handleTocClick(item)">
          <span class="nav-toc__idx">{{ String(index + 1).padStart(2, '0') }}</span>
          <strong class="nav-toc__title">{{ item.title }}</strong>
          <span v-if="item.pageNumber !== undefined" class="nav-toc__page">P.{{ item.pageNumber }}</span>
        </button>
      </div>
    </nav>

    <div v-else-if="activeTab === 'bookmarks'" class="nav-list">
      <p v-if="!bookmarks?.length" class="nav-empty">暂无书签，按 B 或点击页眉书签图标添加。</p>
      <div v-for="bm in bookmarks" :key="bm.id" class="nav-card">
        <button type="button" class="nav-card__body" @click="emit('jumpToOffset', bm.charOffset)">
          <strong>{{ bm.chapterTitle || "正文" }}</strong>
          <p v-if="bm.excerpt">{{ bm.excerpt }}</p>
        </button>
        <button type="button" class="nav-card__del" title="删除书签" aria-label="删除书签" @click="emit('removeBookmark', bm.id)">
          <Trash2 :size="14" />
        </button>
      </div>
    </div>

    <div v-else class="nav-list">
      <p v-if="!selections?.length" class="nav-empty">暂无划线与笔记。</p>
      <div v-for="sel in selections" :key="`${sel.start}-${sel.end}`" class="nav-card">
        <button type="button" class="nav-card__body" @click="emit('jumpToOffset', sel.start)">
          <div class="nav-card__head">
            <i class="color-dot" :class="`dot--${sel.color || 'yellow'}`"></i>
            <strong>{{ sel.surface }}</strong>
          </div>
          <p v-if="sel.note">{{ sel.note }}</p>
        </button>
        <button type="button" class="nav-card__del" title="删除笔记" aria-label="删除笔记" @click="emit('removeSelection', sel)">
          <Trash2 :size="14" />
        </button>
      </div>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.nav-tabs {
  display: flex;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--border-color);
}

.nav-tabs button {
  flex: 1;
  padding: 6px 4px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.74rem;
  cursor: pointer;
}

.nav-tabs button.active {
  background: var(--accent-light);
  color: var(--accent-color);
  font-weight: 600;
}

nav,
.nav-list {
  min-height: 0;
  padding: 8px;
  overflow-y: auto;
}

.nav-toc__row {
  display: flex;
  align-items: center;
  border-radius: 4px;
}

.nav-toc__row:hover,
.nav-toc__row.active {
  background: var(--accent-light);
  color: var(--accent-color);
}

.nav-toc__toggle,
.nav-toc__spacer {
  width: 20px;
  height: 24px;
  flex-shrink: 0;
  display: grid;
  place-items: center;
  border: 0;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.nav-toc__spacer {
  cursor: default;
}

.nav-toc__btn {
  display: grid;
  flex: 1;
  min-width: 0;
  grid-template-columns: 24px minmax(0, 1fr) auto;
  gap: 6px;
  align-items: baseline;
  padding: 8px 8px 8px 2px;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  text-align: left;
}

.nav-toc__row:not(.active) .nav-toc__btn {
  color: var(--text-secondary);
}

.nav-toc__idx,
.nav-toc__page {
  color: var(--text-muted);
  font-size: 0.68rem;
  font-variant-numeric: tabular-nums;
}

.nav-toc__title {
  overflow-wrap: anywhere;
  font-size: 0.8rem;
  font-weight: 500;
}

.nav-empty {
  padding: 20px 12px;
  color: var(--text-muted);
  font-size: 0.78rem;
  text-align: center;
}

.nav-card {
  display: flex;
  align-items: flex-start;
  gap: 4px;
  padding: 6px;
  border-radius: 6px;
}

.nav-card:hover {
  background: var(--bg-secondary);
}

.nav-card__body {
  flex: 1;
  min-width: 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.nav-card__head {
  display: flex;
  align-items: center;
  gap: 6px;
}

.nav-card__body strong {
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--text-primary);
}

.nav-card__body p {
  margin: 4px 0 0;
  color: var(--text-secondary);
  font-size: 0.74rem;
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.nav-card__del {
  flex-shrink: 0;
  padding: 4px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.nav-card__del:hover {
  color: #dc2626;
}

.color-dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
}

.dot--yellow { background: #eab308; }
.dot--green { background: #22c55e; }
.dot--blue { background: #3b82f6; }
.dot--pink { background: #ec4899; }
</style>
