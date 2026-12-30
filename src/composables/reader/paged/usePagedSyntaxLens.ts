import {
  computed,
  nextTick,
  ref,
  shallowRef,
  watch,
  type ComputedRef,
  type Ref,
} from "vue";
import type { BookWritingMode, RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import { resolveCapsuleFocusRanges, type CapsuleActiveRange } from "../../../reader/capsuleRuns";
import type { PageSlice } from "../../../reader/paged/paginator";
import type { PagedCapsulePart } from "../../../reader/paged/sectionProjection";
import {
  hasPageSimplifiedDecorations,
  shouldApplyPagedLensTransform,
  shouldMountPagedSyntaxOverlay,
} from "../../../reader/paged/syntaxHelpers";
import { lineStrutsEqual } from "../../../reader/syntax/overlayGeometry";
import type { ReaderAppearance } from "../../../reader/reading";
import type { DocumentSession } from "../../../reader/session";
import {
  resolveL7Focus,
  type CharRange,
  type GlobalLogicalSentence,
  type L7CorpusIndex,
} from "../../../reader/syntax/model";
import {
  hasActiveSyntaxDecoration,
  type LineStrutSpec,
  type SyntaxDisplayOptions,
} from "../../../reader/syntax/options";
import { L7SessionIndex } from "../../../reader/syntax/store";
import { useReaderGrammarFocus } from "../useReaderGrammarFocus";
import type { useReaderLookup } from "../useReaderLookup";
import { PAGED_COLUMN_GAP, sessionRangeStamp } from "./usePagedPagination";

export function blockCharSpan(block: RichBlockNode): [number, number] {
  return "charRange" in block ? block.charRange : [block.charOffset, block.charOffset];
}

export interface UsePagedSyntaxLensOptions {
  session: ComputedRef<DocumentSession>;
  appearance: ComputedRef<ReaderAppearance>;
  currentSection: ComputedRef<RichSectionNode>;
  currentPage: ComputedRef<PageSlice>;
  writingMode: ComputedRef<BookWritingMode>;
  columnCount: ComputedRef<1 | 2>;
  horizontalColWidth: ComputedRef<number>;
  syntaxOverlayEpoch: Ref<number>;
  currentChapterTitle: ComputedRef<string>;
  syntaxLensClipRef: Ref<HTMLElement | null>;
  syntaxLensFlowRef: Ref<HTMLElement | null>;
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelContentKey: Ref<string>;
  lookup: ReturnType<typeof useReaderLookup>;
  jumpToCharOffset: (offset: number, recordHistory?: boolean, label?: string) => void;
  followFocusAnchor?: (range: readonly [number, number]) => boolean;
}

/**
 * 分页阅读器 L7 句法视窗、局部几何对齐、文法焦点与全句图解状态管理。
 */
export function usePagedSyntaxLens(options: UsePagedSyntaxLensOptions) {
  const {
    session,
    appearance,
    currentSection,
    currentPage,
    writingMode,
    columnCount,
    horizontalColWidth,
    syntaxOverlayEpoch,
    currentChapterTitle,
    syntaxLensClipRef,
    syntaxLensFlowRef,
    docked,
    panelActive,
    panelContentKey,
    lookup,
    jumpToCharOffset,
  } = options;

  const lensTranslateX = ref(0);
  const lensTranslateY = ref(0);
  const diagramOpen = ref(false);
  const diagramSentence = shallowRef<GlobalLogicalSentence | null>(null);
  const activeBunsetsuKey = ref<string | null>(null);

  const l7Index = new L7SessionIndex();
  const l7Corpus = shallowRef<L7CorpusIndex | null>(null);
  const activeSyntaxSentence = shallowRef<GlobalLogicalSentence | null>(null);
  const activeSyntaxLineStruts = shallowRef<Record<string, LineStrutSpec>>({});
  let settledAlignCount = 0;

  const {
    syntaxOptions,
    syntaxEnabled,
    syntaxFocusRange: activeSyntaxRange,
    pinnedGrammarKey,
    hoveredSyntaxRanges,
    hoveredSyntaxEdgeKey,
    activeSyntaxFocus,
    activeSyntaxView,
    activeGrammarResolution,
    activeConstructionView,
    activeConstructionHighlight,
    suppressParticlePopover,
    updateSyntaxOptions: saveSyntaxOptions,
    selectGrammarEntity,
    selectMorphologyGroup,
  } = useReaderGrammarFocus({
    corpus: l7Corpus,
    hasExternalSearchOrRelated: () => Boolean(lookup.relatedWord.value),
    docked,
    panelActive,
    panelContentKey,
    onFocusRange: (range) => handleOverlayFocusRange(range),
  });

  const syntaxLensActive = computed(() =>
    Boolean(
      l7Corpus.value
      && (syntaxEnabled.value || diagramOpen.value)
      && activeSyntaxSentence.value,
    ),
  );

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
    hasPageSimplifiedDecorations(
      l7Corpus.value,
      currentPage.value.charRange,
      syntaxEnabled.value,
      syntaxOptions.value.showGrammarHints,
    ),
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

  function syncL7ForCurrentPage(): L7CorpusIndex {
    const ranges: CharRange[] = [currentPage.value.charRange];
    if (activeSyntaxRange.value) ranges.push(activeSyntaxRange.value);
    const corpus = l7Index.syncSession(session.value, ranges);
    l7Corpus.value = corpus;
    return corpus;
  }

  function updateSyntaxOptions(next: SyntaxDisplayOptions) {
    saveSyntaxOptions(next);
    if (next.highlight === "off") {
      hoveredSyntaxRanges.value = null;
      hoveredSyntaxEdgeKey.value = null;
    }
    if (hasActiveSyntaxDecoration(next)) {
      syncL7ForCurrentPage();
    }
  }

  function selectPagedGrammarEntity(payload: { grammarKey: string; range: CharRange }) {
    if (lookup.relatedWord.value) {
      lookup.relatedWord.value = "";
    }
    void selectGrammarEntity(payload);
  }

  function selectPagedMorphologyGroup(groupId: string) {
    selectMorphologyGroup(groupId);
  }

  function clearSyntaxFocusState() {
    settledAlignCount = 0;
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

  function resetOnPageChange() {
    settledAlignCount = 0;
    activeSyntaxLineStruts.value = {};
    activeSyntaxRange.value = null;
    activeSyntaxSentence.value = null;
    activeBunsetsuKey.value = null;
    pinnedGrammarKey.value = null;
    hoveredSyntaxEdgeKey.value = null;
    hoveredSyntaxRanges.value = null;
    lensTranslateX.value = 0;
    lensTranslateY.value = 0;
    if (diagramOpen.value && diagramSentence.value) {
      const [sStart, sEnd] = diagramSentence.value.globalRange;
      const [pStart, pEnd] = currentPage.value.charRange;
      if (sEnd <= pStart || sStart >= pEnd) {
        diagramOpen.value = false;
      }
    }
  }

  function handlePartEnter(payload: { part: PagedCapsulePart; element: HTMLElement; event: PointerEvent }) {
    if (syntaxOptions.value.highlight === "focus" && activeSyntaxSentence.value) {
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
    options.followFocusAnchor?.(range);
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
   * 在局部单页语法视窗内对齐当前页起始行与焦点句位置，不触发主分栏全章重排。
   */
  function alignSyntaxLens(fromSettled = false) {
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
      const step = horizontalColWidth.value + PAGED_COLUMN_GAP;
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
        let maxTopClear = syntaxOptions.value.highlight === "focus" ? 26 : 8;
        let maxBotClear = (syntaxOptions.value.showBunsetsu || syntaxOptions.value.showClauses) ? 28 : 8;
        const glyphHeight = Math.ceil(appearance.value.fontSize * 1.04);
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
    const shouldApply = shouldApplyPagedLensTransform({
      prevX: lensTranslateX.value,
      prevY: lensTranslateY.value,
      nextX: roundedX,
      nextY: roundedY,
      fromSettled,
      settledAlignCount,
    });
    if (!shouldApply) return;
    if (fromSettled) {
      settledAlignCount += 1;
    }
    lensTranslateX.value = roundedX;
    lensTranslateY.value = roundedY;
    syntaxOverlayEpoch.value += 1;
  }

  function handleSyntaxLineStruts(struts: Record<string, LineStrutSpec>) {
    if (lineStrutsEqual(activeSyntaxLineStruts.value, struts, 2)) return;
    settledAlignCount = 0;
    activeSyntaxLineStruts.value = struts;
    void nextTick(() => {
      alignSyntaxLens(false);
    });
  }

  function handleSyntaxOverlaySettled() {
    if (syntaxLensActive.value) {
      alignSyntaxLens(true);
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

  watch(syntaxLensActive, (active) => {
    settledAlignCount = 0;
    if (!active) {
      activeSyntaxLineStruts.value = {};
      lensTranslateX.value = 0;
      lensTranslateY.value = 0;
    }
  });

  watch(
    syntaxLensSection,
    (section) => {
      settledAlignCount = 0;
      if (section) {
        alignSyntaxLens(false);
      }
    },
    { flush: "post" },
  );

  watch(
    activeCapsuleRanges,
    () => {
      settledAlignCount = 0;
      const prevEpoch = syntaxOverlayEpoch.value;
      if (syntaxLensActive.value) {
        alignSyntaxLens(false);
      }
      if (overlayVisible.value && syntaxOverlayEpoch.value === prevEpoch) {
        syntaxOverlayEpoch.value += 1;
      }
    },
    { flush: "post" },
  );

  // 在当前页邻域单元状态变化或翻页时增量同步 L7/L9 索引
  watch(
    () => {
      const [pStart, pEnd] = currentPage.value.charRange;
      if (pEnd <= pStart) return "";
      return `${pStart}:${pEnd}|${sessionRangeStamp(session.value, Math.max(0, pStart - 768), pEnd + 768)}`;
    },
    (stamp) => {
      if (stamp) {
        syncL7ForCurrentPage();
      }
    },
    { immediate: true },
  );

  return {
    lensTranslateX,
    lensTranslateY,
    diagramOpen,
    diagramSentence,
    activeBunsetsuKey,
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
    pageSimplifiedDecorations,
    overlayVisible,
    activeCapsuleRanges,
    syncL7ForCurrentPage,
    updateSyntaxOptions,
    selectPagedGrammarEntity,
    selectPagedMorphologyGroup,
    clearSyntaxFocusState,
    resetOnPageChange,
    handlePartEnter,
    handlePartLeave,
    focusSyntaxRangeInPage,
    handleOverlayFocusRange,
    alignSyntaxLens,
    handleSyntaxLineStruts,
    handleSyntaxOverlaySettled,
    handleDblclickSentence,
  };
}
