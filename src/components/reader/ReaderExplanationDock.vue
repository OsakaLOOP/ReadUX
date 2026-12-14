<script setup lang="ts">
import type { LookupPanelIds, FloatingPanelBox } from "../../composables/reader/useReaderLookupSession";
import type {
  ConstructionPresentationView,
  GrammarPanelResolution,
} from "../../reader/construction/model";
import type { ReaderChainSummary, ReaderMorphologyDetail, ReaderTargetPresentation } from "../../reader/lookupPresentation";
import { morphologyLocalTransition } from "../../reader/morphologyBubble";
import type { SyntaxHeaderIdentity } from "../../reader/syntax/options";
import type { CharRange } from "../../reader/syntax/model";
import type { DictionaryLookup } from "../../types";
import type { LookupHistoryEntry } from "../../composables/reader/useReaderLookup";
import ParticleGrammarPopover from "../grammar/ParticleGrammarPopover.vue";
import TooltipPanel from "../TooltipPanel.vue";
import ReaderConnectionTree from "./ReaderConnectionTree.vue";
import ReaderConstructionEntry from "./ReaderConstructionEntry.vue";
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

withDefaults(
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
</script>

<template>
  <ReaderExplanationBubble
    v-if="activeConstructionView && !docked && !relatedWord && !quickSearch"
    :id="panelIds.construction"
    :show="active"
    :x="lookupPlacement.left"
    :y="lookupPlacement.top"
    :width="lookupPlacement.width"
    :max-height="lookupPlacement.maxHeight"
    :docked="docked"
    section-title="构式"
    label="构式词条"
    :title="activeConstructionView.functionTitle"
    :surface="activeConstructionView.canonicalForm"
    :identity="activeConstructionView.categoryLabel"
    :conjugation="activeConstructionView.registerLabel"
    :transition="activeConstructionView.morphologyLine"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
  >
    <ReaderConstructionEntry
      :key="activeConstructionView.globalKey"
      :view="activeConstructionView"
      :mode="docked ? 'panel' : 'modal'"
      @focus-range="emit('focusRange', $event)"
      @hover-ranges="emit('hoverRanges', $event)"
    />
  </ReaderExplanationBubble>

  <TooltipPanel
    :show="(active && !activeParticle && primaryTooltipVisible && (docked || !activeConstructionView || Boolean(relatedWord))) || Boolean(quickSearch)"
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
      <ReaderMorphologySummary v-if="!relatedWord && !quickSearch && (chainSummaries.length > 0 || activeDetail)" :chains="chainSummaries" />
    </template>
    <template #context>
      <div v-if="active || quickSearch" class="reader-dock-lookup__context">
        <div v-if="active && showWordStateActions && wordState && !relatedWord" class="reader-dock-lookup__state">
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
    :show="active && !componentParticle && !activeParticle"
    :x="componentPlacement.left"
    :y="componentPlacement.top"
    :width="componentPlacement.width"
    :max-height="componentPlacement.maxHeight"
    :docked="docked"
    :token="null"
    :headword="componentHeadword"
    :lookup="componentLookup"
    :source-presentation="componentSourcePresentation"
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

  <ParticleGrammarPopover
    :show="Boolean(activeParticle) && !suppressParticlePopover && (docked || !activeConstructionView || Boolean(relatedWord))"
    :x="lookupPlacement.left"
    :y="lookupPlacement.top"
    :width="lookupPlacement.width"
    :max-height="lookupPlacement.maxHeight"
    :lookup="activeParticle"
    :syntax-identity="syntaxIdentity"
    :docked="docked"
    :panel-id="panelIds.particlePrimary || 'reader-particle-dictionary'"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
  />

  <ParticleGrammarPopover
    v-if="componentParticle"
    :show="active && !activeParticle"
    :x="componentPlacement.left"
    :y="componentPlacement.top"
    :width="componentPlacement.width"
    :max-height="componentPlacement.maxHeight"
    :lookup="componentParticle"
    :docked="docked"
    :panel-id="panelIds.particleComponent || 'reader-component-particle-dictionary'"
    @enter="emit('enter', $event)"
    @leave="emit('leave', $event)"
  />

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
    v-if="docked && activeGrammarResolution.mode !== 'empty' && !relatedWord"
    :resolution="activeGrammarResolution"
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
