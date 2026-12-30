<script lang="ts">
import type { CapsuleActiveRange as SharedCapsuleActiveRange } from "../../reader/capsuleRuns";

// 模块级共享冻结空数组，避免每次父组件重渲染生成新 [] 破坏数百个 ReaderCapsule 的浅比较。
const EMPTY_ACTIVE_RANGES: SharedCapsuleActiveRange[] = Object.freeze(
  [],
) as unknown as SharedCapsuleActiveRange[];
</script>

<script setup lang="ts">
import {
  BriefcaseBusiness,
  ListTree,
  LoaderCircle,
  Moon,
  RotateCcw,
  Search,
  Settings2,
  Type,
} from "@lucide/vue";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  watch,
} from "vue";
import ExportPanel from "../ExportPanel.vue";
import GraphHubIcon from "../common/GraphHubIcon.vue";
import RubyWingIcon from "../common/RubyWingIcon.vue";
import MorphologyLayoutToggle from "../explanation/MorphologyLayoutToggle.vue";
import ReaderCapsule from "./ReaderCapsule.vue";
import ReaderExplanationDock from "./ReaderExplanationDock.vue";
import ReaderFindModal from "./ReaderFindModal.vue";
import ReaderImageBlock from "./ReaderImageBlock.vue";
import ReaderNavigationPanel from "./ReaderNavigationPanel.vue";
import ReaderProgressBar from "./ReaderProgressBar.vue";
import ReaderSettingsModals from "./ReaderSettingsModals.vue";
import ParagraphSyntaxOverlay from "./syntax/ParagraphSyntaxOverlay.vue";
import { snapshotRect } from "../../explanation/geometry";
import { useMorphologyLayout } from "../../explanation/morphologyLayout";
import { useExplanationSheet } from "../../composables/useExplanationSheet";
import { useReaderAppearance } from "../../composables/reader/useReaderAppearance";
import { useReaderFind } from "../../composables/reader/useReaderFind";
import { useReaderGrammarFocus } from "../../composables/reader/useReaderGrammarFocus";
import { useReaderLookup } from "../../composables/reader/useReaderLookup";
import { useReaderLookupSession } from "../../composables/reader/useReaderLookupSession";
import type { SelectionDraft, TargetHit, TextCapsule, TextPart } from "../../composables/reader/scroll/types";
import { builtinParticleForHit, outerForHit, useScrollTargetSync } from "../../composables/reader/scroll/useScrollTargetSync";
import { useScrollTextInteraction } from "../../composables/reader/scroll/useScrollTextInteraction";
import { useScrollVirtualization } from "../../composables/reader/scroll/useScrollVirtualization";
import type { ReaderDocument, ReaderTextBlock } from "../../reader/document";
import type { FindMatch } from "../../reader/find";
import type { LibraryBook, LibraryResource } from "../../reader/library";
import { readerChains, type ReaderMorphologyDetail } from "../../reader/lookupPresentation";
import { readingEstimate, type ReaderAppearance } from "../../reader/reading";
import { buildReaderRows, rowCharacterOffset, rowIndexForOffset, type ReaderRow, type ReaderTextRow } from "../../reader/rows";
import type { DocumentSession } from "../../reader/session";
import {
  L7SessionIndex,
  hasActiveSyntaxDecoration,
  hasAnySyntaxDisplayOption,
  resolveSentenceHoverPreviewRange,
  type CharRange,
  type L7CorpusIndex,
} from "../../reader/syntax";
import type { DictionarySettings } from "../../types";
import type { SavedSelection } from "../../types/reader";
import "../../styles/eink.css";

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
  updateAppearance: [appearance: ReaderAppearance];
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
}>();

const scrollElement = ref<HTMLElement | null>(null);
const findModalRef = ref<InstanceType<typeof ReaderFindModal> | null>(null);
const showNavigation = ref(false);
const showExport = ref(false);
let disposed = false;

const {
  showAppearance,
  showRubyMenu,
  showSyntaxMenu,
  showDictionarySettings,
  einkMode,
  effectiveFontFamily,
  toggleEinkMode,
} = useReaderAppearance({
  appearance: computed(() => props.appearance),
  emitUpdateAppearance: (next) => emit("updateAppearance", next),
});

const syntaxIndex = new L7SessionIndex({ includePhenomena: false });
const syntaxCorpus = shallowRef<L7CorpusIndex | null>(null);
const syntaxIndexVersion = ref(0);
const syntaxLayoutVersion = ref(0);
const activeDiagram = shallowRef<{ sentenceKey: string; rowKey: string } | null>(null);
const morphologyLayout = useMorphologyLayout();
const panelExpanded = ref(false);
const {
  element: sheetElement,
  height: sheetHeight,
  dragging: sheetDragging,
  startDrag: startSheetDrag,
  moveDrag: moveSheetDrag,
  endDrag: finishSheetDrag,
  handleKey: sheetKeydown,
} = useExplanationSheet(morphologyLayout);

const activeHit = shallowRef<TargetHit | null>(null);
const activePartRange = shallowRef<[number, number] | null>(null);
const activeDetailRole = ref<"stem" | "grammar" | undefined>();
const lookupSource = shallowRef<HTMLElement | null>(null);
const pendingLookupRequest = shallowRef<{ charOffset: number; rowKey: string } | null>(null);
const mergedHit = shallowRef<TargetHit | null>(null);
let activeCapsule: HTMLElement | null = null;
let hoverTimer: ReturnType<typeof setTimeout> | undefined;
let pendingCapsule: HTMLElement | null = null;
let progressTimer: ReturnType<typeof setTimeout> | undefined;
let lastProgressAt = Date.now();
let preserveConnectionScrollUntil = 0;

const lookup = useReaderLookup({
  onRangeEvicted: (range) => emit("range", range),
  onSessionGenerationError: () => {
    closeLookup();
    emit("sync");
  },
  onSelectionResolved: () => {
    if (lookupAnchor.value) positionLookupAt(lookupAnchor.value);
  },
});

const dictionarySettings = computed<DictionarySettings>(() => ({
  available_dictionaries: lookup.availableDictionaries.value,
  dictionary_order: lookup.dictionaryOrder.value,
  default_dictionary: lookup.dictionaryOrder.value[0] ?? lookup.availableDictionaries.value[0] ?? null,
}));

const {
  syntaxOptions,
  syntaxEnabled,
  syntaxFocusRange,
  pinnedGrammarKey,
  hoveredSyntaxRanges,
  hoveredSyntaxEdgeKey,
  activeSyntaxFocus,
  activeGrammarResolution,
  activeConstructionView,
  activeConstructionHighlight,
  activeSyntaxHeaderIdentity,
  suppressParticlePopover,
  updateSyntaxOptions: saveSyntaxOptions,
  scrollGrammarPanelIntoView,
  selectGrammarEntity,
  selectMorphologyGroup: selectGrammarMorphologyGroup,
} = useReaderGrammarFocus({
  corpus: syntaxCorpus,
  indexVersion: syntaxIndexVersion,
  hasExternalSearchOrRelated: () => Boolean(lookup.relatedWord.value || lookup.activeState.value?.unitId === ""),
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelContentKey: morphologyLayout.contentKey,
  resolveUnitContext: (focus) => {
    const unitPlan = props.session.plan.units[focus.unitIndex];
    const unitUpdate = unitPlan ? props.session.units[unitPlan.id] : undefined;
    return {
      explanations: unitUpdate?.document?.application?.explanations ?? [],
      contextOffset: unitPlan?.context_range[0] ?? 0,
    };
  },
  onFocusRange: async (range) => {
    activePartRange.value = range;
    await focusSyntaxRange(range, { scrollIntoView: false });
  },
});

const {
  lookupPlacement: lookupPosition,
  componentPlacement: componentPosition,
  detailPlacement: detailPosition,
  connectionPlacement: connectionPosition,
  lookupAnchor,
  refreshLookupPosition,
  observeLookupPosition,
  positionLookupAt,
  cancelCloseLookup,
  isPointerInsideExplanation,
  scheduleCloseLookup: scheduleCloseLookupSession,
  anchorDockedConnection: anchorDockedConnectionEl,
  clearSessionPlacement,
} = useReaderLookupSession({
  docked: morphologyLayout.docked,
  panelIds: {
    primary: "reader-dictionary",
    particlePrimary: "reader-particle-dictionary",
    component: "reader-component-dictionary",
    particleComponent: "reader-component-particle-dictionary",
    detail: "reader-morphology-detail",
    connection: "reader-morphology-connection",
  },
  extraInsideSelectors: ["[data-syntax-diagram]", ".reader-syntax-panel"],
  hasActiveDetailConnection: () => Boolean(lookup.activeDetail.value?.connection),
  isDetailEntryVisible: () => lookup.activeDetail.value?.entryVisible !== false,
  hasComponentCompanion: () => Boolean(lookup.componentHit.value),
  isDetailCompanionActive: () =>
    Boolean(lookup.activeDetail.value && !lookup.relatedWord.value && !lookup.componentHit.value),
  isCloseSuppressed: () => Boolean(mergedHit.value || lookup.activeState.value?.unitId === ""),
  getAnchorRect: () => lookupSource.value?.getBoundingClientRect() ?? null,
  getActiveKey: () => activeHit.value?.key,
  onClose: () => closeLookup({ preserveDiagram: true, preserveSyntaxFocus: syntaxEnabled.value }),
});

const rows = computed<ReaderRow[]>(() =>
  buildReaderRows(
    props.readerDocument.blocks.filter((block): block is ReaderTextBlock => block.kind !== "image"),
    props.readerDocument,
    (source) => targetSync.resolveImage(source),
    true,
  ),
);
const prepared = computed(() => props.session.plan.prepared);
const preparedCharacters = computed(() => Array.from(prepared.value.text));
const paragraphAnnotationsMap = computed(() => {
  const annotations = prepared.value.annotations;
  const map = new Map<string, typeof annotations>();
  if (!annotations.length) return map;
  const sorted = annotations.slice().sort((a, b) => a.char_range[0] - b.char_range[0]);
  let cursor = 0;
  for (const row of rows.value) {
    if (row.kind !== "text") continue;
    const [pStart, pEnd] = row.paragraph.charRange;
    while (cursor < sorted.length && sorted[cursor].char_range[1] <= pStart) cursor += 1;
    let probe = cursor;
    const bucket: typeof annotations = [];
    while (probe < sorted.length && sorted[probe].char_range[0] < pEnd) {
      if (sorted[probe].char_range[0] >= pStart && sorted[probe].char_range[1] <= pEnd) {
        bucket.push(sorted[probe]);
      }
      probe += 1;
    }
    if (bucket.length) map.set(row.key, bucket);
  }
  return map;
});

const {
  showFind,
  findQuery,
  findActiveIndex,
  findInput,
  findMatches,
  findStatusLabel,
  findMatchClass,
  revealFindMatch,
  openFind,
  closeFind,
  clearFind,
  navigateFind,
} = useReaderFind({
  text: computed(() => prepared.value.text),
  onBeforeOpen: () => closeLookup(),
  onRevealMatch: (match: FindMatch) => {
    const rowIndex = rowIndexForOffset(rows.value, match.start);
    virt.virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
    virt.currentOffset.value = match.start;
    targetSync.requestVisibleUnits(true, [
      match.start,
      Math.min(preparedCharacters.value.length, match.end + 1024),
    ]);
    void nextTick().then(() => {
      scrollElement.value?.querySelector<HTMLElement>("[data-find-active='true']")?.scrollIntoView({
        block: "center",
        behavior: "auto",
      });
    });
  },
});

watch(findModalRef, (modal) => {
  findInput.value = modal
    ? ({ focus: () => modal.focusInput(), select: () => modal.selectInput() } as unknown as HTMLInputElement)
    : null;
});

const activeDiagramSplit = computed<{
  rowKey: string;
  before: TextCapsule[];
  after: TextCapsule[];
  paraBeforeRange: CharRange;
} | null>(() => null);

const virt = useScrollVirtualization({
  rows,
  scrollElement,
  appearance: computed(() => props.appearance),
  initialOffset: props.initialOffset,
  preparedTextLength: computed(() => preparedCharacters.value.length),
  activeDiagram,
  activeDiagramSplit,
  syntaxOptions,
  syntaxLayoutVersion,
  syntaxFocusRange,
  hoveredSyntaxRanges,
  activeSyntaxFocus,
  isDisposed: () => disposed,
});

const targetSync = useScrollTargetSync({
  session: computed(() => props.session),
  readerDocument: computed(() => props.readerDocument),
  resources: computed(() => props.resources),
  appearance: computed(() => props.appearance),
  preparedText: computed(() => prepared.value.text),
  preparedCharacters,
  paragraphAnnotationsMap,
  visibleRows: virt.visibleRows,
  coreViewportRange: virt.coreViewportRange,
  visibleRange: virt.visibleRange,
  offsetRestored: virt.offsetRestored,
  findMatches,
  mergedHit,
  highlightedRange: computed(() => interaction.highlightedRange.value),
  syntaxCorpus,
  syntaxIndex,
  syntaxIndexVersion,
  syntaxOptions,
  hoveredSyntaxRanges,
  activeSyntaxFocus,
  activeConstructionHighlight,
  activeDiagramSplit,
  isDisposed: () => disposed,
  onEmitRange: (range) => emit("range", range),
  onEmitSync: () => emit("sync"),
  onEmitRetry: (unitId) => emit("retry", unitId),
  onHasPendingLookup: () => {
    if (pendingLookupRequest.value) void tryFulfillPendingLookup();
  },
});

const interaction = useScrollTextInteraction({
  scrollElement,
  rows,
  readerDocument: computed(() => props.readerDocument),
  preparedCharacters,
  visibleCapsules: targetSync.visibleCapsules,
  visibleParts: targetSync.visibleParts,
  visibleSyntaxSlices: targetSync.visibleSyntaxSlices,
  syntaxCorpus,
  syntaxEnabled,
  activeSyntaxFocus,
  activeDiagramSentence: computed(() => null),
  syntaxFocusRange,
  activePartRange,
  mergedHit,
  activeDetail: lookup.activeDetail,
  activeHit,
  docked: morphologyLayout.docked,
  panelActive: morphologyLayout.active,
  panelContentKey: morphologyLayout.contentKey,
  unitLookups: targetSync.unitLookups,
  lookupIsCurrent: targetSync.lookupIsCurrent,
  hitsForBlock: targetSync.hitsForBlock,
  partsFor: targetSync.partsFor,
  rowAnalysisState: targetSync.rowAnalysisState,
  requestVisibleUnits: targetSync.requestVisibleUnits,
  openLookup,
  scheduleLookup,
  closeLookup,
  queryTarget: async (hit) => {
    await queryHitTarget(hit);
  },
  positionLookupAt,
  clearActiveForSyntaxOnly: (range) => {
    activeHit.value = null;
    activePartRange.value = range;
    lookup.clearLookup();
  },
  scrollGrammarPanelIntoView,
  onEmitSaveSelection: (selection) => emit("saveSelection", selection),
  onSearchSelection: async (selection, rect) => {
    const word = selection.baseForm || selection.surface;
    if (rect && (rect.width > 0 || rect.height > 0)) positionLookupAt(snapshotRect(rect));
    if (morphologyLayout.docked.value) {
      morphologyLayout.active.value = true;
      morphologyLayout.contentKey.value = `selection:${word}`;
    }
    await lookup.searchWord(word, rect, [selection.start, selection.end], undefined, {
      surface: selection.surface,
      observedForm: selection.surface,
    });
  },
  setActiveCapsule: (el) => { activeCapsule = el; },
  clearHoverTimer: () => clearTimeout(hoverTimer),
  clearComponentForSelection: () => {
    lookup.componentHit.value = null;
    lookup.componentLookup.value = null;
  },
  setPendingLookupRequest: (req) => { pendingLookupRequest.value = req; },
});

const estimate = computed(() => readingEstimate(virt.currentOffset.value, preparedCharacters.value.length));
const currentChapter = computed(() => {
  const chapters = props.readerDocument.chapters.filter((chapter) => chapter.charOffset <= virt.currentOffset.value);
  return chapters[chapters.length - 1]?.title || "正文";
});

const chainSummaries = computed(() => {
  const target = lookup.activeState.value?.target;
  const doc = lookup.activeDocument.value;
  return target && doc ? readerChains(target, doc) : [];
});
const chainOverview = computed(() => {
  const chains = chainSummaries.value;
  const primary = chains.find((chain) => chain.role === "词汇核心") ?? chains[0];
  if (!primary) return null;
  const names = chains.flatMap((chain) => chain.formName.split(" · ").filter(Boolean));
  const specific = names.filter((name) => name !== "接续");
  const target = lookup.activeState.value?.target;
  return {
    name: [...new Set(specific.length ? specific : names)].join(" · ") || primary.conjugation || primary.role,
    conjugation: primary.conjugation,
    surface: target?.decision === "selection" ? target.surface : chains.map((chain) => chain.surface).join(""),
    lemma: target?.decision === "selection" ? target.lookup_forms[0]?.form : primary.lookupForm || primary.lemma,
    members: chains.flatMap((chain) => chain.members.map((member) => member.surface)),
  };
});

function updateSyntaxOptions(next: Parameters<typeof saveSyntaxOptions>[0]) {
  saveSyntaxOptions(next);
  if (next.highlight === "off") {
    hoveredSyntaxRanges.value = null;
    hoveredSyntaxEdgeKey.value = null;
  }
  if (!hasActiveSyntaxDecoration(next)) {
    for (const key of Object.keys(virt.paragraphSyntaxMetrics)) {
      virt.paragraphSyntaxMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
      virt.syncRowMeasurement(key);
    }
  }
  syntaxLayoutVersion.value += 1;
}

function updateSelection(selection: SavedSelection, note: string) {
  emit("updateSelection", selection, note);
}
function exportSelections() {
  emit("exportSelections");
}

function componentForHit(hit: TargetHit, range: [number, number], detail: ReaderMorphologyDetail | null): TargetHit | null {
  const outer = outerForHit(hit);
  if (detail || outer.target.decision === "selection") return null;
  const child = outer.children.find((item) => item.char_range[0] <= range[0] && range[1] <= item.char_range[1]);
  return child ? { key: `${outer.key}:${child.id}`, unit: outer.unit, target: child, range: child.char_range, children: [] } : null;
}

async function queryHitTarget(
  outer: TargetHit,
  detail: ReaderMorphologyDetail | null = lookup.activeDetail.value,
  component: TargetHit | null = null,
) {
  if (!targetSync.lookupIsCurrent(outer.unit)) return;
  activeHit.value = outer;
  if (outer.target.decision === "selection") {
    await lookup.querySelection({
      surface: outer.target.surface,
      range: outer.range,
      unitId: outer.unit.unit.unit_id,
      anchorRect: null,
      routingPolicy: outer.unit.unit.document?.routing.selected ?? props.session.plan.routing.requested,
    });
    return;
  }
  await lookup.queryTarget({
    sessionId: props.session.session_id,
    textVersion: props.session.text_version,
    generation: props.session.generation,
    unitId: outer.unit.unit.unit_id,
    artifactRevision: outer.unit.unit.artifact_revision,
    target: outer.target,
    range: outer.range,
    partRange: activePartRange.value ?? undefined,
    anchorRect: null,
    document: outer.unit.unit.document ?? null,
    detail,
    detailRole: activeDetailRole.value,
    component: component ? { target: component.target, range: component.range } : null,
  });
}

function openLookup(
  hit: TargetHit,
  source: HTMLElement | null,
  range: [number, number],
  detail: ReaderMorphologyDetail | null,
  options: { preserveSyntaxFocus?: boolean; preserveScroll?: boolean; detailRole?: "stem" | "grammar" } = {},
) {
  cancelCloseLookup();
  pendingLookupRequest.value = null;
  if (!options.preserveSyntaxFocus) pinnedGrammarKey.value = null;
  lookupSource.value = source;
  const beforeConnTop = options.preserveScroll && morphologyLayout.docked.value
    ? document.getElementById("reader-morphology-connection")?.getBoundingClientRect().top ?? null
    : null;
  if (options.preserveScroll) {
    preserveConnectionScrollUntil = performance.now() + 400;
    morphologyLayout.preserveNextScroll?.();
  } else {
    preserveConnectionScrollUntil = 0;
  }
  if (!options.preserveScroll && morphologyLayout.mode.value === "sheet") void keepLookupSourceAboveSheet();
  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `${hit.key}:${range.join(":")}`;
  activePartRange.value = range;
  if (!options.preserveSyntaxFocus) syntaxFocusRange.value = range;
  if (mergedHit.value?.key === hit.key) detail ??= lookup.activeDetail.value;
  const outer = outerForHit(hit);
  const component = componentForHit(hit, range, detail);
  activeCapsule = source ? (source.closest<HTMLElement>(".reader-capsule") ?? source) : null;
  activeDetailRole.value = (source?.dataset.detailRole as "stem" | "grammar" | undefined) ?? options.detailRole;
  if (source) positionLookupAt(snapshotRect(source.getBoundingClientRect()));
  if (options.preserveScroll) void anchorDockedConnectionEl(beforeConnTop, sheetElement.value);
  else if (detail && activeDetailRole.value === "grammar") void scrollMorphologyToTop();
  if (activeHit.value?.key !== outer.key || lookup.relatedWord.value || lookup.componentHit.value?.key !== component?.key) {
    void queryHitTarget(outer, detail, component);
  }
}

function scheduleLookup(hit: TargetHit, event: MouseEvent, detail: ReaderMorphologyDetail | null, row?: ReaderTextRow) {
  if (morphologyLayout.docked.value) return;
  if (
    mergedHit.value
    || interaction.mergeDrag.value
    || event.buttons !== 0
    || !targetSync.lookupIsCurrent(hit.unit)
    || (hit.target.decision === "grammar" && !detail && !builtinParticleForHit(hit))
    || window.getSelection()?.isCollapsed === false
  ) {
    return;
  }
  const source = event.currentTarget as HTMLElement;
  const range: [number, number] = [Number(source.dataset.charStart), Number(source.dataset.charEnd)];
  if (syntaxEnabled.value) {
    if (!activeSyntaxFocus.value?.logicalSentence) return;
    if (row && !interaction.isRangeInsideActiveSentence(range, row)) return;
  }
  cancelCloseLookup();
  clearTimeout(hoverTimer);
  pendingCapsule = null;
  const capsule = source.closest<HTMLElement>(".reader-capsule") ?? source;
  const anchor = snapshotRect(source.getBoundingClientRect());
  const outer = outerForHit(hit);
  const component = componentForHit(hit, range, detail);
  if (activeHit.value?.key === outer.key && lookup.componentHit.value?.key === component?.key && !lookup.relatedWord.value) {
    activeCapsule = capsule;
    activePartRange.value = range;
    lookup.activeDetail.value = detail;
    positionLookupAt(anchor);
    return;
  }
  const open = () => {
    if (!capsule.isConnected || !targetSync.lookupIsCurrent(hit.unit) || window.getSelection()?.isCollapsed === false) return;
    if (syntaxEnabled.value && (!activeSyntaxFocus.value?.logicalSentence || (row && !interaction.isRangeInsideActiveSentence(range, row)))) return;
    pendingCapsule = null;
    activeCapsule = capsule;
    if (hit.target.decision !== "grammar" || builtinParticleForHit(hit)) {
      openLookup(hit, source, range, detail, { preserveSyntaxFocus: syntaxEnabled.value });
    }
  };
  pendingCapsule = capsule;
  hoverTimer = setTimeout(open, 100);
}

function scheduleCloseLookup(event?: PointerEvent) {
  scheduleCloseLookupSession(event, activeCapsule);
}

let pointerMonitorRaf: number | null = null;
let lastMonitoredPointer: { target: EventTarget | null; x: number; y: number } | null = null;
function monitorLookupPointer(event: PointerEvent) {
  if (!activeHit.value || mergedHit.value || lookup.activeState.value?.unitId === "" || morphologyLayout.docked.value) return;
  lastMonitoredPointer = { target: event.target, x: event.clientX, y: event.clientY };
  if (pointerMonitorRaf !== null) return;
  pointerMonitorRaf = requestAnimationFrame(() => {
    pointerMonitorRaf = null;
    const latest = lastMonitoredPointer;
    lastMonitoredPointer = null;
    if (!latest || !activeHit.value || mergedHit.value || lookup.activeState.value?.unitId === "" || morphologyLayout.docked.value) return;
    const { target, x, y } = latest;
    if (isPointerInsideExplanation(target, x, y, activeCapsule)) { cancelCloseLookup(); return; }
    if (pendingCapsule && target instanceof Node && pendingCapsule.contains(target)) return;
    scheduleCloseLookup();
  });
}

function leaveCapsule(event: PointerEvent) {
  if (pendingCapsule === event.currentTarget) { clearTimeout(hoverTimer); pendingCapsule = null; }
  if (!morphologyLayout.docked.value && event.currentTarget === activeCapsule) scheduleCloseLookup(event);
}

function handlePartPointerLeave() {
  if (pendingCapsule) { clearTimeout(hoverTimer); pendingCapsule = null; }
}

function closeLookup(options: { preserveDiagram?: boolean; preserveSyntaxFocus?: boolean } = {}) {
  clearTimeout(hoverTimer);
  pendingCapsule = null;
  activeCapsule = null;
  lookupSource.value = null;
  activeHit.value = null;
  activePartRange.value = null;
  if (!options.preserveSyntaxFocus && !hasActiveSyntaxDecoration(syntaxOptions.value)) {
    syntaxFocusRange.value = null;
    pinnedGrammarKey.value = null;
  }
  activeDetailRole.value = undefined;
  mergedHit.value = null;
  lookup.clearLookup();
  clearSessionPlacement();
  preserveConnectionScrollUntil = 0;
  if (morphologyLayout.docked.value) {
    if (morphologyLayout.contentKey.value && !options.preserveSyntaxFocus) morphologyLayout.active.value = false;
    morphologyLayout.contentKey.value = "";
  }
}

async function tryFulfillPendingLookup() {
  const pending = pendingLookupRequest.value;
  if (!pending || disposed) return;
  const [vStart, vEnd] = virt.visibleRange.value;
  if (pending.charOffset < vStart || pending.charOffset >= vEnd) {
    pendingLookupRequest.value = null;
    return;
  }
  const coveringUnit = props.session.plan.units.find(
    (unit) => unit.anchor.char_range[0] <= pending.charOffset && pending.charOffset < unit.anchor.char_range[1],
  );
  if (!coveringUnit || !targetSync.readyUnitIds.value.has(coveringUnit.id)) return;
  await nextTick();
  if (disposed || pendingLookupRequest.value?.charOffset !== pending.charOffset) return;
  const rowParts = (targetSync.visibleCapsules.value.get(pending.rowKey) ?? []).flatMap((c) => c.parts);
  const part =
    rowParts.find((p) => p.range[0] <= pending.charOffset && pending.charOffset < p.range[1] && p.hit && (p.hit.target.decision !== "grammar" || builtinParticleForHit(p.hit)))
    ?? rowParts.find((p) => p.hit && (p.hit.target.decision !== "grammar" || builtinParticleForHit(p.hit)) && Math.abs(p.range[0] - pending.charOffset) <= 8);
  pendingLookupRequest.value = null;
  if (!part?.hit) return;
  const sourceEl = scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`);
  if (sourceEl) openLookup(part.hit, sourceEl, part.range, part.detail);
}

async function scrollMorphologyToTop() {
  if (!morphologyLayout.docked.value || performance.now() < preserveConnectionScrollUntil) return;
  await nextTick();
  await nextTick();
  if (performance.now() < preserveConnectionScrollUntil) return;
  const scroll = sheetElement.value?.querySelector<HTMLElement>("[data-explanation-scroll]");
  const entry = scroll?.querySelector<HTMLElement>(".reader-explanation--docked:not(.reader-explanation--contained)");
  if (!scroll || !entry) return;
  scroll.scrollTop += entry.getBoundingClientRect().top - scroll.getBoundingClientRect().top;
}

async function keepLookupSourceAboveSheet() {
  await nextTick();
  await nextTick();
  const source = lookupSource.value;
  const scroll = scrollElement.value;
  const sheet = sheetElement.value;
  if (!source?.isConnected || !scroll || !sheet || morphologyLayout.mode.value !== "sheet") return;
  let previousTop = Number.NaN;
  let stableFrames = 0;
  for (let frame = 0; frame < 12 && stableFrames < 2; frame++) {
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const top = sheet.getBoundingClientRect().top;
    stableFrames = Math.abs(top - previousTop) < 0.5 ? stableFrames + 1 : 0;
    previousTop = top;
  }
  const area = scroll.getBoundingClientRect();
  const boundary = Math.min(area.bottom, sheet.getBoundingClientRect().top - 32);
  const target = source.getBoundingClientRect();
  const offset = target.top < area.top ? target.top - area.top : target.bottom > boundary ? target.bottom - boundary : 0;
  if (offset) scroll.scrollBy({ top: offset, behavior: "auto" });
}

function hoverConnectionPartRange(localRange: [number, number] | null) {
  if (!localRange) { hoveredSyntaxRanges.value = null; return; }
  const hit = activeHit.value;
  if (!hit) return;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  hoveredSyntaxRanges.value = [[localRange[0] + offset, localRange[1] + offset]];
}

function selectMorphologyGroup(groupId: string) {
  selectGrammarMorphologyGroup(groupId, activeHit.value?.unit.unit.unit_id);
}

function handlePartPointerEnter(part: TextPart, event: PointerEvent, row: ReaderTextRow) {
  if (hoveredSyntaxEdgeKey.value) hoveredSyntaxEdgeKey.value = null;
  const syntaxActive = syntaxOptions.value.highlight === "focus";
  let insideActiveSentence = true;
  if (syntaxActive) {
    const slice = targetSync.visibleSyntaxSlices.value.get(row.key);
    const activeSentence = activeSyntaxFocus.value?.logicalSentence ?? null;
    const bRange = resolveSentenceHoverPreviewRange({ activeSentence, slice, partRange: part.range });
    insideActiveSentence = Boolean(bRange);
    if (!bRange) clearBodySyntaxHover();
    else {
      const prev = hoveredSyntaxRanges.value?.[0];
      if (hoveredSyntaxRanges.value?.length !== 1 || !prev || prev[0] !== bRange[0] || prev[1] !== bRange[1]) {
        hoveredSyntaxRanges.value = [bRange];
      }
    }
  }
  if (syntaxEnabled.value && !insideActiveSentence) return;
  if (part.hit) scheduleLookup(part.hit, event, part.detail, row);
  else scheduleCloseLookup(event);
}

function clearBodySyntaxHover(event?: PointerEvent) {
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".l7-overlay-svg")) return;
  if (hoveredSyntaxRanges.value) hoveredSyntaxRanges.value = null;
  if (hoveredSyntaxEdgeKey.value) hoveredSyntaxEdgeKey.value = null;
}

async function focusSyntaxRange(range: CharRange, options: { scrollIntoView?: boolean } = {}) {
  const scrollIntoView = options.scrollIntoView ?? true;
  const rowIndex = rowIndexForOffset(rows.value, range[0]);
  const targetRow = rows.value[rowIndex];
  if (!targetRow || targetRow.kind !== "text") { syntaxFocusRange.value = range; return; }
  let rowEl = virt.rowElements.get(targetRow.key);
  if (scrollIntoView && !rowEl?.isConnected) {
    virt.virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
    await nextTick();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    rowEl = virt.rowElements.get(targetRow.key);
  }
  const parts = (targetSync.visibleCapsules.value.get(targetRow.key) ?? []).flatMap((c) => c.parts);
  const matched =
    parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1] && p.hit)
    ?? parts.find((p) => p.range[0] < range[1] && range[0] < p.range[1] && p.hit)
    ?? parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1]);
  if (matched) {
    const sourceEl = scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(matched.key)}"]`);
    if (matched.hit && sourceEl && (matched.hit.target.decision !== "grammar" || builtinParticleForHit(matched.hit))) {
      openLookup(matched.hit, sourceEl, matched.range, matched.detail);
      if (scrollIntoView && scrollElement.value) {
        const sRect = scrollElement.value.getBoundingClientRect();
        const tRect = sourceEl.getBoundingClientRect();
        if (tRect.top < sRect.top + 12 || tRect.bottom > sRect.bottom - 12) {
          sourceEl.scrollIntoView({ block: "center", behavior: "smooth" });
        }
      }
      return;
    }
  }
  if (scrollIntoView && scrollElement.value && rowEl?.isConnected) {
    const sRect = scrollElement.value.getBoundingClientRect();
    const rRect = rowEl.getBoundingClientRect();
    if (rRect.bottom < sRect.top + 16 || rRect.top > sRect.bottom - 16) {
      virt.virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
    }
  }
  syntaxFocusRange.value = range;
  activePartRange.value = range;
  if (morphologyLayout.docked.value) morphologyLayout.active.value = true;
}

function preventCapsuleTextSelection(event: Event) {
  const target = event.target instanceof Element ? event.target : event.target instanceof Node ? event.target.parentElement : null;
  if (target?.closest(".reader-capsule")) event.preventDefault();
}

function activeRangesForCapsule(capsule: TextCapsule): SharedCapsuleActiveRange[] {
  if (!activeHit.value) return EMPTY_ACTIVE_RANGES;
  const compHit = lookup.componentHit.value;
  const queryHit: { unit: TargetHit["unit"]; target: TargetHit["target"]; range: [number, number]; selectionDocument?: TargetHit["selectionDocument"] } =
    compHit
      ? { unit: activeHit.value.unit, target: compHit.target, range: compHit.range }
      : activeHit.value;
  if (!capsule.parts.some((part) => part.hit?.unit.unit.unit_id === queryHit.unit.unit.unit_id)) return EMPTY_ACTIVE_RANGES;
  if (queryHit.target.decision === "grammar") {
    const grammarRanges = capsule.parts.flatMap((part) =>
      part.hit?.unit.unit.unit_id === queryHit.unit.unit.unit_id && part.range[0] < queryHit.range[1] && part.range[1] > queryHit.range[0]
        ? [{ range: part.range, tone: "grammar" as const, group: queryHit.target.id }]
        : []);
    return grammarRanges.length ? grammarRanges : EMPTY_ACTIVE_RANGES;
  }
  if (lookup.activeDetail.value) {
    const outerTargetId = activeHit.value.target.id;
    const related = capsule.parts.filter((part) => part.hit?.unit.unit.unit_id === queryHit.unit.unit.unit_id
      && (part.hit.target.id === queryHit.target.id || part.hit.target.id === outerTargetId));
    const selected = related.filter((part) => part.detail?.id === lookup.activeDetail.value!.id);
    if (!selected.length) return EMPTY_ACTIVE_RANGES;
    const clicked = selected.find((part) => activePartRange.value
      && part.range[0] < activePartRange.value[1] && part.range[1] > activePartRange.value[0]) ?? selected[0];
    if (clicked.detail?.highlight) {
      const offset = queryHit.selectionDocument ? queryHit.range[0] : queryHit.unit.contextOffset;
      return clicked.detail.highlight.segments.map((segment) => ({
        ...segment,
        range: [segment.range[0] + offset, segment.range[1] + offset] as [number, number],
        group: clicked.detail!.highlight!.unit,
      }));
    }
    const detailRange = clicked.detailRange ?? clicked.range;
    return [{ range: detailRange, tone: clicked.detailRole === "stem" ? "blue" : "grammar", group: clicked.detail?.id }];
  }
  const matchedRanges = capsule.parts.flatMap((part) => {
    if (part.hit?.unit.unit.unit_id !== queryHit.unit.unit.unit_id || part.range[0] >= queryHit.range[1] || part.range[1] <= queryHit.range[0]) return [];
    return [{ range: part.range, tone: part.detailRole === "grammar" || queryHit.target.decision === "grammar" ? "grammar" as const : "blue" as const, group: queryHit.target.id }];
  });
  return matchedRanges.length ? matchedRanges : EMPTY_ACTIVE_RANGES;
}

let scrollOffsetRaf: number | null = null;
function handleScroll() {
  const element = scrollElement.value;
  if (!element) return;
  interaction.cancelMerge();
  if (mergedHit.value || lookup.activeState.value?.unitId === "") handleLookupResize();
  else if (!morphologyLayout.docked.value) closeLookup({ preserveDiagram: true });
  if (scrollOffsetRaf === null) {
    scrollOffsetRaf = requestAnimationFrame(() => {
      scrollOffsetRaf = null;
      const el = scrollElement.value;
      if (!el) return;
      virt.scrollViewportTop.value = el.scrollTop;
      virt.scrollViewportHeight.value = el.clientHeight;
      const firstVisible = virt.virtualizer.value.getVirtualItems().find((item) => item.end > el.scrollTop);
      if (firstVisible) virt.currentOffset.value = rowCharacterOffset(rows.value[firstVisible.index]);
      if (pendingLookupRequest.value) {
        const [vStart, vEnd] = virt.visibleRange.value;
        if (pendingLookupRequest.value.charOffset < vStart || pendingLookupRequest.value.charOffset >= vEnd) {
          pendingLookupRequest.value = null;
        }
      }
    });
  }
  clearTimeout(progressTimer);
  progressTimer = setTimeout(() => {
    const now = Date.now();
    const seconds = Math.max(0, Math.floor((now - lastProgressAt) / 1000));
    lastProgressAt = now;
    emit("progress", virt.currentOffset.value, currentChapter.value, seconds);
  }, 700);
}

let lookupResizeRaf: number | null = null;
function handleLookupResize() {
  if (lookupResizeRaf !== null) return;
  lookupResizeRaf = requestAnimationFrame(() => {
    lookupResizeRaf = null;
    if (disposed) return;
    if (scrollElement.value) {
      virt.scrollViewportTop.value = scrollElement.value.scrollTop;
      virt.scrollViewportHeight.value = scrollElement.value.clientHeight;
    }
    if (hasActiveSyntaxDecoration(syntaxOptions.value) || activeDiagram.value || hoveredSyntaxRanges.value?.length) {
      syntaxLayoutVersion.value += 1;
    }
    if (morphologyLayout.docked.value) {
      if (lookup.activeState.value && lookupAnchor.value) refreshLookupPosition();
      return;
    }
    if (!mergedHit.value) {
      if (lookup.activeState.value && lookup.activeState.value.unitId !== "") closeLookup();
      return;
    }
    const element = scrollElement.value?.querySelector<HTMLElement>(`[data-lookup-key="${mergedHit.value.key}"]`);
    if (element) lookupAnchor.value = snapshotRect(element.getBoundingClientRect());
    refreshLookupPosition();
  });
}

function navigate(chapter: { charOffset: number }) {
  const headingIndex = rows.value.findIndex((row) => row.kind === "text" && row.heading?.charOffset === chapter.charOffset);
  virt.virtualizer.value.scrollToIndex(headingIndex >= 0 ? headingIndex : rowIndexForOffset(rows.value, chapter.charOffset), { align: "start" });
  virt.currentOffset.value = chapter.charOffset;
  showNavigation.value = false;
  targetSync.requestVisibleUnits(true, [chapter.charOffset, Math.min(preparedCharacters.value.length, chapter.charOffset + 1536)]);
  void nextTick().then(() => {
    if (scrollElement.value) {
      virt.scrollViewportTop.value = scrollElement.value.scrollTop;
      virt.scrollViewportHeight.value = scrollElement.value.clientHeight;
    }
  });
}

async function restoreOffset() {
  await nextTick();
  if (scrollElement.value) {
    virt.scrollViewportTop.value = scrollElement.value.scrollTop;
    virt.scrollViewportHeight.value = scrollElement.value.clientHeight;
  }
  if (!props.initialOffset || !scrollElement.value) {
    virt.offsetRestored.value = true;
    void targetSync.syncTargets();
    targetSync.requestVisibleUnits(true);
    return;
  }
  const targetIndex = rowIndexForOffset(rows.value, props.initialOffset);
  virt.virtualizer.value.scrollToIndex(targetIndex, { align: "start" });
  virt.currentOffset.value = props.initialOffset;
  let lastTop = -1;
  for (let frame = 0; frame < 3; frame++) {
    await nextTick();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    if (disposed || !scrollElement.value) return;
    const currentTop = scrollElement.value.scrollTop;
    const settled = virt.virtualizer.value.getVirtualItems().some((item) => item.index === targetIndex);
    if (settled && Math.abs(currentTop - lastTop) < 2) break;
    lastTop = currentTop;
    virt.virtualizer.value.scrollToIndex(targetIndex, { align: "start" });
  }
  if (scrollElement.value) {
    virt.scrollViewportTop.value = scrollElement.value.scrollTop;
    virt.scrollViewportHeight.value = scrollElement.value.clientHeight;
  }
  virt.offsetRestored.value = true;
  void targetSync.syncTargets();
  targetSync.requestVisibleUnits(true);
}

function dismissLookup(event: PointerEvent) {
  if (interaction.mergeDrag.value) return;
  if (event.target instanceof Element && event.target.closest(".morphology-layout-toggle, [data-lookup-key], [data-syntax-diagram], .l7-overlay-svg")) return;
  if (!isPointerInsideExplanation(event.target, event.clientX, event.clientY, activeCapsule)) closeLookup();
}

function finishPanelClose() {
  if (!morphologyLayout.active.value || morphologyLayout.mode.value === "modal") panelExpanded.value = false;
}

function handleEscape(event: KeyboardEvent) {
  if (event.key === "Escape") { interaction.cancelMerge(); closeLookup(); }
}

function handleKeyboard(event: KeyboardEvent) {
  const modifier = event.ctrlKey || event.metaKey;
  if (modifier && event.key.toLowerCase() === "f") { event.preventDefault(); openFind(); return; }
  if (!showFind.value) return;
  if (event.key === "Escape") { event.preventDefault(); closeFind(); return; }
  if (event.key === "Enter" || event.key === "F3") { event.preventDefault(); navigateFind(event.shiftKey ? -1 : 1); }
}

function syncActiveSyntaxCorpus() {
  const [vStart, vEnd] = virt.visibleRange.value;
  const activeRanges: CharRange[] = [[Math.max(0, vStart - 1536), vEnd + 1536]];
  if (syntaxFocusRange.value) activeRanges.push([Math.max(0, syntaxFocusRange.value[0] - 1536), syntaxFocusRange.value[1] + 1536]);
  syntaxCorpus.value = syntaxIndex.syncSession(props.session, activeRanges);
  if (syntaxIndexVersion.value !== syntaxIndex.version) syntaxIndexVersion.value = syntaxIndex.version;
}

watch(
  () => [
    props.session,
    props.session.session_id,
    props.session.generation,
    props.session.revision,
    virt.visibleRange.value[0],
    virt.visibleRange.value[1],
    syntaxFocusRange.value?.[0] ?? -1,
    syntaxFocusRange.value?.[1] ?? -1,
  ],
  () => {
    syncActiveSyntaxCorpus();
    const drag = interaction.mergeDrag.value;
    if (drag && !targetSync.lookupIsCurrent(drag.unit)) interaction.cancelMerge();
    if (activeHit.value && !targetSync.lookupIsCurrent(activeHit.value.unit)) closeLookup();
  },
  { immediate: true },
);

watch(() => [showNavigation.value, showAppearance.value, showSyntaxMenu.value, showExport.value, showDictionarySettings.value], () => closeLookup());
watch(virt.coreViewportRange, (range) => { emit("viewportRange", range); targetSync.requestVisibleUnits(); }, { immediate: true });
watch(
  [
    () => props.session.session_id,
    () => props.session.revision,
    () => props.session.generation,
    () => props.session.paused,
    () => virt.visibleRows.value.length,
    () => virt.visibleRange.value[0],
    () => virt.visibleRange.value[1],
  ],
  ([sessionId], previous) => {
    if (!previous || sessionId !== previous[0]) {
      targetSync.clearRangeTimer();
      targetSync.groups.value = new Map();
      targetSync.targetErrors.value = new Map();
      pendingLookupRequest.value = null;
    }
    void targetSync.syncTargets();
    targetSync.requestVisibleUnits();
  },
  { immediate: true },
);
watch(() => [props.readerDocument.analysisText, props.appearance.fontSize, props.appearance.lineHeight, props.appearance.contentWidth], () => {
  syntaxLayoutVersion.value += 1;
  virt.remeasureMountedRows(true, "appearanceOrDocumentChange");
});
watch([morphologyLayout.docked, morphologyLayout.mode, sheetHeight], () => {
  if (lookup.activeState.value && lookupAnchor.value) refreshLookupPosition();
  if (lookup.activeState.value && morphologyLayout.mode.value === "sheet") void keepLookupSourceAboveSheet();
}, { flush: "post" });
watch([morphologyLayout.active, morphologyLayout.mode], ([active, mode]) => {
  if (active && mode !== "modal") panelExpanded.value = true;
  else if (mode === "modal") panelExpanded.value = false;
});
watch([lookup.activeLookup, lookup.componentLookup, lookup.activeDetail, activeDetailRole], () => {
  if (activeDetailRole.value === "grammar") void scrollMorphologyToTop();
}, { flush: "post" });
watch([lookup.activeParticle, lookup.componentParticle], () => {
  if (!lookup.activeState.value || !lookupAnchor.value || morphologyLayout.docked.value) return;
  refreshLookupPosition();
  observeLookupPosition();
}, { flush: "post" });
watch([findQuery, () => prepared.value.text], () => {
  findActiveIndex.value = 0;
  void nextTick().then(revealFindMatch);
});
watch(einkMode, (value) => document.body.classList.toggle("eink-mode", value), { immediate: true });

onMounted(() => {
  virt.installLayoutProbe();
  window.addEventListener("blur", interaction.cancelMerge);
  document.addEventListener("pointermove", interaction.moveMerge);
  document.addEventListener("pointerup", interaction.finishMerge);
  document.addEventListener("pointercancel", interaction.cancelMerge);
  document.addEventListener("pointermove", monitorLookupPointer);
  document.addEventListener("pointerdown", dismissLookup);
  document.addEventListener("keydown", handleEscape);
  document.addEventListener("keydown", handleKeyboard);
  window.addEventListener("resize", handleLookupResize);
  lastProgressAt = Date.now();
  void restoreOffset();
});

onBeforeUnmount(() => {
  const hostWindow = window as unknown as Record<string, unknown>;
  if (hostWindow.__readuxLayoutProbe) delete hostWindow.__readuxLayoutProbe;
  disposed = true;
  clearSessionPlacement();
  window.removeEventListener("blur", interaction.cancelMerge);
  interaction.cancelMerge();
  document.removeEventListener("pointermove", interaction.moveMerge);
  document.removeEventListener("pointerup", interaction.finishMerge);
  document.removeEventListener("pointercancel", interaction.cancelMerge);
  document.removeEventListener("pointermove", monitorLookupPointer);
  closeLookup();
  document.removeEventListener("pointerdown", dismissLookup);
  document.removeEventListener("keydown", handleEscape);
  document.removeEventListener("keydown", handleKeyboard);
  window.removeEventListener("resize", handleLookupResize);
  targetSync.clearRangeTimer();
  clearTimeout(hoverTimer);
  clearTimeout(progressTimer);
  if (pointerMonitorRaf !== null) { cancelAnimationFrame(pointerMonitorRaf); pointerMonitorRaf = null; }
  if (scrollOffsetRaf !== null) { cancelAnimationFrame(scrollOffsetRaf); scrollOffsetRaf = null; }
  if (lookupResizeRaf !== null) { cancelAnimationFrame(lookupResizeRaf); lookupResizeRaf = null; }
  document.body.classList.remove("eink-mode");
});
</script>

<template>
  <section
    class="reader-view reader-theme-scope"
    :data-theme="appearance.theme"
    :class="{ 'reader-view--docked': morphologyLayout.docked.value, 'reader-view--sheet': morphologyLayout.mode.value === 'sheet' }"
    @selectstart="preventCapsuleTextSelection"
  >
    <Teleport to="#reader-header-actions">
      <div class="reader-view__actions">
        <button type="button" :title="currentChapter" aria-label="章节" @click="showNavigation = true">
          <ListTree :size="17" aria-hidden="true" /><span class="reader-view__chapter">{{ currentChapter }}</span>
        </button>
        <button type="button" title="阅读排版" aria-label="阅读排版" :aria-expanded="showAppearance" @click="showAppearance = true"><Type :size="17" aria-hidden="true" /></button>
        <button type="button" title="注音显示" aria-label="注音显示" :aria-pressed="appearance.rubyMode !== 'none'" :aria-expanded="showRubyMenu" @click="showRubyMenu = true"><RubyWingIcon :size="17" aria-hidden="true" /></button>
        <button type="button" title="语法显示" aria-label="语法显示" :aria-pressed="hasAnySyntaxDisplayOption(syntaxOptions)" :aria-expanded="showSyntaxMenu" @click="showSyntaxMenu = true"><GraphHubIcon :size="17" aria-hidden="true" /></button>
        <button type="button" title="全文查找 (Ctrl+F)" aria-label="全文查找" @click="openFind"><Search :size="17" aria-hidden="true" /></button>
        <button type="button" title="词典设置" aria-label="词典设置" @click="showDictionarySettings = true"><Settings2 :size="17" aria-hidden="true" /></button>
        <button type="button" :title="`选择与导出（${selections.length}）`" aria-label="选择与导出" @click="showExport = true">
          <BriefcaseBusiness :size="17" aria-hidden="true" /><span v-if="selections.length" class="reader-view__count">{{ selections.length }}</span>
        </button>
        <button type="button" title="墨水屏模式" aria-label="墨水屏模式" :aria-pressed="einkMode" @click="toggleEinkMode"><Moon :size="17" aria-hidden="true" /></button>
        <button v-if="session.paused" type="button" title="继续分析" aria-label="继续分析" @click="emit('continue')"><LoaderCircle :size="17" aria-hidden="true" /></button>
        <button v-if="session.progress.failed" type="button" :disabled="retrying" title="重试失败单元" aria-label="重试失败单元" @click="emit('retry')"><RotateCcw :size="17" aria-hidden="true" /></button>
        <MorphologyLayoutToggle :docked="morphologyLayout.docked.value" :narrow="morphologyLayout.mode.value === 'sheet'" @toggle="morphologyLayout.toggle" />
      </div>
    </Teleport>

    <div v-if="targetSync.targetError.value" class="reader-view__lookup-error" role="alert">
      <span>查词加载失败：{{ targetSync.targetError.value }}</span>
      <button type="button" @click="void targetSync.syncTargets(true)">重试</button>
    </div>

    <div
      class="reader-view__workspace"
      :class="{ 'reader-view__workspace--panel': morphologyLayout.active.value && morphologyLayout.mode.value === 'panel' }"
      @transitionend="virt.handleWorkspaceTransitionEnd"
    >
      <div
        ref="scrollElement"
        class="reader-view__scroll"
        @scroll.passive="handleScroll"
        @mouseup="interaction.captureSelection"
        @keyup="interaction.captureSelection"
        @copy="interaction.copySelection"
      >
        <main
          class="reader-view__content"
          :style="{
            '--reader-text-width': `${appearance.contentWidth}px`,
            fontFamily: effectiveFontFamily,
            fontSize: `${appearance.fontSize}px`,
            lineHeight: appearance.lineHeight,
            letterSpacing: `${appearance.letterSpacing}em`,
            '--reader-paragraph-gap': `${appearance.paragraphGap}px`,
          }"
        >
          <div class="reader-row-layer" :style="{ height: `${virt.virtualizer.value.getTotalSize()}px` }">
            <section
              v-for="visible in virt.visibleRows.value"
              :key="visible.row.key"
              :ref="(node) => virt.measureRow(node, visible.row.key)"
              class="reader-row"
              :data-index="visible.item.index"
              :style="{ transform: `translateY(${visible.item.start - 42}px)` }"
              @dblclick="visible.row.kind === 'text' && interaction.handleParagraphDoubleClick(visible.row, $event)"
            >
              <div class="reader-row__body">
                <ReaderImageBlock
                  v-if="visible.row.kind === 'image'"
                  :items="visible.row.items"
                  :layout="visible.row.layout"
                  class="reader-view__image"
                  @settled="virt.measureSettledImage(visible.row.key)"
                />
                <section
                  v-else
                  class="reader-view__paragraph"
                  :class="{
                    'reader-view__heading': visible.row.heading,
                    'reader-view__paragraph--split-before': targetSync.rowAfterCapsules(visible.row).length > 0,
                    'reader-view__paragraph--analyzing': targetSync.visibleRowStates.value.get(visible.row.key)?.kind === 'analyzing',
                    'reader-view__paragraph--failed': targetSync.visibleRowStates.value.get(visible.row.key)?.kind === 'failed',
                  }"
                  :style="{
                    paddingTop: virt.paragraphSyntaxMetrics[visible.row.key]?.topPadding ? `${virt.paragraphSyntaxMetrics[visible.row.key].topPadding + 6}px` : undefined,
                    paddingBottom: virt.paragraphSyntaxMetrics[visible.row.key]?.bottomPadding ? `${virt.paragraphSyntaxMetrics[visible.row.key].bottomPadding + 6}px` : undefined,
                  }"
                  :data-char-start="visible.row.paragraph.charRange[0]"
                  :data-block-id="visible.row.paragraph.id"
                  @mousedown="interaction.handleParagraphMouseDown(visible.row, $event)"
                  @click="interaction.handleParagraphClick(visible.row, $event)"
                >
                  <div :ref="(node) => virt.setParagraphStageRef(visible.row.key, node)" class="reader-view__paragraph-stage">
                    <ParagraphSyntaxOverlay
                      v-if="syntaxCorpus && targetSync.paragraphNeedsSyntaxOverlay(visible.row) && targetSync.visibleSyntaxSlices.value.get(visible.row.key)"
                      :container="virt.paragraphStageElements[visible.row.key] ?? null"
                      :corpus="syntaxCorpus"
                      :para-range="targetSync.rowOverlayParaRange(visible.row)"
                      :slice="targetSync.visibleSyntaxSlices.value.get(visible.row.key)!"
                      :focus="activeSyntaxFocus"
                      :hovered-highlight-ranges="hoveredSyntaxRanges"
                      :external-hovered-edge-key="hoveredSyntaxEdgeKey"
                      :active-construction="activeConstructionHighlight"
                      :options="syntaxOptions"
                      :layout-version="syntaxLayoutVersion"
                      :base-line-height-px="appearance.fontSize * (visible.row.heading ? 1.25 : 1) * appearance.lineHeight"
                      :reset-metrics-on-unmount="true"
                      @focus-range="pinnedGrammarKey = null; void focusSyntaxRange($event, { scrollIntoView: false })"
                      @select-grammar="void selectGrammarEntity($event)"
                      @hover-edge="hoveredSyntaxEdgeKey = $event"
                      @hover-ranges="hoveredSyntaxRanges = $event"
                      @metrics="virt.updateParagraphSyntaxMetrics(visible.row.key, $event)"
                    />
                    <component
                      :is="visible.row.heading ? 'h2' : 'p'"
                      class="reader-view__paragraph-text"
                      :style="{ lineHeight: virt.paragraphLineHeightStyle(visible.row.key) }"
                      @pointerleave="clearBodySyntaxHover($event)"
                    >
                      <template v-for="capsule in targetSync.rowBeforeCapsules(visible.row)" :key="capsule.key">
                        <ReaderCapsule
                          :grouped="Boolean(capsule.capsuleKey)"
                          :merged="Boolean(mergedHit && capsule.capsuleKey === mergedHit.key)"
                          :active-ranges="activeRangesForCapsule(capsule)"
                          :runs="capsule.runs"
                          @pointerleave="leaveCapsule"
                        ><template #default="{ part }"><span
                              class="reader-capsule__part"
                              :class="[
                                {
                                  'reader-capsule__part--lookup': part.hit,
                                  'reader-capsule__part--merging':
                                    interaction.highlightedRange.value
                                    && part.range[0] < interaction.highlightedRange.value[1]
                                    && part.range[1] > interaction.highlightedRange.value[0],
                                },
                                findMatchClass(part.range),
                              ]"
                              :data-part-key="part.key"
                              :data-detail-role="part.detailRole"
                              :data-touch-brush="part.hit && part.hit.target.decision !== 'grammar' || part.detail || part.hit && builtinParticleForHit(part.hit) ? part.key : undefined"
                              :data-char-start="part.range[0]"
                              :data-char-end="part.range[1]"
                              :data-find-active="findMatchClass(part.range) === 'reader-find-match--active' ? 'true' : undefined"
                              :data-lookup-key="part.hit ? `${part.hit.unit.unit.unit_id}:${part.hit.target.parent_outer_id || part.hit.target.id}` : undefined"
                              @pointerenter="handlePartPointerEnter(part, $event, visible.row)"
                              @pointerleave="handlePartPointerLeave"
                              @pointerdown="(interaction.touchBrush.start($event), interaction.startMerge(part, visible.row.paragraph, $event))"
                              @click="interaction.clickPart(part, $event, visible.row)"
                            >{{ part.text }}</span></template></ReaderCapsule><span
                          v-if="virt.capsuleStrutStyle(visible.row.key, capsule)"
                          class="reader-line-strut"
                          aria-hidden="true"
                          :style="virt.capsuleStrutStyle(visible.row.key, capsule)"
                        />
                      </template>
                    </component>
                  </div>
                  <div
                    v-if="targetSync.rowAfterCapsules(visible.row).length === 0 && targetSync.visibleRowStates.value.get(visible.row.key)?.kind === 'failed'"
                    class="reader-view__paragraph-failed"
                  >
                    <span>该段分析失败</span>
                    <button type="button" :disabled="retrying" @click.stop="targetSync.retryFailedRow(visible.row.key)">
                      {{ retrying ? "重试中" : "重试此段" }}
                    </button>
                  </div>
                </section>
              </div>
            </section>
          </div>
        </main>
      </div>

      <div v-if="morphologyLayout.active.value && morphologyLayout.mode.value === 'sheet'" class="reader-sheet-guard" :style="{ bottom: `${sheetHeight}px` }" aria-hidden="true" @pointerdown.stop />
      <div
        ref="sheetElement"
        class="reader-view__layout-pane"
        :class="{
          'reader-view__layout-pane--dragging': sheetDragging,
          'reader-view__layout-pane--panel': morphologyLayout.mode.value === 'panel',
          'reader-view__layout-pane--sheet': panelExpanded && morphologyLayout.mode.value === 'sheet',
        }"
        data-morphology-layout-shell="reader"
        :style="panelExpanded && morphologyLayout.mode.value === 'sheet' ? { height: `${sheetHeight}px` } : undefined"
        @pointerdown.self="morphologyLayout.docked.value && closeLookup()"
      >
        <button
          v-if="morphologyLayout.active.value && morphologyLayout.mode.value === 'sheet'"
          type="button"
          class="reader-view__sheet-handle"
          aria-label="展开或收起词典、活用与接续面板"
          @pointerdown="startSheetDrag"
          @pointermove="moveSheetDrag"
          @pointerup="finishSheetDrag"
          @pointercancel="finishSheetDrag"
          @keydown="sheetKeydown"
        >
          <span />
        </button>
        <Transition name="reader-dock" @after-leave="finishPanelClose">
          <div
            v-show="morphologyLayout.mode.value === 'modal' || morphologyLayout.active.value"
            class="reader-view__layout-scroll"
            data-explanation-scroll
            :class="{ 'reader-view__layout-scroll--modal': morphologyLayout.mode.value === 'modal' }"
          >
            <div
              class="reader-view__layout-content"
              data-explanation-flow
              :class="{ 'reader-view__layout-content--modal': morphologyLayout.mode.value === 'modal' }"
            >
              <ReaderExplanationDock
                :docked="morphologyLayout.docked.value"
                :active="Boolean(lookup.activeState.value)"
                :panel-ids="{
                  construction: 'reader-construction-detail',
                  primary: 'reader-dictionary',
                  particlePrimary: 'reader-particle-dictionary',
                  component: 'reader-component-dictionary',
                  particleComponent: 'reader-component-particle-dictionary',
                  detail: 'reader-morphology-detail',
                  connection: 'reader-morphology-connection',
                }"
                :lookup-placement="lookupPosition"
                :component-placement="componentPosition"
                :detail-placement="detailPosition"
                :connection-placement="connectionPosition"
                :headword="lookup.activeState.value?.surface"
                :lookup="lookup.activeLookup.value"
                :source-presentation="lookup.activeSourcePresentation.value"
                :syntax-identity="activeSyntaxHeaderIdentity"
                :loading="lookup.lookupLoading.value"
                :lookup-error="lookup.lookupError.value"
                :lookup-history="lookup.lookupHistory.value"
                :related-word="lookup.relatedWord.value"
                :active-particle="lookup.activeParticle.value"
                :suppress-particle-popover="suppressParticlePopover"
                :active-detail="lookup.activeDetail.value"
                :component-hit-active="Boolean(lookup.componentHit.value)"
                :component-headword="lookup.componentWord.value || lookup.componentHit.value?.target.surface"
                :component-lookup="lookup.componentLookup.value"
                :component-source-presentation="lookup.componentWord.value ? null : lookup.componentSourcePresentation.value"
                :component-particle="lookup.componentParticle.value"
                :component-busy="lookup.componentBusy.value"
                :component-error="lookup.componentError.value"
                :component-history="lookup.componentHistory.value"
                :word-state="lookup.wordState.value"
                :active-construction-view="activeConstructionView"
                :active-grammar-resolution="activeGrammarResolution"
                :chain-summaries="chainSummaries"
                :summary-visible="Boolean(chainOverview)"
                :primary-tooltip-visible="!activeHit || activeHit.target.decision !== 'grammar' || Boolean(builtinParticleForHit(activeHit))"
                :show-component-context="true"
                @enter="cancelCloseLookup"
                @leave="scheduleCloseLookup"
                @close="closeLookup()"
                @back="lookup.goBack()"
                @select-form="lookup.selectForm($event)"
                @navigate="void lookup.navigateWord($event)"
                @back-component="lookup.backComponent()"
                @select-component-form="lookup.selectComponentForm($event)"
                @navigate-component="void lookup.navigateComponent($event)"
                @mark-word="void lookup.markWord($event)"
                @focus-range="pinnedGrammarKey = null; void focusSyntaxRange($event, { scrollIntoView: true })"
                @hover-ranges="hoveredSyntaxRanges = $event"
                @select-grammar="void selectGrammarEntity($event)"
                @clear-pin="pinnedGrammarKey = null"
                @connection-resize="refreshLookupPosition()"
                @select-connection-part="interaction.selectConnectionPart($event)"
                @select-morphology-group="selectMorphologyGroup($event)"
                @hover-connection-part-range="hoverConnectionPartRange($event)"
              />
            </div>
          </div>
        </Transition>
      </div>
    </div>

    <ReaderProgressBar
      :percent="estimate.percent"
      :current-chapter="currentChapter"
      :remaining-label="`剩余 ${estimate.remainingCharacters} 字符`"
      :completion-label="estimate.completionLabel"
    />
    <div v-if="pendingLookupRequest" class="reader-pending-lookup" role="status" aria-live="polite">
      <span>当前段落分析中，完成后自动查词</span>
      <button type="button" @click="pendingLookupRequest = null">关闭</button>
    </div>
    <div v-if="interaction.pendingSelection.value" class="reader-selection-action">
      <span>已选择 {{ interaction.pendingSelection.value.end - interaction.pendingSelection.value.start }} 字符</span>
      <button type="button" class="reader-selection-action__cancel" @click="interaction.clearPendingSelection">取消</button>
      <button type="button" @click="void interaction.lookupPendingSelection()">查词</button>
      <button type="button" @click="interaction.savePendingSelection">保存选择</button>
    </div>

    <ReaderFindModal
      ref="findModalRef"
      :show="showFind"
      :query="findQuery"
      :status-label="findStatusLabel"
      :has-matches="findMatches.length > 0"
      @close="closeFind"
      @update:query="findQuery = $event"
      @clear="clearFind"
      @navigate="navigateFind($event)"
    />
    <ReaderNavigationPanel
      :show="showNavigation"
      :chapters="readerDocument.chapters"
      :current-id="readerDocument.chapters.find((item) => item.title === currentChapter)?.id"
      @close="showNavigation = false"
      @navigate="navigate"
    />
    <ReaderSettingsModals
      :show-appearance="showAppearance"
      :appearance="appearance"
      :show-ruby-menu="showRubyMenu"
      :show-syntax-menu="showSyntaxMenu"
      :syntax-options="syntaxOptions"
      :show-dictionary-settings="showDictionarySettings"
      :dictionary-settings="dictionarySettings"
      @close-appearance="showAppearance = false"
      @update-appearance="emit('updateAppearance', $event)"
      @close-ruby-menu="showRubyMenu = false"
      @update-ruby-mode="emit('updateAppearance', { ...appearance, rubyMode: $event })"
      @close-syntax-menu="showSyntaxMenu = false"
      @update-syntax-options="updateSyntaxOptions"
      @close-dictionary-settings="showDictionarySettings = false"
      @reorder-dictionaries="void lookup.setDictionaryOrder($event)"
      @dictionaries-changed="void lookup.refreshDictionaryOrder()"
    />
    <ExportPanel
      :show="showExport"
      :selections="selections"
      @close="showExport = false"
      @remove="emit('removeSelection', $event)"
      @clear-all="emit('clearSelections')"
      @update-note="updateSelection"
      @export="exportSelections"
    />
  </section>
</template>

<style scoped>
.reader-view {
  --reader-side-panel-width: clamp(340px, 32vw, 400px);
  position: relative;
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  background: var(--bg-primary);
  color: var(--text-primary);
}
.reader-view__workspace {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 0;
  grid-template-rows: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  flex: 1;
  transition: grid-template-columns 220ms cubic-bezier(0.2, 0, 0, 1);
}
.reader-view__workspace--panel {
  grid-template-columns: minmax(0, 1fr) var(--reader-side-panel-width);
}
@media (min-width: 961px) {
  .reader-row__body {
    width: min(var(--reader-text-width), calc(100vw - var(--reader-side-panel-width) - 64px));
    min-width: min(var(--reader-text-width), calc(100vw - var(--reader-side-panel-width) - 64px));
  }
}
.reader-view__layout-pane { display: contents; }
.reader-view__layout-pane--panel {
  display: flex;
  grid-column: 2;
  grid-row: 1;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
  overflow: hidden;
  overscroll-behavior: contain;
  border-left: 1px solid var(--border-color);
  background: var(--bg-primary);
  scrollbar-width: thin;
}
.reader-view__layout-pane--sheet {
  position: fixed;
  z-index: 1005;
  inset: auto 12px 0;
  display: flex;
  min-height: 0;
  flex-direction: column;
  overflow: hidden;
  overscroll-behavior: contain;
  border: 1px solid var(--border-color);
  border-radius: 16px 16px 0 0;
  background: #fff;
  scrollbar-width: thin;
}
.reader-view__layout-content { display: flex; width: calc(var(--reader-side-panel-width) - 1px); min-width: calc(var(--reader-side-panel-width) - 1px); flex: 0 0 auto; flex-direction: column; }
.reader-view__layout-content--modal { display: contents; }
.reader-view__layout-scroll { flex: 1 1 auto; min-height: 0; min-width: 0; overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: thin; }
.reader-view__layout-scroll--modal { display: contents; }
.reader-view__layout-pane--sheet .reader-view__layout-content { width: 100%; min-width: 0; }
.reader-dock-enter-active,
.reader-dock-leave-active { transition: opacity 180ms ease, transform 180ms ease; }
.reader-dock-enter-from,
.reader-dock-leave-to { opacity: 0; }
.reader-view__layout-pane--panel .reader-dock-enter-from,
.reader-view__layout-pane--panel .reader-dock-leave-to { transform: translateX(14px); }
.reader-view__layout-pane--sheet .reader-dock-enter-from,
.reader-view__layout-pane--sheet .reader-dock-leave-to { transform: translateY(14px); }
.reader-view__sheet-handle {
  position: relative;
  z-index: 1012;
  display: grid;
  box-sizing: border-box;
  height: 22px;
  min-height: 22px;
  flex: 0 0 22px;
  place-items: center;
  padding: 0;
  border: 0;
  background: var(--bg-primary);
  touch-action: none;
  cursor: grab;
}
.reader-view__sheet-handle:focus-visible { outline: 2px solid var(--accent-color); outline-offset: -3px; }
.reader-sheet-guard { position: fixed; z-index: 1004; left: 12px; right: 12px; height: 32px; }
.reader-view__sheet-handle:active { cursor: grabbing; }
.reader-view__sheet-handle span { width: 36px; height: 4px; border-radius: 2px; background: var(--text-muted); }
.reader-view__actions { display: flex; align-items: center; gap: 4px; }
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
.reader-view__lookup-error {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 6px 14px;
  color: var(--novelty-high-text);
  font-size: 0.75rem;
}
.reader-view__lookup-error span { min-width: 0; overflow-wrap: anywhere; }
.reader-view__lookup-error button { flex: 0 0 auto; border: 0; background: transparent; color: var(--accent-color); cursor: pointer; }
.reader-view__chapter { max-width: 170px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 0.75rem; }
.reader-view__count { font-size: 0.65rem; }
.reader-find-match { border-radius: 2px; background: color-mix(in srgb, var(--accent-color) 18%, transparent); }
.reader-find-match--active { border-radius: 2px; background: var(--accent-color); color: var(--bg-primary); }
.reader-view__scroll { min-height: 0; flex: 1; overflow: auto; overflow-anchor: none; scrollbar-gutter: stable; padding: 42px 24px 92px; }
.reader-view__content { width: 100%; margin: 0 auto; color: var(--text-primary); font-family: var(--font-ja); }
.reader-row-layer { position: relative; width: 100%; }
.reader-row { position: absolute; top: 0; left: 0; width: 100%; }
.reader-row__body { width: 100%; max-width: var(--reader-text-width); margin: 0 auto; }
.reader-view__paragraph { position: relative; margin: 0 0 var(--reader-paragraph-gap, 20px); }
.reader-view__paragraph--split-before { margin-bottom: 4px; }
.reader-view__paragraph--analyzing::before,
.reader-view__paragraph--failed::before {
  position: absolute;
  top: 4px;
  bottom: 4px;
  left: -10px;
  width: 2px;
  border-radius: 999px;
  content: "";
  pointer-events: none;
}
.reader-view__paragraph--analyzing::before { background: color-mix(in srgb, var(--accent-color) 42%, transparent); animation: reader-paragraph-pulse 1.5s ease-in-out infinite; }
.reader-view__paragraph--failed::before { background: var(--novelty-high-text); }
.reader-view__paragraph-failed { display: inline-flex; align-items: center; gap: 8px; margin-top: 6px; color: var(--novelty-high-text); font-size: 0.74rem; }
.reader-view__paragraph-failed button { padding: 2px 8px; border: 1px solid var(--border-color); border-radius: 999px; background: var(--bg-primary); color: var(--text-primary); cursor: pointer; font-size: 0.72rem; }
.reader-view__paragraph-failed button:hover:not(:disabled) { border-color: var(--accent-color); color: var(--accent-color); }
.reader-pending-lookup {
  position: fixed;
  z-index: 41;
  bottom: 56px;
  left: 50%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 12px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-sm);
  transform: translateX(-50%);
  color: var(--text-secondary);
  font-size: 0.74rem;
  white-space: nowrap;
}
.reader-pending-lookup button { border: 0; background: transparent; color: var(--accent-color); cursor: pointer; font-size: 0.74rem; }
@keyframes reader-paragraph-pulse { 50% { opacity: 0.35; } }
.reader-view__paragraph-stage { position: relative; }
.reader-view__paragraph-text { position: relative; z-index: 1; }
.reader-line-strut { display: inline-block; width: 0; overflow: hidden; font-size: 0; line-height: 0; pointer-events: none; user-select: none; }
.reader-view__paragraph p,
.reader-view__paragraph h2 { white-space: pre-wrap; overflow-wrap: anywhere; }
.reader-view__heading { margin-top: 34px; }
.reader-view__heading h2 { margin-bottom: 18px; color: var(--accent-color); font-size: 1.25em; font-weight: 600; }
.reader-view__image { max-width: 100%; margin: 24px auto; }
.reader-capsule__part--lookup { cursor: pointer; touch-action: pan-y; }
.reader-capsule__part--merging { background: var(--accent-light); text-decoration: underline; text-decoration-color: var(--accent-color); }
.reader-capsule__part { white-space: pre-wrap; }
.reader-selection-action {
  position: fixed;
  z-index: 42;
  bottom: 56px;
  left: 50%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 10px 7px 13px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-sm);
  transform: translateX(-50%);
  color: var(--text-secondary);
  font-size: 0.75rem;
}
.reader-selection-action button { padding: 5px 9px; border: 0; border-radius: 999px; background: var(--accent-color); color: #fff; cursor: pointer; font-size: 0.74rem; }
.reader-selection-action__cancel { background: transparent !important; color: var(--text-secondary) !important; }
@media (max-width: 700px) {
  .reader-view__chapter { display: none; }
  .reader-view__scroll { padding-inline: 16px; }
}
@media (prefers-reduced-motion: reduce) {
  .reader-view__workspace { transition: none; }
  .reader-view__paragraph--analyzing::before { animation: none; }
  .reader-dock-enter-active,
  .reader-dock-leave-active { transition: none; }
}
</style>
