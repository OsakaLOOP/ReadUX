<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ArrowDownUp,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Download,
  Pencil,
  Search,
  Trash2,
} from "@lucide/vue";
import type { RichTocNode } from "../../reader/ast/types";
import type { ReaderChapter } from "../../reader/document";
import { formatCompactDateTime } from "../../reader/exportNotes";
import type { HighlightColor, ReaderBookmark, SavedSelection } from "../../types/reader";
import ReaderSurface from "./ReaderSurface.vue";

const COLOR_OPTIONS: Array<{ id: "all" | HighlightColor; label: string; hex?: string }> = [
  { id: "all", label: "全部" },
  { id: "yellow", label: "黄", hex: "#eab308" },
  { id: "green", label: "绿", hex: "#22c55e" },
  { id: "blue", label: "蓝", hex: "#3b82f6" },
  { id: "pink", label: "粉", hex: "#ec4899" },
];

const props = defineProps<{
  show: boolean;
  chapters: ReaderChapter[];
  toc?: RichTocNode[];
  currentId?: string;
  currentOffset?: number;
  pageNumberForOffset?: (offset: number) => number | undefined;
  chapterTitleForOffset?: (offset: number) => string;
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
  updateSelection: [selection: SavedSelection, note: string];
  exportJson: [];
  exportMarkdown: [selections: SavedSelection[]];
}>();

const activeTab = ref<"toc" | "bookmarks" | "notes">("toc");
const collapsedIds = ref<Set<string>>(new Set());

// 目录检索
const tocQuery = ref("");
// 书签筛选与排序
const bookmarkQuery = ref("");
const bookmarkSort = ref<"position" | "time">("position");
// 笔记筛选、排序与行内编辑
const noteQuery = ref("");
const noteColorFilter = ref<"all" | HighlightColor>("all");
const noteOnlyAnnotated = ref(false);
const noteSort = ref<"position" | "time">("position");
const editingNoteKey = ref<string | null>(null);
const editingNoteDraft = ref("");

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

const allParentTocIds = computed<string[]>(() => {
  if (!props.toc?.length) return [];
  const ids: string[] = [];
  const walk = (nodes: RichTocNode[]) => {
    for (const node of nodes) {
      if (node.children.length > 0) {
        ids.push(node.id);
        walk(node.children);
      }
    }
  };
  walk(props.toc);
  return ids;
});

const allTocCollapsed = computed(() =>
  allParentTocIds.value.length > 0
  && allParentTocIds.value.every((id) => collapsedIds.value.has(id)),
);

function toggleAllTocCollapse() {
  if (allTocCollapsed.value) {
    collapsedIds.value = new Set();
  } else {
    collapsedIds.value = new Set(allParentTocIds.value);
  }
}

const flatTocItems = computed<FlatTocItem[]>(() => {
  // 导航侧栏关闭时跳过目录展平与全书页码估算，避免翻页/切节时重复计算
  if (!props.show) return [];
  const q = tocQuery.value.trim().toLocaleLowerCase();

  if (props.toc && props.toc.length > 0) {
    const out: FlatTocItem[] = [];
    const matchesNodeOrDescendant = (node: RichTocNode): boolean => {
      if (!q) return true;
      if (node.title.toLocaleLowerCase().includes(q)) return true;
      return node.children.some(matchesNodeOrDescendant);
    };

    const walk = (nodes: RichTocNode[], depth: number) => {
      for (const node of nodes) {
        if (q && !matchesNodeOrDescendant(node)) continue;
        const hasChildren = node.children.length > 0;
        const collapsed = q ? false : collapsedIds.value.has(node.id);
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

  return props.chapters
    .filter((chapter) => !q || chapter.title.toLocaleLowerCase().includes(q))
    .map((chapter) => ({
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

const filteredBookmarks = computed<ReaderBookmark[]>(() => {
  const list = props.bookmarks ?? [];
  const q = bookmarkQuery.value.trim().toLocaleLowerCase();
  const filtered = q
    ? list.filter(
      (bm) =>
        bm.chapterTitle.toLocaleLowerCase().includes(q)
        || bm.excerpt.toLocaleLowerCase().includes(q),
    )
    : [...list];

  if (bookmarkSort.value === "time") {
    filtered.sort((a, b) => (b.createdAt || "").localeCompare(a.createdAt || ""));
  } else {
    filtered.sort((a, b) => a.charOffset - b.charOffset);
  }
  return filtered;
});

const filteredSelections = computed<SavedSelection[]>(() => {
  const list = props.selections ?? [];
  const q = noteQuery.value.trim().toLocaleLowerCase();
  const filtered = list.filter((sel) => {
    if (noteColorFilter.value !== "all" && (sel.color || "yellow") !== noteColorFilter.value) {
      return false;
    }
    if (noteOnlyAnnotated.value && !(sel.note && sel.note.trim())) {
      return false;
    }
    if (q) {
      const hay = `${sel.surface} ${sel.base_form} ${sel.note}`.toLocaleLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  if (noteSort.value === "time") {
    filtered.sort((a, b) => (b.created_at || "").localeCompare(a.created_at || ""));
  } else {
    filtered.sort((a, b) => a.start - b.start);
  }
  return filtered;
});

function selectionKey(sel: SavedSelection): string {
  return `${sel.start}-${sel.end}`;
}

function startEditNote(sel: SavedSelection) {
  editingNoteKey.value = selectionKey(sel);
  editingNoteDraft.value = sel.note || "";
}

function commitEditNote(sel: SavedSelection) {
  emit("updateSelection", sel, editingNoteDraft.value.trim());
  editingNoteKey.value = null;
}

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

function resolveChapterLabel(offset: number): string {
  if (props.chapterTitleForOffset) return props.chapterTitleForOffset(offset);
  let best = "";
  for (const ch of props.chapters) {
    if (ch.charOffset <= offset) best = ch.title;
    else break;
  }
  return best || "正文";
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

    <!-- 目录栏 -->
    <template v-if="activeTab === 'toc'">
      <div class="nav-toolbar">
        <div class="nav-search-box">
          <Search :size="13" />
          <input v-model="tocQuery" type="search" placeholder="筛选章节..." />
        </div>
        <button
          v-if="allParentTocIds.length > 0"
          type="button"
          class="nav-tool-btn"
          :title="allTocCollapsed ? '全部展开' : '全部折叠'"
          :aria-label="allTocCollapsed ? '全部展开' : '全部折叠'"
          @click="toggleAllTocCollapse"
        >
          <ChevronsUpDown v-if="allTocCollapsed" :size="14" />
          <ChevronsDownUp v-else :size="14" />
        </button>
      </div>

      <nav class="nav-toc">
        <p v-if="!flatTocItems.length" class="nav-empty">无匹配章节。</p>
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
    </template>

    <!-- 书签栏 -->
    <template v-else-if="activeTab === 'bookmarks'">
      <div v-if="bookmarks?.length" class="nav-toolbar">
        <div class="nav-search-box">
          <Search :size="13" />
          <input v-model="bookmarkQuery" type="search" placeholder="筛选书签..." />
        </div>
        <button
          type="button"
          class="nav-tool-btn"
          :title="bookmarkSort === 'position' ? '当前按位置排序，点击按时间排序' : '当前按时间排序，点击按位置排序'"
          @click="bookmarkSort = bookmarkSort === 'position' ? 'time' : 'position'"
        >
          <ArrowDownUp :size="13" />
          <span>{{ bookmarkSort === "position" ? "位置" : "时间" }}</span>
        </button>
      </div>

      <div class="nav-list">
        <p v-if="!bookmarks?.length" class="nav-empty">暂无书签，按 B 或点击页眉书签图标添加。</p>
        <p v-else-if="!filteredBookmarks.length" class="nav-empty">无匹配书签。</p>
        <div v-for="bm in filteredBookmarks" :key="bm.id" class="nav-card">
          <button type="button" class="nav-card__body" @click="emit('jumpToOffset', bm.charOffset)">
            <div class="nav-card__meta">
              <strong class="nav-card__chapter">{{ bm.chapterTitle || "正文" }}</strong>
              <span v-if="pageNumberForOffset?.(bm.charOffset) !== undefined" class="nav-card__page">
                P.{{ pageNumberForOffset?.(bm.charOffset) }}
              </span>
            </div>
            <p v-if="bm.excerpt" class="nav-card__excerpt">{{ bm.excerpt }}</p>
            <span v-if="formatCompactDateTime(bm.createdAt)" class="nav-card__time">
              {{ formatCompactDateTime(bm.createdAt) }}
            </span>
          </button>
          <button type="button" class="nav-card__del" title="删除书签" aria-label="删除书签" @click="emit('removeBookmark', bm.id)">
            <Trash2 :size="14" />
          </button>
        </div>
      </div>
    </template>

    <!-- 笔记与划线栏 -->
    <template v-else>
      <div v-if="selections?.length" class="nav-notes-controls">
        <div class="nav-toolbar nav-toolbar--compact">
          <div class="nav-search-box">
            <Search :size="13" />
            <input v-model="noteQuery" type="search" placeholder="搜索划线与批注..." />
          </div>
          <button
            type="button"
            class="nav-tool-btn"
            :title="noteSort === 'position' ? '按位置排序' : '按时间排序'"
            @click="noteSort = noteSort === 'position' ? 'time' : 'position'"
          >
            <ArrowDownUp :size="13" />
            <span>{{ noteSort === "position" ? "位置" : "时间" }}</span>
          </button>
        </div>

        <div class="nav-filter-row">
          <div class="color-filter-group" role="group" aria-label="按颜色筛选">
            <button
              v-for="opt in COLOR_OPTIONS"
              :key="opt.id"
              type="button"
              class="color-filter-btn"
              :class="{ active: noteColorFilter === opt.id }"
              :title="`筛选：${opt.label}`"
              @click="noteColorFilter = opt.id"
            >
              <i v-if="opt.hex" class="color-dot" :style="{ background: opt.hex }" />
              <span v-else>全部</span>
            </button>
          </div>
          <button
            type="button"
            class="annotated-toggle"
            :class="{ active: noteOnlyAnnotated }"
            @click="noteOnlyAnnotated = !noteOnlyAnnotated"
          >仅批注</button>
        </div>
      </div>

      <div class="nav-list">
        <p v-if="!selections?.length" class="nav-empty">暂无划线与笔记。</p>
        <p v-else-if="!filteredSelections.length" class="nav-empty">当前筛选条件下无记录。</p>

        <div v-for="sel in filteredSelections" :key="selectionKey(sel)" class="nav-card">
          <div class="nav-card__main">
            <button type="button" class="nav-card__body" @click="emit('jumpToOffset', sel.start)">
              <div class="nav-card__meta">
                <div class="nav-card__head">
                  <i class="color-dot" :class="`dot--${sel.color || 'yellow'}`"></i>
                  <span class="nav-card__chapter">{{ resolveChapterLabel(sel.start) }}</span>
                </div>
                <span v-if="pageNumberForOffset?.(sel.start) !== undefined" class="nav-card__page">
                  P.{{ pageNumberForOffset?.(sel.start) }}
                </span>
              </div>
              <strong class="nav-card__surface">{{ sel.surface }}</strong>
              <p v-if="sel.note && editingNoteKey !== selectionKey(sel)" class="nav-card__note">{{ sel.note }}</p>
              <span v-if="formatCompactDateTime(sel.created_at)" class="nav-card__time">
                {{ formatCompactDateTime(sel.created_at) }}
              </span>
            </button>

            <div v-if="editingNoteKey === selectionKey(sel)" class="nav-card__editor">
              <textarea v-model="editingNoteDraft" rows="2" placeholder="输入笔记..." />
              <div class="nav-card__editor-actions">
                <button type="button" @click="editingNoteKey = null">取消</button>
                <button type="button" class="is-primary" @click="commitEditNote(sel)">保存</button>
              </div>
            </div>
          </div>

          <div class="nav-card__side-actions">
            <button
              type="button"
              class="nav-card__action"
              title="编辑笔记"
              aria-label="编辑笔记"
              @click="startEditNote(sel)"
            >
              <Pencil :size="13" />
            </button>
            <button
              type="button"
              class="nav-card__del"
              title="删除笔记"
              aria-label="删除笔记"
              @click="emit('removeSelection', sel)"
            >
              <Trash2 :size="13" />
            </button>
          </div>
        </div>
      </div>

      <footer v-if="selections?.length" class="nav-export-bar">
        <span class="nav-export-bar__count">
          {{ filteredSelections.length === selections.length ? `共 ${selections.length} 条` : `筛选 ${filteredSelections.length}/${selections.length}` }}
        </span>
        <div class="nav-export-bar__actions">
          <button
            type="button"
            class="export-btn"
            :disabled="!filteredSelections.length"
            title="导出当前列表为 Markdown"
            @click="emit('exportMarkdown', filteredSelections)"
          >
            <Download :size="13" />
            <span>Markdown</span>
          </button>
          <button
            type="button"
            class="export-btn"
            title="导出全部为 JSON"
            @click="emit('exportJson')"
          >
            <span>JSON</span>
          </button>
        </div>
      </footer>
    </template>
  </ReaderSurface>
</template>

<style scoped>
.nav-tabs {
  display: flex;
  flex-shrink: 0;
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

.nav-notes-controls {
  flex-shrink: 0;
  border-bottom: 1px solid var(--border-color);
}

.nav-toolbar {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: 6px;
  padding: 8px;
  border-bottom: 1px solid var(--border-color);
}

.nav-toolbar--compact {
  border-bottom: 0;
  padding-bottom: 4px;
}

.nav-search-box {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  gap: 5px;
  padding: 0 7px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-secondary);
  color: var(--text-muted);
}

.nav-search-box input {
  width: 100%;
  min-width: 0;
  padding: 4px 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  font-size: 0.76rem;
  outline: none;
}

.nav-tool-btn {
  display: inline-flex;
  height: 26px;
  flex-shrink: 0;
  align-items: center;
  gap: 3px;
  padding: 0 7px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.7rem;
  cursor: pointer;
}

.nav-tool-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.nav-filter-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 2px 8px 8px;
}

.color-filter-group {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.color-filter-btn {
  display: inline-flex;
  height: 22px;
  align-items: center;
  justify-content: center;
  padding: 0 6px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.68rem;
  cursor: pointer;
}

.color-filter-btn.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
  font-weight: 600;
}

.annotated-toggle {
  height: 22px;
  padding: 0 8px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: transparent;
  color: var(--text-muted);
  font-size: 0.68rem;
  cursor: pointer;
}

.annotated-toggle.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
  font-weight: 600;
}

nav,
.nav-list {
  flex: 1;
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
  padding: 7px 6px;
  border-radius: 6px;
}

.nav-card:hover {
  background: var(--bg-secondary);
}

.nav-card__main {
  flex: 1;
  min-width: 0;
}

.nav-card__body {
  display: block;
  width: 100%;
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.nav-card__meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  margin-bottom: 3px;
}

.nav-card__head {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 5px;
}

.nav-card__chapter {
  min-width: 0;
  overflow: hidden;
  color: var(--text-muted);
  font-size: 0.7rem;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.nav-card__page {
  flex-shrink: 0;
  color: var(--text-muted);
  font-size: 0.68rem;
  font-variant-numeric: tabular-nums;
}

.nav-card__surface {
  display: -webkit-box;
  overflow: hidden;
  font-size: 0.79rem;
  font-weight: 500;
  line-height: 1.45;
  color: var(--text-primary);
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow-wrap: anywhere;
}

.nav-card__excerpt {
  display: -webkit-box;
  margin: 2px 0 0;
  overflow: hidden;
  color: var(--text-secondary);
  font-size: 0.74rem;
  line-height: 1.45;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow-wrap: anywhere;
}

.nav-card__note {
  margin: 5px 0 0;
  padding-left: 7px;
  border-left: 2px solid var(--accent-color);
  color: var(--text-secondary);
  font-size: 0.73rem;
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.nav-card__time {
  display: block;
  margin-top: 4px;
  color: var(--text-muted);
  font-size: 0.66rem;
  font-variant-numeric: tabular-nums;
}

.nav-card__editor {
  margin-top: 6px;
}

.nav-card__editor textarea {
  width: 100%;
  padding: 5px 7px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.75rem;
  resize: vertical;
}

.nav-card__editor-actions {
  display: flex;
  justify-content: flex-end;
  gap: 5px;
  margin-top: 4px;
}

.nav-card__editor-actions button {
  padding: 2px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.7rem;
  cursor: pointer;
}

.nav-card__editor-actions button.is-primary {
  border-color: var(--accent-color);
  background: var(--accent-color);
  color: #fff;
}

.nav-card__side-actions {
  display: flex;
  flex-shrink: 0;
  flex-direction: column;
  gap: 2px;
}

.nav-card__action,
.nav-card__del {
  flex-shrink: 0;
  padding: 4px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.nav-card__action:hover {
  color: var(--accent-color);
}

.nav-card__del:hover {
  color: #dc2626;
}

.nav-export-bar {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  border-top: 1px solid var(--border-color);
  background: var(--bg-secondary);
}

.nav-export-bar__count {
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
}

.nav-export-bar__actions {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.export-btn {
  display: inline-flex;
  height: 26px;
  align-items: center;
  gap: 4px;
  padding: 0 9px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.71rem;
  cursor: pointer;
}

.export-btn:hover:not(:disabled) {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.export-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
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
