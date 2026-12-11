import {
  computed,
  nextTick,
  onMounted,
  ref,
  type ComputedRef,
  type Ref,
} from "vue";
import type { RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import { componentForRange } from "../../../reader/capsuleProjection";
import { extendCrossPageSelection, startCrossPageSelection, type CrossPageSelectionState } from "../../../reader/paged/crossPageSelection";
import { resolveFootnoteTarget, type ResolvedFootnoteTarget } from "../../../reader/paged/footnote";
import type { PageSlice } from "../../../reader/paged/paginator";
import {
  collectSectionUnitLookups,
  projectBlockInlines,
  type PagedCapsulePart,
} from "../../../reader/paged/sectionProjection";
import type { ReaderAppearance } from "../../../reader/reading";
import type { DocumentSession } from "../../../reader/session";
import type { CharRange, GlobalLogicalSentence, L7CorpusIndex } from "../../../reader/syntax/model";
import { resolveL7Focus } from "../../../reader/syntax/model";
import type { HighlightColor, SavedSelection } from "../../../types/reader";
import type { SelectionDraft } from "../../../components/reader/ReaderHost.vue";
import { useReaderBookmarks } from "../useReaderBookmarks";
import type { useReaderLookup } from "../useReaderLookup";
import type { useReaderLookupSession } from "../useReaderLookupSession";
import { blockCharSpan } from "./usePagedSyntaxLens";

export const PAGED_HIGHLIGHT_COLORS: Array<{ id: HighlightColor; label: string; hex: string }> = [
  { id: "yellow", label: "黄色", hex: "#eab308" },
  { id: "green", label: "绿色", hex: "#22c55e" },
  { id: "blue", label: "蓝色", hex: "#3b82f6" },
  { id: "pink", label: "粉色", hex: "#ec4899" },
];

export interface UsePagedSelectionAndHighlightsOptions {
  bookIdRef: ComputedRef<string>;
  textVersionRef: ComputedRef<string>;
  session: ComputedRef<DocumentSession>;
  appearance: ComputedRef<ReaderAppearance>;
  sections: ComputedRef<RichSectionNode[]>;
  currentSectionIndex: Ref<number>;
  currentSection: ComputedRef<RichSectionNode>;
  currentPage: ComputedRef<PageSlice>;
  preparedChars: ComputedRef<string[]>;
  currentChapterTitle: ComputedRef<string>;
  stageViewportRef: Ref<HTMLElement | null>;
  stageCanvasRef: Ref<HTMLElement | null>;
  sheetElement: Ref<HTMLElement | null>;
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelContentKey: Ref<string>;
  preserveNextScroll?: () => void;
  diagramOpen: Ref<boolean>;
  lookup: ReturnType<typeof useReaderLookup>;
  cancelCloseLookup: () => void;
  clearSessionPlacement: () => void;
  updateFloatingPlacements: ReturnType<typeof useReaderLookupSession>["updateFloatingPlacements"];
  anchorDockedConnectionEl: (beforeTop: number | null, sheetEl: HTMLElement | null) => Promise<void>;
  pinnedGrammarKey: Ref<string | null>;
  hoveredSyntaxRanges: Ref<CharRange[] | null>;
  activeSyntaxSentence: Ref<GlobalLogicalSentence | null>;
  activeSyntaxRange: Ref<CharRange | null>;
  activeBunsetsuKey: Ref<string | null>;
  syncL7ForCurrentPage: () => L7CorpusIndex;
  clearSyntaxFocusState: () => void;
  openSearchExpanded: (initial?: string, offset?: number) => { start: number; end: number } | null;
  pageNumberForOffset: (offset: number) => number;
  jumpToCharOffset: (offset: number, recordHistory?: boolean, label?: string) => void;
  followFocusAnchor: (range: readonly [number, number]) => boolean;
  recordInteraction: () => void;
  emitUpdateAppearance: (next: ReaderAppearance) => void;
  emitSaveSelection: (selection: SelectionDraft) => void;
  emitUpdateSelection: (selection: SavedSelection, note: string) => void;
}

/**
 * 分页阅读器的跨页/单页划词、高亮笔记、书签、脚注弹窗、图片灯箱与点击查词联动。
 */
export function usePagedSelectionAndHighlights(options: UsePagedSelectionAndHighlightsOptions) {
  const {
    bookIdRef,
    textVersionRef,
    session,
    appearance,
    sections,
    currentSectionIndex,
    currentSection,
    currentPage,
    preparedChars,
    currentChapterTitle,
    stageViewportRef,
    stageCanvasRef,
    sheetElement,
    docked,
    panelActive,
    panelContentKey,
    diagramOpen,
    lookup,
    pinnedGrammarKey,
    hoveredSyntaxRanges,
    activeSyntaxSentence,
    activeSyntaxRange,
    activeBunsetsuKey,
  } = options;

  const {
    bookmarks,
    loadBookmarks,
    removeBookmark,
    findBookmarkInRange,
    toggleBookmarkForRange,
  } = useReaderBookmarks(bookIdRef, textVersionRef);

  const currentPageBookmarked = computed(() =>
    Boolean(findBookmarkInRange(currentPage.value.charRange)),
  );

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
  const mergeRange = ref<[number, number] | null>(null);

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

  function closeLookupSession() {
    options.clearSessionPlacement();
    lookup.clearLookup();
    panelActive.value = false;
    if (!diagramOpen.value) {
      options.clearSyntaxFocusState();
    }
  }

  function anchorDockedConnection(beforeTop: number | null) {
    return options.anchorDockedConnectionEl(beforeTop, sheetElement.value);
  }

  function refreshConnectionPlacement() {
    if (docked.value) return;
    const anchor = lookup.activeState.value?.anchorRect;
    if (anchor) options.updateFloatingPlacements(anchor);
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
    partOptions: { preserveScroll?: boolean; preserveSyntaxFocus?: boolean } = {},
  ) {
    options.recordInteraction();
    if (crossPageSelection.value) {
      crossPageSelection.value = extendCrossPageSelection(
        crossPageSelection.value,
        part.range[0],
        part.range[1],
      );
      return;
    }
    if (!part.hit) return;
    options.cancelCloseLookup();
    pendingSelection.value = null;
    if (!partOptions.preserveSyntaxFocus) {
      pinnedGrammarKey.value = null;
    }
    window.getSelection?.()?.removeAllRanges();
    const rect = element?.getBoundingClientRect() ?? lookup.activeState.value?.anchorRect ?? null;
    const hit = part.hit;

    const beforeConnTop = partOptions.preserveScroll && docked.value
      ? document.getElementById("paged-morphology-connection")?.getBoundingClientRect().top ?? null
      : null;
    if (partOptions.preserveScroll) options.preserveNextScroll?.();

    const child = !part.detail && hit.target.decision !== "selection"
      ? componentForRange(hit.children, part.range)
      : null;

    options.followFocusAnchor(part.range);
    panelActive.value = true;
    panelContentKey.value = `${hit.key}:${part.range[0]}:${part.range[1]}`;
    if (!docked.value && rect) {
      options.updateFloatingPlacements(rect);
    }

    const corpus = options.syncL7ForCurrentPage();
    const focus = resolveL7Focus(corpus, part.range);
    activeSyntaxSentence.value = focus?.logicalSentence ?? null;
    activeSyntaxRange.value = part.range;
    activeBunsetsuKey.value = focus?.bunsetsu?.globalKey ?? null;

    await lookup.queryTarget({
      sessionId: session.value.session_id,
      textVersion: session.value.text_version,
      generation: session.value.generation,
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

    if (partOptions.preserveScroll) void anchorDockedConnection(beforeConnTop);

    if (!docked.value && rect) {
      await nextTick();
      options.updateFloatingPlacements(rect);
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
      return collectSegments(projectBlockInlines(block.inlines, lookups, block.id, mergeRange.value, appearance.value.rubyMode));
    }
    if (block.kind === "figure" && block.caption) {
      return collectSegments(projectBlockInlines(block.caption.inlines, lookups, `${block.id}:cap`, mergeRange.value, appearance.value.rubyMode));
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
    const lookups = collectSectionUnitLookups(session.value, absRange);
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
    if (part && (source || docked.value)) void openLookupForPart(part, source, { preserveScroll: true });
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
    options.emitSaveSelection({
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
    options.emitUpdateSelection(editingHighlight.value.selection, editingHighlight.value.noteDraft);
    editingHighlight.value = null;
  }

  function savePendingHighlight(color: HighlightColor) {
    if (!pendingSelection.value) return;
    const { start, end, surface } = pendingSelection.value;
    if (appearance.value.lastHighlightColor !== color) {
      options.emitUpdateAppearance({ ...appearance.value, lastHighlightColor: color });
    }
    options.emitSaveSelection({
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
    const color: HighlightColor = appearance.value.lastHighlightColor || "yellow";
    const createdAt = new Date().toISOString();
    options.emitSaveSelection({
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
    const hit = options.openSearchExpanded(surface, start);
    if (hit) options.jumpToCharOffset(hit.start, true, currentChapterTitle.value);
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
      color: appearance.value.lastHighlightColor || "yellow",
      anchorRect: null,
    };
  }

  function cancelCrossPageSelection() {
    crossPageSelection.value = null;
  }

  function lookupPendingSelection() {
    if (!pendingSelection.value) return;
    const { start, end, surface } = pendingSelection.value;
    const unit = session.value.plan.units.find(
      (u) => u.anchor.char_range[0] <= start && start < u.anchor.char_range[1],
    );
    const vpRect = stageViewportRef.value?.getBoundingClientRect() ?? new DOMRect(120, 120, 40, 24);
    pinnedGrammarKey.value = null;
    options.followFocusAnchor([start, end]);
    panelActive.value = true;
    panelContentKey.value = `sel:${start}:${end}`;
    if (!docked.value) {
      options.updateFloatingPlacements(vpRect);
    }
    void lookup.querySelection({
      surface,
      range: [start, end],
      unitId: unit?.id ?? "",
      anchorRect: vpRect,
      routingPolicy: session.value.plan.routing.requested,
    });
  }

  function handleOpenFootnote(payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }) {
    options.recordInteraction();
    const resolved = resolveFootnoteTarget(
      sections.value,
      currentSectionIndex.value,
      payload.targetSectionId,
      payload.targetAnchorId,
      options.pageNumberForOffset,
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
      options.pageNumberForOffset,
    );
    if (!resolved) return;
    footnoteModal.value.show = false;
    options.jumpToCharOffset(resolved.targetCharOffset, true, currentChapterTitle.value);
  }

  async function toggleCurrentBookmark() {
    const [start, end] = currentPage.value.charRange;
    const excerpt = preparedChars.value.slice(start, Math.min(end, start + 60)).join("");
    await toggleBookmarkForRange(currentPage.value.charRange, {
      sectionId: currentSection.value.id,
      chapterTitle: currentChapterTitle.value,
      excerpt,
    });
  }

  function resetOverlaysOnPageChange() {
    footnoteModal.value.show = false;
    editingHighlight.value = null;
    pendingSelection.value = null;
  }

  onMounted(() => {
    void loadBookmarks();
  });

  return {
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
    resetOverlaysOnPageChange,
  };
}
