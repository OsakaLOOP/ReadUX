<script setup lang="ts">
import {
  Info,
  Maximize2,
  Minimize2,
  Redo2,
  SkipBack,
  SkipForward,
  Undo2,
} from "@lucide/vue";
import type { ScrubberTick } from "../../reader/paged/navigation";
import ChapterScrubber, { type ScrubberPreviewInfo } from "./paged/ChapterScrubber.vue";

const props = defineProps<{
  percent: number;
  currentChapter: string;
  remainingLabel: string;
  completionLabel: string;
  sectionPage?: number;
  sectionTotalPages?: number;
  bookPage?: number;
  bookTotalPages?: number;
  canReturnHistory?: boolean;
  historyLabel?: string;
  canForwardHistory?: boolean;
  forwardHistoryLabel?: string;
  canPrevChapter?: boolean;
  prevChapterTitle?: string;
  canNextChapter?: boolean;
  nextChapterTitle?: string;
  chapterTicks?: ScrubberTick[];
  resolvePreview?: (targetPageNumber: number) => ScrubberPreviewInfo;
  isFullscreen?: boolean;
  fullscreenSupported?: boolean;
  showPagedControls?: boolean;
}>();

const emit = defineEmits<{
  seekPage: [globalPageIndex: number];
  returnHistory: [];
  forwardHistory: [];
  prevChapter: [];
  nextChapter: [];
  openJump: [];
  openBookInfo: [];
  toggleFullscreen: [];
  scrubberDraggingChange: [dragging: boolean];
}>();

function defaultPreview(targetPageNumber: number): ScrubberPreviewInfo {
  const total = Math.max(1, props.bookTotalPages ?? 1);
  return {
    pageNumber: targetPageNumber,
    totalPages: total,
    percent: total <= 1 ? 0 : (targetPageNumber - 1) / (total - 1),
    chapterTitle: props.currentChapter || "正文",
    deltaPages: targetPageNumber - (props.bookPage ?? 1),
  };
}
</script>

<template>
  <footer
    class="reading-progress"
    :class="{ 'reading-progress--paged': showPagedControls }"
    aria-label="阅读控制与进度"
    @pointerdown.stop
    @wheel.stop
  >
    <!-- 分页模式呼出态控制栏：切章 + 章节刻度滑块 + 历史前后 + 页码直达 + 详情/全屏 -->
    <template v-if="showPagedControls">
      <div class="control-scrubber-row">
        <button
          type="button"
          class="ctrl-icon-btn"
          :disabled="!canPrevChapter"
          :title="prevChapterTitle ? `上一章：${prevChapterTitle} ([)` : '已是首章'"
          aria-label="上一章"
          @click="emit('prevChapter')"
        >
          <SkipBack :size="14" />
        </button>

        <ChapterScrubber
          v-if="bookTotalPages && bookTotalPages > 1"
          :book-page="bookPage || 1"
          :book-total-pages="bookTotalPages"
          :ticks="chapterTicks || []"
          :resolve-preview="resolvePreview || defaultPreview"
          @seek-page="emit('seekPage', $event)"
          @dragging-change="emit('scrubberDraggingChange', $event)"
        />
        <div v-else class="progress-track progress-track--inline">
          <i :style="{ width: `${Math.min(100, Math.max(0, percent * 100))}%` }"></i>
        </div>

        <button
          type="button"
          class="ctrl-icon-btn"
          :disabled="!canNextChapter"
          :title="nextChapterTitle ? `下一章：${nextChapterTitle} (])` : '已是末章'"
          aria-label="下一章"
          @click="emit('nextChapter')"
        >
          <SkipForward :size="14" />
        </button>
      </div>

      <div class="control-meta-row">
        <div class="control-meta-row__group">
          <div v-if="canReturnHistory || canForwardHistory" class="history-group">
            <button
              type="button"
              class="history-btn"
              :disabled="!canReturnHistory"
              :title="historyLabel ? `返回：${historyLabel} (Alt+←)` : '返回原处 (Alt+←)'"
              aria-label="返回原处"
              @click="emit('returnHistory')"
            >
              <Undo2 :size="13" />
              <span>返回</span>
            </button>
            <button
              type="button"
              class="history-btn"
              :disabled="!canForwardHistory"
              :title="forwardHistoryLabel ? `前进：${forwardHistoryLabel} (Alt+→)` : '前进 (Alt+→)'"
              aria-label="前进"
              @click="emit('forwardHistory')"
            >
              <Redo2 :size="13" />
            </button>
          </div>
          <strong class="chapter-name" :title="currentChapter">{{ currentChapter || "正文" }}</strong>
        </div>

        <div class="control-meta-row__group control-meta-row__center">
          <button
            type="button"
            class="jump-pill"
            title="点击直达页码或百分比 (Ctrl+G)"
            @click="emit('openJump')"
          >
            <span v-if="sectionPage && sectionTotalPages">本章 {{ sectionPage }}/{{ sectionTotalPages }}</span>
            <span v-if="bookPage && bookTotalPages" class="sep">·</span>
            <span v-if="bookPage && bookTotalPages">全书 {{ bookPage }}/{{ bookTotalPages }}</span>
            <span class="sep">·</span>
            <span>{{ Math.round(percent * 100) }}%</span>
          </button>
          <span class="meta-remain">{{ remainingLabel }} · 预计 {{ completionLabel }}</span>
        </div>

        <div class="control-meta-row__group control-meta-row__actions">
          <button
            type="button"
            class="ctrl-icon-btn"
            title="书籍详情与阅读统计 (I)"
            aria-label="书籍详情与阅读统计"
            @click="emit('openBookInfo')"
          >
            <Info :size="14" />
          </button>
          <button
            v-if="fullscreenSupported"
            type="button"
            class="ctrl-icon-btn"
            :title="isFullscreen ? '退出全屏 (F11)' : '全屏阅读 (F11)'"
            :aria-label="isFullscreen ? '退出全屏' : '全屏阅读'"
            @click="emit('toggleFullscreen')"
          >
            <Minimize2 v-if="isFullscreen" :size="14" />
            <Maximize2 v-else :size="14" />
          </button>
        </div>
      </div>
    </template>

    <!-- 滚动模式兼容视图 -->
    <template v-else>
      <div class="progress-track">
        <i :style="{ width: `${Math.min(100, Math.max(0, percent * 100))}%` }"></i>
      </div>
      <div class="progress-copy">
        <strong>{{ currentChapter || "正文" }}</strong>
        <span>{{ Math.round(percent * 100) }}%</span>
        <span>{{ remainingLabel }}</span>
        <span>预计 {{ completionLabel }} 完成</span>
      </div>
    </template>
  </footer>
</template>

<style scoped>
.reading-progress {
  position: absolute;
  z-index: 38;
  right: 0;
  bottom: 0;
  left: 0;
  background: color-mix(in srgb, var(--bg-primary) 95%, transparent);
  backdrop-filter: blur(10px);
}

.reading-progress--paged {
  position: relative;
  border-top: 1px solid var(--border-color);
  padding: 5px 14px 6px;
}

.control-scrubber-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.control-meta-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 3px;
  color: var(--text-muted);
  font-size: 0.71rem;
  font-variant-numeric: tabular-nums;
}

.control-meta-row__group {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 8px;
}

.control-meta-row__center {
  flex-shrink: 0;
}

.control-meta-row__actions {
  flex-shrink: 0;
  gap: 4px;
}

.ctrl-icon-btn {
  display: inline-grid;
  width: 26px;
  height: 26px;
  flex-shrink: 0;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}

.ctrl-icon-btn:hover:not(:disabled) {
  background: var(--bg-secondary);
  color: var(--accent-color);
}

.ctrl-icon-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.history-group {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 2px;
}

.history-btn {
  display: inline-flex;
  height: 22px;
  align-items: center;
  gap: 3px;
  padding: 0 7px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.68rem;
  cursor: pointer;
}

.history-btn:hover:not(:disabled) {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.history-btn:disabled {
  opacity: 0.38;
  cursor: not-allowed;
}

.chapter-name {
  max-width: min(220px, 24vw);
  overflow: hidden;
  color: var(--text-secondary);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.jump-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 9px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font: inherit;
  font-size: 0.7rem;
  cursor: pointer;
}

.jump-pill:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.sep {
  opacity: 0.5;
}

.meta-remain {
  white-space: nowrap;
}

.progress-track {
  height: 2px;
  background: var(--border-color);
}

.progress-track--inline {
  flex: 1;
  border-radius: 2px;
  overflow: hidden;
}

.progress-track i {
  display: block;
  height: 100%;
  background: var(--accent-color);
}

.progress-copy {
  display: flex;
  min-height: 30px;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 4px 16px;
  color: var(--text-muted);
  font-size: 0.7rem;
  font-variant-numeric: tabular-nums;
}

.progress-copy strong {
  max-width: min(320px, 28vw);
  overflow: hidden;
  color: var(--text-secondary);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.progress-copy span + span::before {
  content: "·";
  margin-right: 10px;
}

@media (max-width: 820px) {
  .meta-remain {
    display: none;
  }
}

@media (max-width: 640px) {
  .chapter-name {
    display: none;
  }

  .progress-copy span:last-child {
    display: none;
  }
}
</style>
