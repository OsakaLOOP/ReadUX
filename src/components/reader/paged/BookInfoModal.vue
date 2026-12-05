<script setup lang="ts">
import { computed, ref } from "vue";
import { BookMarked, RotateCcw } from "@lucide/vue";
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import type { BookWritingMode } from "../../../reader/ast/types";
import type { LibraryBook } from "../../../reader/library";
import { formatElapsedDuration } from "../../../reader/paged/readingStats";
import { isWebWasmMode } from "../../../services/runtime";
import { staticUrl } from "../../../services/staticLibrary";
import type { ReadingStatsSummary } from "../../../types/reader";
import ReaderSurface from "../ReaderSurface.vue";

const props = defineProps<{
  show: boolean;
  book: LibraryBook | null;
  fallbackTitle: string;
  fallbackAuthor: string;
  writingMode: BookWritingMode;
  totalChars: number;
  chapterCount: number;
  currentPage: number;
  totalPages: number;
  currentChapter: string;
  percent: number;
  remainingLabel: string;
  completionLabel: string;
  stats: ReadingStatsSummary;
  bookTotalSeconds: number;
  sessionSeconds: number;
  sessionPages: number;
  bookmarkCount: number;
  noteCount: number;
}>();

const emit = defineEmits<{
  close: [];
  openBookmarks: [];
  openNotes: [];
  resetSpeed: [];
}>();

const descExpanded = ref(false);

const coverSrc = computed(() => {
  const path = props.book?.coverPath;
  if (!path) return "";
  if (isTauri()) return convertFileSrc(path);
  if (isWebWasmMode || path.startsWith("blob:") || path.startsWith("data:") || path.startsWith("http")) {
    return path;
  }
  return staticUrl(path);
});

const title = computed(() => props.book?.title || props.fallbackTitle || "文本阅读");
const author = computed(() => props.book?.author || props.fallbackAuthor || "未知作者");
const writingModeLabel = computed(() => (props.writingMode === "vertical-rl" ? "竖排（右翻）" : "横排（左翻）"));
const percentText = computed(() => `${Math.round(props.percent * 100)}%`);
</script>

<template>
  <ReaderSurface :show="show" variant="modal" title="书籍详情与阅读统计" @close="emit('close')">
    <div class="book-info" @wheel.stop>
      <div class="book-info__hero">
        <div class="book-info__cover">
          <img v-if="coverSrc" :src="coverSrc" :alt="title" />
          <BookMarked v-else :size="28" aria-hidden="true" />
        </div>
        <div class="book-info__meta">
          <h3 class="book-info__title">{{ title }}</h3>
          <p class="book-info__author">{{ author }}</p>
          <div class="book-info__facts">
            <span>{{ totalChars.toLocaleString("zh-CN") }} 字</span>
            <span>·</span>
            <span>{{ chapterCount }} 章</span>
            <span>·</span>
            <span>约 {{ totalPages }} 页</span>
            <span>·</span>
            <span>{{ writingModeLabel }}</span>
          </div>
          <div v-if="book?.publisher || book?.publishedDate || book?.sourceName" class="book-info__sub">
            <span v-if="book?.publisher">{{ book.publisher }}</span>
            <span v-if="book?.publishedDate">{{ book.publishedDate }}</span>
            <span v-if="book?.sourceName">{{ book.sourceName }}</span>
          </div>
          <div v-if="book?.tags?.length" class="book-info__tags">
            <span v-for="tag in book.tags" :key="tag" class="book-tag">#{{ tag }}</span>
          </div>
        </div>
      </div>

      <div v-if="book?.description" class="book-info__desc">
        <p :class="{ 'is-clamped': !descExpanded }">{{ book.description }}</p>
        <button
          v-if="book.description.length > 120"
          type="button"
          class="text-link"
          @click="descExpanded = !descExpanded"
        >{{ descExpanded ? "收起简介" : "展开简介" }}</button>
      </div>

      <div class="book-info__progress-box">
        <div class="book-info__progress-head">
          <strong class="book-info__chapter">{{ currentChapter || "正文" }}</strong>
          <span>第 {{ currentPage }}/{{ totalPages }} 页 ({{ percentText }})</span>
        </div>
        <div class="book-info__bar">
          <i :style="{ width: `${Math.min(100, Math.max(0, percent * 100))}%` }" />
        </div>
        <div class="book-info__progress-foot">
          <span>剩余 {{ remainingLabel }}（预计 {{ completionLabel }} 完成）</span>
        </div>
      </div>

      <div class="book-info__stats-grid">
        <div class="stat-card">
          <span class="stat-card__label">本书累计</span>
          <strong class="stat-card__value">{{ formatElapsedDuration(bookTotalSeconds) }}</strong>
          <small>已翻读 {{ stats.bookTotalPagesRead }} 页</small>
        </div>
        <div class="stat-card">
          <span class="stat-card__label">今日阅读</span>
          <strong class="stat-card__value">{{ formatElapsedDuration(stats.todayBookSeconds) }}</strong>
          <small>全库今日 {{ formatElapsedDuration(stats.todayAllBooksSeconds) }}</small>
        </div>
        <div class="stat-card">
          <span class="stat-card__label">本次会话</span>
          <strong class="stat-card__value">{{ formatElapsedDuration(sessionSeconds) }}</strong>
          <small>已翻读 {{ sessionPages }} 页</small>
        </div>
        <div class="stat-card">
          <div class="stat-card__label-row">
            <span class="stat-card__label">阅读速度</span>
            <button
              type="button"
              class="reset-speed-btn"
              title="重置速度校准基准"
              @click="emit('resetSpeed')"
            >
              <RotateCcw :size="11" />
              <span>重置</span>
            </button>
          </div>
          <strong class="stat-card__value">{{ stats.calibratedCharsPerMinute }} 字/分</strong>
          <small>样本 {{ Math.round(stats.speedSeconds / 60) }} 分钟</small>
        </div>
      </div>

      <div class="book-info__shortcuts">
        <button type="button" class="shortcut-btn" @click="emit('openBookmarks')">
          <span>书签</span>
          <strong>{{ bookmarkCount }}</strong>
        </button>
        <button type="button" class="shortcut-btn" @click="emit('openNotes')">
          <span>划线与笔记</span>
          <strong>{{ noteCount }}</strong>
        </button>
      </div>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.book-info {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 6px 18px 20px;
  max-height: min(74vh, 620px);
  overflow-y: auto;
  overscroll-behavior: contain;
}

.book-info__hero {
  display: flex;
  align-items: flex-start;
  gap: 14px;
}

.book-info__cover {
  display: grid;
  width: 68px;
  aspect-ratio: 3 / 4;
  flex-shrink: 0;
  place-items: center;
  overflow: hidden;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-secondary);
  color: var(--accent-color);
}

.book-info__cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.book-info__meta {
  min-width: 0;
  flex: 1;
}

.book-info__title {
  margin: 0;
  font-size: 0.96rem;
  font-weight: 600;
  line-height: 1.35;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}

.book-info__author {
  margin: 3px 0 0;
  color: var(--text-secondary);
  font-size: 0.78rem;
}

.book-info__facts {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 6px;
  color: var(--text-muted);
  font-size: 0.72rem;
  font-variant-numeric: tabular-nums;
}

.book-info__sub {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 4px;
  color: var(--text-muted);
  font-size: 0.7rem;
}

.book-info__tags {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 6px;
}

.book-tag {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.68rem;
}

.book-info__desc {
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
}

.book-info__desc p {
  margin: 0;
  color: var(--text-secondary);
  font-size: 0.77rem;
  line-height: 1.55;
  overflow-wrap: anywhere;
}

.book-info__desc p.is-clamped {
  display: -webkit-box;
  overflow: hidden;
  -webkit-line-clamp: 4;
  -webkit-box-orient: vertical;
}

.text-link {
  margin-top: 5px;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--accent-color);
  font-size: 0.72rem;
  cursor: pointer;
}

.book-info__progress-box {
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
}

.book-info__progress-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 0.74rem;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.book-info__chapter {
  min-width: 0;
  overflow: hidden;
  color: var(--text-primary);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.book-info__bar {
  height: 4px;
  margin: 7px 0;
  border-radius: 999px;
  background: var(--border-color);
  overflow: hidden;
}

.book-info__bar i {
  display: block;
  height: 100%;
  background: var(--accent-color);
}

.book-info__progress-foot {
  color: var(--text-muted);
  font-size: 0.71rem;
  font-variant-numeric: tabular-nums;
}

.book-info__stats-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.stat-card {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 9px 11px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
}

.stat-card__label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.stat-card__label {
  color: var(--text-muted);
  font-size: 0.7rem;
}

.stat-card__value {
  color: var(--text-primary);
  font-size: 0.88rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.stat-card small {
  color: var(--text-muted);
  font-size: 0.68rem;
  font-variant-numeric: tabular-nums;
}

.reset-speed-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 1px 5px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-secondary);
  color: var(--text-muted);
  font-size: 0.65rem;
  cursor: pointer;
}

.reset-speed-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.book-info__shortcuts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.shortcut-btn {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 12px;
  border: 1px solid var(--border-color);
  border-radius: 7px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.76rem;
  cursor: pointer;
}

.shortcut-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.shortcut-btn strong {
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}
</style>
