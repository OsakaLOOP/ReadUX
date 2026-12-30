import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
  type ComputedRef,
  type Ref,
} from "vue";
import type { RichSectionNode, BookWritingMode } from "../../../reader/ast/types";
import { resolveRichBookAst } from "../../../reader/ast/fromMarkdown";
import type { ReaderChapter, ReaderDocument } from "../../../reader/document";
import { buildSelectionsMarkdown, triggerTextDownload } from "../../../reader/exportNotes";
import type { LibraryBook } from "../../../reader/library";
import type { BookTurnDirection } from "../../../reader/markPlayback";
import {
  alignVerticalParagraphGap,
  pageTranslateX,
  quantizeVerticalPageWidth,
  resolveColumnCount,
  resolveEffectiveWritingMode,
  resolvePageProgression,
} from "../../../reader/paged/axis";
import { measureElementCrossPageRects } from "../../../reader/paged/domRange";
import { ReadingHistoryStack } from "../../../reader/paged/history";
import {
  buildChapterNavPoints,
  buildScrubberTicks,
  resolveAdjacentChapter,
  resolveChapterTitleForOffset,
} from "../../../reader/paged/navigation";
import {
  BookPaginationIndex,
  PagedAnchorTracker,
  computeHorizontalPages,
  computeVerticalPages,
  findPageIndexByCharOffset,
  splitOversizedSections,
  type HorizontalImageRange,
  type PageSlice,
  type VerticalMeasuredItem,
} from "../../../reader/paged/paginator";
import { computeCrossSectionPrefetchRange } from "../../../reader/paged/sectionProjection";
import { PagedSlideController } from "../../../reader/paged/slideScheduler";
import {
  formatReadingDuration,
  readingEstimate,
  type ReaderAppearance,
} from "../../../reader/reading";
import { planUnitSpan, type DocumentSession } from "../../../reader/session";
import type { SavedSelection } from "../../../types/reader";
import type { ScrubberPreviewInfo } from "../../../components/reader/paged/ChapterScrubber.vue";

export const PAGED_COLUMN_GAP = 48;

export interface PagedPaginationHooks {
  hasOverlayVisible: () => boolean;
  hasActiveSyntaxLens: () => boolean;
  getSwipeDragOffsetPx: () => number;
  onOverlaySettled?: () => void;
  onPageReset?: () => void;
  onAfterNavigateChapter?: () => void;
  onUnmountCleanup?: () => void;
}

export interface UsePagedPaginationOptions {
  readerDocument: ComputedRef<ReaderDocument>;
  session: ComputedRef<DocumentSession>;
  book: ComputedRef<LibraryBook | null>;
  appearance: ComputedRef<ReaderAppearance>;
  initialOffset: ComputedRef<number>;
  effectiveFontFamily: ComputedRef<string>;
  chromeVisible: Ref<boolean>;
  bookIdRef: ComputedRef<string>;
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelMode: Ref<string>;
  stageViewportRef: Ref<HTMLElement | null>;
  stageClipRef: Ref<HTMLElement | null>;
  stageCanvasRef: Ref<HTMLElement | null>;
  stats: {
    calibratedCpm: ComputedRef<number>;
    flushStatsNow: () => number;
    recordPageTurn: (chars: number, forward: boolean) => void;
    recordJump: () => void;
  };
  emitProgress: (offset: number, chapter: string | null, seconds: number) => void;
  emitRange: (range: [number, number]) => void;
  emitViewportRange: (range: [number, number]) => void;
  emitPageTurn: (direction: BookTurnDirection, durationMs?: number) => void;
  hooks: PagedPaginationHooks;
}

export function sessionRangeStamp(session: DocumentSession, start: number, end: number): string {
  const parts: string[] = [];
  const units = session.plan.units;
  const [first, last] = planUnitSpan(units, start, end);
  for (let index = first; index < last; index++) {
    const unit = units[index];
    const state = session.units[unit.id];
    if (state) parts.push(`${unit.id}:${state.stage}:${state.artifact_revision}`);
  }
  return parts.join(",");
}

/**
 * 分页排版、章节测量、滑动动画调度、导航历史与进度上报状态机。
 */
export function usePagedPagination(options: UsePagedPaginationOptions) {
  const {
    readerDocument,
    session,
    book,
    appearance,
    initialOffset,
    effectiveFontFamily,
    chromeVisible,
    docked,
    panelActive,
    panelMode,
    stageViewportRef,
    stageClipRef,
    stageCanvasRef,
    stats,
    hooks,
  } = options;

  // 1. AST & 分节模型
  const richAst = computed(() =>
    resolveRichBookAst(readerDocument.value, readerDocument.value.richAst ?? book.value?.richAst, book.value?.id),
  );
  const sections = computed(() => splitOversizedSections(richAst.value.sections));
  const preparedText = computed(() => session.value.plan.prepared.text);
  const preparedChars = computed(() => Array.from(preparedText.value));
  const totalChars = computed(() => Math.max(richAst.value.totalPreparedChars, preparedChars.value.length));

  // 2. 分页索引与当前位置
  const paginationIndex = new BookPaginationIndex(sections.value);
  const anchorTracker = new PagedAnchorTracker(initialOffset.value);
  const initialSecIdx = Math.max(
    0,
    sections.value.findIndex((s) => s.charRange[1] > initialOffset.value),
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
  const isCurrentPageImageOnly = computed(() => Boolean(currentPage.value.imageOnly));

  // 3. 排版方向、栏数与视口尺寸
  const viewportWidth = ref(1000);
  const viewportHeight = ref(720);
  const isPanelTransitioning = ref(false);

  const writingMode = computed<BookWritingMode>(() =>
    resolveEffectiveWritingMode(
      appearance.value.writingMode,
      richAst.value,
      currentSection.value.writingModeOverride,
    ),
  );
  const progression = computed<"ltr" | "rtl">(() =>
    resolvePageProgression(writingMode.value, richAst.value),
  );
  const columnCount = computed<1 | 2>(() =>
    resolveColumnCount(appearance.value.columnMode, viewportWidth.value, writingMode.value),
  );

  const verticalQuant = computed(() => {
    const availW = Math.max(200, viewportWidth.value - appearance.value.pageMarginX * 2);
    return quantizeVerticalPageWidth(availW, appearance.value.fontSize, appearance.value.lineHeight);
  });

  const innerPageWidth = computed(() => {
    if (writingMode.value === "vertical-rl") {
      return verticalQuant.value.pageWidth;
    }
    return Math.max(240, viewportWidth.value - appearance.value.pageMarginX * 2);
  });

  const effectiveMarginY = computed(() => {
    const needsBand = appearance.value.showRunningHeader || appearance.value.statusBarMode !== "off";
    return needsBand ? Math.max(28, appearance.value.pageMarginY) : appearance.value.pageMarginY;
  });

  const innerPageHeight = computed(() =>
    Math.max(220, viewportHeight.value - effectiveMarginY.value * 2),
  );

  const horizontalColWidth = computed(() =>
    columnCount.value === 2
      ? Math.max(160, Math.floor((innerPageWidth.value - PAGED_COLUMN_GAP) / 2))
      : innerPageWidth.value,
  );

  function effectivePageAnimation() {
    if (appearance.value.theme === "eink") return "none" as const;
    return appearance.value.pageAnimation;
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
      if (hooks.hasOverlayVisible()) {
        syntaxOverlayEpoch.value += 1;
      }
      hooks.onOverlaySettled?.();
    },
  });

  function syncCanvasImmediate(resetCadence = false) {
    const x = pageTranslateX(currentPage.value.offsetPx, progression.value) + hooks.getSwipeDragOffsetPx();
    slideController.setImmediate(x, { resetCadence });
  }

  function hasPendingProjectionSync(): boolean {
    return projectionSyncTimer !== null;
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

  const stageCssVars = computed<Record<string, string>>(() => {
    const paraGap = writingMode.value === "vertical-rl"
      ? alignVerticalParagraphGap(appearance.value.paragraphGap, verticalQuant.value.linePitch)
      : appearance.value.paragraphGap;
    const padX = writingMode.value === "vertical-rl"
      ? appearance.value.pageMarginX + verticalQuant.value.extraPaddingX
      : appearance.value.pageMarginX;
    return {
      "--page-inner-w": `${innerPageWidth.value}px`,
      "--page-inner-h": `${innerPageHeight.value}px`,
      "--col-w": `${horizontalColWidth.value}px`,
      "--col-gap": `${PAGED_COLUMN_GAP}px`,
      "--page-pad-x": `${padX}px`,
      "--page-pad-y": `${effectiveMarginY.value}px`,
      "--paged-font-size": `${appearance.value.fontSize}px`,
      "--paged-line-height": `${appearance.value.lineHeight}`,
      "--paged-letter-spacing": `${appearance.value.letterSpacing}em`,
      "--paged-para-gap": `${paraGap}px`,
      "--paged-indent": appearance.value.paragraphIndent ? "1em" : "0",
      "--paged-text-align": appearance.value.textAlign,
      "--paged-font-family": effectiveFontFamily.value,
    };
  });

  // 4. 阅读历史栈、章节导航与进度估算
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

  const bookDisplayTitle = computed(() =>
    book.value?.title || readerDocument.value.metadata.title || "文本阅读",
  );

  const chapterNavPoints = computed(() => {
    void layoutEpoch.value;
    return buildChapterNavPoints(
      richAst.value.toc,
      readerDocument.value.chapters,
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
    for (const ch of readerDocument.value.chapters) {
      if (ch.charOffset <= offset) best = ch.id;
      else break;
    }
    return best;
  });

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

  // 底部控制栏收起时冻结页码与滑块属性，减少不可见控件重绘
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
    const pageIdx = paginationIndex.findPageIndexInSectionByCharOffset(secIdx, offset);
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

  // 5. 分页测量与锚点保持
  let lastMeasuredScrollWidth = 0;
  let lastMeasuredSectionId = "";
  let sectionSwitchSeq = 0;
  let lastJumpTargetOffset: number | null = null;

  function layoutSignature(): string {
    return [
      Math.round(viewportWidth.value),
      Math.round(viewportHeight.value),
      writingMode.value,
      columnCount.value,
      appearance.value.fontSize,
      appearance.value.lineHeight,
      appearance.value.letterSpacing,
      appearance.value.paragraphGap,
      appearance.value.pageMarginX,
      appearance.value.pageMarginY,
      appearance.value.fontFamily,
      appearance.value.rubyMode,
      appearance.value.paragraphIndent ? 1 : 0,
      appearance.value.textAlign,
      docked.value && panelActive.value ? panelMode.value : "none",
    ].join("|");
  }

  function currentLayoutAnchorOffset(): number {
    return anchorTracker.offset;
  }

  function followFocusAnchor(range: readonly [number, number]): boolean {
    return anchorTracker.followFocus(range, currentPage.value.charRange);
  }

  function emitElementMeasuredRects(
    el: HTMLElement,
    getRectBin: (rect: DOMRect) => number,
    onRect: (rect: DOMRect, charStart: number, charEnd: number) => void,
  ) {
    const s = el.dataset.charStart !== undefined ? Number(el.dataset.charStart) : NaN;
    const e = el.dataset.charEnd !== undefined ? Number(el.dataset.charEnd) : NaN;
    if (!Number.isFinite(s) || !Number.isFinite(e)) return;
    for (const piece of measureElementCrossPageRects(el, s, e, getRectBin)) {
      onRect(piece.rect, piece.charStart, piece.charEnd);
    }
  }

  function measureCurrentSection(
    preserveAnchorOffset?: number,
    measureOptions?: { skipRangeDispatch?: boolean; deferProjection?: boolean; imageOnlyOrdinal?: number | null },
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
    const anchor = preserveAnchorOffset ?? currentLayoutAnchorOffset();
    const imageOnlyOrdinal =
      measureOptions && "imageOnlyOrdinal" in measureOptions
        ? measureOptions.imageOnlyOrdinal
        : preserveAnchorOffset === undefined
          ? anchorTracker.imageOrdinal
          : null;
    const canvasRect = canvas.getBoundingClientRect();
    const blockSelector =
      ".paged-block--heading, .paged-block--paragraph, figcaption.paged-figure__caption, pre.paged-block--pre[data-char-start][data-char-end], figure, li[data-char-start][data-char-end], td[data-char-start][data-char-end], th[data-char-start][data-char-end]";
    const leafSelector = "[data-part-key][data-char-start][data-char-end]";
    const blocks = Array.from(canvas.querySelectorAll<HTMLElement>(blockSelector));

    let pages: PageSlice[];
    if (writingMode.value === "vertical-rl") {
      const items: VerticalMeasuredItem[] = [];
      const pageW = Math.max(1, innerPageWidth.value);
      let estPageStart = 0;
      const advanceEstPage = (rightOff: number, leftOff: number) => {
        const w = leftOff - rightOff;
        if (leftOff > estPageStart + pageW + 1 && rightOff > estPageStart + 1 && w <= pageW + 2) {
          estPageStart = rightOff;
        }
        while (leftOff > estPageStart + pageW + 1) {
          estPageStart += pageW;
        }
      };
      const getVerticalBin = (r: DOMRect) => {
        const rightOff = Math.max(0, canvasRect.right - r.right);
        const leftOff = Math.max(rightOff, canvasRect.right - r.left);
        const probe = rightOff + Math.min(2, Math.max(0, (leftOff - rightOff) * 0.5));
        return Math.floor((probe - estPageStart) / pageW);
      };
      for (const block of blocks) {
        if (
          block.tagName === "LI"
          && block.querySelector(".paged-block--heading, .paged-block--paragraph, pre.paged-block--pre, figure, table")
        ) {
          continue;
        }
        const isFigure = block.tagName === "FIGURE";
        const isAtomicBlock = isFigure || block.tagName === "PRE";
        const bStart = block.dataset.charStart !== undefined ? Number(block.dataset.charStart) : undefined;
        const bEnd = block.dataset.charEnd !== undefined ? Number(block.dataset.charEnd) : undefined;
        const bCharOffset = block.dataset.charOffset !== undefined ? Number(block.dataset.charOffset) : undefined;
        const bRect = block.getBoundingClientRect();
        if (bRect.width <= 0 && bRect.height <= 0) continue;
        const bRightOff = Math.max(0, canvasRect.right - bRect.right);
        const bLeftOff = Math.max(bRightOff, canvasRect.right - bRect.left);
        if (isAtomicBlock) {
          items.push({
            left: bRect.left,
            right: bRect.right,
            charStart: Number.isFinite(bStart) ? bStart : undefined,
            charEnd: Number.isFinite(bEnd) ? bEnd : undefined,
            atomic: true,
            isImage: isFigure,
            imageCharOffset: isFigure && Number.isFinite(bCharOffset) ? bCharOffset : undefined,
          });
          advanceEstPage(bRightOff, bLeftOff);
          continue;
        }
        if (
          Number.isFinite(bStart)
          && Number.isFinite(bEnd)
          && bStart! < bEnd!
          && (bLeftOff <= estPageStart + pageW + 1 || (bRightOff >= estPageStart + pageW - 1 && bLeftOff - bRightOff <= pageW + 2))
        ) {
          items.push({
            left: bRect.left,
            right: bRect.right,
            charStart: bStart,
            charEnd: bEnd,
            atomic: false,
          });
          advanceEstPage(bRightOff, bLeftOff);
          continue;
        }
        const leaves = Array.from(block.querySelectorAll<HTMLElement>(leafSelector));
        if (leaves.length === 0 && !(Number.isFinite(bStart) && Number.isFinite(bEnd) && bStart! < bEnd!) && block.querySelector("img")) {
          items.push({
            left: bRect.left,
            right: bRect.right,
            atomic: false,
            isImage: true,
          });
          advanceEstPage(bRightOff, bLeftOff);
          continue;
        }
        for (const el of leaves) {
          emitElementMeasuredRects(el, getVerticalBin, (r, charStart, charEnd) => {
            items.push({
              left: r.left,
              right: r.right,
              charStart,
              charEnd,
              atomic: false,
            });
            const rRightOff = Math.max(0, canvasRect.right - r.right);
            const rLeftOff = Math.max(rRightOff, canvasRect.right - r.left);
            advanceEstPage(rRightOff, rLeftOff);
          });
        }
      }
      const totalW = Math.max(innerPageWidth.value, canvas.scrollWidth);
      lastMeasuredScrollWidth = totalW;
      pages = computeVerticalPages(canvasRect.right, totalW, innerPageWidth.value, section.charRange, items);
    } else {
      const scrollW = Math.max(innerPageWidth.value, canvas.scrollWidth);
      lastMeasuredScrollWidth = scrollW;
      const stride = Math.max(1, innerPageWidth.value + PAGED_COLUMN_GAP);
      const getHorizontalBin = (r: DOMRect) => {
        const left = r.left - canvasRect.left;
        const right = r.right - canvasRect.left;
        const probe = left + Math.min(2, Math.max(0, (right - left) * 0.5));
        return Math.max(0, Math.floor(Math.max(0, probe) / stride));
      };
      const itemRanges: Array<{ left: number; right: number; charStart: number; charEnd: number }> = [];
      const imageRanges: HorizontalImageRange[] = [];
      for (const block of blocks) {
        if (block.tagName === "FIGURE") {
          const mediaEl = block.querySelector<HTMLElement>(".paged-figure__media") ?? block;
          const mRect = mediaEl.getBoundingClientRect();
          const rect = mRect.width > 0 || mRect.height > 0 ? mRect : block.getBoundingClientRect();
          if (rect.width > 0 || rect.height > 0) {
            const cOff = block.dataset.charOffset !== undefined ? Number(block.dataset.charOffset) : undefined;
            imageRanges.push({
              left: rect.left - canvasRect.left,
              right: rect.right - canvasRect.left,
              charOffset: Number.isFinite(cOff) ? cOff : undefined,
            });
          }
          continue;
        }
        if (
          block.tagName === "LI"
          && block.querySelector(".paged-block--heading, .paged-block--paragraph, pre.paged-block--pre, figure, table")
        ) {
          continue;
        }
        const bStart = block.dataset.charStart !== undefined ? Number(block.dataset.charStart) : NaN;
        const bEnd = block.dataset.charEnd !== undefined ? Number(block.dataset.charEnd) : NaN;
        const bRect = block.getBoundingClientRect();
        if (bRect.width <= 0 && bRect.height <= 0) continue;
        const unshiftedLeft = bRect.left - canvasRect.left;
        const unshiftedRight = bRect.right - canvasRect.left;
        if (Number.isFinite(bStart) && Number.isFinite(bEnd) && bStart < bEnd) {
          const startPage = Math.floor(Math.max(0, unshiftedLeft + 1) / stride);
          const endPage = Math.floor(Math.max(0, unshiftedRight - 1) / stride);
          if (startPage === endPage) {
            itemRanges.push({ left: unshiftedLeft, right: unshiftedRight, charStart: bStart, charEnd: bEnd });
            continue;
          }
          if (block.tagName === "PRE") {
            for (const piece of measureElementCrossPageRects(block, bStart, bEnd, getHorizontalBin)) {
              itemRanges.push({
                left: piece.rect.left - canvasRect.left,
                right: piece.rect.right - canvasRect.left,
                charStart: piece.charStart,
                charEnd: piece.charEnd,
              });
            }
            continue;
          }
        }
        const leaves = Array.from(block.querySelectorAll<HTMLElement>(leafSelector));
        if (leaves.length === 0 && !(Number.isFinite(bStart) && Number.isFinite(bEnd) && bStart < bEnd) && block.querySelector("img")) {
          imageRanges.push({ left: unshiftedLeft, right: unshiftedRight });
          continue;
        }
        for (const el of leaves) {
          emitElementMeasuredRects(el, getHorizontalBin, (r, s, e) => {
            itemRanges.push({
              left: r.left - canvasRect.left,
              right: r.right - canvasRect.left,
              charStart: s,
              charEnd: e,
            });
          });
        }
      }
      pages = computeHorizontalPages(scrollW, innerPageWidth.value, PAGED_COLUMN_GAP, section.charRange, itemRanges, imageRanges);
    }

    paginationIndex.setMeasuredSection(section.id, pages, sig);
    lastMeasuredSectionId = section.id;
    currentPages.value = pages;
    const targetIdx = findPageIndexByCharOffset(pages, anchor, { imageOnlyOrdinal });
    currentPageIndex.value = Math.max(0, Math.min(pages.length - 1, targetIdx));
    if (!measureOptions?.deferProjection) {
      flushProjectionSync();
    }
    syncCanvasImmediate(true);
    layoutEpoch.value += 1;
    if (hooks.hasOverlayVisible()) {
      syntaxOverlayEpoch.value += 1;
    }
    if (!initialLayoutReady.value) {
      void nextTick(() => {
        initialLayoutReady.value = true;
      });
    }
    if (!measureOptions?.skipRangeDispatch) {
      dispatchRangeRequest(true);
    }
  }

  function resolveLogoTurnDirection(delta: -1 | 1): BookTurnDirection {
    if (progression.value === "rtl") {
      return delta > 0 ? "ltr" : "rtl";
    }
    return delta > 0 ? "rtl" : "ltr";
  }

  function emitLogoPageTurn(delta: -1 | 1, turnOptions?: { repeat?: boolean }) {
    if (turnOptions?.repeat || appearance.value.pageAnimation === "none" || appearance.value.theme === "eink") return;
    options.emitPageTurn(resolveLogoTurnDirection(delta), 380);
  }

  // 6. 翻页与跳转
  function switchToSectionAndMeasure(
    secIdx: number,
    resolveAnchor: (section: RichSectionNode) => number,
    switchOptions?: { repeat?: boolean; preserveAnchor?: boolean },
  ) {
    const targetSection = sections.value[secIdx];
    if (!targetSection) return;
    const seq = ++sectionSwitchSeq;
    const sig = layoutSignature();
    paginationIndex.invalidateIfSignatureChanged(sig);
    const cachedMap = paginationIndex.getSectionMap(targetSection.id);

    if (cachedMap && cachedMap.measured && appearance.value.rubyMode !== "all") {
      currentSectionIndex.value = secIdx;
      currentPages.value = cachedMap.pages;
      const anchor = resolveAnchor(targetSection);
      currentPageIndex.value = findPageIndexByCharOffset(cachedMap.pages, anchor);
      lastMeasuredSectionId = targetSection.id;
      if (switchOptions?.repeat) {
        deferSectionProjection.value = true;
        scheduleProjectionSync(110);
      } else {
        flushProjectionSync();
      }
      syncCanvasImmediate(true);
      onPageChanged({
        immediateRange: !switchOptions?.repeat,
        keepProjection: true,
        preserveAnchor: switchOptions?.preserveAnchor,
      });
      return;
    }

    if (switchOptions?.repeat) {
      deferSectionProjection.value = true;
    }
    currentSectionIndex.value = secIdx;
    currentPages.value = [{
      pageIndexInSection: 0,
      offsetPx: 0,
      widthPx: innerPageWidth.value,
      charRange: targetSection.charRange,
    }];
    currentPageIndex.value = 0;
    syncCanvasImmediate(true);
    void nextTick(() => {
      if (seq !== sectionSwitchSeq) return;
      measureCurrentSection(resolveAnchor(targetSection), {
        skipRangeDispatch: true,
        deferProjection: Boolean(switchOptions?.repeat),
        imageOnlyOrdinal: null,
      });
      if (switchOptions?.repeat) {
        scheduleProjectionSync(110);
      }
      onPageChanged({
        immediateRange: !switchOptions?.repeat,
        keepProjection: true,
        preserveAnchor: switchOptions?.preserveAnchor,
      });
    });
  }

  function turnPage(
    delta: -1 | 1,
    turnOptions?: { skipLogoPulse?: boolean; repeat?: boolean; immediate?: boolean },
  ) {
    lastJumpTargetOffset = null;
    const prevPageChars = Math.max(0, currentPage.value.charRange[1] - currentPage.value.charRange[0]);
    const nextPage = currentPageIndex.value + delta;
    if (nextPage >= 0 && nextPage < currentPages.value.length) {
      stats.recordPageTurn(prevPageChars, delta > 0);
      currentPageIndex.value = nextPage;
      const targetX = pageTranslateX(currentPages.value[nextPage].offsetPx, progression.value);
      slideController.turnTo(targetX, {
        animation: effectivePageAnimation(),
        repeat: turnOptions?.repeat,
        immediate: turnOptions?.immediate,
      });
      if (!turnOptions?.skipLogoPulse) emitLogoPageTurn(delta, { repeat: turnOptions?.repeat });
      onPageChanged();
      return;
    }
    const nextSection = currentSectionIndex.value + delta;
    if (nextSection < 0 || nextSection >= sections.value.length) return;
    stats.recordPageTurn(prevPageChars, delta > 0);
    if (!turnOptions?.skipLogoPulse) emitLogoPageTurn(delta, { repeat: turnOptions?.repeat });
    switchToSectionAndMeasure(nextSection, (section) =>
      delta > 0
        ? section.charRange[0]
        : Math.max(section.charRange[0], section.charRange[1] - 1),
    { repeat: turnOptions?.repeat });
  }

  function jumpToCharOffset(offset: number, recordHistory = true, label?: string) {
    stats.recordJump();
    const prevOffset = currentPage.value.charRange[0];
    const bounded = Math.max(0, Math.min(totalChars.value, Math.floor(offset)));
    lastJumpTargetOffset = bounded;
    anchorTracker.setExplicit(bounded);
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
      switchToSectionAndMeasure(secIdx, () => bounded, { preserveAnchor: true });
    } else {
      const pageIdx = findPageIndexByCharOffset(currentPages.value, bounded);
      if (pageIdx !== currentPageIndex.value) {
        emitLogoPageTurn(pageIdx > currentPageIndex.value ? 1 : -1);
      }
      currentPageIndex.value = pageIdx;
      syncCanvasImmediate(true);
      flushProjectionSync();
      onPageChanged({ immediateRange: true, keepProjection: true, preserveAnchor: true });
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
    hooks.onAfterNavigateChapter?.();
    jumpToCharOffset(chapter.charOffset, true, currentChapterTitle.value);
  }

  function exportFilteredMarkdown(items: SavedSelection[]) {
    if (!items.length) return;
    const md = buildSelectionsMarkdown({
      bookTitle: bookDisplayTitle.value,
      author: book.value?.author || readerDocument.value.metadata.author || "",
      selections: items,
      resolveChapter: chapterTitleForOffset,
      pageNumberForOffset,
    });
    triggerTextDownload(md, `${bookDisplayTitle.value}-notes.md`, "text/markdown;charset=utf-8");
  }

  // 7. DocumentSession 范围请求与进度防抖上报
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
      options.emitViewportRange(currentPage.value.charRange);
      options.emitRange(range);
    };
    if (rangeRequestTimer !== null) {
      window.clearTimeout(rangeRequestTimer);
      rangeRequestTimer = null;
    }
    if (immediate) {
      run();
    } else {
      rangeRequestTimer = window.setTimeout(run, 140);
    }
  }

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
    options.emitProgress(offset, currentChapterTitle.value || null, seconds);
  }

  function scheduleProgressReport() {
    if (progressTimer !== null) window.clearTimeout(progressTimer);
    progressTimer = window.setTimeout(flushProgressNow, 700);
  }

  function onPageChanged(pageOptions?: { immediateRange?: boolean; keepProjection?: boolean; preserveAnchor?: boolean }) {
    if (!pageOptions?.preserveAnchor) {
      anchorTracker.syncToPage(currentPages.value, currentPageIndex.value);
    }
    hooks.onPageReset?.();
    if (!pageOptions?.keepProjection) {
      scheduleProjectionSync(110);
    }
    dispatchRangeRequest(Boolean(pageOptions?.immediateRange));
    scheduleProgressReport();
  }

  // 8. Resize / 面板联动重排 / 滚轮 / 宽度观察
  let resizeObserver: ResizeObserver | null = null;
  let resizeRafId: number | null = null;
  let resizeTimer: number | null = null;
  let pendingResizeAnchor: { offset: number; imageOrdinal: number | null } | null = null;
  let panelSyncSeq = 0;

  async function syncPanelLayout() {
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
      measureCurrentSection();
    } finally {
      if (seq === panelSyncSeq) {
        isPanelTransitioning.value = false;
      }
    }
  }

  watch(
    () => [docked.value, panelActive.value, panelMode.value] as const,
    ([, active, mode], prev) => {
      if (!prev) return;
      const wasPanelOpen = prev[2] === "panel" && prev[1];
      const isPanelOpen = mode === "panel" && active;
      if (wasPanelOpen !== isPanelOpen) {
        void syncPanelLayout();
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
      anchorTracker.setExplicit(initialOffset.value);
      const secIdx = paginationIndex.findSectionIndexByCharOffset(initialOffset.value);
      currentSectionIndex.value = secIdx;
      void nextTick(() => measureCurrentSection());
    },
    { immediate: true },
  );

  watch(
    () => [
      appearance.value.fontSize,
      appearance.value.lineHeight,
      appearance.value.letterSpacing,
      appearance.value.paragraphGap,
      appearance.value.pageMarginX,
      appearance.value.pageMarginY,
      appearance.value.writingMode,
      appearance.value.columnMode,
      appearance.value.fontFamily,
      appearance.value.rubyMode,
      appearance.value.paragraphIndent,
      appearance.value.textAlign,
      appearance.value.statusBarMode,
      appearance.value.showRunningHeader,
    ],
    () => {
      void nextTick(() => measureCurrentSection());
    },
  );

  // 全注音模式下监听当前分节宽度变化
  let scrollWidthCheckTimer: number | null = null;
  function scheduleScrollWidthCheck(delayMs = 280) {
    if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
    scrollWidthCheckTimer = window.setTimeout(() => {
      scrollWidthCheckTimer = null;
      if (appearance.value.rubyMode !== "all" || hooks.hasActiveSyntaxLens() || isPanelTransitioning.value) return;
      if (slideController.active || projectionSyncTimer !== null) {
        scheduleScrollWidthCheck(180);
        return;
      }
      const canvas = stageCanvasRef.value;
      if (!canvas) return;
      const newScrollWidth = canvas.scrollWidth;
      if (Math.abs(newScrollWidth - lastMeasuredScrollWidth) > 2) {
        if (lastJumpTargetOffset !== null) {
          measureCurrentSection(lastJumpTargetOffset, { imageOnlyOrdinal: null });
        } else {
          measureCurrentSection();
        }
      }
    }, delayMs);
  }

  watch(
    () => {
      if (appearance.value.rubyMode !== "all") return "";
      const [sStart, sEnd] = currentSection.value.charRange;
      return sessionRangeStamp(session.value, sStart, sEnd);
    },
    (stamp) => {
      if (!stamp || appearance.value.rubyMode !== "all" || hooks.hasActiveSyntaxLens() || isPanelTransitioning.value) return;
      if (currentSection.value.id !== lastMeasuredSectionId) return;
      scheduleScrollWidthCheck(280);
    },
  );

  watch(progression, () => {
    syncCanvasImmediate(true);
  });

  onMounted(() => {
    if (stageViewportRef.value) {
      const initialRect = stageViewportRef.value.getBoundingClientRect();
      if (initialRect.width > 0 && initialRect.height > 0) {
        viewportWidth.value = Math.max(240, initialRect.width);
        viewportHeight.value = Math.max(240, initialRect.height);
      }
    }
    if (stageViewportRef.value && typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver((entries) => {
        if (isPanelTransitioning.value || resizeRafId !== null) return;
        const fallbackRect = entries[0]?.contentRect;
        resizeRafId = requestAnimationFrame(() => {
          resizeRafId = null;
          if (isPanelTransitioning.value) return;
          const rect = stageViewportRef.value?.getBoundingClientRect() ?? fallbackRect;
          if (!rect) return;
          const nextW = Math.max(240, rect.width);
          const nextH = Math.max(240, rect.height);
          if (Math.abs(nextW - viewportWidth.value) < 1 && Math.abs(nextH - viewportHeight.value) < 1) {
            return;
          }
          if (pendingResizeAnchor === null) {
            pendingResizeAnchor = {
              offset: anchorTracker.offset,
              imageOrdinal: anchorTracker.imageOrdinal,
            };
          }
          viewportWidth.value = nextW;
          viewportHeight.value = nextH;
          if (resizeTimer !== null) window.clearTimeout(resizeTimer);
          resizeTimer = window.setTimeout(() => {
            resizeTimer = null;
            const pending = pendingResizeAnchor;
            pendingResizeAnchor = null;
            if (pending) {
              measureCurrentSection(pending.offset, { imageOnlyOrdinal: pending.imageOrdinal });
            } else {
              measureCurrentSection();
            }
          }, 120);
        });
      });
      resizeObserver.observe(stageViewportRef.value);
    }
    window.addEventListener("beforeunload", handleBeforeUnload);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    anchorTracker.setExplicit(initialOffset.value);
    void nextTick(() => measureCurrentSection());
  });

  onBeforeUnmount(() => {
    panelSyncSeq += 1;
    slideController.dispose();
    flushProgressNow();
    hooks.onUnmountCleanup?.();
    if (resizeRafId !== null) {
      cancelAnimationFrame(resizeRafId);
      resizeRafId = null;
    }
    resizeObserver?.disconnect();
    if (resizeTimer !== null) window.clearTimeout(resizeTimer);
    if (rangeRequestTimer !== null) window.clearTimeout(rangeRequestTimer);
    if (projectionSyncTimer !== null) window.clearTimeout(projectionSyncTimer);
    if (scrollWidthCheckTimer !== null) window.clearTimeout(scrollWidthCheckTimer);
    window.removeEventListener("beforeunload", handleBeforeUnload);
    document.removeEventListener("visibilitychange", handleVisibilityChange);
  });

  return {
    richAst,
    sections,
    preparedText,
    preparedChars,
    totalChars,
    paginationIndex,
    currentSectionIndex,
    currentPageIndex,
    currentPages,
    currentSection,
    currentPage,
    isCurrentPageImageOnly,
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
    effectiveMarginY,
    innerPageHeight,
    horizontalColWidth,
    effectivePageAnimation,
    slideController,
    syncCanvasImmediate,
    hasPendingProjectionSync,
    flushProjectionSync,
    stageCssVars,
    historyStack,
    historyVersion,
    canReturnHistory,
    lastHistoryLabel,
    canForwardHistory,
    lastForwardHistoryLabel,
    bookDisplayTitle,
    chapterNavPoints,
    chapterTitleForOffset,
    currentChapterTitle,
    prevChapterTarget,
    nextChapterTarget,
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
    measureCurrentSection,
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
    effectiveColumnGap: PAGED_COLUMN_GAP,
  };
}
