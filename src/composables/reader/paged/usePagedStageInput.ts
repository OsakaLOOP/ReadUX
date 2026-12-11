import { onBeforeUnmount, onMounted, ref, type ComputedRef, type Ref } from "vue";
import { useTouchBrush } from "../../../composables/useTouchBrush";
import type { BookTurnDirection } from "../../../reader/markPlayback";
import { mapPhysicalDirectionToPageDelta, pageTranslateX } from "../../../reader/paged/axis";
import type { CrossPageSelectionState } from "../../../reader/paged/crossPageSelection";
import { extendCrossPageSelection, startCrossPageSelection } from "../../../reader/paged/crossPageSelection";
import { classifyPointerMove, classifyTap, WheelTurnController, type GestureConfig } from "../../../reader/paged/gestures";
import type { PageSlice } from "../../../reader/paged/paginator";
import type { PagedCapsulePart } from "../../../reader/paged/sectionProjection";
import type { PagedSlideController } from "../../../reader/paged/slideScheduler";
import type { ReaderAppearance } from "../../../reader/reading";
import { constrainMergeRange, selectionExcludedRanges } from "../../../reader/mergeLookup";
import type { DocumentSession } from "../../../reader/session";
import type { CharRange, GlobalLogicalSentence } from "../../../reader/syntax/model";
import type { HighlightColor } from "../../../types/reader";
import type { useReaderLookup } from "../useReaderLookup";
import type { useReaderLookupSession } from "../useReaderLookupSession";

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

export interface UsePagedStageInputOptions {
  session: ComputedRef<DocumentSession>;
  appearance: ComputedRef<ReaderAppearance>;
  preparedChars: ComputedRef<string[]>;
  totalChars: ComputedRef<number>;
  stageViewportRef: Ref<HTMLElement | null>;
  viewportWidth: Ref<number>;
  viewportHeight: Ref<number>;
  innerPageWidth: ComputedRef<number>;
  progression: ComputedRef<"ltr" | "rtl">;
  currentPages: Ref<PageSlice[]>;
  currentPageIndex: Ref<number>;
  currentPage: ComputedRef<PageSlice>;
  chromeOverlayMode: ComputedRef<boolean>;
  chromeVisible: Ref<boolean>;
  bottomChrome: {
    showNow: () => void;
    toggleChrome: () => void;
  };
  fullscreen: {
    isFullscreen: Ref<boolean>;
    toggleFullscreen: () => Promise<void>;
    setFullscreen: (next: boolean) => Promise<void>;
  };
  search: {
    viewMode: Ref<string>;
    openExpanded: (initial?: string, offset?: number) => { start: number; end: number } | null;
    closeSearch: () => void;
  };
  modals: {
    navOpen: Ref<boolean>;
    navRequestedTab: Ref<"toc" | "bookmarks" | "notes">;
    bookInfoOpen: Ref<boolean>;
    pageJumpOpen: Ref<boolean>;
    appearanceOpen: Ref<boolean>;
    showRubyMenu: Ref<boolean>;
    showSyntaxMenu: Ref<boolean>;
    lightbox: Ref<{ show: boolean; src: string; alt: string }>;
    footnoteModal: Ref<{ show: boolean }>;
  };
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelContentKey: Ref<string>;
  diagramOpen: Ref<boolean>;
  activeSyntaxSentence: Ref<GlobalLogicalSentence | null>;
  activeSyntaxRange: Ref<CharRange | null>;
  pinnedGrammarKey: Ref<string | null>;
  lookup: ReturnType<typeof useReaderLookup>;
  updateFloatingPlacements: ReturnType<typeof useReaderLookupSession>["updateFloatingPlacements"];
  pendingSelection: Ref<{
    start: number;
    end: number;
    surface: string;
    color: HighlightColor;
    anchorRect?: { left: number; top: number; right: number; bottom: number } | null;
  } | null>;
  crossPageSelection: Ref<CrossPageSelectionState | null>;
  editingHighlight: Ref<unknown | null>;
  mergeRange: Ref<[number, number] | null>;
  slideController: PagedSlideController;
  effectivePageAnimation: () => "slide" | "fade" | "none";
  hasPendingProjectionSync: () => boolean;
  flushProjectionSync: () => void;
  syncCanvasImmediate: (resetCadence?: boolean) => void;
  resolveLogoTurnDirection: (delta: -1 | 1) => BookTurnDirection;
  emitLogoPageTurn: (delta: -1 | 1, turnOptions?: { repeat?: boolean }) => void;
  turnPage: (delta: -1 | 1, turnOptions?: { skipLogoPulse?: boolean; repeat?: boolean; immediate?: boolean }) => void;
  jumpToCharOffset: (offset: number, recordHistory?: boolean, label?: string) => void;
  followFocusAnchor: (range: readonly [number, number]) => boolean;
  goAdjacentChapter: (direction: -1 | 1) => void;
  returnHistory: () => void;
  forwardHistory: () => void;
  onPageChanged: (pageOptions?: { immediateRange?: boolean; keepProjection?: boolean }) => void;
  finishCrossPageSelection: () => void;
  openLookupForPart: (part: PagedCapsulePart, element: HTMLElement | null) => Promise<void>;
  closeLookupSession: () => void;
  clearSyntaxFocusState: () => void;
  toggleCurrentBookmark: () => Promise<void>;
  recordInteraction: () => void;
  emitPageTurnScrub: (direction: BookTurnDirection, progress: number) => void;
  emitPageTurnSettle: (direction: BookTurnDirection, complete: boolean, durationMs?: number) => void;
}

/**
 * 分页阅读器指针拖拽/5px合并查词、触控滑动、滚轮翻页、快捷键与文档外点击收起控制。
 */
export function usePagedStageInput(options: UsePagedStageInputOptions) {
  const {
    session,
    appearance,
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
    modals,
    docked,
    panelActive,
    panelContentKey,
    diagramOpen,
    activeSyntaxSentence,
    activeSyntaxRange,
    pinnedGrammarKey,
    lookup,
    pendingSelection,
    crossPageSelection,
    editingHighlight,
    mergeRange,
    slideController,
  } = options;

  const swipeDragOffsetPx = ref(0);
  const isSwiping = ref(false);

  let mergeDraft: MergeDraft | null = null;
  let suppressNextTap = false;
  let shiftSelectActive = false;

  const touchBrush = useTouchBrush("[data-touch-brush]", (element, key) => {
    const partStart = Number(element.dataset.charStart);
    const partEnd = Number(element.dataset.charEnd);
    if (!Number.isFinite(partStart) || !Number.isFinite(partEnd)) return;
    const targetUnit = session.value.plan.units.find(
      (u) => u.anchor.char_range[0] <= partStart && partStart < u.anchor.char_range[1],
    );
    if (!targetUnit) return;
    const update = session.value.units[targetUnit.id];
    if (!update || update.stage !== "complete" || !update.document) return;
    const lookupData = update.lookup as { outer_targets?: Array<{ id: string; char_range: [number, number]; surface: string; morpheme_ids: string[]; lexical_core_ids: string[]; source_formation_ids: string[]; lookup_forms: Array<{ kind: string; form: string; reading: string | null }>; reading_evidence: string[]; decision: string; reason: string }> } | undefined;
    const ctx = targetUnit.context_range[0];
    const target = lookupData?.outer_targets?.find(
      (t) => t.char_range[0] + ctx <= partStart && t.char_range[1] + ctx >= partEnd,
    );
    if (!target) return;
    void options.openLookupForPart(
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

  function preventCapsuleTextSelection(event: Event) {
    if (shiftSelectActive) return;
    const target = event.target instanceof Element ? event.target : event.target instanceof Node ? event.target.parentElement : null;
    if (target?.closest(".reader-capsule")) event.preventDefault();
  }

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
      tapZoneTurnPage: appearance.value.tapZoneTurnPage,
      wheelTurnPage: appearance.value.wheelTurnPage,
      immersiveChrome: chromeOverlayMode.value,
    };
  }

  function onStagePointerDown(event: PointerEvent) {
    options.recordInteraction();
    if (options.hasPendingProjectionSync()) {
      options.flushProjectionSync();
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

    if (crossPageSelection.value && !event.shiftKey) {
      return;
    }

    if (event.pointerType === "mouse" && event.button === 0 && partEl) {
      const s = Number(partEl.dataset.charStart);
      const e = Number(partEl.dataset.charEnd);
      const blockEl = partEl.closest<HTMLElement>("[data-block-id][data-char-start][data-char-end]");
      const bStart = blockEl ? Number(blockEl.dataset.charStart) : s;
      const bEnd = blockEl ? Number(blockEl.dataset.charEnd) : e;
      const unit = session.value.plan.units.find(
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
        options.syncCanvasImmediate(true);
        const dir: BookTurnDirection = dx < 0 ? "rtl" : "ltr";
        const progress = Math.min(0.95, Math.abs(dx) / Math.max(180, innerPageWidth.value * 0.45));
        if (appearance.value.pageAnimation !== "none" && appearance.value.theme !== "eink") {
          options.emitPageTurnScrub(dir, progress);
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
            options.turnPage(delta);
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
    const unitUpdate = mergeDraft.unitId ? session.value.units[mergeDraft.unitId] : undefined;
    const unitPlan = mergeDraft.unitId ? session.value.plan.units.find((u) => u.id === mergeDraft!.unitId) : undefined;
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
      options.emitPageTurnSettle(dir, false, 140);
    }
    isSwiping.value = false;
    swipeDragOffsetPx.value = 0;
    options.syncCanvasImmediate(true);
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
          options.finishCrossPageSelection();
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
              color: appearance.value.lastHighlightColor || "yellow",
              anchorRect,
            };
          } else {
            pendingSelection.value = {
              start: finalRange[0],
              end: finalRange[1],
              surface,
              color: appearance.value.lastHighlightColor || "yellow",
              anchorRect,
            };
            pinnedGrammarKey.value = null;
            options.followFocusAnchor(finalRange);
            panelActive.value = true;
            panelContentKey.value = `merge:${finalRange[0]}:${finalRange[1]}`;
            if (!docked.value) {
              options.updateFloatingPlacements(rect);
            }
            void lookup.querySelection({
              surface,
              range: finalRange,
              unitId: draft.unitId,
              anchorRect: rect,
              routingPolicy: session.value.plan.routing.requested,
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
            color: appearance.value.lastHighlightColor || "yellow",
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
      if (wasSwiping && appearance.value.pageAnimation !== "none" && appearance.value.theme !== "eink") {
        options.emitPageTurnSettle(options.resolveLogoTurnDirection(moveDecision.delta), true, 140);
        options.turnPage(moveDecision.delta, { skipLogoPulse: true });
      } else {
        options.turnPage(moveDecision.delta);
      }
      return;
    }
    if (wasSwiping) {
      options.emitPageTurnSettle(dx < 0 ? "rtl" : "ltr", false, 140);
      slideController.turnTo(pageTranslateX(currentPage.value.offsetPx, progression.value), {
        animation: options.effectivePageAnimation(),
      });
      return;
    }
    if (moveDecision.kind === "drag-merge" || moveDecision.kind === "shift-select") {
      return;
    }

    const vpRect = stageViewportRef.value?.getBoundingClientRect();
    const hasDismissibleOverlay = Boolean(
      pendingSelection.value
      || modals.pageJumpOpen.value
      || modals.footnoteModal.value.show
      || diagramOpen.value
      || activeSyntaxSentence.value
      || activeSyntaxRange.value
      || lookup.activeState.value
      || panelActive.value,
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
      options.turnPage(tap.delta);
    } else if (tap.kind === "toggle-chrome") {
      bottomChrome.toggleChrome();
    } else if (tap.kind === "none") {
      pendingSelection.value = null;
      modals.pageJumpOpen.value = false;
      modals.footnoteModal.value.show = false;
      if (diagramOpen.value) diagramOpen.value = false;
      options.closeLookupSession();
      options.clearSyntaxFocusState();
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
      options.turnPage(delta);
    }
  }

  function onKeydown(event: KeyboardEvent) {
    options.recordInteraction();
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
      modals.pageJumpOpen.value = true;
      return;
    }

    if (event.key === "Escape") {
      if (modals.lightbox.value.show) { modals.lightbox.value.show = false; return; }
      if (modals.pageJumpOpen.value) { modals.pageJumpOpen.value = false; return; }
      if (modals.footnoteModal.value.show) { modals.footnoteModal.value.show = false; return; }
      if (editingHighlight.value) { editingHighlight.value = null; return; }
      if (crossPageSelection.value) { crossPageSelection.value = null; return; }
      if (pendingSelection.value) { pendingSelection.value = null; return; }
      if (search.viewMode.value !== "closed") { search.closeSearch(); return; }
      if (diagramOpen.value) { diagramOpen.value = false; return; }
      if (lookup.activeState.value || panelActive.value) { options.closeLookupSession(); return; }
      if (modals.bookInfoOpen.value) { modals.bookInfoOpen.value = false; return; }
      if (modals.appearanceOpen.value) { modals.appearanceOpen.value = false; return; }
      if (modals.showRubyMenu.value) { modals.showRubyMenu.value = false; return; }
      if (modals.showSyntaxMenu.value) { modals.showSyntaxMenu.value = false; return; }
      if (modals.navOpen.value) { modals.navOpen.value = false; return; }
      if (fullscreen.isFullscreen.value) { void fullscreen.setFullscreen(false); return; }
      return;
    }

    if (isInput) return;

    if (event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      options.returnHistory();
      return;
    }
    if (event.altKey && event.key === "ArrowRight") {
      event.preventDefault();
      options.forwardHistory();
      return;
    }

    const isRtl = progression.value === "rtl";
    if (event.key === "ArrowRight") {
      event.preventDefault();
      options.turnPage(isRtl ? -1 : 1, { repeat: event.repeat });
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      options.turnPage(isRtl ? 1 : -1, { repeat: event.repeat });
    } else if (event.key === "PageDown" || (event.key === " " && !event.shiftKey)) {
      event.preventDefault();
      options.turnPage(1, { repeat: event.repeat });
    } else if (event.key === "PageUp" || (event.key === " " && event.shiftKey)) {
      event.preventDefault();
      options.turnPage(-1, { repeat: event.repeat });
    } else if (event.key === "[") {
      event.preventDefault();
      options.goAdjacentChapter(-1);
    } else if (event.key === "]") {
      event.preventDefault();
      options.goAdjacentChapter(1);
    } else if (event.key === "Home") {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) options.jumpToCharOffset(0);
      else if (currentPageIndex.value > 0) {
        currentPageIndex.value = 0;
        options.syncCanvasImmediate(true);
        options.flushProjectionSync();
        options.emitLogoPageTurn(-1);
        options.onPageChanged({ immediateRange: true, keepProjection: true });
      }
    } else if (event.key === "End") {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) options.jumpToCharOffset(Math.max(0, totalChars.value - 1));
      else {
        const last = Math.max(0, currentPages.value.length - 1);
        if (currentPageIndex.value !== last) {
          currentPageIndex.value = last;
          options.syncCanvasImmediate(true);
          options.flushProjectionSync();
          options.emitLogoPageTurn(1);
          options.onPageChanged({ immediateRange: true, keepProjection: true });
        }
      }
    } else if (event.key.toLowerCase() === "b") {
      event.preventDefault();
      void options.toggleCurrentBookmark();
    } else if (event.key.toLowerCase() === "t") {
      event.preventDefault();
      modals.navRequestedTab.value = "toc";
      modals.navOpen.value = !modals.navOpen.value;
    } else if (event.key.toLowerCase() === "m") {
      event.preventDefault();
      bottomChrome.toggleChrome();
    } else if (event.key.toLowerCase() === "i") {
      event.preventDefault();
      modals.bookInfoOpen.value = !modals.bookInfoOpen.value;
    }
  }

  function handleDocumentPointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    if (!lookup.activeState.value && !panelActive.value && !pendingSelection.value && !editingHighlight.value) {
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    if (!target) return;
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
    options.closeLookupSession();
  }

  onMounted(() => {
    window.addEventListener("keydown", onKeydown);
    document.addEventListener("pointerdown", handleDocumentPointerDown);
  });

  onBeforeUnmount(() => {
    clearEdgeAutoTurn();
    window.removeEventListener("keydown", onKeydown);
    document.removeEventListener("pointerdown", handleDocumentPointerDown);
  });

  return {
    swipeDragOffsetPx,
    isSwiping,
    preventCapsuleTextSelection,
    onStagePointerDown,
    onStagePointerMove,
    onStagePointerCancel,
    onStagePointerUp,
    onStageWheel,
  };
}
