<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  watch,
} from "vue";
import {
  Bookmark,
  ChevronLeft,
  ChevronRight,
  ListTree,
  LoaderCircle,
  RotateCcw,
  Search,
  Trash2,
  Type,
  X,
} from "@lucide/vue";
import type { BookWritingMode, RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import { resolveRichBookAst } from "../../../reader/ast/fromMarkdown";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import type { ReaderChapter, ReaderDocument } from "../../../reader/document";
import { findTextMatches } from "../../../reader/find";
import type { LibraryBook, LibraryResource } from "../../../reader/library";
import type { BookTurnDirection } from "../../../reader/markPlayback";
import { morphologyLocalTransition } from "../../../reader/morphologyBubble";
import { constrainMergeRange, selectionExcludedRanges } from "../../../reader/mergeLookup";
import {
  formatReadingDuration,
  readingEstimate,
  type ReaderAppearance,
} from "../../../reader/reading";
import {
  alignVerticalParagraphGap,
  pageTranslateX,
  quantizeVerticalPageWidth,
  resolveColumnCount,
  resolveEffectiveWritingMode,
  resolvePageProgression,
} from "../../../reader/paged/axis";
import {
  classifyPointerMove,
  classifyTap,
  WheelTurnController,
  type GestureConfig,
} from "../../../reader/paged/gestures";
import { ReadingHistoryStack } from "../../../reader/paged/history";
import {
  BookPaginationIndex,
  computeHorizontalPages,
  computeVerticalPages,
  findPageIndexByCharOffset,
  type PageSlice,
  type VerticalMeasuredItem,
} from "../../../reader/paged/paginator";
import {
  computeCrossSectionPrefetchRange,
  type PagedCapsulePart,
} from "../../../reader/paged/sectionProjection";
import { L7SessionIndex } from "../../../reader/syntax/store";
import {
  resolveL7Focus,
  type CharRange,
  type GlobalLogicalSentence,
  type L7CorpusIndex,
  type L7FocusContext,
} from "../../../reader/syntax/model";
import {
  DEFAULT_READER_SYNTAX_OPTIONS,
  hasActiveSyntaxDecoration,
  loadSyntaxDisplayOptions,
  saveSyntaxDisplayOptions,
  type SyntaxDisplayOptions,
} from "../../../reader/syntax/options";
import { buildSyntaxPanelView } from "../../../reader/syntax/presentation";
import {
  isWithinPanelGroupTriangle,
  measureIntrinsicPanel,
  placeExplanationPanels,
  placeMorphologyPanels,
  snapshotRect,
} from "../../../explanation/geometry";
import { useMorphologyLayout } from "../../../explanation/morphologyLayout";
import { useExplanationSheet } from "../../../composables/useExplanationSheet";
import { useTouchBrush } from "../../../composables/useTouchBrush";
import { useReaderBookmarks } from "../../../composables/reader/useReaderBookmarks";
import { useReaderLookup } from "../../../composables/reader/useReaderLookup";
import type { DocumentSession } from "../../../reader/session";
import type { HighlightColor, SavedSelection } from "../../../types/reader";
import type { SelectionDraft } from "../ReaderHost.vue";
import GraphHubIcon from "../../common/GraphHubIcon.vue";
import TooltipPanel from "../../TooltipPanel.vue";
import ParticleGrammarPopover from "../../grammar/ParticleGrammarPopover.vue";
import MorphologyLayoutToggle from "../../explanation/MorphologyLayoutToggle.vue";
import ReaderAppearancePanel from "../ReaderAppearancePanel.vue";
import ReaderConnectionTree from "../ReaderConnectionTree.vue";
import ReaderExplanationBubble from "../ReaderExplanationBubble.vue";
import ReaderMorphologyEntry from "../ReaderMorphologyEntry.vue";
import ReaderMorphologySummary from "../ReaderMorphologySummary.vue";
import ReaderNavigationPanel from "../ReaderNavigationPanel.vue";
import ReaderProgressBar from "../ReaderProgressBar.vue";
import ReaderSyntaxMenu from "../syntax/ReaderSyntaxMenu.vue";
import ReaderSyntaxPanel from "../syntax/ReaderSyntaxPanel.vue";
import SyntaxStructureDiagram from "../syntax/SyntaxStructureDiagram.vue";
import ImageLightbox from "./ImageLightbox.vue";
import PagedSectionRenderer from "./PagedSectionRenderer.vue";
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
}>();

const HIGHLIGHT_COLORS: Array<{ id: HighlightColor; label: string; hex: string }> = [
  { id: "yellow", label: "黄色", hex: "#eab308" },
  { id: "green", label: "绿色", hex: "#22c55e" },
  { id: "blue", label: "蓝色", hex: "#3b82f6" },
  { id: "pink", label: "粉色", hex: "#ec4899" },
];

// 1. AST & 分节模型
const richAst = computed(() =>
  resolveRichBookAst(props.readerDocument, props.readerDocument.richAst ?? props.book?.richAst, props.book?.id),
);
const sections = computed(() => richAst.value.sections);
const preparedChars = computed(() => Array.from(props.session.plan.prepared.text));
const totalChars = computed(() => Math.max(richAst.value.totalPreparedChars, preparedChars.value.length));

// 2. 分页索引与当前位置
const paginationIndex = new BookPaginationIndex(sections.value);
const currentSectionIndex = ref(0);
const currentPageIndex = ref(0);
const currentPages = ref<PageSlice[]>([
  { pageIndexInSection: 0, offsetPx: 0, widthPx: 760, charRange: [0, 0] },
]);
const layoutEpoch = ref(0);
const skipAnimationOnce = ref(false);

const currentSection = computed<RichSectionNode>(() =>
  sections.value[currentSectionIndex.value] ?? sections.value[0] ?? {
    id: "section-1",
    role: "content",
    charRange: [0, 0],
    blocks: [],
  },
);

const currentPage = computed<PageSlice>(() =>
  currentPages.value[currentPageIndex.value] ?? currentPages.value[0] ?? {
    pageIndexInSection: 0,
    offsetPx: 0,
    widthPx: 760,
    charRange: [0, 0],
  },
);

// 3. 排版方向、栏数与视口尺寸
const stageViewportRef = ref<HTMLElement | null>(null);
const stageClipRef = ref<HTMLElement | null>(null);
const stageCanvasRef = ref<HTMLElement | null>(null);
const viewportWidth = ref(1000);
const viewportHeight = ref(720);
const swipeDragOffsetPx = ref(0);
const isSwiping = ref(false);

const writingMode = computed<BookWritingMode>(() =>
  resolveEffectiveWritingMode(
    props.appearance.writingMode,
    richAst.value,
    currentSection.value.writingModeOverride,
  ),
);
const progression = computed<"ltr" | "rtl">(() =>
  resolvePageProgression(writingMode.value, richAst.value),
);
const columnCount = computed<1 | 2>(() =>
  resolveColumnCount(props.appearance.columnMode, viewportWidth.value, writingMode.value),
);

const COLUMN_GAP = 48;

const verticalQuant = computed(() => {
  const availW = Math.max(200, viewportWidth.value - props.appearance.pageMarginX * 2);
  return quantizeVerticalPageWidth(availW, props.appearance.fontSize, props.appearance.lineHeight);
});

const innerPageWidth = computed(() => {
  if (writingMode.value === "vertical-rl") {
    return verticalQuant.value.pageWidth;
  }
  return Math.max(240, viewportWidth.value - props.appearance.pageMarginX * 2);
});

const innerPageHeight = computed(() =>
  Math.max(220, viewportHeight.value - props.appearance.pageMarginY * 2),
);

const horizontalColWidth = computed(() =>
  columnCount.value === 2
    ? Math.max(160, Math.floor((innerPageWidth.value - COLUMN_GAP) / 2))
    : innerPageWidth.value,
);

const canvasTranslateX = computed(() =>
  pageTranslateX(currentPage.value.offsetPx, progression.value) + swipeDragOffsetPx.value,
);

const effectiveFontFamily = computed(() => {
  const family = props.appearance.fontFamily;
  if (family === "mincho") return "var(--font-ja-mincho)";
  if (family === "maru") return "var(--font-ja-maru)";
  if (family === "system") return "system-ui, -apple-system, sans-serif";
  return "var(--font-ja-gothic, var(--font-ja))";
});

const stageCssVars = computed<Record<string, string>>(() => {
  const paraGap = writingMode.value === "vertical-rl"
    ? alignVerticalParagraphGap(props.appearance.paragraphGap, verticalQuant.value.linePitch)
    : props.appearance.paragraphGap;
  const padX = writingMode.value === "vertical-rl"
    ? props.appearance.pageMarginX + verticalQuant.value.extraPaddingX
    : props.appearance.pageMarginX;
  return {
    "--page-inner-w": `${innerPageWidth.value}px`,
    "--page-inner-h": `${innerPageHeight.value}px`,
    "--col-w": `${horizontalColWidth.value}px`,
    "--col-gap": `${COLUMN_GAP}px`,
    "--page-pad-x": `${padX}px`,
    "--page-pad-y": `${props.appearance.pageMarginY}px`,
    "--paged-font-size": `${props.appearance.fontSize}px`,
    "--paged-line-height": `${props.appearance.lineHeight}`,
    "--paged-letter-spacing": `${props.appearance.letterSpacing}em`,
    "--paged-para-gap": `${paraGap}px`,
    "--paged-indent": props.appearance.paragraphIndent ? "1em" : "0",
    "--paged-text-align": props.appearance.textAlign,
    "--paged-font-family": effectiveFontFamily.value,
  };
});

// 4. 界面面板与浮层状态
const chromeVisible = ref(true);
const navOpen = ref(false);
const navRequestedTab = ref<"toc" | "bookmarks" | "notes">("toc");
const appearanceOpen = ref(false);
const searchOpen = ref(false);
const searchQuery = ref("");
const searchIndex = ref(0);
const lightbox = ref<{ show: boolean; src: string; alt: string }>({ show: false, src: "", alt: "" });
const footnoteModal = ref<{ show: boolean; text: string; left: number; top: number }>({
  show: false,
  text: "",
  left: 0,
  top: 0,
});
const syntaxOptions = ref<SyntaxDisplayOptions>(
  loadSyntaxDisplayOptions(DEFAULT_READER_SYNTAX_OPTIONS),
);
const showSyntaxMenu = ref(false);
const syntaxEnabled = computed(() => hasActiveSyntaxDecoration(syntaxOptions.value));
const diagramOpen = ref(false);
const diagramHeight = ref(260);
const diagramSentence = shallowRef<GlobalLogicalSentence | null>(null);
const activeBunsetsuKey = ref<string | null>(null);
const hoveredSyntaxEdgeKey = ref<string | null>(null);
const hoveredSyntaxRanges = shallowRef<CharRange[] | null>(null);

function updateSyntaxOptions(next: SyntaxDisplayOptions) {
  syntaxOptions.value = next;
  saveSyntaxDisplayOptions(next);
  if (hasActiveSyntaxDecoration(next)) {
    syncL7ForCurrentPage();
  }
}

// 5. 解说面板布局与抽屉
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
const lookupPlacement = ref({ left: 24, top: 72, width: 380, maxHeight: 420 });
const componentPlacement = ref({ left: 416, top: 72, width: 340, maxHeight: 420 });
const detailPlacement = ref({ left: 24, top: 72, width: 340, maxHeight: 300 });
const connectionPlacement = ref({ left: 380, top: 72, width: 400, maxHeight: 500 });

const isPanelTransitioning = ref(false);
let closeLookupTimer: number | null = null;
let lastPointerPos = { x: 0, y: 0 };

// 6. 书签与划线笔记
const bookIdRef = computed(() => props.book?.id || props.session.plan.id || "adhoc");
const textVersionRef = computed(() => props.session.text_version || "v1");
const {
  bookmarks,
  loadBookmarks,
  removeBookmark,
  findBookmarkInRange,
  toggleBookmarkForRange,
} = useReaderBookmarks(bookIdRef, textVersionRef);

const pendingSelection = ref<{
  start: number;
  end: number;
  surface: string;
  color: HighlightColor;
} | null>(null);

const editingHighlight = ref<{
  selection: SavedSelection;
  noteDraft: string;
  left: number;
  top: number;
} | null>(null);

// 7. L7 句法索引
const l7Index = new L7SessionIndex();
const l7Corpus = shallowRef<L7CorpusIndex | null>(null);
const activeSyntaxSentence = shallowRef<GlobalLogicalSentence | null>(null);
const activeSyntaxRange = ref<CharRange | null>(null);

const activeSyntaxFocus = computed<L7FocusContext | null>(() => {
  if (!l7Corpus.value || !activeSyntaxRange.value) return null;
  return resolveL7Focus(l7Corpus.value, activeSyntaxRange.value);
});

const activeSyntaxView = computed(() => {
  if (!l7Corpus.value || !activeSyntaxFocus.value) return null;
  return buildSyntaxPanelView(activeSyntaxFocus.value, [], 0, l7Corpus.value);
});

const overlayVisible = computed(() =>
  Boolean(
    l7Corpus.value
    && (syntaxEnabled.value || diagramOpen.value || hoveredSyntaxRanges.value?.length)
    && (activeSyntaxSentence.value || hoveredSyntaxRanges.value?.length),
  ),
);

const activeCapsuleRanges = computed<CapsuleActiveRange[] | undefined>(() => {
  const state = lookup.activeState.value;
  if (!state) return undefined;
  return [
    {
      range: state.range,
      tone: state.detailRole === "grammar" ? "grammar" : "blue",
    },
  ];
});

// 8. 阅读历史栈与统计
const historyStack = new ReadingHistoryStack();
const historyVersion = ref(0);
const canReturnHistory = computed(() => {
  void historyVersion.value;
  return historyStack.canBack;
});
const lastHistoryLabel = computed(() => {
  void historyVersion.value;
  return historyStack.lastBackEntry?.label;
});

const currentChapterTitle = computed(() => {
  const offset = currentPage.value.charRange[0];
  let best = "";
  for (const ch of props.readerDocument.chapters) {
    if (ch.charOffset <= offset) best = ch.title;
    else break;
  }
  return best || props.book?.title || props.readerDocument.metadata.title || "正文";
});

const currentChapterId = computed(() => {
  const offset = currentPage.value.charRange[0];
  let best: string | undefined;
  for (const ch of props.readerDocument.chapters) {
    if (ch.charOffset <= offset) best = ch.id;
    else break;
  }
  return best;
});

const currentPageBookmarked = computed(() =>
  Boolean(findBookmarkInRange(currentPage.value.charRange)),
);

const globalPageNumber = computed(() =>
  paginationIndex.toGlobalPageIndex(currentSectionIndex.value, currentPageIndex.value) + 1,
);
const totalBookPages = computed(() => paginationIndex.getTotalPages());

const estimate = computed(() => readingEstimate(currentPage.value.charRange[0], totalChars.value));
const remainingLabel = computed(() => formatReadingDuration(estimate.value.remainingMinutes));

function pageNumberForOffset(offset: number): number {
  const secIdx = paginationIndex.findSectionIndexByCharOffset(offset);
  const sec = sections.value[secIdx];
  const measured = sec ? paginationIndex.getSectionMap(sec.id) : undefined;
  const pageIdx = measured ? findPageIndexByCharOffset(measured.pages, offset) : 0;
  return paginationIndex.toGlobalPageIndex(secIdx, pageIdx) + 1;
}

// 9. 全文搜索
const searchMatches = computed(() => {
  const q = searchQuery.value.trim();
  if (!q) return [];
  return findTextMatches(props.session.plan.prepared.text, q);
});
const activeSearchHighlight = computed<[number, number] | null>(() => {
  if (!searchOpen.value || searchMatches.value.length === 0) return null;
  const hit = searchMatches.value[searchIndex.value % searchMatches.value.length];
  return hit ? [hit.start, hit.end] : null;
});

// 10. 分页测量与锚点保持
let lastMeasuredScrollWidth = 0;

function layoutSignature(): string {
  return [
    Math.round(viewportWidth.value),
    Math.round(viewportHeight.value),
    writingMode.value,
    columnCount.value,
    props.appearance.fontSize,
    props.appearance.lineHeight,
    props.appearance.letterSpacing,
    props.appearance.paragraphGap,
    props.appearance.pageMarginX,
    props.appearance.pageMarginY,
    props.appearance.fontFamily,
    props.appearance.rubyMode,
    props.appearance.paragraphIndent ? 1 : 0,
    props.appearance.textAlign,
    morphologyLayout.docked.value && morphologyLayout.active.value ? morphologyLayout.mode.value : "none",
  ].join("|");
}

function measureCurrentSection(preserveAnchorOffset?: number) {
  if (isPanelTransitioning.value) return;
  const canvas = stageCanvasRef.value;
  const vp = stageViewportRef.value;
  if (!canvas || !vp) return;

  const sig = layoutSignature();
  paginationIndex.invalidateIfSignatureChanged(sig);

  const section = currentSection.value;
  const anchor = preserveAnchorOffset ?? currentPage.value.charRange[0];
  const vpRect = (stageClipRef.value ?? vp).getBoundingClientRect();
  const canvasRect = canvas.getBoundingClientRect();
  const spans = Array.from(canvas.querySelectorAll<HTMLElement>("[data-char-start][data-char-end], figure"));

  let pages: PageSlice[];
  if (writingMode.value === "vertical-rl") {
    const items: VerticalMeasuredItem[] = [];
    for (const el of spans) {
      const r = el.getBoundingClientRect();
      if (r.width <= 0 && r.height <= 0) continue;
      const charStart = el.dataset.charStart !== undefined ? Number(el.dataset.charStart) : undefined;
      const charEnd = el.dataset.charEnd !== undefined ? Number(el.dataset.charEnd) : undefined;
      items.push({
        left: r.left,
        right: r.right,
        charStart: Number.isFinite(charStart) ? charStart : undefined,
        charEnd: Number.isFinite(charEnd) ? charEnd : undefined,
        atomic: el.tagName === "FIGURE" || el.tagName.startsWith("H"),
      });
    }
    const totalW = Math.max(innerPageWidth.value, canvas.scrollWidth);
    lastMeasuredScrollWidth = totalW;
    pages = computeVerticalPages(canvasRect.right, totalW, innerPageWidth.value, section.charRange, items);
  } else {
    const scrollW = Math.max(innerPageWidth.value, canvas.scrollWidth);
    lastMeasuredScrollWidth = scrollW;
    const itemRanges: Array<{ left: number; right: number; charStart: number; charEnd: number }> = [];
    for (const el of spans) {
      if (el.dataset.charStart === undefined || el.dataset.charEnd === undefined) continue;
      const s = Number(el.dataset.charStart);
      const e = Number(el.dataset.charEnd);
      if (!Number.isFinite(s) || !Number.isFinite(e)) continue;
      const r = el.getBoundingClientRect();
      const unshiftedLeft = r.left - vpRect.left - canvasTranslateX.value;
      const unshiftedRight = r.right - vpRect.left - canvasTranslateX.value;
      itemRanges.push({ left: unshiftedLeft, right: unshiftedRight, charStart: s, charEnd: e });
    }
    pages = computeHorizontalPages(scrollW, innerPageWidth.value, COLUMN_GAP, section.charRange, itemRanges);
  }

  paginationIndex.setMeasuredSection(section.id, pages, sig);
  currentPages.value = pages;
  const targetIdx = findPageIndexByCharOffset(pages, anchor);
  skipAnimationOnce.value = true;
  currentPageIndex.value = Math.max(0, Math.min(pages.length - 1, targetIdx));
  layoutEpoch.value += 1;
  nextTick(() => {
    skipAnimationOnce.value = false;
  });
  dispatchRangeRequest(true);
}

function resolveLogoTurnDirection(delta: -1 | 1): BookTurnDirection {
  // 屏幕视觉流向：LTR 下一页与 RTL 上一页均为右→左翻动；RTL 下一页与 LTR 上一页为左→右翻动
  if (progression.value === "rtl") {
    return delta > 0 ? "ltr" : "rtl";
  }
  return delta > 0 ? "rtl" : "ltr";
}

function emitLogoPageTurn(delta: -1 | 1) {
  if (props.appearance.pageAnimation === "none" || props.appearance.theme === "eink") return;
  emit("pageTurn", resolveLogoTurnDirection(delta), 180);
}

// 11. 翻页与跳转
function turnPage(delta: -1 | 1, options?: { skipLogoPulse?: boolean }) {
  const nextPage = currentPageIndex.value + delta;
  if (nextPage >= 0 && nextPage < currentPages.value.length) {
    currentPageIndex.value = nextPage;
    if (!options?.skipLogoPulse) emitLogoPageTurn(delta);
    onPageChanged();
    return;
  }
  const nextSection = currentSectionIndex.value + delta;
  if (nextSection < 0 || nextSection >= sections.value.length) return;
  if (!options?.skipLogoPulse) emitLogoPageTurn(delta);
  currentSectionIndex.value = nextSection;
  nextTick(() => {
    const targetOffset = delta > 0
      ? sections.value[nextSection].charRange[0]
      : Math.max(sections.value[nextSection].charRange[0], sections.value[nextSection].charRange[1] - 1);
    measureCurrentSection(targetOffset);
    onPageChanged();
  });
}

function jumpToCharOffset(offset: number, recordHistory = true, label?: string) {
  const prevOffset = currentPage.value.charRange[0];
  const bounded = Math.max(0, Math.min(totalChars.value, Math.floor(offset)));
  if (recordHistory) {
    historyStack.push({
      charOffset: prevOffset,
      sectionId: currentSection.value.id,
      label: label ?? currentChapterTitle.value,
    });
    historyVersion.value += 1;
  }
  const secIdx = paginationIndex.findSectionIndexByCharOffset(bounded);
  if (secIdx !== currentSectionIndex.value) {
    emitLogoPageTurn(bounded >= prevOffset ? 1 : -1);
    currentSectionIndex.value = secIdx;
    nextTick(() => {
      measureCurrentSection(bounded);
      onPageChanged();
    });
  } else {
    const pageIdx = findPageIndexByCharOffset(currentPages.value, bounded);
    if (pageIdx !== currentPageIndex.value) {
      emitLogoPageTurn(pageIdx > currentPageIndex.value ? 1 : -1);
    }
    skipAnimationOnce.value = true;
    currentPageIndex.value = pageIdx;
    nextTick(() => {
      skipAnimationOnce.value = false;
    });
    onPageChanged();
  }
}

function seekGlobalPage(globalPageIndex: number) {
  const target = paginationIndex.fromGlobalPageIndex(globalPageIndex);
  jumpToCharOffset(target.estimatedCharOffset, true, currentChapterTitle.value);
}

function returnHistory() {
  const entry = historyStack.back({
    charOffset: currentPage.value.charRange[0],
    sectionId: currentSection.value.id,
    label: currentChapterTitle.value,
  });
  historyVersion.value += 1;
  if (entry) jumpToCharOffset(entry.charOffset, false);
}

function forwardHistory() {
  const entry = historyStack.forward({
    charOffset: currentPage.value.charRange[0],
    sectionId: currentSection.value.id,
    label: currentChapterTitle.value,
  });
  historyVersion.value += 1;
  if (entry) jumpToCharOffset(entry.charOffset, false);
}

function handleNavigateChapter(chapter: ReaderChapter) {
  navOpen.value = false;
  jumpToCharOffset(chapter.charOffset, true, currentChapterTitle.value);
}

// 12. DocumentSession 范围请求（当前页 + 跨章前后各 2 页预取）
let rangeRequestTimer: number | null = null;

function dispatchRangeRequest(immediate = false) {
  const run = () => {
    rangeRequestTimer = null;
    const range = computeCrossSectionPrefetchRange(
      sections.value,
      currentSectionIndex.value,
      currentPages.value,
      currentPageIndex.value,
      paginationIndex,
    );
    emit("viewportRange", currentPage.value.charRange);
    emit("range", range);
  };
  if (rangeRequestTimer !== null) {
    window.clearTimeout(rangeRequestTimer);
    rangeRequestTimer = null;
  }
  if (immediate) {
    run();
  } else {
    // 避开翻页平移动画首帧，减少主线程并发 IPC 与单元投影开销
    rangeRequestTimer = window.setTimeout(run, 48);
  }
}

// 13. 进度防抖上报（700ms）与卸载/切页同步提交
let progressTimer: number | null = null;
let sessionStartMs = Date.now();
let lastReportedOffset = -1;

function flushProgressNow() {
  if (progressTimer !== null) {
    window.clearTimeout(progressTimer);
    progressTimer = null;
  }
  const offset = currentPage.value.charRange[0];
  const now = Date.now();
  const seconds = Math.max(0, Math.round((now - sessionStartMs) / 1000));
  if (offset === lastReportedOffset && seconds === 0) return;
  sessionStartMs = now;
  lastReportedOffset = offset;
  emit("progress", offset, currentChapterTitle.value || null, seconds);
}

function scheduleProgressReport() {
  if (progressTimer !== null) window.clearTimeout(progressTimer);
  progressTimer = window.setTimeout(flushProgressNow, 700);
}

function onPageChanged() {
  layoutEpoch.value += 1;
  footnoteModal.value.show = false;
  editingHighlight.value = null;
  pendingSelection.value = null;
  if (diagramOpen.value && diagramSentence.value) {
    const [sStart, sEnd] = diagramSentence.value.globalRange;
    const [pStart, pEnd] = currentPage.value.charRange;
    if (sEnd <= pStart || sStart >= pEnd) {
      diagramOpen.value = false;
    }
  }
  if (!morphologyLayout.docked.value) {
    closeLookupSession();
  }
  dispatchRangeRequest();
  scheduleProgressReport();
}

// 14. 查词、解说面板定位与 L7 聚焦
function syncL7ForCurrentPage(): L7CorpusIndex {
  const corpus = l7Index.syncSession(props.session, [currentPage.value.charRange]);
  l7Corpus.value = corpus;
  return corpus;
}

function updateFloatingPlacements(anchorRect: DOMRect) {
  const vp = { width: window.innerWidth, height: window.innerHeight };
  const snap = snapshotRect(anchorRect);
  const hasDetail = Boolean(lookup.activeDetail.value && !lookup.relatedWord.value && !lookup.componentHit.value);
  if (hasDetail && lookup.activeDetail.value?.connection) {
    const entryEl = document.getElementById("paged-morphology-detail");
    const connEl = document.getElementById("paged-morphology-connection");
    const dictEl = document.getElementById("paged-primary");
    const entrySize = entryEl ? measureIntrinsicPanel(entryEl) : { width: 340, height: 220 };
    const connSize = connEl ? measureIntrinsicPanel(connEl) : { width: 400, height: 320 };
    const dictSize = dictEl ? measureIntrinsicPanel(dictEl) : { width: 360, height: 340 };
    const placed = placeMorphologyPanels(snap, entrySize, connSize, dictSize, vp, writingMode.value);
    detailPlacement.value = placed.entry;
    connectionPlacement.value = placed.connection;
    lookupPlacement.value = placed.dictionary;
    return;
  }
  const hasComp = Boolean(lookup.componentHit.value);
  const placed = placeExplanationPanels(
    snap,
    snap,
    { width: 360, height: 340 },
    vp,
    hasComp ? { width: 340, height: 340 } : undefined,
    writingMode.value,
  );
  if (hasComp && placed.whole) {
    lookupPlacement.value = placed.whole;
    componentPlacement.value = placed.component;
  } else {
    lookupPlacement.value = placed.component;
  }
}

function cancelCloseLookup() {
  if (closeLookupTimer !== null) {
    window.clearTimeout(closeLookupTimer);
    closeLookupTimer = null;
  }
}

function isPointerInsideExplanation(target: EventTarget | null, x: number, y: number): boolean {
  if (!(target instanceof Element)) return false;
  if (
    target.closest("[data-explanation-panel]")
    || target.closest("[data-morphology-layout-shell]")
    || target.closest("[data-lookup-key]")
    || target.closest(".paged-syntax-overlay")
  ) {
    return true;
  }
  const primaryEl = document.getElementById("paged-primary");
  const compEl = document.getElementById("paged-component");
  if (primaryEl && compEl) {
    const r1 = snapshotRect(primaryEl.getBoundingClientRect());
    const r2 = snapshotRect(compEl.getBoundingClientRect());
    if (isWithinPanelGroupTriangle(x, y, r1, r2, writingMode.value)) return true;
  }
  const detailEl = document.getElementById("paged-morphology-detail");
  const connEl = document.getElementById("paged-morphology-connection");
  if (detailEl && connEl) {
    const r1 = snapshotRect(detailEl.getBoundingClientRect());
    const r2 = snapshotRect(connEl.getBoundingClientRect());
    if (isWithinPanelGroupTriangle(x, y, r1, r2, writingMode.value)) return true;
  }
  return false;
}

function scheduleCloseLookup(event?: PointerEvent) {
  if (morphologyLayout.docked.value) return;
  if (lookup.activeState.value?.isSelection || lookup.relatedWord.value) return;
  if (event) {
    lastPointerPos = { x: event.clientX, y: event.clientY };
    if (isPointerInsideExplanation(event.relatedTarget, event.clientX, event.clientY)) {
      return;
    }
  }
  cancelCloseLookup();
  closeLookupTimer = window.setTimeout(() => {
    const hit = document.elementFromPoint(lastPointerPos.x, lastPointerPos.y);
    if (isPointerInsideExplanation(hit, lastPointerPos.x, lastPointerPos.y)) return;
    closeLookupSession();
  }, 140);
}

function closeLookupSession() {
  cancelCloseLookup();
  lookup.clearLookup();
  morphologyLayout.active.value = false;
}

async function openLookupForPart(part: PagedCapsulePart, element: HTMLElement) {
  if (!part.hit) return;
  cancelCloseLookup();
  const rect = element.getBoundingClientRect();
  const hit = part.hit;

  const child = hit.children
    .filter((c) => c.decision === "queryable" && c.char_range[0] <= part.range[0] && part.range[1] <= c.char_range[1])
    .sort((a, b) => (a.char_range[1] - a.char_range[0]) - (b.char_range[1] - b.char_range[0]))[0] ?? null;

  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `${hit.key}:${part.range[0]}:${part.range[1]}`;
  updateFloatingPlacements(rect);

  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, part.range);
  activeSyntaxSentence.value = focus?.logicalSentence ?? null;
  activeSyntaxRange.value = part.range;
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;

  await lookup.queryTarget({
    sessionId: props.session.session_id,
    textVersion: props.session.text_version,
    generation: props.session.generation,
    unitId: hit.unitId,
    artifactRevision: hit.artifactRevision,
    target: hit.target,
    range: hit.range,
    anchorRect: rect,
    document: hit.document,
    detail: part.detail,
    detailRole: part.detailRole,
    component: child ? { target: child, range: child.char_range } : null,
  });

  await nextTick();
  updateFloatingPlacements(rect);
}

function handlePartEnter(payload: { part: PagedCapsulePart; element: HTMLElement; event: PointerEvent }) {
  if ((syntaxEnabled.value || diagramOpen.value) && activeSyntaxSentence.value) {
    const [sStart, sEnd] = activeSyntaxSentence.value.globalRange;
    if (payload.part.range[0] < sEnd && payload.part.range[1] > sStart) {
      hoveredSyntaxRanges.value = [payload.part.range];
    }
  }
}

function handlePartLeave() {
  hoveredSyntaxRanges.value = null;
}

function handleOverlayFocusRange(range: CharRange) {
  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, range);
  activeSyntaxRange.value = range;
  activeSyntaxSentence.value = focus?.logicalSentence ?? activeSyntaxSentence.value;
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;
  if (range[1] <= currentPage.value.charRange[0] || range[0] >= currentPage.value.charRange[1]) {
    jumpToCharOffset(range[0], true, currentChapterTitle.value);
  }
}

function handleDblclickSentence(payload: { charOffset: number; event: MouseEvent }) {
  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, [payload.charOffset, payload.charOffset + 1]);
  const sentence = focus?.logicalSentence ?? corpus.logicalSentences[0] ?? null;
  if (!sentence) return;
  diagramSentence.value = sentence;
  activeSyntaxSentence.value = sentence;
  activeSyntaxRange.value = [payload.charOffset, payload.charOffset + 1];
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;
  diagramOpen.value = true;
}

// 15. 5px 拖选合并、Shift 自由选区、长按 TouchBrush 与高亮操作
const mergeRange = ref<[number, number] | null>(null);

interface MergeDraft {
  pointerId: number;
  startPartEl: HTMLElement;
  blockRange: [number, number];
  startRange: [number, number];
  startX: number;
  startY: number;
  moved: boolean;
  free: boolean;
  unitId: string;
}
let mergeDraft: MergeDraft | null = null;
let suppressNextTap = false;

const touchBrush = useTouchBrush("[data-touch-brush]", (element, key) => {
  const partStart = Number(element.dataset.charStart);
  const partEnd = Number(element.dataset.charEnd);
  if (!Number.isFinite(partStart) || !Number.isFinite(partEnd)) return;
  const targetUnit = props.session.plan.units.find(
    (u) => u.anchor.char_range[0] <= partStart && partStart < u.anchor.char_range[1],
  );
  if (!targetUnit) return;
  const update = props.session.units[targetUnit.id];
  if (!update || update.stage !== "complete" || !update.document) return;
  const lookupData = update.lookup as { outer_targets?: Array<{ id: string; char_range: [number, number]; surface: string; morpheme_ids: string[]; lexical_core_ids: string[]; source_formation_ids: string[]; lookup_forms: Array<{ kind: string; form: string; reading: string | null }>; reading_evidence: string[]; decision: string; reason: string }> } | undefined;
  const ctx = targetUnit.context_range[0];
  const target = lookupData?.outer_targets?.find(
    (t) => t.char_range[0] + ctx <= partStart && t.char_range[1] + ctx >= partEnd,
  );
  if (!target) return;
  void openLookupForPart(
    {
      key,
      text: element.textContent || "",
      range: [partStart, partEnd],
      capsuleKey: element.dataset.lookupKey ?? null,
      detail: null,
      hit: {
        key: `${targetUnit.id}:${target.id}`,
        unitId: targetUnit.id,
        artifactRevision: update.artifact_revision,
        contextOffset: ctx,
        target: target as NonNullable<PagedCapsulePart["hit"]>["target"],
        range: [target.char_range[0] + ctx, target.char_range[1] + ctx],
        children: [],
        document: update.document,
      },
    },
    element,
  );
});

function charOffsetAtPoint(x: number, y: number): number | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-char-start][data-char-end]");
  if (!el) return null;
  const s = Number(el.dataset.charStart);
  return Number.isFinite(s) ? s : null;
}

function handleHighlightSelect(payload: { selection: SavedSelection; rect: DOMRect }) {
  editingHighlight.value = {
    selection: payload.selection,
    noteDraft: payload.selection.note || "",
    left: Math.max(12, Math.min(window.innerWidth - 300, payload.rect.left)),
    top: Math.max(54, Math.min(window.innerHeight - 200, payload.rect.bottom + 8)),
  };
}

function setHighlightColor(sel: SavedSelection, color: HighlightColor) {
  emit("saveSelection", {
    start: sel.start,
    end: sel.end,
    surface: sel.surface,
    baseForm: sel.base_form,
    reading: sel.reading,
    note: sel.note,
    color,
    kind: sel.kind ?? "highlight",
    created_at: sel.created_at,
  });
  if (editingHighlight.value) {
    editingHighlight.value.selection = { ...sel, color };
  }
}

function saveHighlightNote() {
  if (!editingHighlight.value) return;
  emit("updateSelection", editingHighlight.value.selection, editingHighlight.value.noteDraft);
  editingHighlight.value = null;
}

function savePendingHighlight(color: HighlightColor) {
  if (!pendingSelection.value) return;
  const { start, end, surface } = pendingSelection.value;
  emit("saveSelection", {
    start,
    end,
    surface,
    baseForm: surface,
    reading: "",
    color,
    kind: "highlight",
  });
  pendingSelection.value = null;
  window.getSelection?.()?.removeAllRanges();
}

function lookupPendingSelection() {
  if (!pendingSelection.value) return;
  const { start, end, surface } = pendingSelection.value;
  const unit = props.session.plan.units.find(
    (u) => u.anchor.char_range[0] <= start && start < u.anchor.char_range[1],
  );
  const vpRect = stageViewportRef.value?.getBoundingClientRect() ?? new DOMRect(120, 120, 40, 24);
  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `sel:${start}:${end}`;
  updateFloatingPlacements(vpRect);
  void lookup.querySelection({
    surface,
    range: [start, end],
    unitId: unit?.id ?? "",
    anchorRect: vpRect,
    routingPolicy: props.session.plan.routing.requested,
  });
}

// 16. 脚注与书内链接
function findAnchorBlock(sectionId?: string, anchorId?: string): { section: RichSectionNode; block?: RichBlockNode } | null {
  const sec = sectionId
    ? sections.value.find((s) => s.id === sectionId)
    : currentSection.value;
  if (!sec) return null;
  if (!anchorId) return { section: sec };
  const blk = sec.blocks.find((b) => "anchorIds" in b && b.anchorIds?.includes(anchorId));
  return { section: sec, block: blk };
}

function extractBlockPlainText(block?: RichBlockNode): string {
  if (!block || !("inlines" in block)) return "";
  return block.inlines
    .map((n) => (n.kind === "text" ? n.text : n.kind === "ruby" ? n.runs.map((r) => r.base).join("") : ""))
    .join("");
}

function handleOpenFootnote(payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }) {
  const hit = findAnchorBlock(payload.targetSectionId, payload.targetAnchorId);
  const text = extractBlockPlainText(hit?.block) || "未找到对应脚注内容";
  footnoteModal.value = {
    show: true,
    text,
    left: Math.max(16, Math.min(window.innerWidth - 340, payload.rect.left)),
    top: Math.max(56, Math.min(window.innerHeight - 160, payload.rect.bottom + 8)),
  };
}

function handleNavigateLink(payload: { targetSectionId?: string; targetAnchorId?: string }) {
  const hit = findAnchorBlock(payload.targetSectionId, payload.targetAnchorId);
  if (!hit) return;
  const targetOffset = hit.block && "charRange" in hit.block
    ? hit.block.charRange[0]
    : hit.section.charRange[0];
  jumpToCharOffset(targetOffset, true, currentChapterTitle.value);
}

// 17. 书签切换
async function toggleCurrentBookmark() {
  const [start, end] = currentPage.value.charRange;
  const excerpt = preparedChars.value.slice(start, Math.min(end, start + 60)).join("");
  await toggleBookmarkForRange(currentPage.value.charRange, {
    sectionId: currentSection.value.id,
    chapterTitle: currentChapterTitle.value,
    excerpt,
  });
}

// 18. 手势与滚轮
const wheelController = new WheelTurnController();
let pointerStart: { x: number; y: number; time: number; type: "mouse" | "touch" | "pen"; onText: boolean } | null = null;

function currentGestureConfig(): GestureConfig {
  return {
    progression: progression.value,
    viewportWidth: viewportWidth.value,
    tapZoneTurnPage: props.appearance.tapZoneTurnPage,
    wheelTurnPage: props.appearance.wheelTurnPage,
    immersiveChrome: props.appearance.immersiveChrome,
  };
}

function onStagePointerDown(event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest(".paged-stage__diagram-dock, .paged-syntax-overlay, .page-edge-nav")) {
    return;
  }
  editingHighlight.value = null;
  if (event.pointerType === "touch") {
    touchBrush.start(event);
  }
  const partEl = target?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
  const onText = Boolean(target?.closest("[data-part-key], .paged-inline-link, [data-char-start]"));

  pointerStart = {
    x: event.clientX,
    y: event.clientY,
    time: performance.now(),
    type: (event.pointerType as "mouse" | "touch" | "pen") || "mouse",
    onText,
  };

  if (event.pointerType === "mouse" && event.button === 0 && partEl) {
    const s = Number(partEl.dataset.charStart);
    const e = Number(partEl.dataset.charEnd);
    const blockEl = partEl.closest<HTMLElement>("[data-block-id][data-char-start][data-char-end]");
    const bStart = blockEl ? Number(blockEl.dataset.charStart) : s;
    const bEnd = blockEl ? Number(blockEl.dataset.charEnd) : e;
    const unit = props.session.plan.units.find(
      (u) => u.anchor.char_range[0] <= s && s < u.anchor.char_range[1],
    );
    if (Number.isFinite(s) && Number.isFinite(e)) {
      mergeDraft = {
        pointerId: event.pointerId,
        startPartEl: partEl,
        blockRange: [bStart, bEnd],
        startRange: [s, e],
        startX: event.clientX,
        startY: event.clientY,
        moved: false,
        free: event.shiftKey,
        unitId: unit?.id ?? "",
      };
    }
  }
}

function onStagePointerMove(event: PointerEvent) {
  if (pointerStart && pointerStart.type === "touch" && event.pointerType === "touch" && !mergeDraft) {
    const dx = event.clientX - pointerStart.x;
    const dy = event.clientY - pointerStart.y;
    if (Math.abs(dx) > Math.abs(dy) && Math.abs(dx) > 6) {
      isSwiping.value = true;
      swipeDragOffsetPx.value = dx * 0.42;
      const dir: BookTurnDirection = dx < 0 ? "rtl" : "ltr";
      const progress = Math.min(0.95, Math.abs(dx) / Math.max(180, innerPageWidth.value * 0.45));
      if (props.appearance.pageAnimation !== "none" && props.appearance.theme !== "eink") {
        emit("pageTurnScrub", dir, progress);
      }
    }
    return;
  }
  if (!mergeDraft || event.pointerId !== mergeDraft.pointerId) return;
  const dist = Math.hypot(event.clientX - mergeDraft.startX, event.clientY - mergeDraft.startY);
  if (!mergeDraft.moved && dist < 5) return;

  if (!mergeDraft.free) {
    event.preventDefault();
    const sel = window.getSelection?.();
    if (sel && !sel.isCollapsed) sel.removeAllRanges();
  }
  mergeDraft.moved = true;

  const hoverEl = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
  if (!hoverEl) return;
  const hs = Number(hoverEl.dataset.charStart);
  const he = Number(hoverEl.dataset.charEnd);
  if (!Number.isFinite(hs) || !Number.isFinite(he)) return;

  const rawRange: [number, number] = [
    Math.max(mergeDraft.blockRange[0], Math.min(mergeDraft.startRange[0], hs)),
    Math.min(mergeDraft.blockRange[1], Math.max(mergeDraft.startRange[1], he)),
  ];
  const unitUpdate = mergeDraft.unitId ? props.session.units[mergeDraft.unitId] : undefined;
  const unitPlan = mergeDraft.unitId ? props.session.plan.units.find((u) => u.id === mergeDraft!.unitId) : undefined;
  const excluded = unitUpdate?.document && unitPlan
    ? selectionExcludedRanges(unitUpdate.document, unitPlan.context_range[0])
    : [];
  const constrained = mergeDraft.free
    ? rawRange
    : constrainMergeRange(preparedChars.value, rawRange, mergeDraft.startRange[0], excluded);
  mergeRange.value = constrained;
}

function onStagePointerCancel() {
  if (isSwiping.value && pointerStart) {
    const dir: BookTurnDirection = swipeDragOffsetPx.value < 0 ? "rtl" : "ltr";
    emit("pageTurnSettle", dir, false, 140);
  }
  isSwiping.value = false;
  swipeDragOffsetPx.value = 0;
  pointerStart = null;
  mergeDraft = null;
}

function onStagePointerUp(event: PointerEvent) {
  if (mergeDraft && event.pointerId === mergeDraft.pointerId) {
    const draft = mergeDraft;
    mergeDraft = null;
    if (draft.moved) {
      suppressNextTap = true;
      const finalRange = mergeRange.value;
      mergeRange.value = null;
      if (finalRange && finalRange[1] > finalRange[0]) {
        const surface = preparedChars.value.slice(finalRange[0], finalRange[1]).join("");
        const rect = draft.startPartEl.getBoundingClientRect();
        if (draft.free) {
          pendingSelection.value = {
            start: finalRange[0],
            end: finalRange[1],
            surface,
            color: "yellow",
          };
        } else {
          pendingSelection.value = {
            start: finalRange[0],
            end: finalRange[1],
            surface,
            color: "yellow",
          };
          morphologyLayout.active.value = true;
          morphologyLayout.contentKey.value = `merge:${finalRange[0]}:${finalRange[1]}`;
          updateFloatingPlacements(rect);
          void lookup.querySelection({
            surface,
            range: finalRange,
            unitId: draft.unitId,
            anchorRect: rect,
            routingPolicy: props.session.plan.routing.requested,
          });
        }
      }
      pointerStart = null;
      return;
    }
  }

  if (touchBrush.consumeClick() || suppressNextTap) {
    suppressNextTap = false;
    pointerStart = null;
    return;
  }

  // 检查是否存在原生选区
  const nativeSel = window.getSelection?.();
  if (nativeSel && !nativeSel.isCollapsed && nativeSel.toString().trim().length > 0) {
    const s = charOffsetAtPoint(pointerStart?.x ?? event.clientX, pointerStart?.y ?? event.clientY);
    const e = charOffsetAtPoint(event.clientX, event.clientY);
    const txt = nativeSel.toString().trim();
    if (s !== null && e !== null) {
      const start = Math.min(s, e);
      const end = Math.max(start + Array.from(txt).length, Math.max(s, e));
      pendingSelection.value = { start, end, surface: txt, color: "yellow" };
    }
    pointerStart = null;
    return;
  }

  const wasSwiping = isSwiping.value;
  isSwiping.value = false;
  swipeDragOffsetPx.value = 0;

  if (!pointerStart) return;
  const start = pointerStart;
  pointerStart = null;

  const dx = event.clientX - start.x;
  const dy = event.clientY - start.y;
  const durationMs = performance.now() - start.time;
  const cfg = currentGestureConfig();

  const moveDecision = classifyPointerMove(
    {
      dx,
      dy,
      durationMs,
      pointerType: start.type,
      startedOnText: start.onText,
      shiftKey: event.shiftKey,
    },
    cfg,
  );
  if (moveDecision.kind === "swipe-turn") {
    if (wasSwiping && props.appearance.pageAnimation !== "none" && props.appearance.theme !== "eink") {
      emit("pageTurnSettle", resolveLogoTurnDirection(moveDecision.delta), true, 140);
      turnPage(moveDecision.delta, { skipLogoPulse: true });
    } else {
      turnPage(moveDecision.delta);
    }
    return;
  }
  if (wasSwiping) {
    emit("pageTurnSettle", dx < 0 ? "rtl" : "ltr", false, 140);
    return;
  }
  if (moveDecision.kind === "drag-merge" || moveDecision.kind === "shift-select") {
    return;
  }

  const vp = stageViewportRef.value;
  const vpLeft = vp?.getBoundingClientRect().left ?? 0;
  const tap = classifyTap(
    {
      clientX: event.clientX,
      viewportLeft: vpLeft,
      hitTextOrCapsule: start.onText,
    },
    cfg,
  );
  if (tap.kind === "turn") {
    turnPage(tap.delta);
  } else if (tap.kind === "toggle-chrome") {
    chromeVisible.value = !chromeVisible.value;
  } else if (tap.kind === "none") {
    pendingSelection.value = null;
    if (diagramOpen.value) diagramOpen.value = false;
    if (!morphologyLayout.docked.value) closeLookupSession();
  }
}

function onStageWheel(event: WheelEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest(".tooltip-panel, .reader-surface, .paged-stage__diagram-dock, [data-explanation-scroll]")) return;
  const delta = wheelController.handleWheel(event.deltaX, event.deltaY, performance.now(), currentGestureConfig());
  if (delta !== 0) {
    event.preventDefault();
    turnPage(delta);
  }
}

// 19. 键盘快捷键
function onKeydown(event: KeyboardEvent) {
  const target = event.target as HTMLElement | null;
  const isInput = target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);

  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
    event.preventDefault();
    searchOpen.value = true;
    return;
  }

  if (event.key === "Escape") {
    if (lightbox.value.show) { lightbox.value.show = false; return; }
    if (footnoteModal.value.show) { footnoteModal.value.show = false; return; }
    if (editingHighlight.value) { editingHighlight.value = null; return; }
    if (pendingSelection.value) { pendingSelection.value = null; return; }
    if (searchOpen.value) { searchOpen.value = false; return; }
    if (diagramOpen.value) { diagramOpen.value = false; return; }
    if (lookup.activeState.value || morphologyLayout.active.value) { closeLookupSession(); return; }
    if (appearanceOpen.value) { appearanceOpen.value = false; return; }
    if (navOpen.value) { navOpen.value = false; return; }
    return;
  }

  if (isInput) return;

  if (event.altKey && event.key === "ArrowLeft") {
    event.preventDefault();
    returnHistory();
    return;
  }
  if (event.altKey && event.key === "ArrowRight") {
    event.preventDefault();
    forwardHistory();
    return;
  }

  const isRtl = progression.value === "rtl";
  if (event.key === "ArrowRight") {
    event.preventDefault();
    turnPage(isRtl ? -1 : 1);
  } else if (event.key === "ArrowLeft") {
    event.preventDefault();
    turnPage(isRtl ? 1 : -1);
  } else if (event.key === "PageDown" || (event.key === " " && !event.shiftKey)) {
    event.preventDefault();
    turnPage(1);
  } else if (event.key === "PageUp" || (event.key === " " && event.shiftKey)) {
    event.preventDefault();
    turnPage(-1);
  } else if (event.key === "Home") {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) jumpToCharOffset(0);
    else if (currentPageIndex.value > 0) {
      currentPageIndex.value = 0;
      emitLogoPageTurn(-1);
      onPageChanged();
    }
  } else if (event.key === "End") {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) jumpToCharOffset(Math.max(0, totalChars.value - 1));
    else {
      const last = Math.max(0, currentPages.value.length - 1);
      if (currentPageIndex.value !== last) {
        currentPageIndex.value = last;
        emitLogoPageTurn(1);
        onPageChanged();
      }
    }
  } else if (event.key.toLowerCase() === "b") {
    event.preventDefault();
    void toggleCurrentBookmark();
  } else if (event.key.toLowerCase() === "t") {
    event.preventDefault();
    navRequestedTab.value = "toc";
    navOpen.value = !navOpen.value;
  }
}

// 20. 生命周期与响应式重排
let resizeObserver: ResizeObserver | null = null;
let resizeTimer: number | null = null;

function handleDockTransitionEnd(event: TransitionEvent) {
  if (event.propertyName === "width") {
    isPanelTransitioning.value = false;
    nextTick(() => measureCurrentSection(lookup.activeState.value?.range[0] ?? currentPage.value.charRange[0]));
  }
}

watch(
  () => [morphologyLayout.docked.value, morphologyLayout.active.value, morphologyLayout.mode.value],
  ([docked, active, mode], prev) => {
    if (prev && mode === "panel" && (prev[0] !== docked || prev[1] !== active)) {
      isPanelTransitioning.value = true;
      window.setTimeout(() => {
        if (isPanelTransitioning.value) {
          isPanelTransitioning.value = false;
          measureCurrentSection(lookup.activeState.value?.range[0] ?? currentPage.value.charRange[0]);
        }
      }, 260);
    }
  },
);

function handleVisibilityChange() {
  if (document.visibilityState === "hidden") flushProgressNow();
}

function handleBeforeUnload() {
  flushProgressNow();
}

watch(
  sections,
  (next) => {
    paginationIndex.setSections(next);
    const secIdx = paginationIndex.findSectionIndexByCharOffset(props.initialOffset);
    currentSectionIndex.value = secIdx;
    nextTick(() => measureCurrentSection(props.initialOffset));
  },
  { immediate: true },
);

watch(
  () => [
    props.appearance.fontSize,
    props.appearance.lineHeight,
    props.appearance.letterSpacing,
    props.appearance.paragraphGap,
    props.appearance.pageMarginX,
    props.appearance.pageMarginY,
    props.appearance.writingMode,
    props.appearance.columnMode,
    props.appearance.fontFamily,
    props.appearance.rubyMode,
    props.appearance.paragraphIndent,
    props.appearance.textAlign,
  ],
  () => {
    const anchor = lookup.activeState.value?.range[0] ?? currentPage.value.charRange[0];
    nextTick(() => measureCurrentSection(anchor));
  },
);

// 当分析单元完成并注入注音后，同步 L7 索引；错开翻页动画尾帧，仅当 scrollWidth 变化超过 2px 时执行锚点保持重排
let scrollWidthCheckTimer: number | null = null;
watch(
  () => Object.values(props.session.units).map((u) => `${u.unit_id}:${u.stage}:${u.artifact_revision}`).join(","),
  () => {
    if (syntaxEnabled.value || diagramOpen.value || morphologyLayout.active.value) {
      syncL7ForCurrentPage();
    }
    if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
    scrollWidthCheckTimer = window.setTimeout(() => {
      scrollWidthCheckTimer = null;
      const canvas = stageCanvasRef.value;
      if (!canvas) return;
      const newScrollWidth = canvas.scrollWidth;
      if (Math.abs(newScrollWidth - lastMeasuredScrollWidth) > 2) {
        measureCurrentSection(currentPage.value.charRange[0]);
      }
    }, 180);
  },
);

function jumpSearchHit(step: number) {
  if (searchMatches.value.length === 0) return;
  searchIndex.value = (searchIndex.value + step + searchMatches.value.length) % searchMatches.value.length;
  const hit = searchMatches.value[searchIndex.value];
  if (hit) jumpToCharOffset(hit.start, true, currentChapterTitle.value);
}

// 拖拽调整底部结构图高度
let resizingDiagram = false;
let resizeDiagramStartY = 0;
let resizeDiagramStartH = 260;

function startDiagramResize(event: PointerEvent) {
  resizingDiagram = true;
  resizeDiagramStartY = event.clientY;
  resizeDiagramStartH = diagramHeight.value;
  const onMove = (ev: PointerEvent) => {
    if (!resizingDiagram) return;
    const delta = resizeDiagramStartY - ev.clientY;
    diagramHeight.value = Math.max(180, Math.min(Math.round(window.innerHeight * 0.55), resizeDiagramStartH + delta));
  };
  const onUp = () => {
    resizingDiagram = false;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

onMounted(() => {
  void loadBookmarks();
  if (stageViewportRef.value && typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (!rect) return;
      viewportWidth.value = Math.max(240, rect.width);
      viewportHeight.value = Math.max(240, rect.height);
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => {
        measureCurrentSection(currentPage.value.charRange[0]);
      }, 120);
    });
    resizeObserver.observe(stageViewportRef.value);
  }
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("beforeunload", handleBeforeUnload);
  document.addEventListener("visibilitychange", handleVisibilityChange);
  nextTick(() => measureCurrentSection(props.initialOffset));
});

onBeforeUnmount(() => {
  flushProgressNow();
  cancelCloseLookup();
  resizeObserver?.disconnect();
  if (resizeTimer !== null) window.clearTimeout(resizeTimer);
  if (rangeRequestTimer !== null) window.clearTimeout(rangeRequestTimer);
  if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("beforeunload", handleBeforeUnload);
  document.removeEventListener("visibilitychange", handleVisibilityChange);
});

const animationClass = computed(() => {
  if (isSwiping.value || skipAnimationOnce.value || props.appearance.pageAnimation === "none" || props.appearance.theme === "eink") {
    return "paged-anim--none";
  }
  return `paged-anim--${props.appearance.pageAnimation}`;
});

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
    :class="{ 'is-immersive-hidden': appearance.immersiveChrome && !chromeVisible }"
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
          :aria-pressed="searchOpen"
          @click="searchOpen = !searchOpen"
        >
          <Search :size="17" aria-hidden="true" />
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

    <!-- 全文搜索浮条 -->
    <div v-if="searchOpen" class="paged-search-bar" role="search">
      <input
        v-model="searchQuery"
        type="search"
        placeholder="搜索正文..."
        autofocus
        @keydown.enter.prevent="jumpSearchHit(1)"
      />
      <span v-if="searchQuery.trim()" class="paged-search-bar__count">
        {{ searchMatches.length ? `${(searchIndex % searchMatches.length) + 1} / ${searchMatches.length}` : "0 结果" }}
      </span>
      <button type="button" class="icon-btn" :disabled="!searchMatches.length" @click="jumpSearchHit(-1)">
        <ChevronLeft :size="16" />
      </button>
      <button type="button" class="icon-btn" :disabled="!searchMatches.length" @click="jumpSearchHit(1)">
        <ChevronRight :size="16" />
      </button>
      <button type="button" class="icon-btn" aria-label="关闭搜索" @click="searchOpen = false">
        <X :size="16" />
      </button>
    </div>

    <!-- 主工作区：分页舞台 + 可停靠右侧解说栏 -->
    <div class="paged-workspace">
      <div class="paged-workspace__main">
        <main
          ref="stageViewportRef"
          class="paged-stage"
          :style="stageCssVars"
          @pointerdown="onStagePointerDown"
          @pointermove="onStagePointerMove"
          @pointerup="onStagePointerUp"
          @pointercancel="onStagePointerCancel"
          @wheel="onStageWheel"
        >
          <div ref="stageClipRef" class="paged-stage__clip">
            <div
              ref="stageCanvasRef"
              class="paged-stage__canvas"
              :class="[
                writingMode === 'vertical-rl' ? 'is-vertical' : 'is-horizontal',
                columnCount === 2 ? 'is-double-col' : 'is-single-col',
                animationClass,
              ]"
              :style="{ transform: `translate3d(${canvasTranslateX}px, 0, 0)` }"
            >
              <PagedSectionRenderer
                :section="currentSection"
                :session="session"
                :resources="resources"
                :writing-mode="writingMode"
                :ruby-mode="appearance.rubyMode"
                :active-lookup-key="lookup.activeState.value?.key ?? null"
                :active-ranges="activeCapsuleRanges"
                :merged-range="mergeRange"
                :selections="selections"
                :search-highlight-range="activeSearchHighlight"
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
          </div>

          <!-- 视口级 L7 句法叠加层 -->
          <PagedSyntaxOverlay
            :stage-viewport-el="stageViewportRef"
            :stage-clip-el="stageClipRef"
            :writing-mode="writingMode"
            :ruby-mode="appearance.rubyMode"
            :corpus="l7Corpus"
            :focus="activeSyntaxFocus"
            :sentence="activeSyntaxSentence"
            :options="syntaxOptions"
            :visible="overlayVisible"
            :layout-epoch="layoutEpoch"
            :font-size="appearance.fontSize"
            :line-height="appearance.lineHeight"
            :hovered-edge-key="hoveredSyntaxEdgeKey"
            :hovered-ranges="hoveredSyntaxRanges"
            @focus-range="handleOverlayFocusRange"
            @jump-to-offset="jumpToCharOffset($event, true, currentChapterTitle)"
            @hover-edge="hoveredSyntaxEdgeKey = $event"
            @hover-ranges="hoveredSyntaxRanges = $event"
          />

          <!-- 左右翻页辅助按钮（阻断 pointer 事件防止触发舞台边缘热区导致双次翻页） -->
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

          <!-- 双击句子展开的底部语法结构图抽屉 -->
          <section
            v-if="diagramOpen && diagramSentence && l7Corpus"
            class="paged-stage__diagram-dock"
            :style="{ height: `${diagramHeight}px` }"
            aria-label="句子语法结构图"
          >
            <div class="diagram-dock__handle" title="拖拽调整高度" @pointerdown="startDiagramResize"></div>
            <div class="diagram-dock__body">
              <SyntaxStructureDiagram
                :show="diagramOpen"
                :corpus="l7Corpus"
                :sentence="diagramSentence"
                :active-bunsetsu-key="activeBunsetsuKey"
                :external-hovered-edge-key="hoveredSyntaxEdgeKey"
                :external-hovered-ranges="hoveredSyntaxRanges"
                @close="diagramOpen = false"
                @focus-range="handleOverlayFocusRange"
                @hover-edge="hoveredSyntaxEdgeKey = $event"
                @hover-ranges="hoveredSyntaxRanges = $event"
              />
            </div>
          </section>
        </main>

        <!-- 底部进度条与寻页滑块 -->
        <ReaderProgressBar
          v-show="!appearance.immersiveChrome || chromeVisible"
          :percent="estimate.percent"
          :current-chapter="currentChapterTitle"
          :remaining-label="remainingLabel"
          :completion-label="estimate.completionLabel"
          :section-page="currentPageIndex + 1"
          :section-total-pages="currentPages.length"
          :book-page="globalPageNumber"
          :book-total-pages="totalBookPages"
          :can-return-history="canReturnHistory"
          :history-label="lastHistoryLabel"
          @seek-page="seekGlobalPage"
          @return-history="returnHistory"
        />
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
        @transitionend="handleDockTransitionEnd"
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
            <TooltipPanel
              :show="Boolean(lookup.activeState.value) && !lookup.activeParticle.value"
              :x="lookupPlacement.left"
              :y="lookupPlacement.top"
              :width="lookupPlacement.width"
              :max-height="lookupPlacement.maxHeight"
              :docked="morphologyLayout.docked.value"
              :token="null"
              :headword="lookup.relatedWord.value || lookup.activeState.value?.surface"
              :lookup="lookup.activeLookup.value"
              :source-presentation="lookup.relatedWord.value ? null : lookup.activeSourcePresentation.value"
              :syntax-identity="lookup.relatedWord.value ? null : activeSyntaxView?.headerIdentity"
              :loading="lookup.lookupLoading.value"
              :can-go-back="lookup.lookupHistory.value.length > 0"
              panel-id="paged-primary"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
              @close="closeLookupSession()"
              @back="lookup.goBack()"
              @select-form="lookup.selectForm($event)"
              @navigate="void lookup.navigateWord($event)"
            >
              <template #summary>
                <ReaderMorphologySummary v-if="lookup.activeDetail.value" :chains="[]" />
              </template>
              <template #context>
                <div v-if="lookup.activeState.value" class="paged-lookup-context">
                  <div v-if="lookup.wordState.value && !lookup.relatedWord.value" class="paged-lookup-state">
                    <span>{{ lookup.wordState.value.known ? "已知" : "未标记" }} · 曝光 {{ lookup.wordState.value.exposures }}</span>
                    <button v-if="!lookup.wordState.value.known" type="button" @click="void lookup.markWord(true)">标为已知</button>
                    <button v-else type="button" @click="void lookup.markWord(false)">标为未掌握</button>
                  </div>
                  <p v-if="lookup.lookupError.value" class="paged-lookup-error">{{ lookup.lookupError.value }}</p>
                </div>
              </template>
            </TooltipPanel>

            <TooltipPanel
              v-if="lookup.componentHit.value"
              :show="Boolean(lookup.activeState.value) && !lookup.componentParticle.value && !lookup.activeParticle.value"
              :x="componentPlacement.left"
              :y="componentPlacement.top"
              :width="componentPlacement.width"
              :max-height="componentPlacement.maxHeight"
              :docked="morphologyLayout.docked.value"
              :token="null"
              :headword="lookup.componentWord.value || lookup.componentHit.value.target.surface"
              :lookup="lookup.componentLookup.value"
              :source-presentation="lookup.componentWord.value ? null : lookup.componentSourcePresentation.value"
              :loading="lookup.componentBusy.value"
              :can-go-back="lookup.componentHistory.value.length > 0"
              kind-label="组分"
              panel-id="paged-component"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
              @close="closeLookupSession()"
              @back="lookup.backComponent()"
              @select-form="lookup.selectComponentForm($event)"
              @navigate="void lookup.navigateComponent($event)"
            />

            <ParticleGrammarPopover
              :show="Boolean(lookup.activeParticle.value)"
              :x="lookupPlacement.left"
              :y="lookupPlacement.top"
              :width="lookupPlacement.width"
              :max-height="lookupPlacement.maxHeight"
              :lookup="lookup.activeParticle.value"
              :syntax-identity="activeSyntaxView?.headerIdentity"
              :docked="morphologyLayout.docked.value"
              panel-id="paged-particle"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
            />

            <ParticleGrammarPopover
              v-if="lookup.componentParticle.value"
              :show="Boolean(lookup.activeState.value) && !lookup.activeParticle.value"
              :x="componentPlacement.left"
              :y="componentPlacement.top"
              :width="componentPlacement.width"
              :max-height="componentPlacement.maxHeight"
              :lookup="lookup.componentParticle.value"
              :docked="morphologyLayout.docked.value"
              panel-id="paged-component-particle"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
            />

            <ReaderExplanationBubble
              v-if="lookup.activeDetail.value && lookup.activeDetail.value.entryVisible !== false && !lookup.relatedWord.value && !lookup.componentHit.value"
              id="paged-morphology-detail"
              :show="Boolean(lookup.activeState.value)"
              :x="detailPlacement.left"
              :y="detailPlacement.top"
              :width="detailPlacement.width"
              :max-height="detailPlacement.maxHeight"
              :docked="morphologyLayout.docked.value"
              :title="lookup.activeDetail.value.entry?.usage || lookup.activeDetail.value.title"
              label="活用词条"
              :surface="lookup.activeDetail.value.entry?.headword || lookup.activeDetail.value.surface"
              :identity="lookup.activeDetail.value.entry?.identity"
              :conjugation="lookup.activeDetail.value.entry?.conjugation || lookup.activeDetail.value.conjugation"
              :transition="lookup.activeDetail.value.entry?.transition || morphologyLocalTransition(lookup.activeDetail.value.description, true)"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
            >
              <ReaderMorphologyEntry :key="lookup.activeDetail.value.id" :detail="lookup.activeDetail.value" />
            </ReaderExplanationBubble>

            <ReaderExplanationBubble
              v-if="lookup.activeDetail.value?.connection && !lookup.relatedWord.value && !lookup.componentHit.value"
              id="paged-morphology-connection"
              :show="Boolean(lookup.activeState.value)"
              :x="connectionPlacement.left"
              :y="connectionPlacement.top"
              :width="connectionPlacement.width"
              :max-height="connectionPlacement.maxHeight"
              :docked="morphologyLayout.docked.value"
              title=""
              surface=""
              label="接续方式与接续规则"
              contained
              v-slot="{ available }"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
            >
              <ReaderConnectionTree
                :key="lookup.activeDetail.value.connection.sentence[0]?.id ?? lookup.activeDetail.value.connection.id"
                :diagram="lookup.activeDetail.value.connection"
                :max-height="morphologyLayout.docked.value ? Number.POSITIVE_INFINITY : available"
                :scroll-mode="morphologyLayout.docked.value ? 'flow' : 'split'"
              />
            </ReaderExplanationBubble>

            <ReaderSyntaxPanel
              v-if="morphologyLayout.docked.value && activeSyntaxView && !lookup.relatedWord.value"
              :view="activeSyntaxView"
              :fallback-surface="lookup.activeState.value?.surface"
              @focus-range="jumpToCharOffset($event[0], false)"
              @hover-ranges="hoveredSyntaxRanges = $event"
            />
          </div>
        </div>
      </div>
    </div>

    <!-- 选区保存/划线浮条 -->
    <div v-if="pendingSelection" class="paged-selection-bar" role="toolbar" aria-label="选区操作">
      <span>已选 {{ Array.from(pendingSelection.surface).length }} 字</span>
      <button type="button" @click="lookupPendingSelection()">查词</button>
      <div class="color-swatches">
        <button
          v-for="c in HIGHLIGHT_COLORS"
          :key="c.id"
          type="button"
          class="swatch-btn"
          :style="{ background: c.hex }"
          :title="`高亮：${c.label}`"
          :aria-label="`高亮：${c.label}`"
          @click="savePendingHighlight(c.id)"
        />
      </div>
      <button type="button" class="paged-selection-bar__cancel" @click="pendingSelection = null">取消</button>
    </div>

    <!-- 已有高亮编辑浮条 -->
    <div
      v-if="editingHighlight"
      class="paged-highlight-popover"
      :style="{ left: `${editingHighlight.left}px`, top: `${editingHighlight.top}px` }"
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
        v-model="editingHighlight.noteDraft"
        rows="2"
        placeholder="添加笔记..."
      />
      <div class="paged-highlight-popover__foot">
        <button type="button" class="save-note-btn" @click="saveHighlightNote">保存笔记</button>
      </div>
    </div>

    <!-- 脚注轻浮窗 -->
    <div
      v-if="footnoteModal.show"
      class="paged-footnote-popover"
      :style="{ left: `${footnoteModal.left}px`, top: `${footnoteModal.top}px` }"
    >
      <div class="paged-footnote-popover__head">
        <span>脚注</span>
        <button type="button" class="icon-btn" @click="footnoteModal.show = false"><X :size="14" /></button>
      </div>
      <p>{{ footnoteModal.text }}</p>
    </div>

    <!-- 导航侧栏与排版设置面板 -->
    <ReaderNavigationPanel
      :show="navOpen"
      :chapters="readerDocument.chapters"
      :toc="richAst.toc"
      :current-id="currentChapterId"
      :current-offset="currentPage.charRange[0]"
      :page-number-for-offset="pageNumberForOffset"
      :bookmarks="bookmarks"
      :selections="selections"
      :requested-tab="navRequestedTab"
      @close="navOpen = false"
      @navigate="handleNavigateChapter"
      @jump-to-offset="navOpen = false; jumpToCharOffset($event, true, currentChapterTitle)"
      @remove-bookmark="void removeBookmark($event)"
      @remove-selection="emit('removeSelection', $event)"
    />

    <ReaderAppearancePanel
      :show="appearanceOpen"
      :appearance="appearance"
      @close="appearanceOpen = false"
      @update="emit('updateAppearance', $event)"
    />

    <ReaderSyntaxMenu
      :show="showSyntaxMenu"
      :options="syntaxOptions"
      @close="showSyntaxMenu = false"
      @update="updateSyntaxOptions"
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

.paged-search-bar {
  position: absolute;
  top: 10px;
  right: 16px;
  z-index: 40;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 10px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
}

.paged-search-bar input {
  width: 190px;
  padding: 4px 8px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 0.82rem;
}

.paged-search-bar__count {
  color: var(--text-muted);
  font-size: 0.74rem;
  font-variant-numeric: tabular-nums;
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
  padding-bottom: calc(var(--page-pad-y) + 38px);
}

.paged-stage__clip {
  position: relative;
  width: var(--page-inner-w);
  height: var(--page-inner-h);
  margin: 0 auto;
  overflow: hidden;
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

.paged-anim--slide {
  transition: transform 0.17s cubic-bezier(0.2, 0.9, 0.3, 1);
}

.paged-anim--fade {
  transition: transform 0.01s linear, opacity 0.13s ease;
}

.paged-anim--none {
  transition: none !important;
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

/* 可停靠解说面板（右侧栏 / 底部抽屉） */
.paged-layout-pane--panel {
  width: 0;
  flex: 0 0 auto;
  overflow: hidden;
  border-left: 0 solid var(--border-color);
  background: var(--bg-primary);
  transition: width 220ms cubic-bezier(0.22, 1, 0.36, 1);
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
  overflow-y: auto;
  padding: 12px 14px 28px;
}

.paged-layout-content:not(.paged-layout-content--modal) {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.paged-lookup-context {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 8px;
  font-size: 0.76rem;
}

.paged-lookup-state {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--text-muted);
}

.paged-lookup-state button {
  padding: 2px 8px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.72rem;
  cursor: pointer;
}

.paged-lookup-error {
  color: #dc2626;
  margin: 0;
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
</style>
