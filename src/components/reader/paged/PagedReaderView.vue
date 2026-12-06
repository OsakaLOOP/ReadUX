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
import type { BookWritingMode, RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import { resolveRichBookAst } from "../../../reader/ast/fromMarkdown";
import { resolveCapsuleFocusRanges, type CapsuleActiveRange } from "../../../reader/capsuleRuns";
import { componentForRange } from "../../../reader/capsuleProjection";
import type { ReaderChapter, ReaderDocument } from "../../../reader/document";
import { buildSelectionsMarkdown, triggerTextDownload } from "../../../reader/exportNotes";
import type { LibraryBook, LibraryResource } from "../../../reader/library";
import type { BookTurnDirection } from "../../../reader/markPlayback";
import { morphologyLocalTransition } from "../../../reader/morphologyBubble";
import { constrainMergeRange, selectionExcludedRanges } from "../../../reader/mergeLookup";
import {
  formatReadingDuration,
  readingEstimate,
  type ReaderAppearance,
  type ReaderStatusBarMode,
} from "../../../reader/reading";
import {
  alignVerticalParagraphGap,
  mapPhysicalDirectionToPageDelta,
  pageTranslateX,
  quantizeVerticalPageWidth,
  resolveColumnCount,
  resolveEffectiveWritingMode,
  resolvePageProgression,
} from "../../../reader/paged/axis";
import {
  extendCrossPageSelection,
  startCrossPageSelection,
  type CrossPageSelectionState,
} from "../../../reader/paged/crossPageSelection";
import { resolveFootnoteTarget, type ResolvedFootnoteTarget } from "../../../reader/paged/footnote";
import {
  classifyPointerMove,
  classifyTap,
  WheelTurnController,
  type GestureConfig,
} from "../../../reader/paged/gestures";
import { ReadingHistoryStack } from "../../../reader/paged/history";
import {
  buildChapterNavPoints,
  buildScrubberTicks,
  resolveAdjacentChapter,
  resolveChapterTitleForOffset,
} from "../../../reader/paged/navigation";
import {
  BookPaginationIndex,
  computeHorizontalPages,
  computeVerticalPages,
  findPageIndexByCharOffset,
  splitOversizedSections,
  type PageSlice,
  type VerticalMeasuredItem,
} from "../../../reader/paged/paginator";
import { PagedSlideController } from "../../../reader/paged/slideScheduler";
import {
  hasPageSimplifiedDecorations,
  shouldMountPagedSyntaxOverlay,
  shouldSuppressPagedParticlePopover,
} from "../../../reader/paged/syntaxHelpers";
import {
  collectSectionUnitLookups,
  computeCrossSectionPrefetchRange,
  projectBlockInlines,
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
  type LineStrutSpec,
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
import { useImmersiveChrome } from "../../../composables/reader/useImmersiveChrome";
import { useReaderBookmarks } from "../../../composables/reader/useReaderBookmarks";
import { useReaderFullscreen } from "../../../composables/reader/useReaderFullscreen";
import { useReaderLookup } from "../../../composables/reader/useReaderLookup";
import { useReaderSearch } from "../../../composables/reader/useReaderSearch";
import { useReadingStats } from "../../../composables/reader/useReadingStats";
import { planUnitSpan, type DocumentSession } from "../../../reader/session";
import type { HighlightColor, SavedSelection } from "../../../types/reader";
import type { DictionarySettings } from "../../../types";
import { isWebWasmMode } from "../../../services/runtime";
import type { SelectionDraft } from "../ReaderHost.vue";
import DictionarySettingsPanel from "../../dictionary/DictionarySettingsPanel.vue";
import GraphHubIcon from "../../common/GraphHubIcon.vue";
import RubyWingIcon from "../../common/RubyWingIcon.vue";
import TooltipPanel from "../../TooltipPanel.vue";
import ParticleGrammarPopover from "../../grammar/ParticleGrammarPopover.vue";
import MorphologyLayoutToggle from "../../explanation/MorphologyLayoutToggle.vue";
import ReaderAppearancePanel from "../ReaderAppearancePanel.vue";
import RubyModeMenu from "../RubyModeMenu.vue";
import ReaderConnectionTree from "../ReaderConnectionTree.vue";
import ReaderExplanationBubble from "../ReaderExplanationBubble.vue";
import ReaderMorphologyEntry from "../ReaderMorphologyEntry.vue";
import ReaderConstructionEntry from "../ReaderConstructionEntry.vue";
import {
  resolveConstructionFocus,
  resolveUnifiedGrammarFocus,
} from "../../../reader/construction";
import ReaderMorphologySummary from "../ReaderMorphologySummary.vue";
import ReaderNavigationPanel from "../ReaderNavigationPanel.vue";
import ReaderProgressBar from "../ReaderProgressBar.vue";
import ReaderSyntaxMenu from "../syntax/ReaderSyntaxMenu.vue";
import ReaderGrammarPanel from "../syntax/ReaderGrammarPanel.vue";
import BookInfoModal from "./BookInfoModal.vue";
import type { ScrubberPreviewInfo } from "./ChapterScrubber.vue";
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
const sections = computed(() => splitOversizedSections(richAst.value.sections));
// 仅追踪 prepared.text 原语字符串引用，避免 props.session 每次增量推送都重新拆分全书字符数组
const preparedText = computed(() => props.session.plan.prepared.text);
const preparedChars = computed(() => Array.from(preparedText.value));
const totalChars = computed(() => Math.max(richAst.value.totalPreparedChars, preparedChars.value.length));

// 2. 分页索引与当前位置
const paginationIndex = new BookPaginationIndex(sections.value);
const initialSecIdx = Math.max(
  0,
  sections.value.findIndex((s) => s.charRange[1] > props.initialOffset),
);
const currentSectionIndex = ref(initialSecIdx);
const currentPageIndex = ref(0);
const currentPages = ref<PageSlice[]>([
  { pageIndexInSection: 0, offsetPx: 0, widthPx: 760, charRange: [0, 0] },
]);
const initialLayoutReady = ref(false);
const layoutEpoch = ref(0);
const syntaxOverlayEpoch = ref(0);
const settledVisibleCharRange = ref<[number, number] | null>(null);
const deferSectionProjection = ref(false);
let projectionSyncTimer: number | null = null;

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
const syntaxLensClipRef = ref<HTMLElement | null>(null);
const syntaxLensFlowRef = ref<HTMLElement | null>(null);
const lensTranslateX = ref(0);
const lensTranslateY = ref(0);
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

const effectiveMarginY = computed(() => {
  const needsBand = props.appearance.showRunningHeader || props.appearance.statusBarMode !== "off";
  return needsBand ? Math.max(28, props.appearance.pageMarginY) : props.appearance.pageMarginY;
});

const innerPageHeight = computed(() =>
  Math.max(220, viewportHeight.value - effectiveMarginY.value * 2),
);

const horizontalColWidth = computed(() =>
  columnCount.value === 2
    ? Math.max(160, Math.floor((innerPageWidth.value - COLUMN_GAP) / 2))
    : innerPageWidth.value,
);

function effectivePageAnimation() {
  if (props.appearance.theme === "eink") return "none" as const;
  return props.appearance.pageAnimation;
}

function applyCanvasTransform(x: number) {
  const el = stageCanvasRef.value;
  if (el) {
    el.style.transform = `translate3d(${x}px, 0, 0)`;
  }
}

const slideController = new PagedSlideController({
  onRender: applyCanvasTransform,
  onSettled: () => {
    if (overlayVisible.value) {
      syntaxOverlayEpoch.value += 1;
    }
  },
});

function syncCanvasImmediate(resetCadence = false) {
  const x = pageTranslateX(currentPage.value.offsetPx, progression.value) + swipeDragOffsetPx.value;
  slideController.setImmediate(x, { resetCadence });
}

function flushProjectionSync() {
  if (projectionSyncTimer !== null) {
    window.clearTimeout(projectionSyncTimer);
    projectionSyncTimer = null;
  }
  deferSectionProjection.value = false;
  const [pStart, pEnd] = currentPage.value.charRange;
  const prev = settledVisibleCharRange.value;
  if (!prev || prev[0] !== pStart || prev[1] !== pEnd) {
    settledVisibleCharRange.value = [pStart, pEnd];
  }
}

function scheduleProjectionSync(delayMs = 110) {
  if (projectionSyncTimer !== null) {
    window.clearTimeout(projectionSyncTimer);
  }
  projectionSyncTimer = window.setTimeout(() => {
    projectionSyncTimer = null;
    flushProjectionSync();
  }, delayMs);
}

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
    "--page-pad-y": `${effectiveMarginY.value}px`,
    "--paged-font-size": `${props.appearance.fontSize}px`,
    "--paged-line-height": `${props.appearance.lineHeight}`,
    "--paged-letter-spacing": `${props.appearance.letterSpacing}em`,
    "--paged-para-gap": `${paraGap}px`,
    "--paged-indent": props.appearance.paragraphIndent ? "1em" : "0",
    "--paged-text-align": props.appearance.textAlign,
    "--paged-font-family": effectiveFontFamily.value,
  };
});

// 4. 界面面板、全屏与分层 Chrome 状态
const fullscreen = useReaderFullscreen();
const navOpen = ref(false);
const navRequestedTab = ref<"toc" | "bookmarks" | "notes">("toc");
const appearanceOpen = ref(false);
const showDictionarySettings = ref(false);
const bookInfoOpen = ref(false);
const pageJumpOpen = ref(false);
const scrubberDragging = ref(false);
const showRubyMenu = ref(false);
const lightbox = ref<{ show: boolean; src: string; alt: string }>({ show: false, src: "", alt: "" });
const footnoteModal = ref<{
  show: boolean;
  target: ResolvedFootnoteTarget | null;
  left: number;
  top: number;
}>({
  show: false,
  target: null,
  left: 0,
  top: 0,
});
const syntaxOptions = ref<SyntaxDisplayOptions>(
  loadSyntaxDisplayOptions(DEFAULT_READER_SYNTAX_OPTIONS),
);
const showSyntaxMenu = ref(false);
const syntaxEnabled = computed(() => hasActiveSyntaxDecoration(syntaxOptions.value));
const diagramOpen = ref(false);
const diagramSentence = shallowRef<GlobalLogicalSentence | null>(null);
const activeBunsetsuKey = ref<string | null>(null);
const hoveredSyntaxEdgeKey = ref<string | null>(null);
const hoveredSyntaxRanges = shallowRef<CharRange[] | null>(null);

// 顶栏覆盖隐藏模式：沉浸模式或全屏模式下 AppHeader 与底部控制栏同步覆盖隐藏，不触发布局重排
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
  anchorRect?: { left: number; top: number; right: number; bottom: number } | null;
} | null>(null);

const crossPageSelection = ref<CrossPageSelectionState | null>(null);
const crossSelectionRange = computed<[number, number] | null>(() =>
  crossPageSelection.value ? crossPageSelection.value.resolvedRange : null,
);
const crossSelectionCharCount = computed(() => {
  const r = crossSelectionRange.value;
  return r ? Math.max(0, r[1] - r[0]) : 0;
});

const editingHighlight = ref<{
  selection: SavedSelection;
  noteDraft: string;
  left: number;
  top: number;
} | null>(null);
const highlightNoteTextareaRef = ref<HTMLTextAreaElement | null>(null);

// 7. L7 句法索引
const l7Index = new L7SessionIndex();
const l7Corpus = shallowRef<L7CorpusIndex | null>(null);
const activeSyntaxSentence = shallowRef<GlobalLogicalSentence | null>(null);
const activeSyntaxRange = ref<CharRange | null>(null);
const activeSyntaxLineStruts = shallowRef<Record<string, LineStrutSpec>>({});

const activeSyntaxFocus = computed<L7FocusContext | null>(() => {
  if (!l7Corpus.value || !activeSyntaxRange.value) return null;
  return resolveL7Focus(l7Corpus.value, activeSyntaxRange.value);
});

const activeSyntaxView = computed(() => {
  if (!l7Corpus.value || !activeSyntaxFocus.value) return null;
  return buildSyntaxPanelView(activeSyntaxFocus.value, [], 0, l7Corpus.value);
});

const pinnedGrammarKey = shallowRef<string | null>(null);

const activeGrammarResolution = computed(() => {
  if (!l7Corpus.value || lookup.relatedWord.value) {
    return { mode: "empty" as const, full: null, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: false };
  }
  return resolveUnifiedGrammarFocus({
    constructions: l7Corpus.value.constructions,
    constructionByKey: l7Corpus.value.constructionByKey,
    relationExplanations: l7Corpus.value.relationExplanations,
    relationByKey: l7Corpus.value.relationByKey,
    morphologyGroups: l7Corpus.value.morphologyGroups,
    morphologyGroupByKey: l7Corpus.value.morphologyGroupByKey,
    focusRange: activeSyntaxRange.value,
    pinnedKey: pinnedGrammarKey.value,
    maxBriefHints: 3,
  });
});

const activeConstructionFocus = computed(() => {
  if (!l7Corpus.value || !activeSyntaxRange.value || lookup.relatedWord.value) {
    return { primary: null, primaryHitRole: null, argumentEntries: [], activeOccurrence: null };
  }
  return resolveConstructionFocus(
    l7Corpus.value.constructions,
    l7Corpus.value.constructionByKey,
    activeSyntaxRange.value,
  );
});

const activeConstructionView = computed(() => activeConstructionFocus.value.primary);

const activeConstructionHighlight = computed(() => {
  const full = activeGrammarResolution.value.mode === "full" ? activeGrammarResolution.value.full : null;
  if (full) {
    return {
      skeletonRanges: full.skeletonRanges,
      argumentRanges: full.argumentRanges,
      label: `${full.functionTitle}（${full.canonicalForm}）`,
    };
  }
  const view = activeConstructionView.value;
  if (!view) return null;
  return {
    skeletonRanges: view.skeletonRanges,
    argumentRanges: view.argumentRanges,
    label: `${view.functionTitle}（${view.canonicalForm}）`,
  };
});

function selectPagedGrammarEntity(payload: { grammarKey: string; range: CharRange }) {
  if (lookup.relatedWord.value) {
    lookup.relatedWord.value = "";
  }
  if (morphologyLayout.docked.value) {
    morphologyLayout.active.value = true;
    morphologyLayout.contentKey.value = `grammar:${payload.grammarKey}`;
  }
  handleOverlayFocusRange(payload.range);
  pinnedGrammarKey.value = payload.grammarKey;
  void nextTick(() => {
    requestAnimationFrame(() => {
      const el = document.getElementById("reader-grammar-panel");
      if (el) el.scrollIntoView({ block: "nearest", behavior: "smooth" });
    });
  });
}

function selectPagedMorphologyGroup(groupId: string) {
  const mg = l7Corpus.value?.morphologyGroups?.find((item) => item.id === groupId || item.globalKey === groupId);
  if (!mg) return;
  selectPagedGrammarEntity({ grammarKey: mg.globalKey, range: mg.charRange });
}

const syntaxLensActive = computed(() =>
  Boolean(
    l7Corpus.value
    && (syntaxEnabled.value || diagramOpen.value)
    && activeSyntaxSentence.value,
  ),
);

function blockCharSpan(block: RichBlockNode): [number, number] {
  return "charRange" in block ? block.charRange : [block.charOffset, block.charOffset];
}

const syntaxLensSection = computed<RichSectionNode | null>(() => {
  if (!syntaxLensActive.value) return null;
  const blocks = currentSection.value.blocks;
  if (!blocks.length) return null;
  const [pStart, pEnd] = currentPage.value.charRange;
  const sent = activeSyntaxSentence.value;
  const winStart = sent ? Math.min(pStart, sent.globalRange[0]) : pStart;
  const winEnd = sent ? Math.max(pEnd, sent.globalRange[1]) : pEnd;

  let firstIdx = 0;
  for (let i = 0; i < blocks.length; i++) {
    const [, bEnd] = blockCharSpan(blocks[i]);
    if (bEnd > winStart) {
      firstIdx = i;
      break;
    }
  }
  let lastIdx = firstIdx;
  for (let i = firstIdx; i < blocks.length; i++) {
    const [bStart] = blockCharSpan(blocks[i]);
    lastIdx = i;
    if (bStart >= winEnd) break;
  }
  // 额外包含后续 2 个块作为底部缓冲，避免句末撑开或局部顺延后出现空白
  const endIdx = Math.min(blocks.length - 1, lastIdx + 2);
  const sliced = blocks.slice(firstIdx, endIdx + 1);
  if (!sliced.length) return null;
  const startRange = blockCharSpan(sliced[0])[0];
  const endRange = blockCharSpan(sliced[sliced.length - 1])[1];
  return {
    ...currentSection.value,
    id: `${currentSection.value.id}:lens`,
    charRange: [startRange, endRange],
    blocks: sliced,
  };
});

const pageSimplifiedDecorations = computed(() =>
  hasPageSimplifiedDecorations(l7Corpus.value, currentPage.value.charRange, syntaxEnabled.value),
);

const overlayVisible = computed(() =>
  shouldMountPagedSyntaxOverlay({
    corpus: l7Corpus.value,
    syntaxEnabled: syntaxEnabled.value,
    diagramOpen: diagramOpen.value,
    hasActiveSentence: Boolean(activeSyntaxSentence.value),
    hasHoveredRanges: Boolean(hoveredSyntaxRanges.value?.length),
    hasActiveConstruction: Boolean(activeConstructionHighlight.value),
    hasSimplifiedDecorations: pageSimplifiedDecorations.value,
  }),
);

const activeCapsuleRanges = computed<CapsuleActiveRange[] | undefined>(() => {
  const state = lookup.activeState.value;
  if (!state) return undefined;
  const comp = lookup.componentHit.value;
  return resolveCapsuleFocusRanges({
    isSelection: state.isSelection,
    range: state.range,
    partRange: state.partRange,
    detailRange: state.detailRange,
    contextOffset: state.contextOffset,
    targetDecision: state.target?.decision,
    targetId: state.targetId,
    targetKey: state.key,
    detailRole: state.detailRole,
    detail: lookup.activeDetail.value,
    component: comp
      ? {
          key: comp.key,
          range: comp.range,
          decision: comp.target.decision,
        }
      : null,
  });
});

// 8. 阅读历史栈、章节导航与活跃统计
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
const canForwardHistory = computed(() => {
  void historyVersion.value;
  return historyStack.canForward;
});
const lastForwardHistoryLabel = computed(() => {
  void historyVersion.value;
  return historyStack.lastForwardEntry?.label;
});

const libraryReadingSecondsRef = computed(() => props.book?.readingSeconds ?? 0);
const stats = useReadingStats(bookIdRef, libraryReadingSecondsRef);

const bookDisplayTitle = computed(() =>
  props.book?.title || props.readerDocument.metadata.title || "文本阅读",
);

const chapterNavPoints = computed(() => {
  void layoutEpoch.value;
  return buildChapterNavPoints(
    richAst.value.toc,
    props.readerDocument.chapters,
    sections.value,
    paginationIndex,
  );
});

function chapterTitleForOffset(offset: number): string {
  return resolveChapterTitleForOffset(chapterNavPoints.value, offset, bookDisplayTitle.value);
}

const currentChapterTitle = computed(() =>
  chapterTitleForOffset(currentPage.value.charRange[0]),
);

const prevChapterTarget = computed(() =>
  resolveAdjacentChapter(chapterNavPoints.value, currentPage.value.charRange[0], -1),
);
const nextChapterTarget = computed(() =>
  resolveAdjacentChapter(chapterNavPoints.value, currentPage.value.charRange[0], 1),
);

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

const globalPageNumber = computed(() => {
  void layoutEpoch.value;
  return paginationIndex.toGlobalPageIndex(currentSectionIndex.value, currentPageIndex.value) + 1;
});
const totalBookPages = computed(() => {
  void layoutEpoch.value;
  return paginationIndex.getTotalPages();
});

const chapterTicks = computed(() =>
  buildScrubberTicks(chapterNavPoints.value, totalBookPages.value),
);

const estimate = computed(() =>
  readingEstimate(
    currentPage.value.charRange[0],
    totalChars.value,
    new Date(),
    stats.calibratedCpm.value,
  ),
);
const remainingLabel = computed(() => formatReadingDuration(estimate.value.remainingMinutes));

let cachedBarMeta = {
  percent: 0,
  currentChapter: "",
  remainingLabel: "",
  completionLabel: "",
  sectionPage: 1,
  sectionTotalPages: 1,
  bookPage: 1,
  bookTotalPages: 1,
  canPrevChapter: false,
  prevChapterTitle: undefined as string | undefined,
  canNextChapter: false,
  nextChapterTitle: undefined as string | undefined,
};

// 底部控制栏处于收起状态时冻结页码与滑块属性，避免长按连续翻页期间驱动隐藏的 range 控件 DOM 更新
const barMeta = computed(() => {
  if (!chromeVisible.value) {
    return cachedBarMeta;
  }
  cachedBarMeta = {
    percent: estimate.value.percent,
    currentChapter: currentChapterTitle.value,
    remainingLabel: remainingLabel.value,
    completionLabel: estimate.value.completionLabel,
    sectionPage: currentPageIndex.value + 1,
    sectionTotalPages: currentPages.value.length,
    bookPage: globalPageNumber.value,
    bookTotalPages: totalBookPages.value,
    canPrevChapter: Boolean(prevChapterTarget.value),
    prevChapterTitle: prevChapterTarget.value?.title,
    canNextChapter: Boolean(nextChapterTarget.value),
    nextChapterTitle: nextChapterTarget.value?.title,
  };
  return cachedBarMeta;
});

function pageNumberForOffset(offset: number): number {
  const secIdx = paginationIndex.findSectionIndexByCharOffset(offset);
  const sec = sections.value[secIdx];
  const measured = sec ? paginationIndex.getSectionMap(sec.id) : undefined;
  const pageIdx = measured ? findPageIndexByCharOffset(measured.pages, offset) : 0;
  return paginationIndex.toGlobalPageIndex(secIdx, pageIdx) + 1;
}

function chapterTitleForPage(pageNumber: number): string {
  const target = paginationIndex.fromGlobalPageIndex(Math.max(0, pageNumber - 1));
  return chapterTitleForOffset(target.estimatedCharOffset);
}

function resolveScrubberPreview(targetPageNumber: number): ScrubberPreviewInfo {
  const total = Math.max(1, totalBookPages.value);
  const bounded = Math.max(1, Math.min(total, targetPageNumber));
  return {
    pageNumber: bounded,
    totalPages: total,
    percent: total <= 1 ? 0 : (bounded - 1) / (total - 1),
    chapterTitle: chapterTitleForPage(bounded),
    deltaPages: bounded - globalPageNumber.value,
  };
}

// 9. 全文搜索（按书持久状态 + 结果列表）
const search = useReaderSearch({
  bookId: bookIdRef,
  preparedText,
  preparedChars,
  resolveChapter: chapterTitleForOffset,
  pageNumberForOffset,
});
const activeSearchHighlight = search.activeHighlight;

// 10. 分页测量与锚点保持
let lastMeasuredScrollWidth = 0;
let lastMeasuredSectionId = "";
let sectionSwitchSeq = 0;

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

function currentLayoutAnchorOffset(): number {
  const [pStart, pEnd] = currentPage.value.charRange;
  const activeStart = lookup.activeState.value?.partRange?.[0] ?? lookup.activeState.value?.range[0];
  if (activeStart !== undefined && activeStart >= pStart && activeStart < pEnd) {
    return activeStart;
  }
  return pStart;
}

function emitElementMeasuredRects(
  el: HTMLElement,
  isVertical: boolean,
  onRect: (rect: DOMRect, charStart: number, charEnd: number) => void,
) {
  const s = el.dataset.charStart !== undefined ? Number(el.dataset.charStart) : NaN;
  const e = el.dataset.charEnd !== undefined ? Number(el.dataset.charEnd) : NaN;
  if (!Number.isFinite(s) || !Number.isFinite(e)) return;
  const rects = Array.from(el.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
  if (rects.length === 0) return;
  // 未按词切分的整块纯文本跨多行跨页时，按行内尺寸比例分配字符区间，确保跨页寻页坐标准确
  if (rects.length > 1 && e - s > 24) {
    const weights = rects.map((r) => Math.max(1, isVertical ? r.height : r.width));
    const totalWeight = weights.reduce((acc, w) => acc + w, 0);
    const totalChars = e - s;
    let accWeight = 0;
    let prevChar = s;
    for (let i = 0; i < rects.length; i++) {
      accWeight += weights[i];
      const nextChar = i === rects.length - 1
        ? e
        : Math.max(prevChar, Math.min(e, s + Math.round((totalChars * accWeight) / totalWeight)));
      onRect(rects[i], prevChar, Math.max(prevChar, nextChar));
      prevChar = nextChar;
    }
    return;
  }
  for (const r of rects) {
    onRect(r, s, e);
  }
}

function measureCurrentSection(
  preserveAnchorOffset?: number,
  options?: { skipRangeDispatch?: boolean; deferProjection?: boolean },
) {
  if (isPanelTransitioning.value) return;
  const canvas = stageCanvasRef.value;
  const vp = stageViewportRef.value;
  const clip = stageClipRef.value;
  if (!canvas || !vp) return;
  if (clip) {
    clip.scrollLeft = 0;
    clip.scrollTop = 0;
  }

  const sig = layoutSignature();
  paginationIndex.invalidateIfSignatureChanged(sig);

  const section = currentSection.value;
  const anchor = preserveAnchorOffset ?? currentPage.value.charRange[0];
  const canvasRect = canvas.getBoundingClientRect();
  // 块级粗筛 + 跨页细测：先按顶层文本块/原子块调用一次 getBoundingClientRect()，
  // 整块落入单页时直接使用块级范围，仅对跨页边界的少数块展开叶子 [data-part-key] 的 getClientRects()。
  const blockSelector =
    ".paged-block--heading, .paged-block--paragraph, figcaption.paged-figure__caption, pre.paged-block--pre[data-char-start][data-char-end], figure, li[data-char-start][data-char-end], td[data-char-start][data-char-end], th[data-char-start][data-char-end]";
  const leafSelector = "[data-part-key][data-char-start][data-char-end]";
  const blocks = Array.from(canvas.querySelectorAll<HTMLElement>(blockSelector));

  let pages: PageSlice[];
  if (writingMode.value === "vertical-rl") {
    const items: VerticalMeasuredItem[] = [];
    const pageW = Math.max(1, innerPageWidth.value);
    for (const block of blocks) {
      const isAtomicBlock = block.tagName === "FIGURE" || block.tagName === "PRE";
      const bStart = block.dataset.charStart !== undefined ? Number(block.dataset.charStart) : undefined;
      const bEnd = block.dataset.charEnd !== undefined ? Number(block.dataset.charEnd) : undefined;
      const bRect = block.getBoundingClientRect();
      if (bRect.width <= 0 && bRect.height <= 0) continue;
      if (isAtomicBlock) {
        items.push({
          left: bRect.left,
          right: bRect.right,
          charStart: Number.isFinite(bStart) ? bStart : undefined,
          charEnd: Number.isFinite(bEnd) ? bEnd : undefined,
          atomic: true,
        });
        continue;
      }
      if (Number.isFinite(bStart) && Number.isFinite(bEnd) && bStart! < bEnd!) {
        const startPage = Math.floor(Math.max(0, canvasRect.right - bRect.right) / pageW);
        const endPage = Math.floor(Math.max(0, canvasRect.right - bRect.left - 1) / pageW);
        if (startPage === endPage) {
          items.push({
            left: bRect.left,
            right: bRect.right,
            charStart: bStart,
            charEnd: bEnd,
            atomic: false,
          });
          continue;
        }
      }
      for (const el of Array.from(block.querySelectorAll<HTMLElement>(leafSelector))) {
        emitElementMeasuredRects(el, true, (r, charStart, charEnd) => {
          items.push({
            left: r.left,
            right: r.right,
            charStart,
            charEnd,
            atomic: false,
          });
        });
      }
    }
    const totalW = Math.max(innerPageWidth.value, canvas.scrollWidth);
    lastMeasuredScrollWidth = totalW;
    pages = computeVerticalPages(canvasRect.right, totalW, innerPageWidth.value, section.charRange, items);
  } else {
    const scrollW = Math.max(innerPageWidth.value, canvas.scrollWidth);
    lastMeasuredScrollWidth = scrollW;
    const stride = Math.max(1, innerPageWidth.value + COLUMN_GAP);
    const itemRanges: Array<{ left: number; right: number; charStart: number; charEnd: number }> = [];
    for (const block of blocks) {
      if (block.tagName === "FIGURE") continue;
      const bStart = block.dataset.charStart !== undefined ? Number(block.dataset.charStart) : NaN;
      const bEnd = block.dataset.charEnd !== undefined ? Number(block.dataset.charEnd) : NaN;
      const bRect = block.getBoundingClientRect();
      if (bRect.width <= 0 && bRect.height <= 0) continue;
      const unshiftedLeft = bRect.left - canvasRect.left;
      const unshiftedRight = bRect.right - canvasRect.left;
      if (Number.isFinite(bStart) && Number.isFinite(bEnd) && bStart < bEnd) {
        const startPage = Math.floor(Math.max(0, unshiftedLeft + 1) / stride);
        const endPage = Math.floor(Math.max(0, unshiftedRight - 1) / stride);
        if (block.tagName === "PRE" || startPage === endPage) {
          itemRanges.push({ left: unshiftedLeft, right: unshiftedRight, charStart: bStart, charEnd: bEnd });
          continue;
        }
      }
      for (const el of Array.from(block.querySelectorAll<HTMLElement>(leafSelector))) {
        emitElementMeasuredRects(el, false, (r, s, e) => {
          itemRanges.push({
            left: r.left - canvasRect.left,
            right: r.right - canvasRect.left,
            charStart: s,
            charEnd: e,
          });
        });
      }
    }
    pages = computeHorizontalPages(scrollW, innerPageWidth.value, COLUMN_GAP, section.charRange, itemRanges);
  }

  paginationIndex.setMeasuredSection(section.id, pages, sig);
  lastMeasuredSectionId = section.id;
  currentPages.value = pages;
  const targetIdx = findPageIndexByCharOffset(pages, anchor);
  currentPageIndex.value = Math.max(0, Math.min(pages.length - 1, targetIdx));
  if (!options?.deferProjection) {
    flushProjectionSync();
  }
  syncCanvasImmediate(true);
  layoutEpoch.value += 1;
  if (overlayVisible.value) {
    syntaxOverlayEpoch.value += 1;
  }
  if (!initialLayoutReady.value) {
    void nextTick(() => {
      initialLayoutReady.value = true;
    });
  }
  if (!options?.skipRangeDispatch) {
    dispatchRangeRequest(true);
  }
}

function resolveLogoTurnDirection(delta: -1 | 1): BookTurnDirection {
  // 屏幕视觉流向：LTR 下一页与 RTL 上一页均为右→左翻动；RTL 下一页与 LTR 上一页为左→右翻动
  if (progression.value === "rtl") {
    return delta > 0 ? "ltr" : "rtl";
  }
  return delta > 0 ? "rtl" : "ltr";
}

function emitLogoPageTurn(delta: -1 | 1, options?: { repeat?: boolean }) {
  if (options?.repeat || props.appearance.pageAnimation === "none" || props.appearance.theme === "eink") return;
  emit("pageTurn", resolveLogoTurnDirection(delta), 380);
}

// 11. 翻页与跳转
function switchToSectionAndMeasure(
  secIdx: number,
  resolveAnchor: (section: RichSectionNode) => number,
  options?: { repeat?: boolean },
) {
  const targetSection = sections.value[secIdx];
  if (!targetSection) return;
  const seq = ++sectionSwitchSeq;
  const sig = layoutSignature();
  paginationIndex.invalidateIfSignatureChanged(sig);
  const cachedMap = paginationIndex.getSectionMap(targetSection.id);

  // 非全注音模式下，同一布局签名内已测量分节可直接复用页表，避免重复 DOM 测量阻塞跨节翻页
  if (cachedMap && cachedMap.measured && props.appearance.rubyMode !== "all") {
    currentSectionIndex.value = secIdx;
    currentPages.value = cachedMap.pages;
    const anchor = resolveAnchor(targetSection);
    currentPageIndex.value = findPageIndexByCharOffset(cachedMap.pages, anchor);
    lastMeasuredSectionId = targetSection.id;
    if (options?.repeat) {
      deferSectionProjection.value = true;
      scheduleProjectionSync(110);
    } else {
      flushProjectionSync();
    }
    syncCanvasImmediate(true);
    onPageChanged({ immediateRange: !options?.repeat, keepProjection: true });
    return;
  }

  if (options?.repeat) {
    deferSectionProjection.value = true;
  }
  currentSectionIndex.value = secIdx;
  // 切节瞬间重置临时页表与页码，避免在 nextTick 重测完成前使用上一章的 offsetPx 与字符区间
  currentPages.value = [{
    pageIndexInSection: 0,
    offsetPx: 0,
    widthPx: innerPageWidth.value,
    charRange: targetSection.charRange,
  }];
  currentPageIndex.value = 0;
  syncCanvasImmediate(true);
  nextTick(() => {
    if (seq !== sectionSwitchSeq) return;
    measureCurrentSection(resolveAnchor(targetSection), {
      skipRangeDispatch: true,
      deferProjection: Boolean(options?.repeat),
    });
    if (options?.repeat) {
      scheduleProjectionSync(110);
    }
    onPageChanged({ immediateRange: !options?.repeat, keepProjection: true });
  });
}

function turnPage(
  delta: -1 | 1,
  options?: { skipLogoPulse?: boolean; repeat?: boolean; immediate?: boolean },
) {
  const prevPageChars = Math.max(0, currentPage.value.charRange[1] - currentPage.value.charRange[0]);
  const nextPage = currentPageIndex.value + delta;
  if (nextPage >= 0 && nextPage < currentPages.value.length) {
    stats.recordPageTurn(prevPageChars, delta > 0);
    currentPageIndex.value = nextPage;
    const targetX = pageTranslateX(currentPages.value[nextPage].offsetPx, progression.value);
    slideController.turnTo(targetX, {
      animation: effectivePageAnimation(),
      repeat: options?.repeat,
      immediate: options?.immediate,
    });
    if (!options?.skipLogoPulse) emitLogoPageTurn(delta, { repeat: options?.repeat });
    onPageChanged();
    return;
  }
  const nextSection = currentSectionIndex.value + delta;
  if (nextSection < 0 || nextSection >= sections.value.length) return;
  stats.recordPageTurn(prevPageChars, delta > 0);
  if (!options?.skipLogoPulse) emitLogoPageTurn(delta, { repeat: options?.repeat });
  switchToSectionAndMeasure(nextSection, (section) =>
    delta > 0
      ? section.charRange[0]
      : Math.max(section.charRange[0], section.charRange[1] - 1),
  { repeat: options?.repeat });
}

function jumpToCharOffset(offset: number, recordHistory = true, label?: string) {
  stats.recordJump();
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
    switchToSectionAndMeasure(secIdx, () => bounded);
  } else {
    const pageIdx = findPageIndexByCharOffset(currentPages.value, bounded);
    if (pageIdx !== currentPageIndex.value) {
      emitLogoPageTurn(pageIdx > currentPageIndex.value ? 1 : -1);
    }
    currentPageIndex.value = pageIdx;
    syncCanvasImmediate(true);
    flushProjectionSync();
    onPageChanged({ immediateRange: true, keepProjection: true });
  }
}

function goAdjacentChapter(direction: -1 | 1) {
  const target = direction < 0 ? prevChapterTarget.value : nextChapterTarget.value;
  if (!target) return;
  jumpToCharOffset(target.charOffset, true, currentChapterTitle.value);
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

function exportFilteredMarkdown(items: SavedSelection[]) {
  if (!items.length) return;
  const md = buildSelectionsMarkdown({
    bookTitle: bookDisplayTitle.value,
    author: props.book?.author || props.readerDocument.metadata.author || "",
    selections: items,
    resolveChapter: chapterTitleForOffset,
    pageNumberForOffset,
  });
  triggerTextDownload(md, `${bookDisplayTitle.value}-notes.md`, "text/markdown;charset=utf-8");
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
    // 避开连续翻页期，在停顿后统一派发预取请求以减少主线程 IPC 与单元更新竞争
    rangeRequestTimer = window.setTimeout(run, 140);
  }
}

// 13. 进度防抖上报（700ms）与卸载/切页同步提交（使用活跃统计剔除挂机空闲时长）
let progressTimer: number | null = null;
let lastReportedOffset = -1;

function flushProgressNow() {
  if (progressTimer !== null) {
    window.clearTimeout(progressTimer);
    progressTimer = null;
  }
  const offset = currentPage.value.charRange[0];
  const seconds = stats.flushStatsNow();
  if (offset === lastReportedOffset && seconds === 0) return;
  lastReportedOffset = offset;
  emit("progress", offset, currentChapterTitle.value || null, seconds);
}

function scheduleProgressReport() {
  if (progressTimer !== null) window.clearTimeout(progressTimer);
  progressTimer = window.setTimeout(flushProgressNow, 700);
}

function onPageChanged(options?: { immediateRange?: boolean; keepProjection?: boolean }) {
  activeSyntaxLineStruts.value = {};
  activeSyntaxRange.value = null;
  activeSyntaxSentence.value = null;
  activeBunsetsuKey.value = null;
  pinnedGrammarKey.value = null;
  hoveredSyntaxEdgeKey.value = null;
  hoveredSyntaxRanges.value = null;
  lensTranslateX.value = 0;
  lensTranslateY.value = 0;
  footnoteModal.value.show = false;
  editingHighlight.value = null;
  // 处于跨页选区模式时保留 crossPageSelection，仅清空单页临时选区条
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
  syncL7ForCurrentPage();
  if (!options?.keepProjection) {
    scheduleProjectionSync(110);
  }
  dispatchRangeRequest(Boolean(options?.immediateRange));
  scheduleProgressReport();
}

// 14. 查词、解说面板定位与 L7 聚焦
function syncL7ForCurrentPage(): L7CorpusIndex {
  const ranges: CharRange[] = [currentPage.value.charRange];
  if (activeSyntaxRange.value) ranges.push(activeSyntaxRange.value);
  const corpus = l7Index.syncSession(props.session, ranges);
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

function clearSyntaxFocusState() {
  if (activeSyntaxSentence.value || activeSyntaxRange.value || activeBunsetsuKey.value || pinnedGrammarKey.value) {
    activeSyntaxRange.value = null;
    activeSyntaxSentence.value = null;
    activeBunsetsuKey.value = null;
    pinnedGrammarKey.value = null;
    hoveredSyntaxEdgeKey.value = null;
    hoveredSyntaxRanges.value = null;
    activeSyntaxLineStruts.value = {};
    lensTranslateX.value = 0;
    lensTranslateY.value = 0;
    syntaxOverlayEpoch.value += 1;
  }
}

function closeLookupSession() {
  cancelCloseLookup();
  lookup.clearLookup();
  morphologyLayout.active.value = false;
  if (!diagramOpen.value) {
    clearSyntaxFocusState();
  }
}

async function anchorDockedConnection(beforeTop: number | null) {
  if (beforeTop === null || !morphologyLayout.docked.value) return;
  await nextTick();
  await nextTick();
  const scroll = sheetElement.value?.querySelector<HTMLElement>("[data-explanation-scroll]");
  const conn = document.getElementById("paged-morphology-connection");
  if (!scroll || !conn) return;
  const delta = conn.getBoundingClientRect().top - beforeTop;
  if (Math.abs(delta) >= 1) scroll.scrollTop += delta;
}

function refreshConnectionPlacement() {
  if (morphologyLayout.docked.value) return;
  const anchor = lookup.activeState.value?.anchorRect;
  if (anchor) updateFloatingPlacements(anchor);
}

function hoverConnectionPartRange(localRange: [number, number] | null) {
  if (!localRange) {
    hoveredSyntaxRanges.value = null;
    return;
  }
  const state = lookup.activeState.value;
  if (!state) return;
  const offset = state.isSelection ? state.range[0] : (state.contextOffset ?? 0);
  hoveredSyntaxRanges.value = [[localRange[0] + offset, localRange[1] + offset]];
}

async function openLookupForPart(
  part: PagedCapsulePart,
  element: HTMLElement | null,
  options: { preserveScroll?: boolean; preserveSyntaxFocus?: boolean } = {},
) {
  stats.recordInteraction();
  // 跨页选区激活期间，点击正文片段用于更新选区终点而非触发查词
  if (crossPageSelection.value) {
    crossPageSelection.value = extendCrossPageSelection(
      crossPageSelection.value,
      part.range[0],
      part.range[1],
    );
    return;
  }
  if (!part.hit) return;
  cancelCloseLookup();
  pendingSelection.value = null;
  if (!options.preserveSyntaxFocus) {
    pinnedGrammarKey.value = null;
  }
  window.getSelection?.()?.removeAllRanges();
  const rect = element?.getBoundingClientRect() ?? lookup.activeState.value?.anchorRect ?? null;
  const hit = part.hit;

  const beforeConnTop = options.preserveScroll && morphologyLayout.docked.value
    ? document.getElementById("paged-morphology-connection")?.getBoundingClientRect().top ?? null
    : null;
  if (options.preserveScroll) morphologyLayout.preserveNextScroll?.();

  // 已有细粒度活用/接续细节时不再并发挂载组分词典，避免遮蔽或隐藏形态解说气泡
  const child = !part.detail && hit.target.decision !== "selection"
    ? componentForRange(hit.children, part.range)
    : null;

  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `${hit.key}:${part.range[0]}:${part.range[1]}`;
  if (!morphologyLayout.docked.value && rect) {
    updateFloatingPlacements(rect);
  }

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
    partRange: part.range,
    detailRange: part.detailRange,
    contextOffset: hit.contextOffset,
    anchorRect: rect,
    document: hit.document,
    detail: part.detail,
    detailRole: part.detailRole,
    component: child ? { target: child, range: child.char_range } : null,
  });

  if (options.preserveScroll) void anchorDockedConnection(beforeConnTop);

  if (!morphologyLayout.docked.value && rect) {
    await nextTick();
    updateFloatingPlacements(rect);
  }
}

/** 递归检索当前分节块内与指定字符区间重叠的胶囊片段，用于接续图节点联动聚焦。 */
function findProjectedPartsInBlock(
  block: RichBlockNode,
  range: [number, number],
  lookups: ReturnType<typeof collectSectionUnitLookups>,
): PagedCapsulePart[] {
  const collectSegments = (segs: ReturnType<typeof projectBlockInlines>): PagedCapsulePart[] => {
    const out: PagedCapsulePart[] = [];
    for (const seg of segs) {
      if (seg.kind === "capsules") {
        for (const cap of seg.capsules) {
          for (const part of cap.parts) {
            if (part.range[0] < range[1] && part.range[1] > range[0]) out.push(part);
          }
        }
      } else if (seg.kind === "mark" || seg.kind === "link") {
        out.push(...collectSegments(seg.children));
      }
    }
    return out;
  };
  if (block.kind === "heading" || block.kind === "paragraph") {
    return collectSegments(projectBlockInlines(block.inlines, lookups, block.id, mergeRange.value, props.appearance.rubyMode));
  }
  if (block.kind === "figure" && block.caption) {
    return collectSegments(projectBlockInlines(block.caption.inlines, lookups, `${block.id}:cap`, mergeRange.value, props.appearance.rubyMode));
  }
  if (block.kind === "blockquote" || block.kind === "aside") {
    return block.children.flatMap((child) => findProjectedPartsInBlock(child, range, lookups));
  }
  if (block.kind === "list") {
    return block.items.flatMap((item) => item.blocks.flatMap((child) => findProjectedPartsInBlock(child, range, lookups)));
  }
  return [];
}

function selectConnectionPart(id: string) {
  const localRange = lookup.activeDetail.value?.connection?.sentence.find((part) => part.id === id)?.range;
  const state = lookup.activeState.value;
  if (!localRange || !state) return;
  const offset = state.isSelection ? state.range[0] : (state.contextOffset ?? 0);
  const absRange: [number, number] = [localRange[0] + offset, localRange[1] + offset];
  const lookups = collectSectionUnitLookups(props.session, absRange);
  const candidates = currentSection.value.blocks
    .filter((block) => {
      const [bStart, bEnd] = blockCharSpan(block);
      return bStart < absRange[1] && bEnd > absRange[0];
    })
    .flatMap((block) => findProjectedPartsInBlock(block, absRange, lookups))
    .filter((item) => item.hit && item.hit.unitId === state.unitId);
  const part = candidates.find((item) => item.detail && item.range[0] === absRange[0] && item.range[1] === absRange[1])
    ?? candidates.find((item) => item.detailRole === "grammar" && item.detail)
    ?? candidates.find((item) => item.detail)
    ?? candidates.find((item) => item.range[0] === absRange[0] && item.range[1] === absRange[1])
    ?? candidates[0];
  const source = part ? stageCanvasRef.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null : null;
  if (part && (source || morphologyLayout.docked.value)) void openLookupForPart(part, source, { preserveScroll: true });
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

function focusSyntaxRangeInPage(range: CharRange) {
  const corpus = syncL7ForCurrentPage();
  const focus = resolveL7Focus(corpus, range);
  activeSyntaxRange.value = range;
  activeSyntaxSentence.value = focus?.logicalSentence ?? activeSyntaxSentence.value;
  activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;
}

function handleOverlayFocusRange(range: CharRange) {
  focusSyntaxRangeInPage(range);
  if (range[1] <= currentPage.value.charRange[0] || range[0] >= currentPage.value.charRange[1]) {
    jumpToCharOffset(range[0], true, currentChapterTitle.value);
  }
}

/**
 * 在局部单页语法视窗内对齐当前页起始行与焦点句位置：
 * 不触碰主分栏画布，避免后续全章重排卡顿；若末行句法展开溢出底/左边，则局部顺延平移保证整句完整且前后文连续无空白。
 */
function alignSyntaxLens() {
  const clipEl = syntaxLensClipRef.value;
  const flowEl = syntaxLensFlowRef.value;
  const sent = activeSyntaxSentence.value;
  if (!clipEl || !flowEl || !sent) return;
  clipEl.scrollLeft = 0;
  clipEl.scrollTop = 0;

  const clipRect = clipEl.getBoundingClientRect();
  const flowRect = flowEl.getBoundingClientRect();
  const parts = Array.from(flowEl.querySelectorAll<HTMLElement>("[data-part-key][data-char-start][data-char-end]"));
  if (!parts.length) return;

  const [pStart] = currentPage.value.charRange;
  const [sStart, sEnd] = sent.globalRange;
  const firstPagePart = parts.find((el) => Number(el.dataset.charEnd) > pStart) ?? parts[0];

  let sentLeft = Infinity;
  let sentRight = -Infinity;
  let sentTop = Infinity;
  let sentBottom = -Infinity;
  for (const el of parts) {
    const cs = Number(el.dataset.charStart);
    const ce = Number(el.dataset.charEnd);
    if (ce <= sStart || cs >= sEnd) continue;
    for (const r of Array.from(el.getClientRects())) {
      if (r.width <= 0 && r.height <= 0) continue;
      sentLeft = Math.min(sentLeft, r.left - flowRect.left);
      sentRight = Math.max(sentRight, r.right - flowRect.left);
      sentTop = Math.min(sentTop, r.top - flowRect.top);
      sentBottom = Math.max(sentBottom, r.bottom - flowRect.top);
    }
  }
  const hasSentBox = Number.isFinite(sentTop) && Number.isFinite(sentBottom);

  let nextX = lensTranslateX.value;
  let nextY = lensTranslateY.value;

  if (writingMode.value === "vertical-rl") {
    const anchorRect = firstPagePart.getClientRects()[0] ?? firstPagePart.getBoundingClientRect();
    const anchorRightRelRight = Math.max(0, flowRect.right - anchorRect.right);
    nextX = Math.max(0, anchorRightRelRight - 4);
    if (hasSentBox) {
      const sentLeftRelRight = flowRect.width - sentLeft;
      const sentRightRelRight = flowRect.width - sentRight;
      if (sentLeftRelRight > nextX + clipRect.width - 10) {
        nextX += sentLeftRelRight - (nextX + clipRect.width - 14);
      }
      if (sentRightRelRight < nextX + 4) {
        nextX = Math.max(0, sentRightRelRight - 4);
      }
    }
    nextY = 0;
  } else if (columnCount.value === 2) {
    const step = horizontalColWidth.value + COLUMN_GAP;
    const anchorRect = firstPagePart.getClientRects()[0] ?? firstPagePart.getBoundingClientRect();
    const anchorLeft = Math.max(0, anchorRect.left - flowRect.left);
    const baseCol = Math.max(0, Math.floor((anchorLeft + 4) / step));
    nextX = -baseCol * step;
    if (hasSentBox) {
      if (sentRight + nextX > clipRect.width + 2) {
        const extraCols = Math.ceil((sentRight + nextX - clipRect.width) / step);
        nextX -= extraCols * step;
      }
      if (sentLeft + nextX < 0) {
        nextX = -Math.floor(Math.max(0, sentLeft) / step) * step;
      }
    }
    nextY = 0;
  } else {
    const anchorRect = firstPagePart.getClientRects()[0] ?? firstPagePart.getBoundingClientRect();
    const anchorTop = Math.max(0, anchorRect.top - flowRect.top - 4);
    nextY = -anchorTop;
    if (hasSentBox) {
      let maxTopClear = syntaxEnabled.value ? 26 : 8;
      let maxBotClear = (syntaxOptions.value.showBunsetsu || syntaxOptions.value.showClauses) ? 28 : 8;
      const glyphHeight = Math.ceil(props.appearance.fontSize * 1.04);
      for (const s of Object.values(activeSyntaxLineStruts.value)) {
        const bot = Math.max(0, -s.verticalAlignPx);
        const top = Math.max(0, s.heightPx - bot - glyphHeight);
        maxTopClear = Math.max(maxTopClear, top + 6);
        maxBotClear = Math.max(maxBotClear, bot + 6);
      }
      const topPad = Math.min(Math.round(clipRect.height * 0.28), maxTopClear);
      const botPad = Math.min(Math.round(clipRect.height * 0.28), maxBotClear);
      if (sentBottom + nextY > clipRect.height - botPad) {
        nextY -= (sentBottom + nextY) - (clipRect.height - botPad);
      }
      if (sentTop + nextY < topPad) {
        nextY += topPad - (sentTop + nextY);
      }
    }
    nextX = 0;
  }

  const roundedX = Math.round(nextX);
  const roundedY = Math.round(nextY);
  const changed = roundedX !== lensTranslateX.value || roundedY !== lensTranslateY.value;
  lensTranslateX.value = roundedX;
  lensTranslateY.value = roundedY;
  if (changed) {
    syntaxOverlayEpoch.value += 1;
  }
}

function handleSyntaxLineStruts(struts: Record<string, LineStrutSpec>) {
  activeSyntaxLineStruts.value = struts;
  // 绝不在此处调用 measureCurrentSection：仅在单页局部语法视窗内对齐，不触碰后续页分页与页码
  void nextTick(() => {
    alignSyntaxLens();
  });
}

function handleSyntaxOverlaySettled() {
  if (syntaxLensActive.value) {
    alignSyntaxLens();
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
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
  if (!el) return null;
  const s = Number(el.dataset.charStart);
  return Number.isFinite(s) ? s : null;
}

let shiftSelectActive = false;
function preventCapsuleTextSelection(event: Event) {
  if (shiftSelectActive) return;
  const target = event.target instanceof Element ? event.target : event.target instanceof Node ? event.target.parentElement : null;
  if (target?.closest(".reader-capsule")) event.preventDefault();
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
  if (props.appearance.lastHighlightColor !== color) {
    emit("updateAppearance", { ...props.appearance, lastHighlightColor: color });
  }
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

function addNoteForPendingSelection() {
  if (!pendingSelection.value) return;
  const { start, end, surface, anchorRect } = pendingSelection.value;
  const color: HighlightColor = props.appearance.lastHighlightColor || "yellow";
  const createdAt = new Date().toISOString();
  emit("saveSelection", {
    start,
    end,
    surface,
    baseForm: surface,
    reading: "",
    note: "",
    color,
    kind: "highlight",
    created_at: createdAt,
  });
  const selObj: SavedSelection = {
    book_id: bookIdRef.value,
    text_version: textVersionRef.value,
    start,
    end,
    surface,
    base_form: surface,
    reading: "",
    note: "",
    color,
    kind: "highlight",
    created_at: createdAt,
  };
  const left = anchorRect
    ? Math.max(12, Math.min(window.innerWidth - 312, anchorRect.left))
    : Math.max(12, Math.round((window.innerWidth - 300) / 2));
  const top = anchorRect
    ? Math.max(54, Math.min(window.innerHeight - 210, anchorRect.bottom + 8))
    : Math.max(54, Math.round(window.innerHeight * 0.4));
  pendingSelection.value = null;
  window.getSelection?.()?.removeAllRanges();
  editingHighlight.value = {
    selection: selObj,
    noteDraft: "",
    left,
    top,
  };
  void nextTick(() => {
    highlightNoteTextareaRef.value?.focus();
  });
}

function searchPendingSelectionInBook() {
  if (!pendingSelection.value) return;
  const { start, surface } = pendingSelection.value;
  pendingSelection.value = null;
  window.getSelection?.()?.removeAllRanges();
  const hit = search.openExpanded(surface, start);
  if (hit) jumpToCharOffset(hit.start, true, currentChapterTitle.value);
}

function startCrossPageFromPending() {
  if (!pendingSelection.value) return;
  crossPageSelection.value = startCrossPageSelection(
    pendingSelection.value.start,
    pendingSelection.value.end,
  );
  pendingSelection.value = null;
  window.getSelection?.()?.removeAllRanges();
}

function finishCrossPageSelection() {
  const state = crossPageSelection.value;
  if (!state) return;
  const [start, end] = state.resolvedRange;
  crossPageSelection.value = null;
  if (end <= start) return;
  const surface = preparedChars.value.slice(start, end).join("");
  if (!surface.trim()) return;
  pendingSelection.value = {
    start,
    end,
    surface,
    color: props.appearance.lastHighlightColor || "yellow",
    anchorRect: null,
  };
}

function cancelCrossPageSelection() {
  crossPageSelection.value = null;
}

function lookupPendingSelection() {
  if (!pendingSelection.value) return;
  const { start, end, surface } = pendingSelection.value;
  const unit = props.session.plan.units.find(
    (u) => u.anchor.char_range[0] <= start && start < u.anchor.char_range[1],
  );
  const vpRect = stageViewportRef.value?.getBoundingClientRect() ?? new DOMRect(120, 120, 40, 24);
  pinnedGrammarKey.value = null;
  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `sel:${start}:${end}`;
  if (!morphologyLayout.docked.value) {
    updateFloatingPlacements(vpRect);
  }
  void lookup.querySelection({
    surface,
    range: [start, end],
    unitId: unit?.id ?? "",
    anchorRect: vpRect,
    routingPolicy: props.session.plan.routing.requested,
  });
}

// 16. 脚注与书内链接（递归锚点解析 + 富文本弹窗）
function handleOpenFootnote(payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }) {
  stats.recordInteraction();
  const resolved = resolveFootnoteTarget(
    sections.value,
    currentSectionIndex.value,
    payload.targetSectionId,
    payload.targetAnchorId,
    pageNumberForOffset,
  );
  footnoteModal.value = {
    show: true,
    target: resolved,
    left: Math.max(12, Math.min(window.innerWidth - 392, payload.rect.left)),
    top: Math.max(54, Math.min(window.innerHeight - 240, payload.rect.bottom + 8)),
  };
}

function handleNavigateLink(payload: { targetSectionId?: string; targetAnchorId?: string }) {
  const resolved = resolveFootnoteTarget(
    sections.value,
    currentSectionIndex.value,
    payload.targetSectionId,
    payload.targetAnchorId,
    pageNumberForOffset,
  );
  if (!resolved) return;
  footnoteModal.value.show = false;
  jumpToCharOffset(resolved.targetCharOffset, true, currentChapterTitle.value);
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
let pointerStart: {
  x: number;
  y: number;
  time: number;
  type: "mouse" | "touch" | "pen";
  onText: boolean;
  onInteractive: boolean;
} | null = null;
let edgeAutoTurnTimer: number | null = null;
let edgeAutoTurnSide: "left" | "right" | null = null;

function clearEdgeAutoTurn() {
  if (edgeAutoTurnTimer !== null) {
    window.clearTimeout(edgeAutoTurnTimer);
    edgeAutoTurnTimer = null;
  }
  edgeAutoTurnSide = null;
}

function currentGestureConfig(): GestureConfig {
  return {
    progression: progression.value,
    viewportWidth: viewportWidth.value,
    tapZoneTurnPage: props.appearance.tapZoneTurnPage,
    wheelTurnPage: props.appearance.wheelTurnPage,
    immersiveChrome: chromeOverlayMode.value,
  };
}

function onStagePointerDown(event: PointerEvent) {
  stats.recordInteraction();
  if (projectionSyncTimer !== null) {
    flushProjectionSync();
  }
  const target = event.target as HTMLElement | null;
  if (target?.closest(".paged-stage__diagram-dock, .paged-syntax-overlay, .page-edge-nav, .paged-chrome-hotspot, .cross-select-banner")) {
    return;
  }
  shiftSelectActive = event.shiftKey;
  editingHighlight.value = null;
  if (event.pointerType === "touch") {
    touchBrush.start(event);
  }
  const partEl = target?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
  const onText = Boolean(target?.closest("[data-part-key], .paged-inline-link, .paged-inline-image, .paged-figure__media img"));
  const onInteractive = Boolean(target?.closest("[data-lookup-key], .paged-inline-link, .paged-inline-image, .paged-figure__media img"));

  pointerStart = {
    x: event.clientX,
    y: event.clientY,
    time: performance.now(),
    type: (event.pointerType as "mouse" | "touch" | "pen") || "mouse",
    onText,
    onInteractive,
  };

  // 跨页选区模式下，普通点击由 openLookupForPart / pointerup 更新终点，不新建单页 mergeDraft
  if (crossPageSelection.value && !event.shiftKey) {
    return;
  }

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
      syncCanvasImmediate(true);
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

  // Shift 自由选区拖动至舞台左右边缘持续 550ms 时，自动提升为跨页选区并翻页延续
  if (mergeDraft.free && stageViewportRef.value) {
    const vpRect = stageViewportRef.value.getBoundingClientRect();
    const nearLeft = event.clientX - vpRect.left <= 28;
    const nearRight = vpRect.right - event.clientX <= 28;
    const side: "left" | "right" | null = nearLeft ? "left" : nearRight ? "right" : null;
    if (side) {
      if (edgeAutoTurnSide !== side) {
        clearEdgeAutoTurn();
        edgeAutoTurnSide = side;
        edgeAutoTurnTimer = window.setTimeout(() => {
          edgeAutoTurnTimer = null;
          if (!mergeDraft || !mergeDraft.free) return;
          if (!crossPageSelection.value) {
            const cur = mergeRange.value ?? mergeDraft.startRange;
            crossPageSelection.value = startCrossPageSelection(cur[0], cur[1]);
          }
          const delta = mapPhysicalDirectionToPageDelta(side, progression.value);
          turnPage(delta);
        }, 550);
      }
    } else if (edgeAutoTurnSide !== null) {
      clearEdgeAutoTurn();
    }
  }

  const hoverEl = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
  if (!hoverEl) return;
  const hs = Number(hoverEl.dataset.charStart);
  const he = Number(hoverEl.dataset.charEnd);
  if (!Number.isFinite(hs) || !Number.isFinite(he)) return;

  if (crossPageSelection.value && mergeDraft.free) {
    crossPageSelection.value = extendCrossPageSelection(crossPageSelection.value, hs, he);
    mergeRange.value = crossPageSelection.value.resolvedRange;
    return;
  }

  const rawRange: [number, number] = mergeDraft.free
    ? [Math.min(mergeDraft.startRange[0], hs), Math.max(mergeDraft.startRange[1], he)]
    : [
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
  clearEdgeAutoTurn();
  if (isSwiping.value && pointerStart) {
    const dir: BookTurnDirection = swipeDragOffsetPx.value < 0 ? "rtl" : "ltr";
    emit("pageTurnSettle", dir, false, 140);
  }
  isSwiping.value = false;
  swipeDragOffsetPx.value = 0;
  syncCanvasImmediate(true);
  pointerStart = null;
  mergeDraft = null;
}

function onStagePointerUp(event: PointerEvent) {
  clearEdgeAutoTurn();
  if (mergeDraft && event.pointerId === mergeDraft.pointerId) {
    const draft = mergeDraft;
    mergeDraft = null;
    if (draft.moved) {
      suppressNextTap = true;
      const finalRange = mergeRange.value;
      mergeRange.value = null;
      if (crossPageSelection.value && draft.free) {
        finishCrossPageSelection();
        pointerStart = null;
        return;
      }
      if (finalRange && finalRange[1] > finalRange[0]) {
        const surface = preparedChars.value.slice(finalRange[0], finalRange[1]).join("");
        const rect = draft.startPartEl.getBoundingClientRect();
        const anchorRect = { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
        if (draft.free) {
          pendingSelection.value = {
            start: finalRange[0],
            end: finalRange[1],
            surface,
            color: props.appearance.lastHighlightColor || "yellow",
            anchorRect,
          };
        } else {
          pendingSelection.value = {
            start: finalRange[0],
            end: finalRange[1],
            surface,
            color: props.appearance.lastHighlightColor || "yellow",
            anchorRect,
          };
          pinnedGrammarKey.value = null;
          morphologyLayout.active.value = true;
          morphologyLayout.contentKey.value = `merge:${finalRange[0]}:${finalRange[1]}`;
          if (!morphologyLayout.docked.value) {
            updateFloatingPlacements(rect);
          }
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

  // 跨页选区模式下，点击无词典命中的普通文本片段也可更新选区终点
  if (crossPageSelection.value) {
    const hitEl = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-part-key][data-char-start][data-char-end]");
    if (hitEl) {
      const hs = Number(hitEl.dataset.charStart);
      const he = Number(hitEl.dataset.charEnd);
      if (Number.isFinite(hs) && Number.isFinite(he)) {
        crossPageSelection.value = extendCrossPageSelection(crossPageSelection.value, hs, he);
        pointerStart = null;
        return;
      }
    }
  }

  const pointerMoved = pointerStart
    ? Math.hypot(event.clientX - pointerStart.x, event.clientY - pointerStart.y)
    : 0;
  // 仅在存在实际拖拽位移（>= 5px）或按住 Shift 时捕获原生选区，防止单击微抖误触发大跨度选词
  const nativeSel = window.getSelection?.();
  if (nativeSel && !nativeSel.isCollapsed && nativeSel.toString().trim().length > 0) {
    if (pointerMoved >= 5 || shiftSelectActive || event.shiftKey) {
      const s = charOffsetAtPoint(pointerStart?.x ?? event.clientX, pointerStart?.y ?? event.clientY);
      const e = charOffsetAtPoint(event.clientX, event.clientY);
      const txt = nativeSel.toString().trim();
      if (s !== null && e !== null) {
        const start = Math.min(s, e);
        const end = Math.max(start + Array.from(txt).length, Math.max(s, e));
        const rangeRect = nativeSel.rangeCount > 0 ? nativeSel.getRangeAt(0).getBoundingClientRect() : null;
        const surfaceFromPrepared = preparedChars.value.slice(start, end).join("") || txt;
        pendingSelection.value = {
          start,
          end,
          surface: surfaceFromPrepared,
          color: props.appearance.lastHighlightColor || "yellow",
          anchorRect: rangeRect
            ? { left: rangeRect.left, top: rangeRect.top, right: rangeRect.right, bottom: rangeRect.bottom }
            : null,
        };
      }
      shiftSelectActive = false;
      pointerStart = null;
      return;
    }
    nativeSel.removeAllRanges();
  }
  shiftSelectActive = false;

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
    slideController.turnTo(pageTranslateX(currentPage.value.offsetPx, progression.value), {
      animation: effectivePageAnimation(),
    });
    return;
  }
  if (moveDecision.kind === "drag-merge" || moveDecision.kind === "shift-select") {
    return;
  }

  const vpRect = stageViewportRef.value?.getBoundingClientRect();
  const hasDismissibleOverlay = Boolean(
    pendingSelection.value
    || pageJumpOpen.value
    || footnoteModal.value.show
    || diagramOpen.value
    || activeSyntaxSentence.value
    || activeSyntaxRange.value
    || lookup.activeState.value
    || morphologyLayout.active.value,
  );
  const tap = classifyTap(
    {
      clientX: event.clientX,
      viewportLeft: vpRect?.left ?? 0,
      clientY: event.clientY,
      viewportTop: vpRect?.top ?? 0,
      viewportHeight: vpRect?.height ?? viewportHeight.value,
      chromeVisible: chromeVisible.value,
      hitTextOrCapsule: hasDismissibleOverlay ? start.onInteractive : start.onText,
      pointerType: start.type,
      hasDismissibleOverlay,
    },
    cfg,
  );
  if (tap.kind === "turn") {
    turnPage(tap.delta);
  } else if (tap.kind === "toggle-chrome") {
    bottomChrome.toggleChrome();
  } else if (tap.kind === "none") {
    pendingSelection.value = null;
    pageJumpOpen.value = false;
    footnoteModal.value.show = false;
    if (diagramOpen.value) diagramOpen.value = false;
    closeLookupSession();
    clearSyntaxFocusState();
  }
}

function onStageWheel(event: WheelEvent) {
  const target = event.target as HTMLElement | null;
  if (
    target?.closest(
      ".tooltip-panel, .reader-surface, .paged-stage__diagram-dock, [data-explanation-scroll], .paged-footnote-popover, .paged-search-panel, .paged-search-pill, .page-jump-popover, .reading-progress",
    )
  ) {
    return;
  }
  const delta = wheelController.handleWheel(event.deltaX, event.deltaY, performance.now(), currentGestureConfig());
  if (delta !== 0) {
    event.preventDefault();
    turnPage(delta);
  }
}

// 19. 键盘快捷键
function onKeydown(event: KeyboardEvent) {
  stats.recordInteraction();
  const target = event.target as HTMLElement | null;
  const isInput = target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);

  if (event.key === "F11") {
    event.preventDefault();
    void fullscreen.toggleFullscreen();
    return;
  }

  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
    event.preventDefault();
    search.openExpanded();
    return;
  }

  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "g") {
    event.preventDefault();
    bottomChrome.showNow();
    pageJumpOpen.value = true;
    return;
  }

  if (event.key === "Escape") {
    if (lightbox.value.show) { lightbox.value.show = false; return; }
    if (pageJumpOpen.value) { pageJumpOpen.value = false; return; }
    if (footnoteModal.value.show) { footnoteModal.value.show = false; return; }
    if (editingHighlight.value) { editingHighlight.value = null; return; }
    if (crossPageSelection.value) { crossPageSelection.value = null; return; }
    if (pendingSelection.value) { pendingSelection.value = null; return; }
    if (search.viewMode.value !== "closed") { search.closeSearch(); return; }
    if (diagramOpen.value) { diagramOpen.value = false; return; }
    if (lookup.activeState.value || morphologyLayout.active.value) { closeLookupSession(); return; }
    if (bookInfoOpen.value) { bookInfoOpen.value = false; return; }
    if (appearanceOpen.value) { appearanceOpen.value = false; return; }
    if (showRubyMenu.value) { showRubyMenu.value = false; return; }
    if (showSyntaxMenu.value) { showSyntaxMenu.value = false; return; }
    if (navOpen.value) { navOpen.value = false; return; }
    if (fullscreen.isFullscreen.value) { void fullscreen.setFullscreen(false); return; }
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
    turnPage(isRtl ? -1 : 1, { repeat: event.repeat });
  } else if (event.key === "ArrowLeft") {
    event.preventDefault();
    turnPage(isRtl ? 1 : -1, { repeat: event.repeat });
  } else if (event.key === "PageDown" || (event.key === " " && !event.shiftKey)) {
    event.preventDefault();
    turnPage(1, { repeat: event.repeat });
  } else if (event.key === "PageUp" || (event.key === " " && event.shiftKey)) {
    event.preventDefault();
    turnPage(-1, { repeat: event.repeat });
  } else if (event.key === "[") {
    event.preventDefault();
    goAdjacentChapter(-1);
  } else if (event.key === "]") {
    event.preventDefault();
    goAdjacentChapter(1);
  } else if (event.key === "Home") {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) jumpToCharOffset(0);
    else if (currentPageIndex.value > 0) {
      currentPageIndex.value = 0;
      syncCanvasImmediate(true);
      flushProjectionSync();
      emitLogoPageTurn(-1);
      onPageChanged({ immediateRange: true, keepProjection: true });
    }
  } else if (event.key === "End") {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) jumpToCharOffset(Math.max(0, totalChars.value - 1));
    else {
      const last = Math.max(0, currentPages.value.length - 1);
      if (currentPageIndex.value !== last) {
        currentPageIndex.value = last;
        syncCanvasImmediate(true);
        flushProjectionSync();
        emitLogoPageTurn(1);
        onPageChanged({ immediateRange: true, keepProjection: true });
      }
    }
  } else if (event.key.toLowerCase() === "b") {
    event.preventDefault();
    void toggleCurrentBookmark();
  } else if (event.key.toLowerCase() === "t") {
    event.preventDefault();
    navRequestedTab.value = "toc";
    navOpen.value = !navOpen.value;
  } else if (event.key.toLowerCase() === "m") {
    event.preventDefault();
    bottomChrome.toggleChrome();
  } else if (event.key.toLowerCase() === "i") {
    event.preventDefault();
    bookInfoOpen.value = !bookInfoOpen.value;
  }
}

// 20. 生命周期与响应式重排
let resizeObserver: ResizeObserver | null = null;
let resizeTimer: number | null = null;
let pendingResizeAnchor: number | null = null;
let panelSyncSeq = 0;

/**
 * 右侧停靠栏切换为单步终态布局同步：
 * 避免在过渡动画期间逐帧改动舞台宽度与 CSS 分栏变量，确保单次开关仅执行一次重排与分页测量。
 */
async function syncPanelLayout(anchor: number) {
  const seq = ++panelSyncSeq;
  isPanelTransitioning.value = true;
  if (resizeTimer !== null) {
    window.clearTimeout(resizeTimer);
    resizeTimer = null;
  }
  pendingResizeAnchor = null;
  try {
    await nextTick();
    if (seq !== panelSyncSeq) return;
    const vp = stageViewportRef.value;
    if (vp) {
      const rect = vp.getBoundingClientRect();
      const nextW = Math.max(240, rect.width);
      const nextH = Math.max(240, rect.height);
      if (Math.abs(nextW - viewportWidth.value) >= 1 || Math.abs(nextH - viewportHeight.value) >= 1) {
        viewportWidth.value = nextW;
        viewportHeight.value = nextH;
        await nextTick();
        if (seq !== panelSyncSeq) return;
      }
    }
    if (resizeTimer !== null) {
      window.clearTimeout(resizeTimer);
      resizeTimer = null;
    }
    pendingResizeAnchor = null;
    isPanelTransitioning.value = false;
    measureCurrentSection(anchor);
  } finally {
    if (seq === panelSyncSeq) {
      isPanelTransitioning.value = false;
    }
  }
}

watch(
  () => [morphologyLayout.docked.value, morphologyLayout.active.value, morphologyLayout.mode.value] as const,
  ([, active, mode], prev) => {
    if (!prev) return;
    const wasPanelOpen = prev[2] === "panel" && prev[1];
    const isPanelOpen = mode === "panel" && active;
    if (wasPanelOpen !== isPanelOpen) {
      void syncPanelLayout(currentLayoutAnchorOffset());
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
    props.appearance.statusBarMode,
    props.appearance.showRunningHeader,
  ],
  () => {
    const anchor = currentLayoutAnchorOffset();
    nextTick(() => measureCurrentSection(anchor));
  },
);

watch(
  syntaxLensActive,
  (active) => {
    if (!active) {
      activeSyntaxLineStruts.value = {};
      lensTranslateX.value = 0;
      lensTranslateY.value = 0;
    }
  },
);

function sessionRangeStamp(start: number, end: number): string {
  const parts: string[] = [];
  const units = props.session.plan.units;
  const [first, last] = planUnitSpan(units, start, end);
  for (let index = first; index < last; index++) {
    const unit = units[index];
    const state = props.session.units[unit.id];
    if (state) parts.push(`${unit.id}:${state.stage}:${state.artifact_revision}`);
  }
  return parts.join(",");
}

// 在当前页邻域单元状态变化或翻页时增量同步 L7/L9 索引（含关闭弧线时的简化正文装饰）
watch(
  () => {
    const [pStart, pEnd] = currentPage.value.charRange;
    if (pEnd <= pStart) return "";
    return `${pStart}:${pEnd}|${sessionRangeStamp(Math.max(0, pStart - 768), pEnd + 768)}`;
  },
  (stamp) => {
    if (stamp) {
      syncL7ForCurrentPage();
    }
  },
  { immediate: true },
);

// 全注音模式下才需监听当前分节的宽度变化（author/none 模式注音不改变字宽或换行）
let scrollWidthCheckTimer: number | null = null;
function scheduleScrollWidthCheck(delayMs = 280) {
  if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
  scrollWidthCheckTimer = window.setTimeout(() => {
    scrollWidthCheckTimer = null;
    if (props.appearance.rubyMode !== "all" || syntaxLensActive.value || isPanelTransitioning.value) return;
    if (slideController.active || projectionSyncTimer !== null) {
      scheduleScrollWidthCheck(180);
      return;
    }
    const canvas = stageCanvasRef.value;
    if (!canvas) return;
    const newScrollWidth = canvas.scrollWidth;
    if (Math.abs(newScrollWidth - lastMeasuredScrollWidth) > 2) {
      measureCurrentSection(currentPage.value.charRange[0]);
    }
  }, delayMs);
}

watch(
  () => {
    if (props.appearance.rubyMode !== "all") return "";
    const [sStart, sEnd] = currentSection.value.charRange;
    return sessionRangeStamp(sStart, sEnd);
  },
  (stamp) => {
    if (!stamp || props.appearance.rubyMode !== "all" || syntaxLensActive.value || isPanelTransitioning.value) return;
    if (currentSection.value.id !== lastMeasuredSectionId) return;
    scheduleScrollWidthCheck(280);
  },
);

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

function handleDocumentPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  if (!lookup.activeState.value && !morphologyLayout.active.value && !pendingSelection.value && !editingHighlight.value) {
    return;
  }
  const target = event.target instanceof Element ? event.target : null;
  if (!target) return;
  // 阅读舞台内部点击交由 onStagePointerUp 统一区分点击空白与拖拽/翻页手势
  if (stageViewportRef.value?.contains(target)) return;
  if (
    target.closest(".morphology-layout-toggle")
    || target.closest("[data-explanation-panel]")
    || target.closest("[data-explanation-flow]")
    || target.closest(".reader-syntax-panel")
    || target.closest(".paged-sheet-handle")
    || target.closest("[data-lookup-key]")
    || target.closest("[data-part-key]")
    || target.closest(".paged-footnote-popover")
    || target.closest(".paged-highlight-popover")
    || target.closest(".paged-selection-bar")
    || target.closest(".paged-search-panel")
    || target.closest(".page-jump-popover")
    || target.closest(".reader-surface")
    || target.closest(".reading-progress")
    || target.closest(".paged-control-bar-shell")
    || target.closest("button, a, input, textarea, select, [role='button']")
  ) {
    return;
  }
  pendingSelection.value = null;
  editingHighlight.value = null;
  closeLookupSession();
}

onMounted(() => {
  void loadBookmarks();
  if (stageViewportRef.value) {
    const initialRect = stageViewportRef.value.getBoundingClientRect();
    if (initialRect.width > 0 && initialRect.height > 0) {
      viewportWidth.value = Math.max(240, initialRect.width);
      viewportHeight.value = Math.max(240, initialRect.height);
    }
  }
  if (stageViewportRef.value && typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      if (isPanelTransitioning.value) return;
      const rect = stageViewportRef.value?.getBoundingClientRect() ?? entries[0]?.contentRect;
      if (!rect) return;
      const nextW = Math.max(240, rect.width);
      const nextH = Math.max(240, rect.height);
      if (Math.abs(nextW - viewportWidth.value) < 1 && Math.abs(nextH - viewportHeight.value) < 1) {
        return;
      }
      if (pendingResizeAnchor === null) {
        pendingResizeAnchor = currentLayoutAnchorOffset();
      }
      viewportWidth.value = nextW;
      viewportHeight.value = nextH;
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => {
        resizeTimer = null;
        const anchor = pendingResizeAnchor ?? currentLayoutAnchorOffset();
        pendingResizeAnchor = null;
        measureCurrentSection(anchor);
      }, 120);
    });
    resizeObserver.observe(stageViewportRef.value);
  }
  window.addEventListener("keydown", onKeydown);
  document.addEventListener("pointerdown", handleDocumentPointerDown);
  window.addEventListener("beforeunload", handleBeforeUnload);
  document.addEventListener("visibilitychange", handleVisibilityChange);
  nextTick(() => measureCurrentSection(props.initialOffset));
});

onBeforeUnmount(() => {
  panelSyncSeq += 1;
  slideController.dispose();
  flushProgressNow();
  cancelCloseLookup();
  clearEdgeAutoTurn();
  resizeObserver?.disconnect();
  if (resizeTimer !== null) window.clearTimeout(resizeTimer);
  if (rangeRequestTimer !== null) window.clearTimeout(rangeRequestTimer);
  if (projectionSyncTimer !== null) window.clearTimeout(projectionSyncTimer);
  if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
  window.removeEventListener("keydown", onKeydown);
  document.removeEventListener("pointerdown", handleDocumentPointerDown);
  window.removeEventListener("beforeunload", handleBeforeUnload);
  document.removeEventListener("visibilitychange", handleVisibilityChange);
});

watch(progression, () => {
  syncCanvasImmediate(true);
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
            :ruby-mode="appearance.rubyMode"
            :corpus="l7Corpus"
            :focus="activeSyntaxFocus"
            :sentence="activeSyntaxSentence"
            :options="syntaxOptions"
            :visible="overlayVisible"
            :layout-epoch="layoutEpoch + syntaxOverlayEpoch"
            :font-size="appearance.fontSize"
            :line-height="appearance.lineHeight"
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

          <!-- 已取消全宽结构图抽屉，语法解说统一收拢至右侧栏与底部解释抽屉 -->
          <!-- 页内常态只读页脚（不放滑块，沉浸/全屏自动收敛为精简反馈） -->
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
            <ReaderExplanationBubble
              v-if="activeConstructionView && !morphologyLayout.docked.value && !lookup.relatedWord.value"
              id="paged-construction-detail"
              :show="Boolean(lookup.activeState.value)"
              :x="lookupPlacement.left"
              :y="lookupPlacement.top"
              :width="lookupPlacement.width"
              :max-height="lookupPlacement.maxHeight"
              :docked="morphologyLayout.docked.value"
              section-title="构式"
              label="构式词条"
              :title="activeConstructionView.functionTitle"
              :surface="activeConstructionView.canonicalForm"
              :identity="activeConstructionView.categoryLabel"
              :conjugation="activeConstructionView.registerLabel"
              :transition="activeConstructionView.morphologyLine"
              @enter="cancelCloseLookup"
              @leave="scheduleCloseLookup"
            >
              <ReaderConstructionEntry
                :key="activeConstructionView.globalKey"
                :view="activeConstructionView"
                :mode="morphologyLayout.docked.value ? 'panel' : 'modal'"
                @focus-range="focusSyntaxRangeInPage($event)"
                @hover-ranges="hoveredSyntaxRanges = $event"
              />
            </ReaderExplanationBubble>

            <TooltipPanel
              :show="Boolean(lookup.activeState.value) && !lookup.activeParticle.value && (morphologyLayout.docked.value || !activeConstructionView || Boolean(lookup.relatedWord.value))"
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
              :show="Boolean(lookup.activeParticle.value) && !shouldSuppressPagedParticlePopover({ docked: morphologyLayout.docked.value, resolution: activeGrammarResolution }) && (morphologyLayout.docked.value || !activeConstructionView || Boolean(lookup.relatedWord.value))"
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
                :diagram="lookup.activeDetail.value.connection"
                :max-height="morphologyLayout.docked.value ? Number.POSITIVE_INFINITY : available"
                :scroll-mode="morphologyLayout.docked.value ? 'flow' : 'split'"
                @resize="refreshConnectionPlacement"
                @select="selectConnectionPart"
                @select-group="selectPagedMorphologyGroup"
                @hover-range="hoverConnectionPartRange"
              />
            </ReaderExplanationBubble>

            <ReaderGrammarPanel
              v-if="morphologyLayout.docked.value && activeGrammarResolution.mode !== 'empty' && !lookup.relatedWord.value"
              :resolution="activeGrammarResolution"
              @focus-range="pinnedGrammarKey = null; focusSyntaxRangeInPage($event)"
              @hover-ranges="hoveredSyntaxRanges = $event"
              @select-grammar="selectPagedGrammarEntity($event)"
              @clear-pin="pinnedGrammarKey = null"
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

    <!-- 富文本脚注浮窗（支持递归尾注块、内部滚动、弹窗内查词与前往原处） -->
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

    <!-- 导航侧栏与排版设置面板 -->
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

    <ReaderAppearancePanel
      :show="appearanceOpen"
      :appearance="appearance"
      @close="appearanceOpen = false"
      @update="emit('updateAppearance', $event)"
    />

    <DictionarySettingsPanel
      :show="showDictionarySettings"
      :settings="dictionarySettings"
      @close="showDictionarySettings = false"
      @reorder="lookup.setDictionaryOrder($event)"
      @dictionaries-changed="handleDictionariesChanged"
    />

    <RubyModeMenu
      :show="showRubyMenu"
      :ruby-mode="appearance.rubyMode"
      @close="showRubyMenu = false"
      @update="emit('updateAppearance', { ...appearance, rubyMode: $event })"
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
