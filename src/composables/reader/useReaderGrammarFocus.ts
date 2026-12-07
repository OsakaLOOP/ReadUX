import { computed, nextTick, ref, shallowRef, type Ref } from "vue";
import {
  resolveConstructionFocus,
  resolveUnifiedGrammarFocus,
} from "../../reader/construction/model";
import { shouldSuppressPagedParticlePopover } from "../../reader/paged/syntaxHelpers";
import {
  resolveL7Focus,
  type CharRange,
  type L7CorpusIndex,
  type L7FocusContext,
} from "../../reader/syntax/model";
import {
  DEFAULT_READER_SYNTAX_OPTIONS,
  hasActiveSyntaxDecoration,
  loadSyntaxDisplayOptions,
  saveSyntaxDisplayOptions,
  type SyntaxDisplayOptions,
} from "../../reader/syntax/options";
import { buildSyntaxPanelView } from "../../reader/syntax/presentation";
import type { LanguageExplanation } from "../../types/nlp";

/**
 * 滚动端与分页端共享的语法焦点与 L9 双态仲裁状态：
 * 管理语法显示选项、焦点范围、显式点选锁定、L7 上下文投影、助词兜底气泡抑制及右侧文法面板展开滚入。
 */
export function useReaderGrammarFocus(params: {
  corpus: Ref<L7CorpusIndex | null>;
  indexVersion?: Ref<number>;
  hasExternalSearchOrRelated: () => boolean;
  docked: Ref<boolean>;
  panelActive: Ref<boolean>;
  panelContentKey: Ref<string>;
  panelElementId?: string;
  resolveUnitContext?: (focus: L7FocusContext) => {
    explanations: LanguageExplanation[];
    contextOffset: number;
  };
  onFocusRange?: (range: CharRange) => void | Promise<void>;
}) {
  const syntaxOptions = ref<SyntaxDisplayOptions>(
    loadSyntaxDisplayOptions(DEFAULT_READER_SYNTAX_OPTIONS),
  );
  const syntaxEnabled = computed(() => hasActiveSyntaxDecoration(syntaxOptions.value));
  const syntaxFocusRange = shallowRef<CharRange | null>(null);
  const pinnedGrammarKey = shallowRef<string | null>(null);
  const hoveredSyntaxRanges = shallowRef<CharRange[] | null>(null);
  const hoveredSyntaxEdgeKey = ref<string | null>(null);

  const panelId = params.panelElementId ?? "reader-grammar-panel";

  const activeSyntaxFocus = computed<L7FocusContext | null>(() => {
    void params.indexVersion?.value;
    if (!params.corpus.value || !syntaxFocusRange.value) return null;
    return resolveL7Focus(params.corpus.value, syntaxFocusRange.value);
  });

  const activeSyntaxView = computed(() => {
    const focus = activeSyntaxFocus.value;
    const corpus = params.corpus.value;
    if (!focus || !corpus) return null;
    const ctx = params.resolveUnitContext?.(focus) ?? { explanations: [], contextOffset: 0 };
    return buildSyntaxPanelView(focus, ctx.explanations, ctx.contextOffset, corpus);
  });

  const activeGrammarResolution = computed(() => {
    void params.indexVersion?.value;
    const corpus = params.corpus.value;
    if (!corpus || params.hasExternalSearchOrRelated()) {
      return {
        mode: "empty" as const,
        full: null,
        briefHints: [],
        allBriefHints: [],
        overflowCount: 0,
        pinned: false,
      };
    }
    return resolveUnifiedGrammarFocus({
      constructions: corpus.constructions,
      constructionByKey: corpus.constructionByKey,
      relationExplanations: corpus.relationExplanations,
      relationByKey: corpus.relationByKey,
      morphologyGroups: corpus.morphologyGroups,
      morphologyGroupByKey: corpus.morphologyGroupByKey,
      focusRange: syntaxFocusRange.value,
      pinnedKey: pinnedGrammarKey.value,
      maxBriefHints: 3,
    });
  });

  const activeConstructionFocus = computed(() => {
    void params.indexVersion?.value;
    const corpus = params.corpus.value;
    if (!corpus || !syntaxFocusRange.value || params.hasExternalSearchOrRelated()) {
      return { primary: null, primaryHitRole: null, argumentEntries: [], activeOccurrence: null };
    }
    return resolveConstructionFocus(
      corpus.constructions,
      corpus.constructionByKey,
      syntaxFocusRange.value,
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

  const activeSyntaxHeaderIdentity = computed(() =>
    params.hasExternalSearchOrRelated() ? null : activeSyntaxView.value?.headerIdentity ?? null,
  );

  const suppressParticlePopover = computed(() =>
    shouldSuppressPagedParticlePopover({
      docked: params.docked.value,
      resolution: activeGrammarResolution.value,
    }),
  );

  function updateSyntaxOptions(next: SyntaxDisplayOptions) {
    syntaxOptions.value = next;
    saveSyntaxDisplayOptions(next);
  }

  function scrollGrammarPanelIntoView() {
    void nextTick(() => {
      requestAnimationFrame(() => {
        const el = document.getElementById(panelId);
        if (el) el.scrollIntoView({ block: "nearest", behavior: "smooth" });
      });
    });
  }

  async function selectGrammarEntity(payload: { grammarKey: string; range: CharRange }) {
    if (params.docked.value) {
      params.panelActive.value = true;
      params.panelContentKey.value = `grammar:${payload.grammarKey}`;
    }
    pinnedGrammarKey.value = payload.grammarKey;
    syntaxFocusRange.value = payload.range;
    if (params.onFocusRange) {
      await params.onFocusRange(payload.range);
    }
    pinnedGrammarKey.value = payload.grammarKey;
    scrollGrammarPanelIntoView();
  }

  function selectMorphologyGroup(groupId: string, unitId?: string) {
    const corpus = params.corpus.value;
    if (!corpus) return;
    const globalKey = unitId ? `${unitId}:${groupId}` : groupId;
    const mg = corpus.morphologyGroupByKey?.get(globalKey)
      ?? corpus.morphologyGroups?.find((item) => item.id === groupId || item.globalKey === globalKey);
    if (!mg) return;
    void selectGrammarEntity({ grammarKey: mg.globalKey, range: mg.charRange });
  }

  return {
    syntaxOptions,
    syntaxEnabled,
    syntaxFocusRange,
    pinnedGrammarKey,
    hoveredSyntaxRanges,
    hoveredSyntaxEdgeKey,
    activeSyntaxFocus,
    activeSyntaxView,
    activeGrammarResolution,
    activeConstructionFocus,
    activeConstructionView,
    activeConstructionHighlight,
    activeSyntaxHeaderIdentity,
    suppressParticlePopover,
    updateSyntaxOptions,
    scrollGrammarPanelIntoView,
    selectGrammarEntity,
    selectMorphologyGroup,
  };
}
