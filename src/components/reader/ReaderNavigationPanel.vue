<script setup lang="ts">
import { ref } from "vue";
import { Trash2 } from "@lucide/vue";
import type { ReaderChapter } from "../../reader/document";
import type { ReaderBookmark, SavedSelection } from "../../types/reader";
import ReaderSurface from "./ReaderSurface.vue";

defineProps<{
  show: boolean;
  chapters: ReaderChapter[];
  currentId?: string;
  bookmarks?: ReaderBookmark[];
  selections?: SavedSelection[];
}>();

const emit = defineEmits<{
  close: [];
  navigate: [chapter: ReaderChapter];
  jumpToOffset: [offset: number];
  removeBookmark: [id: string];
  removeSelection: [selection: SavedSelection];
}>();

const activeTab = ref<"toc" | "bookmarks" | "notes">("toc");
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

    <nav v-if="activeTab === 'toc'">
      <button
        v-for="(chapter, index) in chapters"
        :key="chapter.id"
        type="button"
        :class="{ active: chapter.id === currentId }"
        :style="{ paddingLeft: `${14 + Math.max(0, chapter.level - 1) * 10}px` }"
        @click="emit('navigate', chapter)"
      >
        <span>{{ String(index + 1).padStart(2, '0') }}</span>
        <strong>{{ chapter.title }}</strong>
      </button>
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

nav button {
  display: grid;
  width: 100%;
  grid-template-columns: 28px minmax(0, 1fr);
  gap: 7px;
  align-items: baseline;
  padding-top: 9px;
  padding-right: 10px;
  padding-bottom: 9px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  text-align: left;
}

nav button:hover,
nav button.active {
  background: var(--accent-light);
  color: var(--accent-color);
}

nav span {
  color: var(--text-muted);
  font-size: 0.68rem;
  font-variant-numeric: tabular-nums;
}

nav strong {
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
