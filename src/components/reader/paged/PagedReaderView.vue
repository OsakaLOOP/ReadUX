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
  ArrowLeft,
  Bookmark,
  ChevronLeft,
  ChevronRight,
  List,
  Search,
  SlidersHorizontal,
  Sparkles,
  X,
} from "@lucide/vue";
import type { BookWritingMode, RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import { resolveRichBookAst } from "../../../reader/ast/fromMarkdown";
import type { ReaderChapter, ReaderDocument } from "../../../reader/document";
import { findTextMatches } from "../../../reader/find";
import type { LibraryBook, LibraryResource } from "../../../reader/library";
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
import { L7SessionIndex } from "../../../reader/syntax/store";
import { resolveL7Focus, type GlobalLogicalSentence, type L7CorpusIndex } from "../../../reader/syntax/model";
import { placeExplanationPanels, snapshotRect } from "../../../explanation/geometry";
import { useReaderBookmarks } from "../../../composables/reader/useReaderBookmarks";
import { useReaderLookup } from "../../../composables/reader/useReaderLookup";
import type { DocumentSession } from "../../../reader/session";
import type { SavedSelection } from "../../../types/reader";
import TooltipPanel from "../../TooltipPanel.vue";
import ReaderAppearancePanel from "../ReaderAppearancePanel.vue";
import ReaderNavigationPanel from "../ReaderNavigationPanel.vue";
import ReaderProgressBar from "../ReaderProgressBar.vue";
import ImageLightbox from "./ImageLightbox.vue";
import PagedSectionRenderer from "./PagedSectionRenderer.vue";
import PagedSyntaxOverlay from "./PagedSyntaxOverlay.vue";
import SyntaxStructureDiagram from "../syntax/SyntaxStructureDiagram.vue";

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
  saveSelection: [selection: { start: number; end: number; surface: string; baseForm: string; reading: string }];
  removeSelection: [selection: SavedSelection];
  clearSelections: [];
  updateSelection: [selection: SavedSelection, note: string];
  exportSelections: [];
}>();

// 1. AST & 分节模型
const richAst = computed(() =>
  resolveRichBookAst(props.readerDocument, props.readerDocument.richAst ?? props.book?.richAst, props.book?.id),
);
const sections = computed(() => richAst.value.sections);
const totalChars = computed(() => Math.max(richAst.value.totalPreparedChars, props.readerDocument.analysisText.length));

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
const stageCanvasRef = ref<HTMLElement | null>(null);
const viewportWidth = ref(1000);
const viewportHeight = ref(720);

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
  pageTranslateX(currentPage.value.offsetPx, progression.value),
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
const syntaxEnabled = ref(false);
const diagramOpen = ref(false);
const diagramHeight = ref(260);
const diagramSentence = shallowRef<GlobalLogicalSentence | null>(null);
const activeBunsetsuKey = ref<string | null>(null);

// 5. 书签与查词
const bookIdRef = computed(() => props.book?.id || props.session.plan.id || "adhoc");
const textVersionRef = computed(() => props.session.text_version || "v1");
const {
  bookmarks,
  loadBookmarks,
  removeBookmark,
  findBookmarkInRange,
  toggleBookmarkForRange,
} = useReaderBookmarks(bookIdRef, textVersionRef);

const lookup = useReaderLookup();
const lookupPlacement = ref<{ left: number; top: number; width: number; maxHeight: number }>({
  left: 24,
  top: 72,
  width: 380,
  maxHeight: 420,
});

// 6. L7 句法索引
const l7Index = new L7SessionIndex();
const l7Corpus = shallowRef<L7CorpusIndex | null>(null);
const activeSyntaxSentence = shallowRef<GlobalLogicalSentence | null>(null);

// 7. 阅读历史栈与统计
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

// 8. 全文搜索
const searchMatches = computed(() => {
  const q = searchQuery.value.trim();
  if (!q) return [];
  return findTextMatches(props.readerDocument.analysisText, q);
});
const activeSearchHighlight = computed<[number, number] | null>(() => {
  if (!searchOpen.value || searchMatches.value.length === 0) return null;
  const hit = searchMatches.value[searchIndex.value % searchMatches.value.length];
  return hit ? [hit.start, hit.end] : null;
});

// 9. 分页测量与锚点保持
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
  ].join("|");
}

function measureCurrentSection(preserveAnchorOffset?: number) {
  const canvas = stageCanvasRef.value;
  const vp = stageViewportRef.value;
  if (!canvas || !vp) return;

  const sig = layoutSignature();
  paginationIndex.invalidateIfSignatureChanged(sig);

  const section = currentSection.value;
  const anchor = preserveAnchorOffset ?? currentPage.value.charRange[0];
  const vpRect = vp.getBoundingClientRect();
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
      // 还原未平移的 canvas 局部横坐标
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
  dispatchRangeRequest();
}

// 10. 翻页与跳转
function turnPage(delta: -1 | 1) {
  const nextPage = currentPageIndex.value + delta;
  if (nextPage >= 0 && nextPage < currentPages.value.length) {
    currentPageIndex.value = nextPage;
    onPageChanged();
    return;
  }
  const nextSection = currentSectionIndex.value + delta;
  if (nextSection < 0 || nextSection >= sections.value.length) return;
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
  const bounded = Math.max(0, Math.min(totalChars.value, Math.floor(offset)));
  if (recordHistory) {
    historyStack.push({
      charOffset: currentPage.value.charRange[0],
      sectionId: currentSection.value.id,
      label: label ?? currentChapterTitle.value,
    });
    historyVersion.value += 1;
  }
  const secIdx = paginationIndex.findSectionIndexByCharOffset(bounded);
  if (secIdx !== currentSectionIndex.value) {
    currentSectionIndex.value = secIdx;
    nextTick(() => {
      measureCurrentSection(bounded);
      onPageChanged();
    });
  } else {
    const pageIdx = findPageIndexByCharOffset(currentPages.value, bounded);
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

// 11. DocumentSession 范围请求（当前页 + 前后 2 页预取）
function dispatchRangeRequest() {
  const pages = currentPages.value;
  if (pages.length === 0) return;
  const lo = Math.max(0, currentPageIndex.value - 2);
  const hi = Math.min(pages.length - 1, currentPageIndex.value + 2);
  const start = pages[lo].charRange[0];
  const end = Math.max(pages[hi].charRange[1], start + 1);
  emit("viewportRange", currentPage.value.charRange);
  emit("range", [start, end]);
}

// 12. 进度防抖上报（700ms）与卸载/切页同步提交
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
  if (diagramOpen.value) {
    diagramOpen.value = false;
  }
  dispatchRangeRequest();
  scheduleProgressReport();
}

// 13. 查词与 L7 聚焦
function syncL7ForCurrentPage(): L7CorpusIndex {
  const corpus = l7Index.syncSession(props.session, [currentPage.value.charRange]);
  l7Corpus.value = corpus;
  return corpus;
}

async function handleLookupTarget(payload: { targetId: string; surface: string; range: [number, number]; unitId: string; rect: DOMRect }) {
  const placed = placeExplanationPanels(
    snapshotRect(payload.rect),
    snapshotRect(payload.rect),
    { width: 380, height: 340 },
    { width: window.innerWidth, height: window.innerHeight },
    undefined,
    writingMode.value,
  );
  lookupPlacement.value = {
    left: placed.component.left,
    top: placed.component.top,
    width: placed.component.width,
    maxHeight: placed.component.maxHeight,
  };

  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, payload.range);
  activeSyntaxSentence.value = focus?.logicalSentence ?? null;
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;

  await lookup.queryTarget({
    sessionId: props.session.session_id,
    generation: props.session.generation,
    unitId: payload.unitId,
    targetId: payload.targetId,
    surface: payload.surface,
    range: payload.range,
    anchorRect: payload.rect,
  });
}

function handleDblclickSentence(payload: { charOffset: number; unitId: string }) {
  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, [payload.charOffset, payload.charOffset + 1]);
  const sentence = focus?.logicalSentence ?? corpus.logicalSentences[0] ?? null;
  if (!sentence) return;
  diagramSentence.value = sentence;
  activeSyntaxSentence.value = sentence;
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;
  diagramOpen.value = true;
}

// 14. 脚注与书内链接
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

// 15. 书签切换
async function toggleCurrentBookmark() {
  const [start, end] = currentPage.value.charRange;
  const excerpt = props.readerDocument.analysisText.slice(start, Math.min(end, start + 60));
  await toggleBookmarkForRange(currentPage.value.charRange, {
    sectionId: currentSection.value.id,
    chapterTitle: currentChapterTitle.value,
    excerpt,
  });
}

// 16. 手势与滚轮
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
  const onText = Boolean(target?.closest(".paged-capsule-host, .paged-inline-link, [data-char-start]"));
  pointerStart = {
    x: event.clientX,
    y: event.clientY,
    time: performance.now(),
    type: (event.pointerType as "mouse" | "touch" | "pen") || "mouse",
    onText,
  };
}

function onStagePointerUp(event: PointerEvent) {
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
    turnPage(moveDecision.delta);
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
  }
}

function onStageWheel(event: WheelEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest(".tooltip-panel, .reader-surface, .paged-stage__diagram-dock")) return;
  const delta = wheelController.handleWheel(event.deltaX, event.deltaY, performance.now(), currentGestureConfig());
  if (delta !== 0) {
    event.preventDefault();
    turnPage(delta);
  }
}

// 17. 键盘快捷键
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
    if (searchOpen.value) { searchOpen.value = false; return; }
    if (diagramOpen.value) { diagramOpen.value = false; return; }
    if (lookup.activeState.value) { lookup.clearLookup(); return; }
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
    else { currentPageIndex.value = 0; onPageChanged(); }
  } else if (event.key === "End") {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) jumpToCharOffset(Math.max(0, totalChars.value - 1));
    else { currentPageIndex.value = Math.max(0, currentPages.value.length - 1); onPageChanged(); }
  } else if (event.key.toLowerCase() === "b") {
    event.preventDefault();
    void toggleCurrentBookmark();
  } else if (event.key.toLowerCase() === "t") {
    event.preventDefault();
    navOpen.value = !navOpen.value;
  }
}

// 18. 生命周期与响应式重排
let resizeObserver: ResizeObserver | null = null;
let resizeTimer: number | null = null;

function handleVisibilityChange() {
  if (document.visibilityState === "hidden") {
    flushProgressNow();
  }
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

// 当分析单元完成并注入注音后，仅当 scrollWidth 变化超过 2px 时执行锚点保持重排
watch(
  () => Object.values(props.session.units).map((u) => `${u.unit_id}:${u.stage}:${u.artifact_revision}`).join(","),
  () => {
    nextTick(() => {
      const canvas = stageCanvasRef.value;
      if (!canvas) return;
      const newScrollWidth = canvas.scrollWidth;
      if (Math.abs(newScrollWidth - lastMeasuredScrollWidth) > 2) {
        measureCurrentSection(currentPage.value.charRange[0]);
      }
    });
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
  resizeObserver?.disconnect();
  if (resizeTimer !== null) window.clearTimeout(resizeTimer);
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("beforeunload", handleBeforeUnload);
  document.removeEventListener("visibilitychange", handleVisibilityChange);
});

const animationClass = computed(() => {
  if (skipAnimationOnce.value || props.appearance.pageAnimation === "none" || props.appearance.theme === "eink") {
    return "paged-anim--none";
  }
  return `paged-anim--${props.appearance.pageAnimation}`;
});

function handleThemeSync() {
  if (typeof document === "undefined") return;
  document.body.classList.toggle("eink-mode", props.appearance.theme === "eink");
}

watch(() => props.appearance.theme, handleThemeSync, { immediate: true });
</script>

<template>
  <div
    class="paged-reader"
    :data-theme="appearance.theme"
    :class="{ 'is-immersive-hidden': appearance.immersiveChrome && !chromeVisible }"
  >
    <!-- 顶部栏 -->
    <header v-show="!appearance.immersiveChrome || chromeVisible" class="paged-header">
      <div class="paged-header__left">
        <button type="button" class="icon-btn" title="返回书架" aria-label="返回书架" @click="flushProgressNow(); emit('back')">
          <ArrowLeft :size="18" />
        </button>
        <button type="button" class="icon-btn" title="目录 / 书签 / 笔记 (T)" aria-label="打开导航" @click="navOpen = !navOpen">
          <List :size="18" />
        </button>
        <span class="paged-header__title">{{ currentChapterTitle }}</span>
      </div>

      <div class="paged-header__right">
        <span class="paged-header__page">{{ currentPageIndex + 1 }} / {{ currentPages.length }}</span>
        <button
          type="button"
          class="icon-btn"
          :class="{ 'is-active': syntaxEnabled }"
          title="切换 L7 句法叠加层"
          aria-label="切换 L7 句法叠加层"
          @click="syntaxEnabled = !syntaxEnabled"
        >
          <Sparkles :size="17" />
        </button>
        <button
          type="button"
          class="icon-btn"
          :class="{ 'is-active': searchOpen }"
          title="全文搜索 (Ctrl/Cmd+F)"
          aria-label="全文搜索"
          @click="searchOpen = !searchOpen"
        >
          <Search :size="17" />
        </button>
        <button
          type="button"
          class="icon-btn"
          :class="{ 'is-active': currentPageBookmarked }"
          title="切换本页书签 (B)"
          aria-label="切换书签"
          @click="void toggleCurrentBookmark()"
        >
          <Bookmark :size="17" :fill="currentPageBookmarked ? 'currentColor' : 'none'" />
        </button>
        <button type="button" class="icon-btn" title="阅读排版设置" aria-label="排版设置" @click="appearanceOpen = !appearanceOpen">
          <SlidersHorizontal :size="17" />
        </button>
      </div>
    </header>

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

    <!-- 分页舞台 -->
    <main
      ref="stageViewportRef"
      class="paged-stage"
      :style="stageCssVars"
      @pointerdown="onStagePointerDown"
      @pointerup="onStagePointerUp"
      @wheel="onStageWheel"
    >
      <div class="paged-stage__clip">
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
            :active-target-id="lookup.activeState.value?.targetId ?? null"
            :active-unit-id="lookup.activeState.value?.unitId ?? null"
            :selections="selections"
            :search-highlight-range="activeSearchHighlight"
            @lookup-target="void handleLookupTarget($event)"
            @dblclick-sentence="handleDblclickSentence"
            @open-image="lightbox = { show: true, src: $event.src, alt: $event.alt }"
            @open-footnote="handleOpenFootnote"
            @navigate-link="handleNavigateLink"
          />
        </div>
      </div>

      <!-- 视口级 L7 句法叠加层 -->
      <PagedSyntaxOverlay
        :stage-viewport-el="stageViewportRef"
        :writing-mode="writingMode"
        :corpus="l7Corpus"
        :sentence="activeSyntaxSentence"
        :visible="syntaxEnabled && Boolean(activeSyntaxSentence)"
        :layout-epoch="layoutEpoch"
        @jump-to-offset="jumpToCharOffset($event, true, currentChapterTitle)"
      />

      <!-- 左右翻页辅助按钮 -->
      <button
        type="button"
        class="page-edge-nav page-edge-nav--left"
        :title="progression === 'rtl' ? '下一页' : '上一页'"
        :aria-label="progression === 'rtl' ? '下一页' : '上一页'"
        @click.stop="turnPage(progression === 'rtl' ? 1 : -1)"
      >
        <ChevronLeft :size="20" />
      </button>
      <button
        type="button"
        class="page-edge-nav page-edge-nav--right"
        :title="progression === 'rtl' ? '上一页' : '下一页'"
        :aria-label="progression === 'rtl' ? '上一页' : '下一页'"
        @click.stop="turnPage(progression === 'rtl' ? -1 : 1)"
      >
        <ChevronRight :size="20" />
      </button>

      <!-- 双击句子展开的底部语法结构图抽屉 -->
      <section
        v-if="diagramOpen && diagramSentence"
        class="paged-stage__diagram-dock"
        :style="{ height: `${diagramHeight}px` }"
        aria-label="句子语法结构图"
      >
        <div class="diagram-dock__handle" title="拖拽调整高度" @pointerdown="startDiagramResize"></div>
        <div class="diagram-dock__head">
          <strong>句子语法结构</strong>
          <button type="button" class="icon-btn" aria-label="关闭结构图" @click="diagramOpen = false">
            <X :size="15" />
          </button>
        </div>
        <div class="diagram-dock__body">
          <SyntaxStructureDiagram
            v-if="l7Corpus"
            :show="diagramOpen"
            :corpus="l7Corpus"
            :sentence="diagramSentence"
            :active-bunsetsu-key="activeBunsetsuKey"
            @close="diagramOpen = false"
            @focus-range="jumpToCharOffset($event[0], false)"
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

    <!-- 查词悬浮气泡 -->
    <TooltipPanel
      :show="Boolean(lookup.activeState.value)"
      :x="lookupPlacement.left"
      :y="lookupPlacement.top"
      :width="lookupPlacement.width"
      :max-height="lookupPlacement.maxHeight"
      :token="null"
      :headword="lookup.activeState.value?.surface"
      :lookup="lookup.activeLookup.value"
      :loading="lookup.lookupLoading.value"
      :can-go-back="false"
      panel-id="paged-primary"
      @close="lookup.clearLookup()"
    />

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
      :current-id="currentChapterId"
      :bookmarks="bookmarks"
      :selections="selections"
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
  flex-direction: column;
  width: 100%;
  height: 100vh;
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

.paged-header {
  position: relative;
  z-index: 30;
  display: flex;
  height: 44px;
  flex-shrink: 0;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  border-bottom: 1px solid var(--border-color);
  background: color-mix(in srgb, var(--bg-primary) 94%, transparent);
}

.paged-header__left,
.paged-header__right {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.paged-header__title {
  max-width: 42vw;
  overflow: hidden;
  color: var(--text-secondary);
  font-size: 0.84rem;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.paged-header__page {
  margin-right: 4px;
  color: var(--text-muted);
  font-size: 0.74rem;
  font-variant-numeric: tabular-nums;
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
  top: 50px;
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
  transition: transform 0.24s cubic-bezier(0.22, 1, 0.36, 1);
}

.paged-anim--fade {
  transition: transform 0.01s linear, opacity 0.16s ease;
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

.page-edge-nav--left {
  left: 6px;
}

.page-edge-nav--right {
  right: 6px;
}

.paged-stage__diagram-dock {
  position: absolute;
  right: 0;
  bottom: 38px;
  left: 0;
  z-index: 32;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--border-color);
  background: var(--bg-primary);
  box-shadow: 0 -6px 20px rgba(0, 0, 0, 0.08);
}

.diagram-dock__handle {
  height: 6px;
  cursor: ns-resize;
  background: transparent;
}

.diagram-dock__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 4px 14px;
  border-bottom: 1px solid var(--border-color);
  font-size: 0.78rem;
}

.diagram-dock__body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 12px 16px;
}

.diagram-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.diagram-chip {
  display: inline-flex;
  flex-direction: column;
  align-items: flex-start;
  padding: 6px 10px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
  color: var(--text-primary);
  cursor: pointer;
}

.diagram-chip:hover {
  border-color: var(--accent-color);
}

.diagram-chip__surface {
  font-size: 0.9rem;
  font-weight: 500;
}

.diagram-chip small {
  color: var(--text-muted);
  font-size: 0.68rem;
}

.paged-footnote-popover {
  position: fixed;
  z-index: 90;
  width: min(320px, 86vw);
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  font-size: 0.82rem;
  line-height: 1.6;
}

.paged-footnote-popover__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
  color: var(--text-muted);
  font-size: 0.74rem;
}

.paged-footnote-popover p {
  margin: 0;
}
</style>
