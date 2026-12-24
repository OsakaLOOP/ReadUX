<script setup lang="ts">
import { computed } from "vue";
import type { LookupPanelIds, FloatingPanelBox } from "../../composables/reader/useReaderLookupSession";
import type {
  ConstructionPresentationView,
  GrammarPanelResolution,
} from "../../reader/construction/model";
import {
  buildGrammarBlockFromBuiltinLookup,
  resolveDictionaryGrammarBlock,
  type DictionaryGrammarBlockModel,
} from "../../reader/dictionaryGrammarBlock";
import type { ReaderChainSummary, ReaderMorphologyDetail, ReaderTargetPresentation } from "../../reader/lookupPresentation";
import { morphologyLocalTransition } from "../../reader/morphologyBubble";
import type { SyntaxHeaderIdentity } from "../../reader/syntax/options";
import type { CharRange } from "../../reader/syntax/model";
import type { DictionaryLookup } from "../../types";
import type { UnifiedDocument } from "../../types/nlp";
import type { LookupHistoryEntry } from "../../composables/reader/useReaderLookup";
import TooltipPanel from "../TooltipPanel.vue";
import ReaderConnectionTree from "./ReaderConnectionTree.vue";
import ReaderExplanationBubble from "./ReaderExplanationBubble.vue";
import ReaderMorphologyEntry from "./ReaderMorphologyEntry.vue";
import ReaderMorphologySummary from "./ReaderMorphologySummary.vue";
import ReaderGrammarPanel from "./syntax/ReaderGrammarPanel.vue";

export interface DockQuickSearchState {
  surface: string;
  query: DictionaryLookup | null;
  busy: boolean;
  error: string;
}

const props = withDefaults(
  defineProps<{
    docked: boolean;
    active: boolean;
    panelIds: LookupPanelIds & { construction: string };
    lookupPlacement: FloatingPanelBox;
    componentPlacement: FloatingPanelBox;
    detailPlacement: FloatingPanelBox;
    connectionPlacement: FloatingPanelBox;
    headword?: string;
    lookup: DictionaryLookup | null;
    sourcePresentation: ReaderTargetPresentation | null;
    syntaxIdentity?: SyntaxHeaderIdentity | null;
    loading: boolean;
    lookupError: string;
    lookupHistory: LookupHistoryEntry[];
    relatedWord: string;
    activeParticle: DictionaryLookup | null;
    suppressParticlePopover: boolean;
    activeDetail: ReaderMorphologyDetail | null;
    activeDocument?: UnifiedDocument | null;
    activeLocalRange?: CharRange | null;
    componentHitActive: boolean;
    componentHeadword?: string;
    componentLookup: DictionaryLookup | null;
    componentSourcePresentation: ReaderTargetPresentation | null;
    componentParticle: DictionaryLookup | null;
    componentBusy: boolean;
    componentError: string;
    componentHistory: LookupHistoryEntry[];
    wordState: { known: boolean; exposures: number } | null;
    activeConstructionView: ConstructionPresentationView | null;
    activeGrammarResolution: GrammarPanelResolution;
    chainSummaries?: ReaderChainSummary[];
    summaryVisible?: boolean;
    primaryTooltipVisible?: boolean;
    showComponentContext?: boolean;
    quickSearch?: DockQuickSearchState | null;
    showWordStateActions?: boolean;
  }>(),
  {
    activeDocument: null,
    activeLocalRange: null,
    chainSummaries: () => [],
    summaryVisible: undefined,
    primaryTooltipVisible: true,
    showComponentContext: false,
    quickSearch: null,
    showWordStateActions: true,
  },
);

const emit = defineEmits<{
  enter: [event: PointerEvent];
  leave: [event: PointerEvent];
  close: [];
  back: [];
  selectForm: [formId: string];
  navigate: [target: string];
  backComponent: [];
  selectComponentForm: [formId: string];
  navigateComponent: [target: string];
  markWord: [known: boolean];
  focusRange: [range: CharRange];
  hoverRanges: [ranges: CharRange[] | null];
  selectGrammar: [payload: { grammarKey: string; range: CharRange }];
  clearPin: [];
  connectionResize: [];
  selectConnectionPart: [id: string];
  selectMorphologyGroup: [groupId: string];
  hoverConnectionPartRange: [range: [number, number] | null];
}>();

const activeGrammarBlock = computed<DictionaryGrammarBlockModel | null>(() => {
  if (!props.active || props.relatedWord || props.quickSearch) return null;
  return resolveDictionaryGrammarBlock({
    grammarResolution: props.activeGrammarResolution,
    document: props.activeDocument,
    localRange: props.activeLocalRange,
    fallbackParticleLookup: props.activeParticle,
  });
});

const componentGrammarBlock = computed<DictionaryGrammarBlockModel | null>(() => {
  if (!props.componentHitActive || !props.componentParticle) return null;
  return buildGrammarBlockFromBuiltinLookup(props.componentParticle);
});

/** 纯功能虚词隐藏生词曝光与“标为已知”行，将首屏空间留给释义。 */
const isPureFunctionWord = computed(() =>
  ["助詞", "助動詞"].includes(props.sourcePresentation?.pos?.major ?? ""),
);

/** 当词典面板已渲染当前语法焦点的完整词典块时，底部语法面板自动退为本句简明概览导航，避免上下重复。 */
const dedupedGrammarResolution = computed<GrammarPanelResolution>(() => {
  const res = props.activeGrammarResolution;
  const shownKey = activeGrammarBlock.value?.grammarGlobalKey;
  if (res.mode === "full" && res.full && shownKey && res.full.globalKey === shownKey) {
    if (res.briefHints.length > 0 || res.allBriefHints.length > 0) {
      return {
        ...res,
        mode: "brief",
        full: null,
      };
    }
    return {
      ...res,
      mode: "empty",
      full: null,
    };
  }
  return res;
});

const showMorphologySummarySlot = computed(() => {
  if (props.relatedWord || props.quickSearch) return false;
  if (
    activeGrammarBlock.value?.source === "l9_morphology_group"
    || activeGrammarBlock.value?.source === "l4_voice"
  ) {
    return false;
  }
  return props.chainSummaries.length > 0 || Boolean(props.activeDetail);
});
</script>

<template>
  <TooltipPanel
    :show="(active && (primaryTooltipVisible || Boolean(activeGrammarBlock))) || Boolean(quickSearch)"
    :x="lookupPlacement.left"
    :y="lookupPlacement.top"
    :width="lookupPlacement.width"
    :max-height="lookupPlacement.maxHeight"
    :docked="docked"
    :token="null"
    :headword="relatedWord || quickSearch?.surface || headword"
    :lookup="quickSearch ? quickSearch.query : lookup"
    :source-presentation="relatedWord || quickSearch ? null : sourcePresentation"
    :syntax-identity="quickSearch ? null : syntaxIdentity"
    :grammar-block="activeGrammarBlock"
    :loading="quickSearch ? quickSearch.busy : loading"
    :can-go-back="lookupHistory.length > 0"
    :summary-visible="summaryVisible !== undefined ? !relatedWord && !quickSearch && summaryVisible : undefined"
    :panel-id="panelIds.primary"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
    @close="emit('close')"
    @back="emit('back')"
    @select-form="emit('selectForm', $event)"
    @navigate="emit('navigate', $event)"
  >
    <template #summary>
      <ReaderMorphologySummary v-if="showMorphologySummarySlot" :chains="chainSummaries" />
    </template>
    <template #context>
      <div v-if="active || quickSearch" class="reader-dock-lookup__context">
        <div v-if="active && showWordStateActions && wordState && !relatedWord && !isPureFunctionWord" class="reader-dock-lookup__state">
          <span>{{ wordState.known ? "已知" : "未标记" }} · 曝光 {{ wordState.exposures }}</span>
          <button v-if="!wordState.known" type="button" @click="emit('markWord', true)">标为已知</button>
          <button v-else type="button" @click="emit('markWord', false)">标为未掌握</button>
        </div>
        <p v-if="quickSearch?.error || lookupError" class="reader-dock-lookup__error">{{ quickSearch?.error || lookupError }}</p>
      </div>
    </template>
  </TooltipPanel>

  <TooltipPanel
    v-if="componentHitActive"
    :show="active"
    :x="componentPlacement.left"
    :y="componentPlacement.top"
    :width="componentPlacement.width"
    :max-height="componentPlacement.maxHeight"
    :docked="docked"
    :token="null"
    :headword="componentHeadword"
    :lookup="componentLookup"
    :source-presentation="componentSourcePresentation"
    :grammar-block="componentGrammarBlock"
    :loading="componentBusy"
    :can-go-back="componentHistory.length > 0"
    kind-label="组分"
    :panel-id="panelIds.component"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
    @close="emit('close')"
    @back="emit('backComponent')"
    @select-form="emit('selectComponentForm', $event)"
    @navigate="emit('navigateComponent', $event)"
  >
    <template v-if="showComponentContext" #context>
      <div v-if="activeDetail && showComponentContext && componentHeadword" class="reader-dock-lookup__detail">
        <strong>{{ activeDetail.title }}</strong>
        <span v-if="activeDetail.description">{{ activeDetail.description }}</span>
        <span v-for="tag in activeDetail.tags" :key="tag" class="reader-dock-lookup__tag">{{ tag }}</span>
      </div>
      <p v-if="componentError" class="reader-dock-lookup__error">{{ componentError }}</p>
    </template>
  </TooltipPanel>

  <ReaderExplanationBubble
    v-if="activeDetail && activeDetail.entryVisible !== false && !relatedWord && !componentHitActive"
    :id="panelIds.detail"
    :show="active && Boolean(activeDetail)"
    :x="detailPlacement.left"
    :y="detailPlacement.top"
    :width="detailPlacement.width"
    :max-height="detailPlacement.maxHeight"
    :docked="docked"
    :title="activeDetail.entry?.usage || activeDetail.title"
    label="活用词条"
    :surface="activeDetail.entry?.headword || activeDetail.surface"
    :identity="activeDetail.entry?.identity"
    :conjugation="activeDetail.entry?.conjugation || activeDetail.conjugation"
    :transition="activeDetail.entry?.transition || morphologyLocalTransition(activeDetail.description, true)"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
  >
    <ReaderMorphologyEntry :key="activeDetail.id" :detail="activeDetail" />
  </ReaderExplanationBubble>

  <ReaderExplanationBubble
    v-if="activeDetail?.connection && !relatedWord && !componentHitActive"
    :id="panelIds.connection"
    :show="active"
    :x="connectionPlacement.left"
    :y="connectionPlacement.top"
    :width="connectionPlacement.width"
    :max-height="connectionPlacement.maxHeight"
    :docked="docked"
    title=""
    surface=""
    label="接续方式与接续规则"
    contained
    v-slot="{ available }"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
  >
    <ReaderConnectionTree
      :diagram="activeDetail.connection"
      :max-height="docked ? Number.POSITIVE_INFINITY : available"
      :scroll-mode="docked ? 'flow' : 'split'"
      @resize="emit('connectionResize')"
      @select="emit('selectConnectionPart', $event)"
      @select-group="emit('selectMorphologyGroup', $event)"
      @hover-range="emit('hoverConnectionPartRange', $event)"
    />
  </ReaderExplanationBubble>

  <ReaderGrammarPanel
    v-if="docked && dedupedGrammarResolution.mode !== 'empty' && !relatedWord"
    :resolution="dedupedGrammarResolution"
    @focus-range="emit('focusRange', $event)"
    @hover-ranges="emit('hoverRanges', $event)"
    @select-grammar="emit('selectGrammar', $event)"
    @clear-pin="emit('clearPin')"
  />
</template>

<style scoped>
.reader-dock-lookup__context {
  padding-bottom: 6px;
}

.reader-dock-lookup__detail {
  display: grid;
  gap: 2px;
  color: var(--text-secondary);
  font-size: 0.75rem;
}

.reader-dock-lookup__detail strong {
  color: var(--accent-color);
}

.reader-dock-lookup__tag {
  display: inline-block;
  justify-self: start;
  max-width: 100%;
  box-sizing: border-box;
  margin-right: 4px;
  padding: 1px 6px;
  border: 1px solid var(--glass-border);
  border-radius: 4px;
  color: var(--text-secondary);
  font-size: 0.72rem;
}

.reader-dock-lookup__state {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 5px;
  margin: 8px 0;
  color: var(--text-muted);
  font-size: 0.72rem;
}

.reader-dock-lookup__state button {
  padding: 4px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 0.75rem;
}

.reader-dock-lookup__state button:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.reader-dock-lookup__error {
  margin: 8px 0;
  color: var(--novelty-high-text);
  font-size: 0.8rem;
}
</style>
