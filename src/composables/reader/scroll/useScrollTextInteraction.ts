// 连续阅读器文本交互、5px 划词合并、自由选区捕获与触控/鼠标查词触发。

import { computed, nextTick, ref, shallowRef, type ComputedRef, type Ref } from "vue";
import { useTouchBrush } from "../../useTouchBrush";
import type { RectSnapshot } from "../../../explanation/geometry";
import { snapshotRect } from "../../../explanation/geometry";
import type { ReaderDocument, ReaderTextBlock } from "../../../reader/document";
import type { ReaderMorphologyDetail } from "../../../reader/lookupPresentation";
import { constrainMergeRange, selectionExcludedRanges } from "../../../reader/mergeLookup";
import type { CharRange, GlobalLogicalSentence, L7CorpusIndex, L7FocusContext, ParagraphL7Slice } from "../../../reader/syntax/model";
import { resolveL7Focus, resolveSentenceHoverPreviewRange } from "../../../reader/syntax/model";
import type { ReaderRow, ReaderTextRow } from "../../../reader/rows";
import { builtinParticleForHit } from "./useScrollTargetSync";
import type {
  LookupTarget,
  MergeDrag,
  SelectionDraft,
  TargetHit,
  TextPart,
  UnitLookup,
} from "./types";

export function useScrollTextInteraction(params: {
  scrollElement: Ref<HTMLElement | null>;
  rows: ComputedRef<ReaderRow[]>;
  readerDocument: ComputedRef<ReaderDocument>;
  preparedCharacters: ComputedRef<string[]>;
  visibleCapsules: ComputedRef<Map<string, { parts: TextPart[] }[]>>;
  visibleParts: ComputedRef<Map<string, TextPart>>;
  visibleSyntaxSlices: ComputedRef<Map<string, ParagraphL7Slice>>;
  syntaxCorpus: Ref<L7CorpusIndex | null>;
  syntaxEnabled: ComputedRef<boolean>;
  activeSyntaxFocus: ComputedRef<L7FocusContext | null>;
  activeDiagramSentence: ComputedRef<GlobalLogicalSentence | null>;
  syntaxFocusRange: Ref<CharRange | null>;
  activePartRange: Ref<[number, number] | null>;
  mergedHit: Ref<TargetHit | null>;
  activeDetail: Ref<ReaderMorphologyDetail | null>;
  activeHit: Ref<TargetHit | null>;
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelContentKey: Ref<string>;
  unitLookups: () => UnitLookup[];
  lookupIsCurrent: (lookup: UnitLookup) => boolean;
  hitsForBlock: (block: ReaderTextBlock, lookups?: UnitLookup[]) => TargetHit[];
  partsFor: (row: ReaderTextRow, lookups: UnitLookup[]) => TextPart[];
  rowAnalysisState: (row: ReaderTextRow) => { kind: "ready" | "analyzing" | "failed" };
  requestVisibleUnits: (immediate?: boolean, overrideRange?: [number, number]) => void;
  openLookup: (
    hit: TargetHit,
    source: HTMLElement | null,
    range: [number, number],
    detail: ReaderMorphologyDetail | null,
    options?: { preserveSyntaxFocus?: boolean; preserveScroll?: boolean; detailRole?: "stem" | "grammar" },
  ) => void;
  scheduleLookup: (hit: TargetHit, event: MouseEvent, detail: ReaderMorphologyDetail | null, row?: ReaderTextRow) => void;
  closeLookup: (options?: { preserveDiagram?: boolean; preserveSyntaxFocus?: boolean }) => void;
  queryTarget: (hit: TargetHit) => Promise<void>;
  positionLookupAt: (rect: RectSnapshot) => void;
  clearActiveForSyntaxOnly: (range: CharRange) => void;
  scrollGrammarPanelIntoView: () => void;
  onEmitSaveSelection: (selection: SelectionDraft) => void;
  onSearchSelection: (selection: SelectionDraft, anchorRect: DOMRect | null) => Promise<void>;
  setActiveCapsule: (el: HTMLElement | null) => void;
  clearHoverTimer: () => void;
  clearComponentForSelection: () => void;
  setPendingLookupRequest: (req: { charOffset: number; rowKey: string } | null) => void;
}) {
  const pendingSelection = ref<SelectionDraft | null>(null);
  const mergeDrag = shallowRef<MergeDrag | null>(null);
  let suppressPartClick = false;
  let lastParagraphTap: { blockId: string; part: TextPart; range: CharRange; time: number } | null = null;
  let lastDoubleClickAt = 0;

  const touchBrush = useTouchBrush("[data-touch-brush]", (element, key) => {
    const part = params.visibleParts.value.get(key);
    if (part?.hit && (part.hit.target.decision !== "grammar" || builtinParticleForHit(part.hit))) {
      params.openLookup(part.hit, element, part.range, part.detail);
    }
  });

  const mergeRange = computed<[number, number] | null>(() => {
    const drag = mergeDrag.value;
    if (!drag?.moved) return null;
    const excluded = selectionExcludedRanges(drag.unit.unit.document!, drag.unit.contextOffset);
    if (drag.free) {
      return constrainMergeRange(
        params.preparedCharacters.value,
        [Math.min(drag.anchor, drag.focus), Math.max(drag.anchor, drag.focus)],
        drag.anchor,
        excluded,
      );
    }
    return constrainMergeRange(
      params.preparedCharacters.value,
      [Math.min(drag.start.range[0], drag.end.range[0]), Math.max(drag.start.range[1], drag.end.range[1])],
      drag.start.range[0],
      excluded,
    );
  });

  const highlightedRange = computed(() => mergeRange.value ?? params.mergedHit.value?.range ?? null);

  function capsuleRange(part: TextPart): [number, number] {
    return (
      part.hit?.unit.capsules.find((capsule) => capsule.key === part.capsuleKey)?.range
      ?? part.hit?.range
      ?? part.range
    );
  }

  function selectionOffset(node: Node, offset: number): number | null {
    const element = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement;
    if (element?.closest("rt, rp")) return null;
    const part = element?.closest<HTMLElement>("[data-char-start]");
    if (!part || !params.scrollElement.value?.contains(part)) return null;
    const start = Number(part.dataset.charStart);
    if (!Number.isFinite(start)) return null;
    const prefix = document.createRange();
    prefix.selectNodeContents(part);
    prefix.setEnd(node, offset);
    const content = prefix.cloneContents();
    content.querySelectorAll("rt, rp").forEach((reading) => reading.remove());
    return start + Array.from(content.textContent ?? "").length;
  }

  function pointerTextOffset(event: { clientX: number; clientY: number }): number | null {
    const caret = (
      document as Document & { caretRangeFromPoint(x: number, y: number): Range | null }
    ).caretRangeFromPoint(event.clientX, event.clientY);
    return caret ? selectionOffset(caret.startContainer, caret.startOffset) : null;
  }

  function startMerge(part: TextPart, block: ReaderTextBlock, event: PointerEvent) {
    suppressPartClick = false;
    if (event.button !== 0 || !event.isPrimary || event.pointerType === "touch") return;
    if (params.mergedHit.value && part.hit?.key === params.mergedHit.value.key && !event.shiftKey) return;
    const unit =
      part.hit?.unit
      ?? (event.shiftKey
        ? params.unitLookups().find((lookup) => lookup.range[0] <= part.range[0] && part.range[0] < lookup.range[1])
        : undefined);
    if (!unit || !params.lookupIsCurrent(unit)) return;
    const anchor = event.shiftKey ? pointerTextOffset(event) : part.range[0];
    if (anchor === null) return;
    const excluded = selectionExcludedRanges(unit.unit.document!, unit.contextOffset);
    if (
      !constrainMergeRange(
        params.preparedCharacters.value,
        part.range,
        Math.min(anchor, part.range[1] - 1),
        excluded,
      )
    ) {
      return;
    }
    event.preventDefault();
    const source = event.currentTarget as HTMLElement;
    mergeDrag.value = {
      pointerId: event.pointerId,
      source,
      block,
      start: part,
      end: part,
      x: event.clientX,
      y: event.clientY,
      moved: false,
      unit,
      free: event.shiftKey,
      anchor,
      focus: anchor,
    };
  }

  function moveMerge(event: PointerEvent) {
    const drag = mergeDrag.value;
    if (!drag || event.pointerId !== drag.pointerId) return;
    if (!drag.moved && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
    event.preventDefault();
    const element = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-part-key]");
    const part = element ? params.visibleParts.value.get(element.dataset.partKey!) : undefined;
    if (!part || element?.closest<HTMLElement>("[data-block-id]")?.dataset.blockId !== drag.block.id) return;
    const focus = drag.free ? pointerTextOffset(event) : part.range[1];
    if (focus === null) return;
    if (!drag.moved) {
      params.closeLookup();
      clearPendingSelection();
      params.scrollElement.value?.setPointerCapture(event.pointerId);
    }
    if (!drag.moved || part.key !== drag.end.key || focus !== drag.focus) {
      mergeDrag.value = { ...drag, end: part, focus, moved: true };
    }
  }

  function cancelMerge() {
    const drag = mergeDrag.value;
    if (drag?.moved) suppressPartClick = true;
    mergeDrag.value = null;
    if (drag && params.scrollElement.value?.hasPointerCapture(drag.pointerId)) {
      params.scrollElement.value.releasePointerCapture(drag.pointerId);
    }
  }

  function finishMerge(event: PointerEvent) {
    moveMerge(event);
    const drag = mergeDrag.value;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const range = mergeRange.value;
    cancelMerge();
    if (!range) return;
    suppressPartClick = true;
    event.preventDefault();
    if (!params.lookupIsCurrent(drag.unit)) return;
    const source =
      document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-part-key]")
      ?? drag.source;
    params.setActiveCapsule(source.closest<HTMLElement>(".reader-capsule") ?? source);
    params.positionLookupAt(snapshotRect(source.getBoundingClientRect()));
    const target: LookupTarget = {
      id: `selection:${range[0]}:${range[1]}`,
      parent_outer_id: null,
      char_range: [0, range[1] - range[0]],
      reason: "selection",
      surface: params.preparedCharacters.value.slice(...range).join(""),
      decision: "selection",
      morpheme_ids: [],
      lexical_core_ids: [],
      source_formation_ids: [],
      lookup_forms: [],
      reading_evidence: [],
    };
    params.clearComponentForSelection();
    const hit: TargetHit = {
      key: `${drag.unit.unit.unit_id}:${target.id}`,
      unit: drag.unit,
      target,
      range,
      children: [],
    };
    params.mergedHit.value = hit;
    void params.queryTarget(hit);
    void nextTick().then(() => {
      const element = params.scrollElement.value?.querySelector<HTMLElement>(`[data-lookup-key="${hit.key}"]`);
      if (params.mergedHit.value?.key === hit.key && element) {
        params.setActiveCapsule(element.closest<HTMLElement>(".reader-capsule") ?? element);
      }
    });
  }

  function isRangeInsideActiveSentence(range: CharRange, row: ReaderTextRow): boolean {
    const activeSentence = params.activeDiagramSentence.value ?? params.activeSyntaxFocus.value?.logicalSentence ?? null;
    const slice = params.visibleSyntaxSlices.value.get(row.key);
    if (!activeSentence || !slice) return false;
    return Boolean(
      resolveSentenceHoverPreviewRange({
        activeSentence,
        slice,
        partRange: range,
      }),
    );
  }

  function clickPart(part: TextPart, event: MouseEvent, row?: ReaderTextRow) {
    if (touchBrush.consumeClick()) return;
    if (suppressPartClick) {
      suppressPartClick = false;
      return;
    }
    if (row) {
      if (event.button === 0 && event.detail >= 2) {
        handleParagraphDoubleClick(row, event);
        return;
      }
      lastParagraphTap = { blockId: row.paragraph.id, part, range: part.range, time: performance.now() };
    }
    if (part.hit && (part.hit.target.decision !== "grammar" || builtinParticleForHit(part.hit))) {
      event.stopPropagation();
      params.openLookup(part.hit, event.currentTarget as HTMLElement, part.range, part.detail);
    } else if (part.hit && part.detail) {
      if (params.syntaxEnabled.value && params.syntaxCorpus.value) {
        event.stopPropagation();
        params.syntaxFocusRange.value = part.range;
        params.activePartRange.value = part.range;
      }
      params.scheduleLookup(part.hit, event, part.detail);
    } else if ((params.docked.value || params.syntaxEnabled.value) && params.syntaxCorpus.value) {
      const focus = resolveL7Focus(params.syntaxCorpus.value, part.range);
      if (focus) {
        event.stopPropagation();
        params.syntaxFocusRange.value = part.range;
        params.clearActiveForSyntaxOnly(part.range);
        if (params.docked.value) {
          params.panelActive.value = true;
          params.panelContentKey.value = `syntax:${part.range[0]}:${part.range[1]}`;
        }
      }
    }
  }

  function handleParagraphMouseDown(row: ReaderTextRow, event: MouseEvent) {
    if (event.button !== 0) return;
    if (event.detail === 1 && event.target instanceof Element) {
      const hitEl = event.target.closest<HTMLElement>("[data-char-start][data-char-end]");
      const part = hitEl?.dataset.partKey ? params.visibleParts.value.get(hitEl.dataset.partKey) : undefined;
      if (part) {
        lastParagraphTap = { blockId: row.paragraph.id, part, range: part.range, time: performance.now() };
      }
    } else if (event.detail >= 2 && !event.shiftKey) {
      event.preventDefault();
    }
  }

  function handleParagraphClick(row: ReaderTextRow, event: MouseEvent) {
    if (event.button !== 0) return;
    if (event.detail >= 2) {
      handleParagraphDoubleClick(row, event);
      return;
    }
    if (window.getSelection()?.isCollapsed === false) return;
    if (params.rowAnalysisState(row).kind !== "analyzing") return;
    event.stopPropagation();
    const clickedOffset = pointerTextOffset(event);
    const charOffset =
      clickedOffset !== null
      && clickedOffset >= row.paragraph.charRange[0]
      && clickedOffset < row.paragraph.charRange[1]
        ? clickedOffset
        : row.paragraph.charRange[0];
    params.setPendingLookupRequest({ charOffset, rowKey: row.key });
    params.requestVisibleUnits(true, row.paragraph.charRange);
  }

  function resolveRowDoubleClickTarget(
    row: ReaderTextRow,
    event: MouseEvent,
  ): { part: TextPart | null; range: CharRange | null; sourceEl: HTMLElement | null } {
    const capsules = params.visibleCapsules.value.get(row.key) ?? [];
    const rowParts = capsules.flatMap((c) => c.parts);
    const hitEl = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-char-start][data-char-end]") : null;
    if (hitEl) {
      const start = Number(hitEl.dataset.charStart);
      const end = Number(hitEl.dataset.charEnd);
      if (Number.isFinite(start) && Number.isFinite(end) && end > start) {
        const part =
          (hitEl.dataset.partKey ? params.visibleParts.value.get(hitEl.dataset.partKey) : undefined)
          ?? rowParts.find((p) => p.range[0] <= start && start < p.range[1])
          ?? null;
        return { part, range: part?.range ?? [start, end], sourceEl: hitEl };
      }
    }
    const caretOffset = pointerTextOffset(event);
    if (caretOffset !== null && caretOffset >= row.paragraph.charRange[0] && caretOffset < row.paragraph.charRange[1]) {
      const part =
        rowParts.find((p) => p.range[0] <= caretOffset && caretOffset < p.range[1])
        ?? rowParts.find((p) => p.range[0] <= caretOffset && caretOffset <= p.range[1])
        ?? null;
      const sourceEl = part
        ? params.scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null
        : null;
      return {
        part,
        range: part?.range ?? [caretOffset, Math.min(row.paragraph.charRange[1], caretOffset + 1)],
        sourceEl,
      };
    }
    const tap =
      lastParagraphTap && lastParagraphTap.blockId === row.paragraph.id && performance.now() - lastParagraphTap.time < 650
        ? lastParagraphTap
        : null;
    const fallbackRange = tap?.range ?? params.activePartRange.value ?? params.syntaxFocusRange.value;
    if (fallbackRange && fallbackRange[0] < row.paragraph.charRange[1] && fallbackRange[1] > row.paragraph.charRange[0]) {
      const part = tap?.part ?? rowParts.find((p) => p.range[0] < fallbackRange[1] && p.range[1] > fallbackRange[0]) ?? null;
      const sourceEl = part
        ? params.scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null
        : null;
      return { part, range: part?.range ?? fallbackRange, sourceEl };
    }
    return { part: null, range: null, sourceEl: null };
  }

  function handleParagraphDoubleClick(row: ReaderTextRow, event: MouseEvent) {
    if (!params.syntaxCorpus.value) return;
    if (event.target instanceof Element && event.target.closest("[data-syntax-diagram]")) return;
    event.stopPropagation();
    cancelMerge();
    params.clearHoverTimer();
    pendingSelection.value = null;
    window.getSelection()?.removeAllRanges();
    const now = performance.now();
    if (now - lastDoubleClickAt < 120) return;
    const { part, range, sourceEl } = resolveRowDoubleClickTarget(row, event);
    if (!range) return;
    const focus = resolveL7Focus(params.syntaxCorpus.value, range);
    if (!focus?.logicalSentence) return;
    lastDoubleClickAt = now;
    if (part?.hit && sourceEl && (part.hit.target.decision !== "grammar" || builtinParticleForHit(part.hit))) {
      params.openLookup(part.hit, sourceEl, part.range, part.detail);
    } else {
      params.syntaxFocusRange.value = range;
      params.activePartRange.value = range;
      if (params.docked.value) {
        params.panelActive.value = true;
        params.panelContentKey.value = `syntax:${range[0]}:${range[1]}`;
      }
    }
    params.scrollGrammarPanelIntoView();
  }

  function selectedRange(): [number, number] | null {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || !params.scrollElement.value || !selection.rangeCount) return null;
    const range = selection.getRangeAt(0);
    if (!params.scrollElement.value.contains(range.commonAncestorContainer)) return null;
    const anchor = selectionOffset(range.startContainer, range.startOffset);
    const focus = selectionOffset(range.endContainer, range.endOffset);
    return anchor === null || focus === null ? null : [Math.min(anchor, focus), Math.max(anchor, focus)];
  }

  function copySelection(event: ClipboardEvent) {
    const range = selectedRange();
    if (!range || range[0] === range[1] || !event.clipboardData) return;
    event.clipboardData.setData("text/plain", params.preparedCharacters.value.slice(...range).join(""));
    event.preventDefault();
  }

  function captureSelection() {
    pendingSelection.value = null;
    const range = selectedRange();
    if (!range) return;
    let [start, end] = range;
    const chars = params.preparedCharacters.value;
    while (start < end && /\s/u.test(chars[start])) start++;
    while (end > start && /\s/u.test(chars[end - 1])) end--;
    const surface = chars.slice(start, end).join("");
    if (!surface) return;
    const block =
      params.readerDocument.value.blocks.find(
        (item): item is ReaderTextBlock => item.kind !== "image" && item.charRange[0] <= start && start < item.charRange[1],
      )
      || params.readerDocument.value.blocks.find((item): item is ReaderTextBlock => item.kind !== "image");
    if (!block) return;
    const hit = params.hitsForBlock(block);
    const form = hit.find((item) => item.range[0] <= start && start < item.range[1])?.target.lookup_forms[0];
    pendingSelection.value = { start, end, surface, baseForm: form?.form || "", reading: form?.reading || "" };
  }

  function clearPendingSelection() {
    pendingSelection.value = null;
    window.getSelection()?.removeAllRanges();
  }

  function savePendingSelection() {
    if (!pendingSelection.value) return;
    params.onEmitSaveSelection(pendingSelection.value);
    clearPendingSelection();
  }

  async function lookupPendingSelection() {
    const selection = pendingSelection.value;
    if (!selection) return;
    const domSelection = window.getSelection();
    const rect = domSelection && domSelection.rangeCount > 0 ? domSelection.getRangeAt(0).getBoundingClientRect() : null;
    params.closeLookup({ preserveDiagram: true });
    clearPendingSelection();
    await params.onSearchSelection(selection, rect);
  }

  function selectConnectionPart(id: string) {
    const localRange = params.activeDetail.value?.connection?.sentence.find((part) => part.id === id)?.range;
    const hit = params.activeHit.value;
    if (!localRange || !hit) return;
    const unitId = hit.unit.unit.unit_id;
    const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
    const range: [number, number] = [localRange[0] + offset, localRange[1] + offset];
    let parts = [...params.visibleCapsules.value.values()]
      .flat()
      .flatMap((capsule) => capsule.parts)
      .filter((item) => item.hit?.unit.unit.unit_id === unitId && item.range[0] < range[1] && item.range[1] > range[0]);
    if (!parts.length) {
      const targetRow = params.rows.value.find(
        (row): row is ReaderTextRow => row.kind === "text" && row.paragraph.charRange[0] < range[1] && row.paragraph.charRange[1] > range[0],
      );
      if (targetRow) {
        parts = params.partsFor(targetRow, [hit.unit]).filter(
          (item) => item.hit?.unit.unit.unit_id === unitId && item.range[0] < range[1] && item.range[1] > range[0],
        );
      }
    }
    const part =
      parts.find((item) => item.detail && item.range[0] === range[0] && item.range[1] === range[1])
      ?? parts.find((item) => item.detailRole === "grammar" && item.detail)
      ?? parts.find((item) => item.detail)
      ?? parts.find((item) => item.range[0] === range[0] && item.range[1] === range[1])
      ?? parts[0];
    const source = part ? params.scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null : null;
    if (part?.hit && (source || params.docked.value)) {
      params.openLookup(part.hit, source, part.range, part.detail ?? null, {
        preserveScroll: true,
        detailRole: part.detailRole,
      });
    }
  }

  return {
    pendingSelection,
    mergeDrag,
    touchBrush,
    mergeRange,
    highlightedRange,
    capsuleRange,
    isRangeInsideActiveSentence,
    startMerge,
    moveMerge,
    cancelMerge,
    finishMerge,
    clickPart,
    handleParagraphMouseDown,
    handleParagraphClick,
    handleParagraphDoubleClick,
    copySelection,
    captureSelection,
    clearPendingSelection,
    savePendingSelection,
    lookupPendingSelection,
    selectConnectionPart,
  };
}
