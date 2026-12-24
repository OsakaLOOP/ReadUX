<script setup lang="ts">
import {
  computed,
  ref,
  watch,
} from "vue";
import {
  Bookmark,
  ChevronLeft,
  ChevronRight,
  Info,
  ListTree,
  LoaderCircle,
  Maximize2,
  Minimize2,
  RotateCcw,
  Search,
  Settings2,
  Trash2,
  Type,
  X,
} from "@lucide/vue";
import type { ReaderDocument } from "../../../reader/document";
import type { LibraryBook, LibraryResource } from "../../../reader/library";
import type { BookTurnDirection } from "../../../reader/markPlayback";
import type { ReaderAppearance, ReaderStatusBarMode } from "../../../reader/reading";
import { useMorphologyLayout } from "../../../explanation/morphologyLayout";
import { useExplanationSheet } from "../../../composables/useExplanationSheet";
import { useImmersiveChrome } from "../../../composables/reader/useImmersiveChrome";
import { useReaderAppearance } from "../../../composables/reader/useReaderAppearance";
import { useReaderFullscreen } from "../../../composables/reader/useReaderFullscreen";
import { useReaderLookup } from "../../../composables/reader/useReaderLookup";
import { useReaderLookupSession } from "../../../composables/reader/useReaderLookupSession";
import { useReaderSearch } from "../../../composables/reader/useReaderSearch";
import { useReadingStats } from "../../../composables/reader/useReadingStats";
import {
  usePagedPagination,
  type PagedPaginationHooks,
} from "../../../composables/reader/paged/usePagedPagination";
import { usePagedSyntaxLens } from "../../../composables/reader/paged/usePagedSyntaxLens";
import {
  PAGED_HIGHLIGHT_COLORS as HIGHLIGHT_COLORS,
  usePagedSelectionAndHighlights,
} from "../../../composables/reader/paged/usePagedSelectionAndHighlights";
import { usePagedStageInput } from "../../../composables/reader/paged/usePagedStageInput";
import type { DocumentSession } from "../../../reader/session";
import type { SavedSelection } from "../../../types/reader";
import type { DictionarySettings } from "../../../types";
import { isWebWasmMode } from "../../../services/runtime";
import type { SelectionDraft } from "../ReaderHost.vue";
import GraphHubIcon from "../../common/GraphHubIcon.vue";
import RubyWingIcon from "../../common/RubyWingIcon.vue";
import MorphologyLayoutToggle from "../../explanation/MorphologyLayoutToggle.vue";
import ReaderExplanationDock from "../ReaderExplanationDock.vue";
import ReaderNavigationPanel from "../ReaderNavigationPanel.vue";
import ReaderProgressBar from "../ReaderProgressBar.vue";
import ReaderSettingsModals from "../ReaderSettingsModals.vue";
import BookInfoModal from "./BookInfoModal.vue";
import ImageLightbox from "./ImageLightbox.vue";
import PageJumpPopover from "./PageJumpPopover.vue";
import PagedFootnotePopover from "./PagedFootnotePopover.vue";
import PagedRunningFooter from "./PagedRunningFooter.vue";
import PagedRunningHeader from "./PagedRunningHeader.vue";
import PagedSearchPanel from "./PagedSearchPanel.vue";
import PagedSectionRenderer from "./PagedSectionRenderer.vue";
import PagedSelectionToolbar from "./PagedSelectionToolbar.vue";
import PagedSyntaxOverlay from "./PagedSyntaxOverlay.vue";

const props = defineProps<{
  readerDocument: ReaderDocument;
  session: DocumentSession;
  book: LibraryBook | null;
  resources: LibraryResource[];
  appearance: ReaderAppearance;
  initialOffset: number;
  selections: SavedSelection[];
  retrying: boolean;
  bookInfoTrigger?: number;
  chromeHoverTick?: { kind: "enter" | "leave"; seq: number } | null;
}>();

const emit = defineEmits<{
  back: [];
  progress: [offset: number, chapter: string | null, seconds: number];
  updateAppearance: [value: ReaderAppearance];
  continue: [];
  range: [range: [number, number]];
  viewportRange: [range: [number, number]];
  retry: [unitId?: string];
  sync: [];
  saveSelection: [selection: SelectionDraft];
  removeSelection: [selection: SavedSelection];
  clearSelections: [];
  updateSelection: [selection: SavedSelection, note: string];
  exportSelections: [];
  pageTurn: [direction: BookTurnDirection, durationMs?: number];
  pageTurnScrub: [direction: BookTurnDirection, progress: number];
  pageTurnSettle: [direction: BookTurnDirection, complete: boolean, durationMs?: number];
  chromeStateChange: [state: { overlayMode: boolean; visible: boolean }];
}>();

// 1. 舞台与视窗引用
const stageViewportRef = ref<HTMLElement | null>(null);
const stageClipRef = ref<HTMLElement | null>(null);
const stageCanvasRef = ref<HTMLElement | null>(null);
const syntaxLensClipRef = ref<HTMLElement | null>(null);
const syntaxLensFlowRef = ref<HTMLElement | null>(null);

// 2. 界面面板、外观、全屏与分层 Chrome 状态
const fullscreen = useReaderFullscreen();
const navOpen = ref(false);
const navRequestedTab = ref<"toc" | "bookmarks" | "notes">("toc");
const bookInfoOpen = ref(false);
const pageJumpOpen = ref(false);
const scrubberDragging = ref(false);

const {
  showAppearance: appearanceOpen,
  showRubyMenu,
  showSyntaxMenu,
  showDictionarySettings,
  effectiveFontFamily,
} = useReaderAppearance({
  appearance: computed(() => props.appearance),
  emitUpdateAppearance: (next) => emit("updateAppearance", next),
});

const chromeOverlayMode = computed(() =>
  Boolean(props.appearance.immersiveChrome || fullscreen.isFullscreen.value),
);
const chromePinned = computed(() =>
  Boolean(
    scrubberDragging.value
    || pageJumpOpen.value
    || navOpen.value
    || appearanceOpen.value
    || bookInfoOpen.value
    || showRubyMenu.value
    || showSyntaxMenu.value,
  ),
);
// 底部控制栏始终作为按需覆盖层，在常规模式下不常驻占用版心高度，悬停底边/点击状态栏/按 M 呼出
const bottomChrome = useImmersiveChrome({
  overlayMode: computed(() => true),
  pinned: chromePinned,
});
const chromeVisible = bottomChrome.chromeVisible;

const effectiveStatusBarMode = computed<ReaderStatusBarMode>(() => {
  if (props.appearance.statusBarMode === "off") return "off";
  if (chromeOverlayMode.value && props.appearance.statusBarMode === "full") {
    return "minimal";
  }
  return props.appearance.statusBarMode;
});

watch(
  [chromeOverlayMode, chromeVisible],
  ([overlayMode, visible]) => {
    emit("chromeStateChange", { overlayMode, visible });
  },
  { immediate: true },
);

watch(
  () => props.bookInfoTrigger,
  (val, prev) => {
    if (val !== undefined && val !== prev && val > 0) {
      bookInfoOpen.value = true;
    }
  },
);

watch(
  () => props.chromeHoverTick,
  (tick) => {
    if (!tick) return;
    if (tick.kind === "enter") bottomChrome.onChromeEnter();
    else bottomChrome.onChromeLeave();
  },
);

// 3. 解说面板布局、查词服务与阅读统计
const morphologyLayout = useMorphologyLayout();
const {
  element: sheetElement,
  height: sheetHeight,
  dragging: sheetDragging,
  startDrag: startSheetDrag,
  moveDrag: moveSheetDrag,
  endDrag: finishSheetDrag,
  handleKey: sheetKeydown,
} = useExplanationSheet(morphologyLayout);

const lookup = useReaderLookup();
const dictionarySettings = computed<DictionarySettings>(() => ({
  available_dictionaries: lookup.availableDictionaries.value,
  dictionary_order: lookup.dictionaryOrder.value,
  default_dictionary: lookup.dictionaryOrder.value[0] ?? lookup.availableDictionaries.value[0] ?? null,
}));

function handleDictionariesChanged() {
  void lookup.refreshDictionaryOrder();
  lookup.clearCache();
  if (isWebWasmMode) {
    emit("retry");
  }
}

const bookIdRef = computed(() => props.book?.id || props.session.plan.id || "adhoc");
const textVersionRef = computed(() => props.session.text_version || "v1");
const libraryReadingSecondsRef = computed(() => props.book?.readingSeconds ?? 0);
const stats = useReadingStats(bookIdRef, libraryReadingSecondsRef);

// 4. 分页排版、测量、历史与进度上报
const paginationHooks: PagedPaginationHooks = {
  hasOverlayVisible: () => false,
  hasActiveSyntaxLens: () => false,
  getSwipeDragOffsetPx: () => 0,
  onAfterNavigateChapter: () => {
    navOpen.value = false;
  },
};

const {
  richAst,
  sections,
  preparedText,
  preparedChars,
  totalChars,
  currentSectionIndex,
  currentPageIndex,
  currentPages,
  currentSection,
  currentPage,
  initialLayoutReady,
  layoutEpoch,
  syntaxOverlayEpoch,
  settledVisibleCharRange,
  deferSectionProjection,
  viewportWidth,
  viewportHeight,
  writingMode,
  progression,
  columnCount,
  innerPageWidth,
  horizontalColWidth,
  effectivePageAnimation,
  slideController,
  syncCanvasImmediate,
  hasPendingProjectionSync,
  flushProjectionSync,
  stageCssVars,
  canReturnHistory,
  lastHistoryLabel,
  canForwardHistory,
  lastForwardHistoryLabel,
  bookDisplayTitle,
  chapterNavPoints,
  chapterTitleForOffset,
  currentChapterTitle,
  currentChapterId,
  globalPageNumber,
  totalBookPages,
  chapterTicks,
  estimate,
  remainingLabel,
  barMeta,
  pageNumberForOffset,
  chapterTitleForPage,
  resolveScrubberPreview,
  resolveLogoTurnDirection,
  emitLogoPageTurn,
  turnPage,
  jumpToCharOffset,
  goAdjacentChapter,
  seekGlobalPage,
  returnHistory,
  forwardHistory,
  handleNavigateChapter,
  exportFilteredMarkdown,
  followFocusAnchor,
  onPageChanged,
} = usePagedPagination({
  readerDocument: computed(() => props.readerDocument),
  session: computed(() => props.session),
  book: computed(() => props.book),
  appearance: computed(() => props.appearance),
  initialOffset: computed(() => props.initialOffset),
  effectiveFontFamily,
  chromeVisible,
  bookIdRef,
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelMode: morphologyLayout.mode,
  stageViewportRef,
  stageClipRef,
  stageCanvasRef,
  stats,
  emitProgress: (offset, chapter, seconds) => emit("progress", offset, chapter, seconds),
  emitRange: (range) => emit("range", range),
  emitViewportRange: (range) => emit("viewportRange", range),
  emitPageTurn: (direction, durationMs) => emit("pageTurn", direction, durationMs),
  hooks: paginationHooks,
});

// 5. L7 句法视窗与焦点管理
const syntaxLens = usePagedSyntaxLens({
  session: computed(() => props.session),
  appearance: computed(() => props.appearance),
  currentSection,
  currentPage,
  writingMode,
  columnCount,
  horizontalColWidth,
  syntaxOverlayEpoch,
  currentChapterTitle,
  syntaxLensClipRef,
  syntaxLensFlowRef,
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelContentKey: morphologyLayout.contentKey,
  lookup,
  jumpToCharOffset,
  followFocusAnchor,
});

const {
  lensTranslateX,
  lensTranslateY,
  diagramOpen,
  l7Corpus,
  activeSyntaxSentence,
  activeSyntaxLineStruts,
  syntaxOptions,
  syntaxEnabled,
  activeSyntaxRange,
  pinnedGrammarKey,
  hoveredSyntaxRanges,
  hoveredSyntaxEdgeKey,
  activeSyntaxFocus,
  activeSyntaxView,
  activeGrammarResolution,
  activeConstructionView,
  activeConstructionHighlight,
  suppressParticlePopover,
  syntaxLensActive,
  syntaxLensSection,
  overlayVisible,
  activeCapsuleRanges,
  syncL7ForCurrentPage,
  updateSyntaxOptions,
  selectPagedGrammarEntity,
  selectPagedMorphologyGroup,
  clearSyntaxFocusState,
  handlePartEnter,
  handlePartLeave,
  focusSyntaxRangeInPage,
  handleOverlayFocusRange,
  handleSyntaxLineStruts,
  handleSyntaxOverlaySettled,
  handleDblclickSentence,
} = syntaxLens;

// 6. 全文搜索
const search = useReaderSearch({
  bookId: bookIdRef,
  preparedText,
  preparedChars,
  resolveChapter: chapterTitleForOffset,
  pageNumberForOffset,
  layoutEpoch,
});
const activeSearchHighlight = search.activeHighlight;

function handleSearchStep(step: -1 | 1) {
  const hit = search.stepHit(step);
  if (hit) jumpToCharOffset(hit.start, true, currentChapterTitle.value);
}

function handleSelectSearchHit(index: number) {
  const hit = search.selectHit(index);
  if (hit) jumpToCharOffset(hit.start, true, currentChapterTitle.value);
}

function handleApplyRecentSearch(q: string) {
  const hit = search.openExpanded(q);
  if (hit) jumpToCharOffset(hit.start, true, currentChapterTitle.value);
}

// 7. 查词气泡/停靠区浮窗定位会话
const closeSessionProxy = { fn: () => {} };
const {
  lookupPlacement,
  componentPlacement,
  detailPlacement,
  connectionPlacement,
  updateFloatingPlacements,
  cancelCloseLookup,
  scheduleCloseLookup,
  anchorDockedConnection: anchorDockedConnectionEl,
  clearSessionPlacement,
} = useReaderLookupSession({
  docked: morphologyLayout.docked,
  writingMode,
  panelIds: {
    primary: "paged-primary",
    component: "paged-component",
    detail: "paged-morphology-detail",
    connection: "paged-morphology-connection",
  },
  extraInsideSelectors: [".paged-syntax-overlay"],
  closeGraceMs: 140,
  hasActiveDetailConnection: () => Boolean(lookup.activeDetail.value?.connection),
  isDetailEntryVisible: () => true,
  hasComponentCompanion: () => Boolean(lookup.componentHit.value),
  isDetailCompanionActive: () =>
    Boolean(lookup.activeDetail.value && !lookup.relatedWord.value && !lookup.componentHit.value),
  isCloseSuppressed: () =>
    Boolean(lookup.activeState.value?.isSelection || lookup.relatedWord.value),
  getAnchorRect: () => lookup.activeState.value?.anchorRect ?? null,
  onClose: () => closeSessionProxy.fn(),
});

// 8. 选区、高亮、书签、脚注与点击查词联动
const selectionHighlights = usePagedSelectionAndHighlights({
  bookIdRef,
  textVersionRef,
  session: computed(() => props.session),
  appearance: computed(() => props.appearance),
  sections,
  currentSectionIndex,
  currentSection,
  currentPage,
  preparedChars,
  currentChapterTitle,
  stageViewportRef,
  stageCanvasRef,
  sheetElement,
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelContentKey: morphologyLayout.contentKey,
  preserveNextScroll: morphologyLayout.preserveNextScroll,
  diagramOpen,
  lookup,
  cancelCloseLookup,
  clearSessionPlacement,
  updateFloatingPlacements,
  anchorDockedConnectionEl,
  pinnedGrammarKey,
  hoveredSyntaxRanges,
  activeSyntaxSentence,
  activeSyntaxRange,
  activeBunsetsuKey: syntaxLens.activeBunsetsuKey,
  syncL7ForCurrentPage,
  clearSyntaxFocusState,
  openSearchExpanded: (initial, offset) => search.openExpanded(initial, offset),
  pageNumberForOffset,
  jumpToCharOffset,
  followFocusAnchor,
  recordInteraction: () => stats.recordInteraction(),
  emitUpdateAppearance: (next) => emit("updateAppearance", next),
  emitSaveSelection: (sel) => emit("saveSelection", sel),
  emitUpdateSelection: (sel, note) => emit("updateSelection", sel, note),
});
closeSessionProxy.fn = selectionHighlights.closeLookupSession;

const {
  bookmarks,
  removeBookmark,
  currentPageBookmarked,
  pendingSelection,
  crossPageSelection,
  crossSelectionRange,
  crossSelectionCharCount,
  editingHighlight,
  highlightNoteTextareaRef,
  mergeRange,
  lightbox,
  footnoteModal,
  closeLookupSession,
  refreshConnectionPlacement,
  hoverConnectionPartRange,
  openLookupForPart,
  selectConnectionPart,
  handleHighlightSelect,
  setHighlightColor,
  saveHighlightNote,
  savePendingHighlight,
  addNoteForPendingSelection,
  searchPendingSelectionInBook,
  startCrossPageFromPending,
  finishCrossPageSelection,
  cancelCrossPageSelection,
  lookupPendingSelection,
  handleOpenFootnote,
  handleNavigateLink,
  toggleCurrentBookmark,
} = selectionHighlights;

// 9. 舞台指针、触控滑动、滚轮与快捷键控制
const stageInput = usePagedStageInput({
  session: computed(() => props.session),
  appearance: computed(() => props.appearance),
  preparedChars,
  totalChars,
  stageViewportRef,
  viewportWidth,
  viewportHeight,
  innerPageWidth,
  progression,
  currentPages,
  currentPageIndex,
  currentPage,
  chromeOverlayMode,
  chromeVisible,
  bottomChrome,
  fullscreen,
  search,
  modals: {
    navOpen,
    navRequestedTab,
    bookInfoOpen,
    pageJumpOpen,
    appearanceOpen,
    showRubyMenu,
    showSyntaxMenu,
    lightbox,
    footnoteModal,
  },
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelContentKey: morphologyLayout.contentKey,
  diagramOpen,
  activeSyntaxSentence,
  activeSyntaxRange,
  pinnedGrammarKey,
  lookup,
  updateFloatingPlacements,
  pendingSelection,
  crossPageSelection,
  editingHighlight,
  mergeRange,
  slideController,
  effectivePageAnimation,
  hasPendingProjectionSync,
  flushProjectionSync,
  syncCanvasImmediate,
  resolveLogoTurnDirection,
  emitLogoPageTurn,
  turnPage,
  jumpToCharOffset,
  followFocusAnchor,
  goAdjacentChapter,
  returnHistory,
  forwardHistory,
  onPageChanged,
  finishCrossPageSelection,
  openLookupForPart,
  closeLookupSession,
  clearSyntaxFocusState,
  toggleCurrentBookmark,
  recordInteraction: () => stats.recordInteraction(),
  emitPageTurnScrub: (direction, progress) => emit("pageTurnScrub", direction, progress),
  emitPageTurnSettle: (direction, complete, durationMs) => emit("pageTurnSettle", direction, complete, durationMs),
});

const {
  preventCapsuleTextSelection,
  onStagePointerDown,
  onStagePointerMove,
  onStagePointerCancel,
  onStagePointerUp,
  onStageWheel,
} = stageInput;

paginationHooks.hasOverlayVisible = () => overlayVisible.value;
paginationHooks.hasActiveSyntaxLens = () => syntaxLensActive.value;
paginationHooks.getSwipeDragOffsetPx = () => stageInput.swipeDragOffsetPx.value;
paginationHooks.onPageReset = () => {
  syntaxLens.resetOnPageChange();
  selectionHighlights.resetOverlaysOnPageChange();
  if (!morphologyLayout.docked.value) {
    closeLookupSession();
  }
  syncL7ForCurrentPage();
};
paginationHooks.onUnmountCleanup = () => {
  clearSessionPlacement();
};

watch(
  () => props.appearance.theme,
  (theme) => {
    if (typeof document !== "undefined") {
      document.body.classList.toggle("eink-mode", theme === "eink");
    }
  },
  { immediate: true },
);
</script>

<template>
  <div
    class="paged-reader"
    :data-theme="appearance.theme"
    :class="{ 'is-immersive-hidden': chromeOverlayMode && !chromeVisible }"
  >
    <!-- 将功能按钮组传送至全局 AppHeader 右侧，保持单层标题栏 -->
    <Teleport to="#reader-header-actions">
      <div class="reader-view__actions">
        <button
          type="button"
          :title="currentChapterTitle"
          aria-label="目录与笔记"
          @click="navRequestedTab = 'toc'; navOpen = !navOpen"
        >
          <ListTree :size="17" aria-hidden="true" /><span class="reader-view__chapter">{{ currentChapterTitle }}</span>
        </button>
        <button
          type="button"
          title="阅读排版"
          aria-label="阅读排版"
          @click="appearanceOpen = !appearanceOpen"
        >
          <Type :size="17" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="注音显示"
          aria-label="注音显示"
          :aria-pressed="appearance.rubyMode === 'all'"
          @click="showRubyMenu = true"
        >
          <RubyWingIcon :size="17" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="语法显示"
          aria-label="语法显示"
          :aria-pressed="syntaxEnabled"
          @click="showSyntaxMenu = true"
        >
          <GraphHubIcon :size="17" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="全文查找 (Ctrl+F)"
          aria-label="全文查找"
          :aria-pressed="search.viewMode.value !== 'closed'"
          @click="search.viewMode.value === 'closed' ? search.openExpanded() : search.closeSearch()"
        >
          <Search :size="17" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="词典设置"
          aria-label="词典设置"
          :aria-pressed="showDictionarySettings"
          @click="showDictionarySettings = true"
        >
          <Settings2 :size="17" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="切换本页书签 (B)"
          aria-label="切换书签"
          :aria-pressed="currentPageBookmarked"
          @click="void toggleCurrentBookmark()"
        >
          <Bookmark :size="17" :fill="currentPageBookmarked ? 'currentColor' : 'none'" aria-hidden="true" />
        </button>
        <button
          type="button"
          title="书籍详情与阅读统计 (I)"
          aria-label="书籍详情与阅读统计"
          :aria-pressed="bookInfoOpen"
          @click="bookInfoOpen = !bookInfoOpen"
        >
          <Info :size="17" aria-hidden="true" />
        </button>
        <button
          v-if="fullscreen.supported"
          type="button"
          :title="fullscreen.isFullscreen.value ? '退出全屏 (F11)' : '全屏阅读 (F11)'"
          :aria-label="fullscreen.isFullscreen.value ? '退出全屏' : '全屏阅读'"
          :aria-pressed="fullscreen.isFullscreen.value"
          @click="void fullscreen.toggleFullscreen()"
        >
          <Minimize2 v-if="fullscreen.isFullscreen.value" :size="17" aria-hidden="true" />
          <Maximize2 v-else :size="17" aria-hidden="true" />
        </button>
        <button
          v-if="session.paused"
          type="button"
          title="继续分析"
          aria-label="继续分析"
          @click="emit('continue')"
        >
          <LoaderCircle :size="17" aria-hidden="true" />
        </button>
        <button
          v-if="session.progress.failed"
          type="button"
          :disabled="retrying"
          title="重试失败单元"
          aria-label="重试失败单元"
          @click="emit('retry')"
        >
          <RotateCcw :size="17" aria-hidden="true" />
        </button>
        <MorphologyLayoutToggle
          :docked="morphologyLayout.docked.value"
          :narrow="morphologyLayout.mode.value === 'sheet'"
          @toggle="morphologyLayout.toggle()"
        />
      </div>
    </Teleport>

    <!-- 主工作区：分页舞台 + 可停靠右侧解说栏 -->
    <div class="paged-workspace">
      <div class="paged-workspace__main">
        <!-- 非全屏遮挡的全文搜索结果面板 / 紧凑胶囊 -->
        <PagedSearchPanel
          :view-mode="search.viewMode.value"
          :query="search.query.value"
          :case-insensitive="search.caseInsensitive.value"
          :total-matches="search.matches.value.length"
          :truncated="search.truncated.value"
          :active-index="search.activeIndex.value"
          :previews="search.previews.value"
          :recent-queries="search.recentQueries.value"
          :list-scroll-top="search.listScrollTop.value"
          @update:query="search.query.value = $event"
          @update:case-insensitive="search.caseInsensitive.value = $event"
          @update:list-scroll-top="search.listScrollTop.value = $event"
          @step="handleSearchStep"
          @select-hit="handleSelectSearchHit"
          @apply-recent="handleApplyRecentSearch"
          @clear-recent="search.clearRecentQueries()"
          @set-view-mode="search.setViewMode($event)"
          @close="search.closeSearch()"
        />

        <!-- 跨页选区进行中提示栏 -->
        <div
          v-if="crossPageSelection"
          class="cross-select-banner"
          role="status"
          @pointerdown.stop
        >
          <span>跨页选区（已选 {{ crossSelectionCharCount }} 字）· 翻页后点击目标文本结束</span>
          <div class="cross-select-banner__actions">
            <button type="button" class="is-primary" @click="finishCrossPageSelection">完成</button>
            <button type="button" @click="cancelCrossPageSelection">取消</button>
          </div>
        </div>

        <main
          ref="stageViewportRef"
          class="paged-stage"
          :style="stageCssVars"
          @selectstart="preventCapsuleTextSelection"
          @pointerdown="onStagePointerDown"
          @pointermove="onStagePointerMove"
          @pointerup="onStagePointerUp"
          @pointercancel="onStagePointerCancel"
          @wheel="onStageWheel"
        >
          <!-- 桌面端上下边缘呼出热区：确保满页正文在沉浸/全屏下也可稳定呼出顶/底栏 -->
          <div
            v-if="chromeOverlayMode && !chromeVisible"
            class="paged-chrome-hotspot paged-chrome-hotspot--top"
            @pointerenter="bottomChrome.onHotspotEnter()"
            @pointerleave="bottomChrome.onChromeLeave()"
            @click.stop="bottomChrome.showNow()"
          />
          <div
            v-if="!chromeVisible"
            class="paged-chrome-hotspot paged-chrome-hotspot--bottom"
            @pointerenter="bottomChrome.onHotspotEnter()"
            @pointerleave="bottomChrome.onChromeLeave()"
            @click.stop="bottomChrome.showNow()"
          />

          <!-- 页内常态只读页眉 -->
          <PagedRunningHeader
            :visible="appearance.showRunningHeader"
            :book-title="bookDisplayTitle"
            :chapter-title="currentChapterTitle"
          />

          <div
            ref="stageClipRef"
            class="paged-stage__clip"
            @scroll="($event.currentTarget as HTMLElement).scrollLeft = 0; ($event.currentTarget as HTMLElement).scrollTop = 0"
          >
            <div
              ref="stageCanvasRef"
              class="paged-stage__canvas"
              :class="[
                writingMode === 'vertical-rl' ? 'is-vertical' : 'is-horizontal',
                columnCount === 2 ? 'is-double-col' : 'is-single-col',
                !initialLayoutReady || (syntaxLensActive && syntaxLensSection) ? 'is-lens-masked' : '',
              ]"
            >
              <PagedSectionRenderer
                :section="currentSection"
                :session="session"
                :resources="resources"
                :writing-mode="writingMode"
                :ruby-mode="appearance.rubyMode"
                :visible-char-range="settledVisibleCharRange"
                :defer-projection="deferSectionProjection"
                :active-ranges="activeCapsuleRanges"
                :merged-range="mergeRange"
                :selections="selections"
                :search-highlight-range="activeSearchHighlight"
                :cross-selection-range="crossSelectionRange"
                :highlights-active="!(syntaxLensActive && Boolean(syntaxLensSection))"
                :auto-tcy="writingMode === 'vertical-rl'"
                @lookup-part="void openLookupForPart($event.part, $event.element)"
                @part-enter="handlePartEnter"
                @part-leave="handlePartLeave"
                @dblclick-sentence="handleDblclickSentence"
                @open-image="lightbox = { show: true, src: $event.src, alt: $event.alt }"
                @open-footnote="handleOpenFootnote"
                @navigate-link="handleNavigateLink"
                @select-highlight="handleHighlightSelect"
              />
            </div>

            <!-- 隔离的单页语法展开视窗：仅重排当前页邻域 4~9 块，不触碰后续页分页 -->
            <div
              v-if="syntaxLensActive && syntaxLensSection"
              ref="syntaxLensClipRef"
              class="paged-syntax-lens"
              @scroll="($event.currentTarget as HTMLElement).scrollLeft = 0; ($event.currentTarget as HTMLElement).scrollTop = 0"
            >
              <div
                ref="syntaxLensFlowRef"
                class="paged-syntax-lens__flow"
                :class="[
                  writingMode === 'vertical-rl' ? 'is-vertical' : 'is-horizontal',
                  columnCount === 2 ? 'is-double-col' : 'is-single-col',
                ]"
                :style="{ transform: `translate3d(${lensTranslateX}px, ${lensTranslateY}px, 0)` }"
              >
                <PagedSectionRenderer
                  :section="syntaxLensSection"
                  :session="session"
                  :resources="resources"
                  :writing-mode="writingMode"
                  :ruby-mode="appearance.rubyMode"
                  :active-ranges="activeCapsuleRanges"
                  :merged-range="mergeRange"
                  :selections="selections"
                  :search-highlight-range="activeSearchHighlight"
                  :cross-selection-range="crossSelectionRange"
                  :highlights-active="true"
                  :auto-tcy="writingMode === 'vertical-rl'"
                  :line-struts="activeSyntaxLineStruts"
                  @lookup-part="void openLookupForPart($event.part, $event.element)"
                  @part-enter="handlePartEnter"
                  @part-leave="handlePartLeave"
                  @dblclick-sentence="handleDblclickSentence"
                  @open-image="lightbox = { show: true, src: $event.src, alt: $event.alt }"
                  @open-footnote="handleOpenFootnote"
                  @navigate-link="handleNavigateLink"
                  @select-highlight="handleHighlightSelect"
                />
              </div>
            </div>
          </div>

          <!-- 视口级 L7 句法叠加层 -->
          <PagedSyntaxOverlay
            :stage-viewport-el="stageViewportRef"
            :stage-clip-el="syntaxLensActive ? syntaxLensClipRef : stageClipRef"
            :is-lens-mode="syntaxLensActive"
            :scope-range="overlayVisible ? (syntaxLensSection?.charRange ?? currentPage.charRange) : null"
            :writing-mode="writingMode"
            :column-count="columnCount"
            :ruby-mode="appearance.rubyMode"
            :corpus="l7Corpus"
            :focus="activeSyntaxFocus"
            :sentence="activeSyntaxSentence"
            :options="syntaxOptions"
            :visible="overlayVisible"
            :layout-epoch="layoutEpoch"
            :redraw-epoch="syntaxOverlayEpoch"
            :font-size="appearance.fontSize"
            :line-height="appearance.lineHeight"
            :line-struts="activeSyntaxLineStruts"
            :hovered-edge-key="hoveredSyntaxEdgeKey"
            :hovered-ranges="hoveredSyntaxRanges"
            :active-construction="activeConstructionHighlight"
            @focus-range="pinnedGrammarKey = null; handleOverlayFocusRange($event)"
            @select-grammar="selectPagedGrammarEntity($event)"
            @jump-to-offset="jumpToCharOffset($event, true, currentChapterTitle)"
            @hover-edge="hoveredSyntaxEdgeKey = $event"
            @hover-ranges="hoveredSyntaxRanges = $event"
            @line-struts="handleSyntaxLineStruts"
            @settled="handleSyntaxOverlaySettled"
          />

          <!-- 左右翻页辅助按钮 -->
          <button
            type="button"
            class="page-edge-nav page-edge-nav--left"
            :title="progression === 'rtl' ? '下一页' : '上一页'"
            :aria-label="progression === 'rtl' ? '下一页' : '上一页'"
            @pointerdown.stop
            @pointerup.stop
            @click.stop="turnPage(progression === 'rtl' ? 1 : -1)"
          >
            <ChevronLeft :size="20" />
          </button>
          <button
            type="button"
            class="page-edge-nav page-edge-nav--right"
            :title="progression === 'rtl' ? '上一页' : '下一页'"
            :aria-label="progression === 'rtl' ? '上一页' : '下一页'"
            @pointerdown.stop
            @pointerup.stop
            @click.stop="turnPage(progression === 'rtl' ? -1 : 1)"
          >
            <ChevronRight :size="20" />
          </button>

          <!-- 页内常态只读页脚 -->
          <PagedRunningFooter
            :mode="effectiveStatusBarMode"
            :show-clock="appearance.showClockInStatusBar"
            :section-page="currentPageIndex + 1"
            :section-total-pages="currentPages.length"
            :book-page="globalPageNumber"
            :book-total-pages="totalBookPages"
            :percent="estimate.percent"
            :remaining-label="remainingLabel"
            @open-jump="bottomChrome.showNow(); pageJumpOpen = true"
            @reveal-chrome="bottomChrome.toggleChrome()"
          />
        </main>

        <!-- 页码 / 百分比直达浮层 -->
        <PageJumpPopover
          :show="pageJumpOpen"
          :current-page="globalPageNumber"
          :total-pages="totalBookPages"
          :total-chars="totalChars"
          :current-percent="estimate.percent"
          :resolve-chapter-by-page="chapterTitleForPage"
          :resolve-chapter-by-offset="chapterTitleForOffset"
          @close="pageJumpOpen = false"
          @jump-page="seekGlobalPage"
          @jump-offset="jumpToCharOffset($event, true, currentChapterTitle)"
        />

        <!-- 呼出态底部控制栏（零重排覆盖层） -->
        <div
          class="paged-control-bar-shell"
          :class="{ 'is-visible': chromeVisible }"
          @pointerenter="bottomChrome.onChromeEnter()"
          @pointerleave="bottomChrome.onChromeLeave()"
        >
          <ReaderProgressBar
            show-paged-controls
            :percent="barMeta.percent"
            :current-chapter="barMeta.currentChapter"
            :remaining-label="barMeta.remainingLabel"
            :completion-label="barMeta.completionLabel"
            :section-page="barMeta.sectionPage"
            :section-total-pages="barMeta.sectionTotalPages"
            :book-page="barMeta.bookPage"
            :book-total-pages="barMeta.bookTotalPages"
            :can-return-history="canReturnHistory"
            :history-label="lastHistoryLabel"
            :can-forward-history="canForwardHistory"
            :forward-history-label="lastForwardHistoryLabel"
            :can-prev-chapter="barMeta.canPrevChapter"
            :prev-chapter-title="barMeta.prevChapterTitle"
            :can-next-chapter="barMeta.canNextChapter"
            :next-chapter-title="barMeta.nextChapterTitle"
            :chapter-ticks="chapterTicks"
            :resolve-preview="resolveScrubberPreview"
            :is-fullscreen="fullscreen.isFullscreen.value"
            :fullscreen-supported="fullscreen.supported"
            @seek-page="seekGlobalPage"
            @return-history="returnHistory"
            @forward-history="forwardHistory"
            @prev-chapter="goAdjacentChapter(-1)"
            @next-chapter="goAdjacentChapter(1)"
            @open-jump="pageJumpOpen = !pageJumpOpen"
            @open-book-info="bookInfoOpen = true"
            @toggle-fullscreen="void fullscreen.toggleFullscreen()"
            @scrubber-dragging-change="scrubberDragging = $event"
          />
        </div>
      </div>

      <!-- 解说体系（支持悬浮气泡 modal / 固定右侧栏 panel / 底部抽屉 sheet） -->
      <div
        ref="sheetElement"
        class="paged-layout-pane"
        :class="{
          'paged-layout-pane--dragging': sheetDragging,
          'paged-layout-pane--panel': morphologyLayout.mode.value === 'panel',
          'paged-layout-pane--panel-open': morphologyLayout.mode.value === 'panel' && morphologyLayout.active.value,
          'paged-layout-pane--sheet': morphologyLayout.mode.value === 'sheet' && morphologyLayout.active.value,
        }"
        data-morphology-layout-shell="reader"
        :style="morphologyLayout.mode.value === 'sheet' && morphologyLayout.active.value ? { height: `${sheetHeight}px` } : undefined"
      >
        <button
          v-if="morphologyLayout.active.value && morphologyLayout.mode.value === 'sheet'"
          type="button"
          class="paged-sheet-handle"
          aria-label="展开或收起词典、活用与接续面板"
          @pointerdown="startSheetDrag"
          @pointermove="moveSheetDrag"
          @pointerup="finishSheetDrag"
          @pointercancel="finishSheetDrag"
          @keydown="sheetKeydown"
        >
          <span />
        </button>
        <Transition name="paged-dock" :css="morphologyLayout.mode.value !== 'modal'">
          <div
            v-show="morphologyLayout.mode.value === 'modal' || morphologyLayout.active.value"
            class="paged-layout-scroll"
            data-explanation-scroll
            :class="{ 'paged-layout-scroll--modal': morphologyLayout.mode.value === 'modal' }"
          >
            <div
              class="paged-layout-content"
              data-explanation-flow
              :class="{ 'paged-layout-content--modal': morphologyLayout.mode.value === 'modal' }"
            >
              <ReaderExplanationDock
                :docked="morphologyLayout.docked.value"
                :active="Boolean(lookup.activeState.value)"
                :panel-ids="{
                  construction: 'paged-construction-detail',
                  primary: 'paged-primary',
                  particlePrimary: 'paged-particle',
                  component: 'paged-component',
                  particleComponent: 'paged-component-particle',
                  detail: 'paged-morphology-detail',
                  connection: 'paged-morphology-connection',
                }"
                :lookup-placement="lookupPlacement"
                :component-placement="componentPlacement"
                :detail-placement="detailPlacement"
                :connection-placement="connectionPlacement"
                :headword="lookup.activeState.value?.surface"
                :lookup="lookup.activeLookup.value"
                :source-presentation="lookup.activeSourcePresentation.value"
                :syntax-identity="activeSyntaxView?.headerIdentity"
                :loading="lookup.lookupLoading.value"
                :lookup-error="lookup.lookupError.value"
                :lookup-history="lookup.lookupHistory.value"
                :related-word="lookup.relatedWord.value"
                :active-particle="lookup.activeParticle.value"
                :suppress-particle-popover="suppressParticlePopover"
                :active-detail="lookup.activeDetail.value"
                :active-document="lookup.activeDocument.value"
                :active-local-range="lookup.activeState.value ? [lookup.activeState.value.range[0] - (lookup.activeState.value.contextOffset ?? 0), lookup.activeState.value.range[1] - (lookup.activeState.value.contextOffset ?? 0)] : null"
                :component-hit-active="Boolean(lookup.componentHit.value)"
                :component-headword="lookup.componentWord.value || lookup.componentHit.value?.target.surface"
                :component-lookup="lookup.componentLookup.value"
                :component-source-presentation="lookup.componentSourcePresentation.value"
                :component-particle="lookup.componentParticle.value"
                :component-busy="lookup.componentBusy.value"
                :component-error="lookup.componentError.value"
                :component-history="lookup.componentHistory.value"
                :word-state="lookup.wordState.value"
                :active-construction-view="activeConstructionView"
                :active-grammar-resolution="activeGrammarResolution"
                :chain-summaries="[]"
                :show-component-context="false"
                @enter="cancelCloseLookup"
                @leave="scheduleCloseLookup"
                @close="closeLookupSession()"
                @back="lookup.goBack()"
                @select-form="lookup.selectForm($event)"
                @navigate="void lookup.navigateWord($event)"
                @back-component="lookup.backComponent()"
                @select-component-form="lookup.selectComponentForm($event)"
                @navigate-component="void lookup.navigateComponent($event)"
                @mark-word="void lookup.markWord($event)"
                @focus-range="pinnedGrammarKey = null; focusSyntaxRangeInPage($event)"
                @hover-ranges="hoveredSyntaxRanges = $event"
                @select-grammar="selectPagedGrammarEntity($event)"
                @clear-pin="pinnedGrammarKey = null"
                @connection-resize="refreshConnectionPlacement()"
                @select-connection-part="selectConnectionPart($event)"
                @select-morphology-group="selectPagedMorphologyGroup($event)"
                @hover-connection-part-range="hoverConnectionPartRange($event)"
              />
            </div>
          </div>
        </Transition>
      </div>
    </div>

    <!-- 选区操作工具栏（查词、复制、写笔记、书内搜索、跨页延伸、4 色高亮） -->
    <PagedSelectionToolbar
      v-if="pendingSelection"
      :surface="pendingSelection.surface"
      :anchor-rect="pendingSelection.anchorRect"
      :writing-mode="writingMode"
      :can-extend-cross-page="!crossPageSelection"
      @lookup="lookupPendingSelection()"
      @highlight="savePendingHighlight"
      @add-note="addNoteForPendingSelection()"
      @search-in-book="searchPendingSelectionInBook()"
      @extend-cross-page="startCrossPageFromPending()"
      @cancel="pendingSelection = null"
    />

    <!-- 已有高亮编辑浮条 -->
    <div
      v-if="editingHighlight"
      class="paged-highlight-popover"
      :style="{ left: `${editingHighlight.left}px`, top: `${editingHighlight.top}px` }"
      @pointerdown.stop
      @wheel.stop
    >
      <div class="paged-highlight-popover__head">
        <div class="color-swatches">
          <button
            v-for="c in HIGHLIGHT_COLORS"
            :key="c.id"
            type="button"
            class="swatch-btn"
            :class="{ 'is-selected': (editingHighlight.selection.color || 'yellow') === c.id }"
            :style="{ background: c.hex }"
            :title="c.label"
            @click="setHighlightColor(editingHighlight.selection, c.id)"
          />
        </div>
        <div class="paged-highlight-popover__actions">
          <button
            type="button"
            class="text-btn"
            @click="navRequestedTab = 'notes'; navOpen = true; editingHighlight = null"
          >侧栏</button>
          <button
            type="button"
            class="icon-btn"
            title="删除高亮"
            @click="emit('removeSelection', editingHighlight.selection); editingHighlight = null"
          >
            <Trash2 :size="14" />
          </button>
          <button type="button" class="icon-btn" @click="editingHighlight = null"><X :size="14" /></button>
        </div>
      </div>
      <textarea
        ref="highlightNoteTextareaRef"
        v-model="editingHighlight.noteDraft"
        rows="2"
        placeholder="添加笔记..."
      />
      <div class="paged-highlight-popover__foot">
        <button type="button" class="save-note-btn" @click="saveHighlightNote">保存笔记</button>
      </div>
    </div>

    <!-- 富文本脚注浮窗 -->
    <PagedFootnotePopover
      :show="footnoteModal.show"
      :blocks="footnoteModal.target?.blocks || []"
      :section-char-range="footnoteModal.target?.section.charRange || [0, 0]"
      :target-char-offset="footnoteModal.target?.targetCharOffset ?? 0"
      :page-number="footnoteModal.target?.pageNumber"
      :left="footnoteModal.left"
      :top="footnoteModal.top"
      :session="session"
      :resources="resources"
      :ruby-mode="appearance.rubyMode"
      :active-lookup-key="lookup.activeState.value?.key ?? null"
      :active-ranges="activeCapsuleRanges"
      :selections="selections"
      @close="footnoteModal.show = false"
      @jump-to-source="footnoteModal.show = false; jumpToCharOffset($event, true, currentChapterTitle)"
      @lookup-part="void openLookupForPart($event.part, $event.element)"
      @open-image="lightbox = { show: true, src: $event.src, alt: $event.alt }"
      @open-footnote="handleOpenFootnote"
      @navigate-link="handleNavigateLink"
    />

    <!-- 导航侧栏 -->
    <ReaderNavigationPanel
      :show="navOpen"
      :chapters="readerDocument.chapters"
      :toc="richAst.toc"
      :current-id="currentChapterId"
      :current-offset="currentPage.charRange[0]"
      :page-number-for-offset="pageNumberForOffset"
      :chapter-title-for-offset="chapterTitleForOffset"
      :bookmarks="bookmarks"
      :selections="selections"
      :requested-tab="navRequestedTab"
      @close="navOpen = false"
      @navigate="handleNavigateChapter"
      @jump-to-offset="navOpen = false; jumpToCharOffset($event, true, currentChapterTitle)"
      @remove-bookmark="void removeBookmark($event)"
      @remove-selection="emit('removeSelection', $event)"
      @update-selection="(sel, note) => emit('updateSelection', sel, note)"
      @export-json="emit('exportSelections')"
      @export-markdown="exportFilteredMarkdown"
    />

    <!-- 书籍详情与阅读统计面板 -->
    <BookInfoModal
      :show="bookInfoOpen"
      :book="book"
      :fallback-title="readerDocument.metadata.title || '文本阅读'"
      :fallback-author="readerDocument.metadata.author || ''"
      :writing-mode="writingMode"
      :total-chars="totalChars"
      :chapter-count="chapterNavPoints.length"
      :current-page="globalPageNumber"
      :total-pages="totalBookPages"
      :current-chapter="currentChapterTitle"
      :percent="estimate.percent"
      :remaining-label="remainingLabel"
      :completion-label="estimate.completionLabel"
      :stats="stats.summary.value"
      :book-total-seconds="stats.effectiveBookTotalSeconds.value"
      :session-seconds="stats.sessionSeconds.value"
      :session-pages="stats.sessionPages.value"
      :bookmark-count="bookmarks.length"
      :note-count="selections.length"
      @close="bookInfoOpen = false"
      @open-bookmarks="bookInfoOpen = false; navRequestedTab = 'bookmarks'; navOpen = true"
      @open-notes="bookInfoOpen = false; navRequestedTab = 'notes'; navOpen = true"
      @reset-speed="void stats.resetSpeedCalibration()"
    />

    <ReaderSettingsModals
      :show-appearance="appearanceOpen"
      :appearance="appearance"
      :show-ruby-menu="showRubyMenu"
      :show-syntax-menu="showSyntaxMenu"
      :syntax-options="syntaxOptions"
      :show-dictionary-settings="showDictionarySettings"
      :dictionary-settings="dictionarySettings"
      @close-appearance="appearanceOpen = false"
      @update-appearance="emit('updateAppearance', $event)"
      @close-ruby-menu="showRubyMenu = false"
      @update-ruby-mode="emit('updateAppearance', { ...appearance, rubyMode: $event })"
      @close-syntax-menu="showSyntaxMenu = false"
      @update-syntax-options="updateSyntaxOptions"
      @close-dictionary-settings="showDictionarySettings = false"
      @reorder-dictionaries="lookup.setDictionaryOrder($event)"
      @dictionaries-changed="handleDictionariesChanged"
      @packs-changed="emit('sync')"
    />

    <ImageLightbox
      :show="lightbox.show"
      :src="lightbox.src"
      :alt="lightbox.alt"
      @close="lightbox.show = false"
    />
  </div>
</template>

<style scoped>
.paged-reader {
  position: relative;
  display: flex;
  flex: 1;
  min-height: 0;
  width: 100%;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg-primary);
  color: var(--text-primary);
}

/* 五套阅读主题变量 */
.paged-reader[data-theme="paper"] {
  --bg-primary: #fcfbfa;
  --bg-secondary: #f3f1ec;
  --text-primary: #1f2328;
  --text-secondary: #57606a;
  --text-muted: #7a828e;
  --border-color: #e4e1da;
}

.paged-reader[data-theme="sepia"] {
  --bg-primary: #f6eedc;
  --bg-secondary: #ece1c8;
  --text-primary: #3b2f23;
  --text-secondary: #685543;
  --text-muted: #8a7763;
  --border-color: #ddd0b4;
}

.paged-reader[data-theme="dark"] {
  --bg-primary: #181b22;
  --bg-secondary: #222630;
  --text-primary: #e4e8f0;
  --text-secondary: #a8b0be;
  --text-muted: #7d8696;
  --border-color: #2f3542;
}

.paged-reader[data-theme="oled"] {
  --bg-primary: #000000;
  --bg-secondary: #111317;
  --text-primary: #e6e8ec;
  --text-secondary: #9aa3b2;
  --text-muted: #6e7787;
  --border-color: #23262e;
}

.paged-reader[data-theme="eink"] {
  --bg-primary: #ffffff;
  --bg-secondary: #ffffff;
  --text-primary: #000000;
  --text-secondary: #000000;
  --text-muted: #222222;
  --border-color: #000000;
}

.reader-view__actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.reader-view__actions button {
  position: relative;
  display: inline-flex;
  min-width: 32px;
  height: 32px;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 6px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}

.reader-view__actions button:hover,
.reader-view__actions button[aria-pressed="true"] {
  background: var(--accent-light);
  color: var(--accent-color);
}

.reader-view__chapter {
  max-width: 170px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 0.75rem;
}

@media (max-width: 700px) {
  .reader-view__chapter {
    display: none;
  }
}

.icon-btn {
  display: grid;
  width: 30px;
  height: 30px;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}

.icon-btn:hover {
  background: var(--bg-secondary);
  color: var(--text-primary);
}

.icon-btn.is-active {
  color: var(--accent-color);
  background: var(--accent-light);
}

.paged-workspace {
  position: relative;
  display: flex;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.paged-workspace__main {
  position: relative;
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
}

.paged-stage {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  direction: ltr;
  padding: var(--page-pad-y) var(--page-pad-x);
}

.paged-chrome-hotspot {
  position: absolute;
  right: 0;
  left: 0;
  z-index: 30;
  background: transparent;
}

.paged-chrome-hotspot--top {
  top: 0;
  height: 18px;
}

.paged-chrome-hotspot--bottom {
  bottom: 0;
  height: 24px;
}

.paged-control-bar-shell {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  z-index: 38;
  transform: translateY(100%);
  opacity: 0;
  pointer-events: none;
  transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.16s ease;
}

.paged-control-bar-shell.is-visible {
  transform: translateY(0);
  opacity: 1;
  pointer-events: auto;
}

.paged-reader[data-theme="eink"] .paged-control-bar-shell {
  transition: none;
}

.cross-select-banner {
  position: absolute;
  top: 8px;
  left: 50%;
  z-index: 44;
  transform: translateX(-50%);
  display: inline-flex;
  max-width: calc(100% - 28px);
  align-items: center;
  gap: 10px;
  padding: 5px 12px;
  border: 1px solid var(--accent-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  color: var(--text-primary);
  font-size: 0.74rem;
}

.cross-select-banner__actions {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 5px;
}

.cross-select-banner button {
  padding: 2px 9px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 0.71rem;
  cursor: pointer;
}

.cross-select-banner button.is-primary {
  border-color: var(--accent-color);
  background: var(--accent-color);
  color: #fff;
}

.paged-stage__clip {
  position: relative;
  width: var(--page-inner-w);
  height: var(--page-inner-h);
  margin: 0 auto;
  overflow: hidden;
  contain: layout style;
}

.paged-stage__canvas {
  font-family: var(--paged-font-family);
  font-size: var(--paged-font-size);
  line-height: var(--paged-line-height);
  letter-spacing: var(--paged-letter-spacing);
  ruby-position: over;
  will-change: transform;
}

.paged-stage__canvas.is-horizontal {
  height: var(--page-inner-h);
  column-width: var(--col-w);
  column-gap: var(--col-gap);
  column-fill: auto;
  writing-mode: horizontal-tb;
}

.paged-stage__canvas.is-vertical {
  position: absolute;
  top: 0;
  right: 0;
  height: var(--page-inner-h);
  width: max-content;
  writing-mode: vertical-rl;
  text-orientation: mixed;
}

.paged-stage__canvas.is-lens-masked {
  visibility: hidden;
  pointer-events: none;
}

.paged-syntax-lens {
  position: absolute;
  inset: 0;
  z-index: 2;
  overflow: hidden;
}

.paged-syntax-lens__flow {
  font-family: var(--paged-font-family);
  font-size: var(--paged-font-size);
  line-height: var(--paged-line-height);
  letter-spacing: var(--paged-letter-spacing);
  ruby-position: over;
  will-change: transform;
}

.paged-syntax-lens__flow.is-horizontal.is-single-col {
  width: var(--col-w);
  writing-mode: horizontal-tb;
}

.paged-syntax-lens__flow.is-horizontal.is-double-col {
  height: var(--page-inner-h);
  column-width: var(--col-w);
  column-gap: var(--col-gap);
  column-fill: auto;
  writing-mode: horizontal-tb;
}

.paged-syntax-lens__flow.is-vertical {
  position: absolute;
  top: 0;
  right: 0;
  height: var(--page-inner-h);
  width: max-content;
  writing-mode: vertical-rl;
  text-orientation: mixed;
}

.page-edge-nav {
  position: absolute;
  top: 50%;
  z-index: 15;
  display: grid;
  width: 34px;
  height: 56px;
  place-items: center;
  transform: translateY(-50%);
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  opacity: 0;
  cursor: pointer;
  transition: opacity 0.16s ease, background 0.16s ease;
}

.paged-stage:hover .page-edge-nav {
  opacity: 0.55;
}

.page-edge-nav:hover {
  opacity: 1 !important;
  background: var(--bg-secondary);
  color: var(--text-primary);
}

.page-edge-nav--left { left: 6px; }
.page-edge-nav--right { right: 6px; }

.paged-stage__diagram-dock {
  position: absolute;
  right: 0;
  bottom: 44px;
  left: 0;
  z-index: 32;
  display: flex;
  flex-direction: column;
  height: clamp(220px, 34vh, 360px);
  border-top: 1px solid var(--border-color);
  background: var(--bg-primary);
  box-shadow: 0 -6px 20px rgba(0, 0, 0, 0.08);
}

.diagram-dock__handle {
  height: 6px;
  cursor: ns-resize;
  background: transparent;
}

.diagram-dock__body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 4px 12px 10px;
}

/* 可停靠解说面板（右侧栏 / 底部抽屉）：取消 width 逐帧过渡以消除正文整章逐帧重排，改用合成层位移与淡入 */
.paged-layout-pane--panel {
  width: 0;
  flex: 0 0 auto;
  overflow: hidden;
  border-left: 0 solid var(--border-color);
  background: var(--bg-primary);
}

.paged-layout-pane--panel-open {
  width: 400px;
  border-left-width: 1px;
}

.paged-layout-pane--sheet {
  position: fixed;
  right: 0;
  bottom: 0;
  left: 0;
  z-index: 60;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--border-color);
  border-radius: 12px 12px 0 0;
  background: var(--bg-primary);
  box-shadow: 0 -8px 28px rgba(0, 0, 0, 0.14);
}

.paged-sheet-handle {
  display: grid;
  height: 22px;
  place-items: center;
  border: 0;
  background: transparent;
  cursor: ns-resize;
}

.paged-sheet-handle span {
  width: 36px;
  height: 4px;
  border-radius: 999px;
  background: var(--border-color);
}

.paged-layout-scroll:not(.paged-layout-scroll--modal) {
  height: 100%;
  overflow-x: hidden;
  overflow-y: auto;
  padding: 12px 14px 28px;
}

.paged-layout-pane--panel .paged-layout-scroll:not(.paged-layout-scroll--modal) {
  width: 399px;
  min-width: 399px;
}

.paged-layout-content:not(.paged-layout-content--modal) {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: 100%;
  min-width: 0;
}

.paged-layout-pane--panel .paged-dock-enter-active,
.paged-layout-pane--sheet .paged-dock-enter-active {
  transition: transform 160ms cubic-bezier(0.22, 1, 0.36, 1), opacity 140ms ease;
  will-change: transform, opacity;
}

.paged-layout-pane--panel .paged-dock-enter-from {
  opacity: 0;
  transform: translateX(20px);
}

.paged-layout-pane--sheet .paged-dock-enter-from {
  opacity: 0;
  transform: translateY(16px);
}

.paged-reader[data-theme="eink"] .paged-dock-enter-active {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .paged-dock-enter-active {
    transition: none;
  }
}

/* 选区操作条与高亮编辑浮窗 */
.paged-selection-bar {
  position: fixed;
  bottom: 52px;
  left: 50%;
  z-index: 75;
  transform: translateX(-50%);
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 12px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  font-size: 0.78rem;
}

.paged-selection-bar button {
  padding: 3px 9px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 0.74rem;
  cursor: pointer;
}

.color-swatches {
  display: flex;
  align-items: center;
  gap: 6px;
}

.swatch-btn {
  width: 16px !important;
  height: 16px !important;
  padding: 0 !important;
  border: 1.5px solid rgba(0, 0, 0, 0.16) !important;
  border-radius: 50% !important;
  cursor: pointer;
}

.swatch-btn.is-selected {
  outline: 2px solid var(--accent-color);
  outline-offset: 1px;
}

.paged-highlight-popover,
.paged-footnote-popover {
  position: fixed;
  z-index: 90;
  width: min(300px, 86vw);
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  font-size: 0.8rem;
  line-height: 1.5;
}

.paged-highlight-popover__head,
.paged-footnote-popover__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}

.paged-highlight-popover__actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.paged-highlight-popover textarea {
  width: 100%;
  padding: 6px 8px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 0.78rem;
  resize: vertical;
}

.paged-highlight-popover__foot {
  display: flex;
  justify-content: flex-end;
  margin-top: 6px;
}

.save-note-btn,
.text-btn {
  padding: 3px 9px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 0.74rem;
  cursor: pointer;
}

.paged-footnote-popover p {
  margin: 0;
}

.syntax-construction-links {
  display: grid;
  gap: 6px;
}

.syntax-construction-link {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  width: 100%;
  min-width: 0;
  padding: 6px 9px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-subtle, #f7f9fc);
  color: var(--text-primary);
  font: 12.5px/1.45 var(--font-ui);
  text-align: left;
  cursor: pointer;
  transition: border-color 120ms ease, background-color 120ms ease;
}

.syntax-construction-link:hover {
  border-color: var(--accent-color);
  background: color-mix(in srgb, var(--accent-color) 7%, #fff);
}

.syntax-construction-link__tag {
  color: var(--text-muted);
  font-size: 11.5px;
  font-weight: 600;
}

.syntax-construction-link__form {
  color: var(--accent-color);
  font-family: var(--font-ja);
  font-weight: 600;
}

.syntax-construction-link__sep {
  color: var(--text-muted);
}

.syntax-construction-link__title {
  color: var(--text-secondary);
}

.syntax-construction-link__arrow {
  margin-left: auto;
  color: var(--accent-color);
}
</style>
