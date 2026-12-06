<script lang="ts">
import type { DictionaryLookup as SharedDictionaryLookup } from "../../types";
import type { CapsuleActiveRange as SharedCapsuleActiveRange } from "../../reader/capsuleRuns";

// 模块级共享冻结空数组，避免每次父组件重渲染生成新 [] 破坏数百个 ReaderCapsule 的浅比较。
const EMPTY_ACTIVE_RANGES: SharedCapsuleActiveRange[] = Object.freeze(
  [],
) as unknown as SharedCapsuleActiveRange[];

// 前端查词结果有界 LRU（容量 512）及并发请求去重表，实现二次点击/悬停 < 1 ms 响应。
const LOOKUP_RESULT_LRU_LIMIT = 512;
const FRONTEND_UNIT_LRU_LIMIT = 64;
const lookupResultCache = new Map<string, SharedDictionaryLookup>();
const inflightLookupMap = new Map<string, Promise<SharedDictionaryLookup>>();

function getCachedLookupResult(key: string): SharedDictionaryLookup | undefined {
  const cached = lookupResultCache.get(key);
  if (!cached) return undefined;
  lookupResultCache.delete(key);
  lookupResultCache.set(key, cached);
  return cached;
}

function setCachedLookupResult(key: string, value: SharedDictionaryLookup) {
  if (lookupResultCache.has(key)) lookupResultCache.delete(key);
  lookupResultCache.set(key, value);
  while (lookupResultCache.size > LOOKUP_RESULT_LRU_LIMIT) {
    const oldest = lookupResultCache.keys().next().value;
    if (oldest === undefined) break;
    lookupResultCache.delete(oldest);
  }
}
</script>

<script setup lang="ts">
import { convertFileSrc } from "@tauri-apps/api/core";
import { useVirtualizer, type Virtualizer } from "@tanstack/vue-virtual";
import {
  BriefcaseBusiness,
  ChevronDown,
  ChevronUp,
  ListTree,
  LoaderCircle,
  Moon,
  RotateCcw,
  Search,
  Settings2,
  Type,
  X,
} from "@lucide/vue";
import GraphHubIcon from "../common/GraphHubIcon.vue";
import RubyWingIcon from "../common/RubyWingIcon.vue";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  shallowReactive,
  shallowRef,
  watch,
} from "vue";
import TooltipPanel from "../TooltipPanel.vue";
import DictionarySettingsPanel from "../dictionary/DictionarySettingsPanel.vue";
import ExportPanel from "../ExportPanel.vue";
import ReaderAppearancePanel from "./ReaderAppearancePanel.vue";
import RubyModeMenu from "./RubyModeMenu.vue";
import ReaderCapsule from "./ReaderCapsule.vue";
import ReaderMorphologySummary from "./ReaderMorphologySummary.vue";
import ParticleGrammarPopover from "../grammar/ParticleGrammarPopover.vue";
import MorphologyLayoutToggle from "../explanation/MorphologyLayoutToggle.vue";
import ParagraphSyntaxOverlay from "./syntax/ParagraphSyntaxOverlay.vue";
import ReaderGrammarPanel from "./syntax/ReaderGrammarPanel.vue";
import ReaderSyntaxMenu from "./syntax/ReaderSyntaxMenu.vue";
import {
  DEFAULT_READER_SYNTAX_OPTIONS,
  L7SessionIndex,
  buildSyntaxPanelView,
  hasActiveSyntaxDecoration,
  loadSyntaxDisplayOptions,
  resolveL7Focus,
  resolveSentenceHoverPreviewRange,
  saveSyntaxDisplayOptions,
  type CharRange,
  type L7CorpusIndex,
  type L7FocusContext,
  type ParagraphL7Slice,
  type ParagraphSyntaxMetrics,
  type SyntaxDisplayOptions,
} from "../../reader/syntax";
import { useMorphologyLayout } from "../../explanation/morphologyLayout";
import { useExplanationSheet } from "../../composables/useExplanationSheet";
import { useTouchBrush } from "../../composables/useTouchBrush";
import ReaderMorphologyEntry from "./ReaderMorphologyEntry.vue";
import ReaderConstructionEntry from "./ReaderConstructionEntry.vue";
import {
  resolveConstructionFocus,
  resolveUnifiedGrammarFocus,
} from "../../reader/construction";
import { morphologyLocalTransition } from "../../reader/morphologyBubble";
import ReaderConnectionTree from "./ReaderConnectionTree.vue";
import { capsulesForParts, componentForRange } from "../../reader/capsuleProjection";
import { splitCapsulesAtOffset } from "../../reader/capsuleRuns";
import type { CapsuleActiveRange } from "../../reader/capsuleRuns";
import { grammarMorphemeLookup } from "../../grammar/particleEntries";
import ReaderExplanationBubble from "./ReaderExplanationBubble.vue";
import ReaderImageBlock from "./ReaderImageBlock.vue";
import ReaderNavigationPanel from "./ReaderNavigationPanel.vue";
import ReaderProgressBar from "./ReaderProgressBar.vue";
import ReaderSurface from "./ReaderSurface.vue";
import { isTauri } from "@tauri-apps/api/core";
import { nlpRequest } from "../../services/nlp";
import { hasLocalNlpRuntime, isWebWasmMode } from "../../services/runtime";
import { getMountedDictsSnapshot, subscribeWebDriver } from "../../services/webWasmDriver";
import { readerRequest } from "../../services/reader";
import {
  isSessionGenerationError,
  matchesSessionGeneration,
  type AnalysisUnit,
  type DocumentSession,
  type UnitUpdate,
} from "../../reader/session";
import {
  buildReaderRows,
  rowCharacterOffset,
  rowIndexForOffset,
  type ReaderRow,
  type ReaderTextRow,
} from "../../reader/rows";
import { findTextMatches, type FindMatch } from "../../reader/find";
import { readingEstimate, type ReaderAppearance } from "../../reader/reading";
import {
  effectiveReaderContentWidth,
  estimateReaderRow,
  resolveReaderRowMeasurement,
} from "../../reader/virtualization";
import { computeCoreViewportRange } from "../../reader/viewportRange";
import {
  dictionaryLookupFromSearch,
  kanjiRubySegments,
  readerCapsuleRanges,
  readerChains,
  readerMorphologyHits,
  readerRubyAnnotations,
  readerTargetPresentation,
  type ReaderMorphologyDetail,
  type ReaderMorphologyHit,
} from "../../reader/lookupPresentation";
import {
  constrainMergeRange,
  mergedLookupTarget,
  selectionExcludedRanges,
} from "../../reader/mergeLookup";
import {
  explanationPanelWidth,
  measureIntrinsicPanel,
  placeExplanationPanels,
  placeMorphologyPanels,
  snapshotRect,
  type Size,
} from "../../explanation/geometry";
import { EXPLANATION_CLOSE_GRACE_MS } from "../../explanation/closeGrace";
import {
  resourceKey,
  type LibraryBook,
  type LibraryResource,
} from "../../reader/library";
import type { ReaderDocument, ReaderTextBlock } from "../../reader/document";
import type { DictionaryLookup, DictionarySettings } from "../../types";
import type { QueryOutput, UnifiedDocument } from "../../types/nlp";
import type { SavedSelection } from "../../types/reader";
import "../../styles/eink.css";

interface LookupTarget {
  id: string;
  parent_outer_id: string | null;
  char_range: [number, number];
  surface: string;
  morpheme_ids: string[];
  lexical_core_ids: string[];
  source_formation_ids: string[];
  lookup_forms: { kind: string; form: string; reading: string | null }[];
  reading_evidence: string[];
  decision: string;
  reason: string;
}

interface LookupGroup {
  outer_targets: LookupTarget[];
  inner_targets: LookupTarget[];
  grammar_targets: {
    char_range: [number, number];
    display_form: string;
    normalized_form: string;
  }[];
  coverage_status: string;
}

interface UnitLookup {
  sessionId: string;
  generation: number;
  unit: UnitUpdate;
  contextOffset: number;
  group: LookupGroup;
  range: [number, number];
  capsules: { key: string; range: [number, number] }[];
  morphology: ReaderMorphologyHit[];
}

interface TargetHit {
  key: string;
  unit: UnitLookup;
  target: LookupTarget;
  range: [number, number];
  children: LookupTarget[];
  selectionDocument?: UnifiedDocument;
}

interface TextPart {
  key: string;
  text: string;
  annotation?: { char_range: [number, number]; reading: string };
  range: [number, number];
  hit: TargetHit | null;
  detail: ReaderMorphologyDetail | null;
  detailRole?: "stem" | "grammar";
  detailRange?: [number, number];
  capsuleKey: string | null;
}

interface TextCapsule {
  key: string;
  capsuleKey: string | null;
  parts: TextPart[];
  runs: TextRun[];
}

interface TextRun {
  key: string;
  reading?: string;
  parts: TextPart[];
}

interface MergeDrag {
  pointerId: number;
  source: HTMLElement;
  block: ReaderTextBlock;
  start: TextPart;
  end: TextPart;
  x: number;
  y: number;
  moved: boolean;
  unit: UnitLookup;
  free: boolean;
  anchor: number;
  focus: number;
}

interface SelectionDraft {
  start: number;
  end: number;
  surface: string;
  baseForm: string;
  reading: string;
}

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
const showNavigation = ref(false);
const showAppearance = ref(false);
const showRubyMenu = ref(false);
const showSyntaxMenu = ref(false);
const showExport = ref(false);
const showDictionarySettings = ref(false);
const syntaxOptions = ref<SyntaxDisplayOptions>(
  loadSyntaxDisplayOptions(DEFAULT_READER_SYNTAX_OPTIONS),
);
const syntaxEnabled = computed(() => hasActiveSyntaxDecoration(syntaxOptions.value));
const syntaxIndex = new L7SessionIndex({ includePhenomena: false });
const syntaxCorpus = shallowRef<L7CorpusIndex | null>(null);
const syntaxIndexVersion = ref(0);
const syntaxLayoutVersion = ref(0);
const syntaxFocusRange = shallowRef<CharRange | null>(null);
const hoveredSyntaxRanges = shallowRef<CharRange[] | null>(null);
const hoveredSyntaxEdgeKey = ref<string | null>(null);
const activeDiagram = shallowRef<{ sentenceKey: string; rowKey: string } | null>(null);
const paragraphSyntaxMetrics = reactive<Record<string, ParagraphSyntaxMetrics>>({});
const paragraphStageElements = shallowReactive<Record<string, HTMLElement>>({});
const diagramHeights = reactive<Record<string, number>>({});
const morphologyLayout = useMorphologyLayout();
const panelExpanded = ref(false);
const { element: sheetElement, height: sheetHeight, dragging: sheetDragging,
  startDrag: startSheetDrag, moveDrag: moveSheetDrag, endDrag: finishSheetDrag, handleKey: sheetKeydown } = useExplanationSheet(morphologyLayout);
const showFind = ref(false);
const findQuery = ref("");
const findActiveIndex = ref(0);
const findInput = ref<HTMLInputElement | null>(null);
const einkMode = ref(false);
const groups = shallowRef(new Map<string, UnitLookup>());
const pendingTargets = new Set<string>();
let requestedRange = "";
let rangeTimer: ReturnType<typeof setTimeout> | undefined;
const targetErrors = shallowRef(new Map<string, string>());
const targetError = computed(() => [...targetErrors.value.values()][0] ?? "");
const activeHit = shallowRef<TargetHit | null>(null);
const componentHit = shallowRef<TargetHit | null>(null);
const activePartRange = shallowRef<[number, number] | null>(null);
const componentQuery = shallowRef<DictionaryLookup | null>(null);
const componentBusy = ref(false);
const componentError = ref("");
const componentWord = ref("");
const componentSearch = shallowRef<QueryOutput | null>(null);
const componentHistory = shallowRef<
  { query: DictionaryLookup; word: string; search: QueryOutput | null }[]
>([]);
const activeDetail = shallowRef<ReaderMorphologyDetail | null>(null);
const activeDetailRole = ref<"stem" | "grammar" | undefined>();
const activeQuery = shallowRef<DictionaryLookup | null>(null);
const lookupSource = shallowRef<HTMLElement | null>(null);
const queryBusy = ref(false);
const queryError = ref("");
const lookupAnchor = shallowRef<ReturnType<typeof snapshotRect> | null>(null);
const lookupCompanion = ref<"component" | "detail" | null>(null);
const lookupPosition = ref({ x: 12, y: 72, width: 420, maxHeight: 480 });
const detailPosition = ref({ x: 12, y: 12, width: 310, maxHeight: 240 });
const connectionPosition = ref({ x: 12, y: 12, width: 310, maxHeight: 280 });
const componentPosition = ref({ x: 12, y: 12, width: 420, maxHeight: 480 });
const relatedWord = ref("");
const relatedSearch = shallowRef<QueryOutput | null>(null);
const dictionaryNames = ref<string[]>([]);
const dictionaryOrder = ref<string[]>([]);
const dictionarySettings = computed<DictionarySettings>(() => ({
  available_dictionaries: dictionaryNames.value,
  dictionary_order: [
    ...dictionaryOrder.value.filter((name) =>
      dictionaryNames.value.includes(name),
    ),
    ...dictionaryNames.value.filter(
      (name) => !dictionaryOrder.value.includes(name),
    ),
  ],
  default_dictionary:
    dictionaryOrder.value[0] ?? dictionaryNames.value[0] ?? null,
}));
const lookupHistory = shallowRef<
  { query: DictionaryLookup; word: string; search: QueryOutput | null }[]
>([]);
let queryGeneration = 0;
let componentGeneration = 0;
let disposed = false;
const wordState = ref<{ known: boolean; exposures: number } | null>(null);
const pendingSelection = ref<SelectionDraft | null>(null);
const pendingLookupRequest = shallowRef<{ charOffset: number; rowKey: string } | null>(null);
const quickSearch = shallowRef<{ surface: string; query: DictionaryLookup | null; busy: boolean; error: string } | null>(null);
let quickSearchGeneration = 0;
const mergeDrag = shallowRef<MergeDrag | null>(null);
const mergedHit = shallowRef<TargetHit | null>(null);
let suppressPartClick = false;
const exposedTargets = new Set<string>();
let hoverTimer: ReturnType<typeof setTimeout> | undefined;
let closeTimer: ReturnType<typeof setTimeout> | undefined;
let pointerPosition: { x: number; y: number } | null = null;
let lookupPositionObserver: ResizeObserver | null = null;
let activeCapsule: HTMLElement | null = null;
let pendingCapsule: HTMLElement | null = null;
let progressTimer: ReturnType<typeof setTimeout> | undefined;
let lastProgressAt = Date.now();

const rows = computed<ReaderRow[]>(() =>
  buildReaderRows(
    props.readerDocument.blocks.filter(
      (block): block is ReaderTextBlock => block.kind !== "image",
    ),
    props.readerDocument,
    resolveImage,
    true,
  ),
);
const prepared = computed(() => props.session.plan.prepared);
const preparedCharacters = computed(() => Array.from(prepared.value.text));
// 整书作者注音按段落区间预索引分桶，消除 partsFor() 中每段排序全书数千条注音的热点。
const paragraphAnnotationsMap = computed(() => {
  const annotations = prepared.value.annotations;
  const map = new Map<string, typeof annotations>();
  if (!annotations.length) return map;
  const sorted = annotations.slice().sort((a, b) => a.char_range[0] - b.char_range[0]);
  let cursor = 0;
  for (const row of rows.value) {
    if (row.kind !== "text") continue;
    const [pStart, pEnd] = row.paragraph.charRange;
    while (cursor < sorted.length && sorted[cursor].char_range[1] <= pStart) {
      cursor += 1;
    }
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
const findMatches = computed<FindMatch[]>(() => {
  return findTextMatches(prepared.value.text, findQuery.value);
});
const findStatusLabel = computed(() => {
  if (!findQuery.value) return "请先输入文本";
  if (!findMatches.value.length) return "未找到";
  return `${findActiveIndex.value + 1} / ${findMatches.value.length}`;
});
const rowElements = new Map<string, HTMLElement>();

function estimateRow(index: number): number {
  const row = rows.value[index];
  const images = row?.kind === "image" ? row.items : [];
  const imageWidth =
    row?.kind === "image" && row.layout === "pair"
      ? images.reduce((total, item) => total + (item.intrinsicWidth ?? 0), 0)
      : images[0]?.intrinsicWidth;
  const metrics = row?.kind === "text" ? paragraphSyntaxMetrics[row.key] : undefined;
  const hasDiagram = row?.kind === "text" && activeDiagram.value?.rowKey === row.key;
  const diagramExtra = hasDiagram ? (diagramHeights[row.key] ?? 220) : 0;
  const splitExtra = row?.kind === "text" && activeDiagramSplit.value?.rowKey === row.key ? 4 : 0;
  const extraHeight =
    (metrics?.topPadding ? metrics.topPadding + 6 : 0)
    + (metrics?.bottomPadding ? metrics.bottomPadding + 6 : 0)
    + diagramExtra
    + splitExtra;
  return estimateReaderRow({
    kind: row?.kind ?? "text",
    heading: row?.kind === "text" && Boolean(row.heading),
    viewportHeight: scrollElement.value?.clientHeight ?? window.innerHeight,
    fontSize: props.appearance.fontSize,
    lineHeight: props.appearance.lineHeight,
    contentWidth: effectiveReaderContentWidth(
      props.appearance.contentWidth,
      window.innerWidth,
      scrollElement.value?.clientWidth,
    ),
    text: row?.kind === "text" ? row.paragraph.text : undefined,
    paragraphGap: props.appearance.paragraphGap,
    extraHeight,
    imageWidth,
    imageHeight:
      images.reduce(
        (height, item) => Math.max(height, item.intrinsicHeight ?? 0),
        0,
      ) || undefined,
    imageLayout: row?.kind === "image" ? row.layout : undefined,
    hasCaption:
      row?.kind === "image" &&
      row.layout !== "symbols" &&
      images.some((item) => Boolean(item.image.title || item.image.alt)),
  });
}

function measureReaderRow(
  element: HTMLElement,
  entry: ResizeObserverEntry | undefined,
  instance: Virtualizer<HTMLElement, HTMLElement>,
): number {
  const index = Number(element.dataset.index);
  const row = rows.value[index];
  const rectHeight = element.isConnected ? element.getBoundingClientRect().height : 0;
  const observedSize = rectHeight > 0 ? rectHeight : entry?.borderBoxSize?.[0]?.blockSize;
  return resolveReaderRowMeasurement({
    kind: row?.kind ?? "text",
    imageState:
      element.querySelector<HTMLElement>("[data-image-state]")?.dataset
        .imageState,
    cachedSize: row ? instance.itemSizeCache.get(row.key) : undefined,
    estimatedSize: row?.kind === "image" ? estimateRow(index) : 0,
    observedSize,
    elementSize: observedSize ?? 0,
  });
}

const virtualizer = useVirtualizer<HTMLElement, HTMLElement>(
  computed(() => ({
    count: rows.value.length,
    getScrollElement: () => scrollElement.value,
    getItemKey: (index: number) => rows.value[index]?.key ?? index,
    estimateSize: estimateRow,
    measureElement: measureReaderRow,
    scrollMargin: 42,
    overscan: 6,
  })),
);
virtualizer.value.shouldAdjustScrollPositionOnItemSizeChange = (
  item,
  _delta,
  instance,
) => item.end <= (scrollElement.value?.scrollTop ?? instance.scrollOffset ?? 0);

// 控制台排版诊断探针：记录 resizeItem、滚动补偿与指标变更序列，便于验证 0 爬行与 0 二次跳跃。
interface LayoutProbeEntry {
  seq: number;
  timeMs: number;
  kind: "resize" | "metrics" | "diagram" | "remeasure";
  rowKey?: string;
  index?: number;
  source?: string;
  prevSize?: number;
  nextSize?: number;
  delta?: number;
  scrollTopBefore?: number;
  scrollTopAfter?: number;
  totalSizeAfter?: number;
  detail?: unknown;
}

const layoutProbeState = {
  liveLog: false,
  seq: 0,
  currentSource: "observer",
  entries: [] as LayoutProbeEntry[],
};

function pushLayoutProbe(entry: Omit<LayoutProbeEntry, "seq" | "timeMs">) {
  const full: LayoutProbeEntry = {
    seq: ++layoutProbeState.seq,
    timeMs: Number(performance.now().toFixed(2)),
    ...entry,
  };
  layoutProbeState.entries.push(full);
  if (layoutProbeState.entries.length > 240) {
    layoutProbeState.entries.shift();
  }
  if (layoutProbeState.liveLog) {
    console.info("[ReadUX:LayoutProbe]", full);
  }
}

const rawVirtualizerResizeItem = virtualizer.value.resizeItem;
virtualizer.value.resizeItem = (index: number, size: number) => {
  const row = rows.value[index];
  const prevSize = row ? virtualizer.value.itemSizeCache.get(row.key) : undefined;
  const scrollTopBefore = scrollElement.value?.scrollTop;
  rawVirtualizerResizeItem(index, size);
  const nextSize = row ? virtualizer.value.itemSizeCache.get(row.key) : size;
  const delta = prevSize !== undefined && nextSize !== undefined ? nextSize - prevSize : undefined;
  if (delta !== 0) {
    pushLayoutProbe({
      kind: "resize",
      rowKey: row?.key,
      index,
      source: layoutProbeState.currentSource,
      prevSize,
      nextSize,
      delta,
      scrollTopBefore,
      scrollTopAfter: scrollElement.value?.scrollTop,
      totalSizeAfter: virtualizer.value.getTotalSize(),
    });
  }
};

function withResizeSource(source: string, fn: () => void) {
  const prev = layoutProbeState.currentSource;
  layoutProbeState.currentSource = source;
  try {
    fn();
  } finally {
    layoutProbeState.currentSource = prev;
  }
}
const currentOffset = ref(props.initialOffset);
const offsetRestored = ref(!props.initialOffset);
const scrollViewportTop = ref(0);
const scrollViewportHeight = ref(0);
const visibleRows = computed(() =>
  virtualizer.value
    .getVirtualItems()
    .map((item) => ({ item, row: rows.value[item.index] }))
    .filter((value) => value.row),
);
const coreViewportRange = computed<[number, number]>(() =>
  computeCoreViewportRange({
    offsetRestored: offsetRestored.value,
    initialOffset: props.initialOffset,
    currentOffset: currentOffset.value,
    scrollTop: scrollViewportTop.value,
    clientHeight: scrollViewportHeight.value || scrollElement.value?.clientHeight || window.innerHeight,
    textLength: preparedCharacters.value.length,
    rows: rows.value,
    virtualItems: visibleRows.value.map(({ item }) => ({
      index: item.index,
      start: item.start,
      end: item.end,
    })),
  }),
);
const visibleRange = computed<[number, number]>(() => {
  if (!offsetRestored.value) {
    const anchor = Math.max(0, props.initialOffset || 0);
    return [anchor, anchor + 2304];
  }
  const ranges = visibleRows.value
    .map(({ row }) => (row.kind === "text" ? row.paragraph.charRange : null))
    .filter((range): range is [number, number] => Boolean(range));
  if (ranges.length === 0) {
    const anchor = Math.max(0, currentOffset.value || props.initialOffset || 0);
    return [Math.max(0, anchor - 768), anchor + 2304];
  }
  return [
    Math.max(0, Math.min(...ranges.map((range) => range[0])) - 768),
    Math.max(...ranges.map((range) => range[1])) + 768,
  ];
});
const estimate = computed(() =>
  readingEstimate(currentOffset.value, preparedCharacters.value.length),
);
const currentChapter = computed(() => {
  const chapters = props.readerDocument.chapters.filter(
    (chapter) => chapter.charOffset <= currentOffset.value,
  );
  return chapters[chapters.length - 1]?.title || "正文";
});
const chainSummaries = computed(() =>
  activeHit.value
    ? readerChains(
        activeHit.value.target,
        activeHit.value.selectionDocument ?? activeHit.value.unit.unit.document,
      )
    : [],
);
const chainOverview = computed(() => {
  const chains = chainSummaries.value;
  const primary =
    chains.find((chain) => chain.role === "词汇核心") ?? chains[0];
  if (!primary) return null;
  const names = chains.flatMap((chain) =>
    chain.formName.split(" · ").filter(Boolean),
  );
  const specific = names.filter((name) => name !== "接续");
  return {
    name:
      [...new Set(specific.length ? specific : names)].join(" · ") ||
      primary.conjugation ||
      primary.role,
    conjugation: primary.conjugation,
    surface:
      activeHit.value?.target.decision === "selection"
        ? activeHit.value.target.surface
        : chains.map((chain) => chain.surface).join(""),
    lemma:
      activeHit.value?.target.decision === "selection"
        ? activeHit.value.target.lookup_forms[0]?.form
        : primary.lookupForm || primary.lemma,
    members: chains.flatMap((chain) =>
      chain.members.map((member) => member.surface),
    ),
  };
});

function sourcePresentationForHit(hit: TargetHit | null) {
  if (!hit) return null;
  const document = hit.selectionDocument ?? hit.unit.unit.document;
  return document ? readerTargetPresentation(hit.target, document) : null;
}

const activeSourcePresentation = computed(() => sourcePresentationForHit(activeHit.value));
const componentSourcePresentation = computed(() => sourcePresentationForHit(componentHit.value));

const activeSyntaxFocus = computed<L7FocusContext | null>(() => {
  if (!syntaxCorpus.value || !syntaxFocusRange.value) return null;
  // 依赖 syntaxIndexVersion 确保增量单元到达后自动重算焦点
  void syntaxIndexVersion.value;
  return resolveL7Focus(syntaxCorpus.value, syntaxFocusRange.value);
});

const activeSyntaxView = computed(() => {
  const focus = activeSyntaxFocus.value;
  if (!focus) return null;
  const unitPlan = props.session.plan.units[focus.unitIndex];
  const unitUpdate = unitPlan ? props.session.units[unitPlan.id] : undefined;
  const explanations = unitUpdate?.document?.application?.explanations ?? [];
  const contextOffset = unitPlan?.context_range[0] ?? 0;
  return buildSyntaxPanelView(focus, explanations, contextOffset, syntaxCorpus.value);
});

const pinnedGrammarKey = shallowRef<string | null>(null);

const activeGrammarResolution = computed(() => {
  void syntaxIndexVersion.value;
  if (!syntaxCorpus.value || relatedWord.value || quickSearch.value) {
    return { mode: "empty" as const, full: null, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: false };
  }
  return resolveUnifiedGrammarFocus({
    constructions: syntaxCorpus.value.constructions,
    constructionByKey: syntaxCorpus.value.constructionByKey,
    relationExplanations: syntaxCorpus.value.relationExplanations,
    relationByKey: syntaxCorpus.value.relationByKey,
    morphologyGroups: syntaxCorpus.value.morphologyGroups,
    morphologyGroupByKey: syntaxCorpus.value.morphologyGroupByKey,
    focusRange: syntaxFocusRange.value,
    pinnedKey: pinnedGrammarKey.value,
    maxBriefHints: 3,
  });
});

const activeConstructionFocus = computed(() => {
  void syntaxIndexVersion.value;
  if (!syntaxCorpus.value || !syntaxFocusRange.value || relatedWord.value || quickSearch.value) {
    return { primary: null, primaryHitRole: null, argumentEntries: [], activeOccurrence: null };
  }
  return resolveConstructionFocus(
    syntaxCorpus.value.constructions,
    syntaxCorpus.value.constructionByKey,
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
  relatedWord.value ? null : activeSyntaxView.value?.headerIdentity ?? null,
);

const activeDiagramSentence = computed(() => {
  if (!activeDiagram.value || !syntaxCorpus.value) return null;
  void syntaxIndexVersion.value;
  return syntaxCorpus.value.sentenceByKey.get(activeDiagram.value.sentenceKey) ?? null;
});

const activeDiagramSplit = computed(() => {
  const diag = activeDiagram.value;
  const sent = activeDiagramSentence.value;
  if (!diag || !sent) return null;
  const capsules = visibleCapsules.value.get(diag.rowKey);
  if (!capsules?.length) return null;
  const row = rows.value.find((r): r is ReaderTextRow => r.kind === "text" && r.key === diag.rowKey);
  if (!row) return null;
  const sentEnd = sent.globalRange[1];
  if (sentEnd >= row.paragraph.charRange[1]) return null;
  const { before, after } = splitCapsulesAtOffset(capsules, sentEnd);
  const hasVisibleAfter = after.some((c) => c.parts.some((p) => !/^\s*$/u.test(p.text)));
  if (!before.length || !hasVisibleAfter) return null;
  return {
    rowKey: diag.rowKey,
    before,
    after,
    paraBeforeRange: [row.paragraph.charRange[0], sentEnd] as CharRange,
  };
});

function rowBeforeCapsules(row: ReaderTextRow): TextCapsule[] {
  if (activeDiagramSplit.value?.rowKey === row.key) {
    return activeDiagramSplit.value.before;
  }
  return visibleCapsules.value.get(row.key) ?? [];
}

function rowAfterCapsules(row: ReaderTextRow): TextCapsule[] {
  if (activeDiagramSplit.value?.rowKey === row.key) {
    return activeDiagramSplit.value.after;
  }
  return [];
}

function rowOverlayParaRange(row: ReaderTextRow): CharRange {
  if (activeDiagramSplit.value?.rowKey === row.key) {
    return activeDiagramSplit.value.paraBeforeRange;
  }
  return row.paragraph.charRange;
}

const visibleSyntaxSlices = computed(() => {
  void syntaxIndexVersion.value;
  const result = new Map<string, ParagraphL7Slice>();
  if (!syntaxCorpus.value) return result;
  for (const { row } of visibleRows.value) {
    if (row.kind !== "text") continue;
    const slice = syntaxIndex.sliceParagraph(row.paragraph.charRange);
    if (slice) result.set(row.key, slice);
  }
  return result;
});

function paragraphNeedsSyntaxOverlay(row: ReaderTextRow): boolean {
  if (!syntaxCorpus.value) return false;
  const paraRange = row.paragraph.charRange;
  if (
    activeConstructionHighlight.value
    && (
      activeConstructionHighlight.value.skeletonRanges.some((r) => r[0] < paraRange[1] && r[1] > paraRange[0])
      || activeConstructionHighlight.value.argumentRanges.some((r) => r[0] < paraRange[1] && r[1] > paraRange[0])
    )
  ) {
    return true;
  }
  if (
    hoveredSyntaxRanges.value?.some(
      (r) => r[0] < paraRange[1] && r[1] > paraRange[0],
    )
  ) {
    return true;
  }
  if (
    !hasActiveSyntaxDecoration(syntaxOptions.value)
  ) {
    // 关闭弧线与托盘时：若本段含高价值复合语法对象（构式、助词叠加栈、多步连续活用），挂载零行距简化装饰层。
    const slice = visibleSyntaxSlices.value.get(row.key);
    if (!slice) return false;
    return Boolean(
      slice.constructions?.some((c) => !c.supersededByGlobalKey)
      || slice.relationExplanations?.some((r) => r.particleStack.length >= 2)
      || slice.morphologyGroups?.some((g) => g.enclosesOperatorIds.length >= 2),
    );
  }
  const focus = activeSyntaxFocus.value;
  if (!focus) return false;
  const sentRange = focus.logicalSentence?.globalRange ?? focus.range;
  return sentRange[0] < paraRange[1] && sentRange[1] > paraRange[0];
}

function setParagraphStageRef(rowKey: string, node: unknown) {
  if (node instanceof HTMLElement) {
    if (paragraphStageElements[rowKey] !== node) {
      paragraphStageElements[rowKey] = node;
    }
  } else if (rowKey in paragraphStageElements) {
    delete paragraphStageElements[rowKey];
  }
}

const pendingRowMeasurements = new Set<string>();
let rowMeasurementScheduled = false;

function flushRowMeasurements() {
  rowMeasurementScheduled = false;
  if (disposed) {
    pendingRowMeasurements.clear();
    return;
  }
  const keys = [...pendingRowMeasurements];
  pendingRowMeasurements.clear();
  withResizeSource("syncRowMeasurement", () => {
    for (const rowKey of keys) {
      const element = rowElements.get(rowKey);
      if (element?.isConnected) {
        const index = Number(element.dataset.index);
        if (!Number.isFinite(index) || rows.value[index]?.key !== rowKey) continue;
        const diagramEl = element.querySelector<HTMLElement>("[data-syntax-diagram]");
        if (diagramEl) {
          diagramHeights[rowKey] = Math.ceil(diagramEl.getBoundingClientRect().height + 26);
        } else {
          delete diagramHeights[rowKey];
        }
        const measured = measureReaderRow(element, undefined, virtualizer.value);
        virtualizer.value.resizeItem(index, measured);
        continue;
      }
      // 离屏行在结构图或 L7 留白退出时需同步刷新缓存，防止保留旧的展开态高度导致回滚爬行。
      delete diagramHeights[rowKey];
      const offscreenIndex = rows.value.findIndex((row) => row.key === rowKey);
      if (offscreenIndex >= 0 && virtualizer.value.itemSizeCache.has(rowKey)) {
        virtualizer.value.resizeItem(offscreenIndex, estimateRow(offscreenIndex));
      }
    }
  });
}

function syncRowMeasurement(rowKey: string) {
  pendingRowMeasurements.add(rowKey);
  if (rowMeasurementScheduled) return;
  rowMeasurementScheduled = true;
  void nextTick().then(flushRowMeasurements);
}

/** 仅刷新已挂载行（按需将离屏缓存更新为新估算值），避免 virtualizer.measure() 整表清空缓存引起回退估算与二次跳跃。 */
function remeasureMountedRows(invalidateUnmounted: boolean, source: string) {
  void nextTick().then(() => {
    if (disposed) return;
    withResizeSource(source, () => {
      if (invalidateUnmounted) {
        const mountedKeys = new Set<string>();
        for (const [key, element] of rowElements) {
          if (element.isConnected) mountedKeys.add(key);
        }
        const staleKeys = [...virtualizer.value.itemSizeCache.keys()].filter(
          (key): key is string => typeof key === "string" && !mountedKeys.has(key),
        );
        if (staleKeys.length > 0) {
          const staleSet = new Set(staleKeys);
          for (let i = 0; i < rows.value.length; i++) {
            const key = rows.value[i].key;
            if (!staleSet.has(key)) continue;
            virtualizer.value.resizeItem(i, estimateRow(i));
          }
        }
      }
      for (const [rowKey, element] of rowElements) {
        if (!element.isConnected) continue;
        const index = Number(element.dataset.index);
        if (!Number.isFinite(index) || rows.value[index]?.key !== rowKey) continue;
        const diagramEl = element.querySelector<HTMLElement>("[data-syntax-diagram]");
        if (diagramEl) {
          diagramHeights[rowKey] = Math.ceil(diagramEl.getBoundingClientRect().height + 26);
        }
        const measured = measureReaderRow(element, undefined, virtualizer.value);
        virtualizer.value.resizeItem(index, measured);
      }
    });
    pushLayoutProbe({
      kind: "remeasure",
      source,
      totalSizeAfter: virtualizer.value.getTotalSize(),
      detail: { invalidateUnmounted },
    });
  });
}

function lineStrutsMatch(
  a: ParagraphSyntaxMetrics["lineStruts"],
  b: ParagraphSyntaxMetrics["lineStruts"],
): boolean {
  const keysA = a ? Object.keys(a) : [];
  const keysB = b ? Object.keys(b) : [];
  if (keysA.length !== keysB.length) return false;
  for (const key of keysA) {
    const va = a?.[key];
    const vb = b?.[key];
    if (!va || !vb) return false;
    if (va.heightPx !== vb.heightPx || va.verticalAlignPx !== vb.verticalAlignPx) return false;
  }
  return true;
}

function updateParagraphSyntaxMetrics(rowKey: string, metrics: ParagraphSyntaxMetrics) {
  const prev = paragraphSyntaxMetrics[rowKey];
  if (
    prev
    && prev.topPadding === metrics.topPadding
    && prev.bottomPadding === metrics.bottomPadding
    && prev.minLineHeightPx === metrics.minLineHeightPx
    && lineStrutsMatch(prev.lineStruts, metrics.lineStruts)
  ) {
    return;
  }
  paragraphSyntaxMetrics[rowKey] = metrics;
  pushLayoutProbe({
    kind: "metrics",
    rowKey,
    detail: {
      topPadding: metrics.topPadding,
      bottomPadding: metrics.bottomPadding,
      strutCount: metrics.lineStruts ? Object.keys(metrics.lineStruts).length : 0,
    },
  });
  syncRowMeasurement(rowKey);
}

function paragraphLineHeightStyle(rowKey: string): string | undefined {
  const needed = paragraphSyntaxMetrics[rowKey]?.minLineHeightPx ?? 0;
  if (!needed) return undefined;
  const basePx = props.appearance.fontSize * props.appearance.lineHeight;
  return needed > basePx ? `${needed}px` : undefined;
}

function capsuleStrutStyle(
  rowKey: string,
  capsule: TextCapsule,
): { height: string; verticalAlign: string } | undefined {
  const struts = paragraphSyntaxMetrics[rowKey]?.lineStruts;
  if (!struts) return undefined;
  const lastKey = capsule.parts[capsule.parts.length - 1]?.key;
  const spec = (lastKey ? struts[lastKey] : undefined)
    ?? capsule.parts.map((p) => struts[p.key]).find(Boolean);
  if (!spec) return undefined;
  return {
    height: `${spec.heightPx}px`,
    verticalAlign: `${spec.verticalAlignPx}px`,
  };
}

function updateSyntaxOptions(next: SyntaxDisplayOptions) {
  syntaxOptions.value = next;
  saveSyntaxDisplayOptions(next);
  if (!hasActiveSyntaxDecoration(next)) {
    for (const key of Object.keys(paragraphSyntaxMetrics)) {
      paragraphSyntaxMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
      syncRowMeasurement(key);
    }
  }
  syntaxLayoutVersion.value += 1;
}

function closeSyntaxDiagram() {
  const prevRowKey = activeDiagram.value?.rowKey;
  const prevSentenceKey = activeDiagram.value?.sentenceKey;
  activeDiagram.value = null;
  hoveredSyntaxEdgeKey.value = null;
  hoveredSyntaxRanges.value = null;
  if (prevRowKey) {
    delete diagramHeights[prevRowKey];
  }
  // 未开启常驻 L7 语法菜单选项时，关闭结构图同步清除临时焦点与段落留白，使行高恢复初始测量值。
  if (!hasActiveSyntaxDecoration(syntaxOptions.value)) {
    syntaxFocusRange.value = null;
    if (!activeHit.value && !mergedHit.value && !quickSearch.value) {
      activePartRange.value = null;
      if (morphologyLayout.docked.value && morphologyLayout.contentKey.value.startsWith("syntax:")) {
        morphologyLayout.active.value = false;
        morphologyLayout.contentKey.value = "";
      }
    }
    if (prevRowKey) {
      const m = paragraphSyntaxMetrics[prevRowKey];
      if (m && (m.topPadding || m.bottomPadding || m.minLineHeightPx || m.lineStruts)) {
        paragraphSyntaxMetrics[prevRowKey] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
      }
    }
  }
  if (prevRowKey) {
    pushLayoutProbe({
      kind: "diagram",
      rowKey: prevRowKey,
      detail: { action: "close", sentenceKey: prevSentenceKey },
    });
    syncRowMeasurement(prevRowKey);
  }
}

function handleWorkspaceTransitionEnd(event: TransitionEvent) {
  if (event.propertyName !== "grid-template-columns") return;
  const hasOverlayOrDiagram =
    hasActiveSyntaxDecoration(syntaxOptions.value)
    || Boolean(activeDiagram.value)
    || Boolean(hoveredSyntaxRanges.value?.length);
  if (hasOverlayOrDiagram) {
    syntaxLayoutVersion.value += 1;
  }
  // 宽屏下 .reader-row__body 宽度与侧栏开关解耦，仅在窄屏或存在结构图/叠加层时重测已挂载行，保留缓存。
  if (window.innerWidth <= 960 || hasOverlayOrDiagram) {
    remeasureMountedRows(false, "workspaceTransitionEnd");
  }
}

const activeParticle = computed(() => activeHit.value ? builtinParticle(activeHit.value) : null);
const componentParticle = computed(() => componentHit.value ? builtinParticle(componentHit.value) : null);
function createUnitLookup(
  unitPlan: AnalysisUnit,
  unit: UnitUpdate,
  group: LookupGroup,
): UnitLookup {
  const offset = unitPlan.context_range[0];
  const [start, end] = localLookupRange(unitPlan, unit.document!);
  const globalRange = (range: [number, number]): [number, number] => [
    range[0] + offset,
    range[1] + offset,
  ];
  return {
    sessionId: props.session.session_id,
    generation: props.session.generation,
    unit,
    group,
    contextOffset: offset,
    range: unitPlan.anchor.char_range,
    capsules: readerCapsuleRanges(group.outer_targets, unit.document!)
      .filter((capsule) => capsule.range[0] >= start && capsule.range[1] <= end)
      .map((capsule) => ({
        key: `${unit.unit_id}:${capsule.id}`,
        range: globalRange(capsule.range),
      })),
    morphology: readerMorphologyHits(
      [
        ...group.inner_targets.filter(
          (target) => target.decision === "queryable",
        ),
        ...group.outer_targets,
      ],
      unit.document,
    )
      .filter((hit) => hit.range[0] >= start && hit.range[1] <= end)
      .map((hit) => ({ ...hit, range: globalRange(hit.range) })),
  };
}

function resolveImage(source: string) {
  const resource = props.resources.find(
    (item) => resourceKey(item.href) === resourceKey(source),
  );
  if (!resource) return undefined;
  return {
    src: isTauri() ? convertFileSrc(resource.path) : resource.path,
    width: resource.width,
    height: resource.height,
  };
}

function measureRow(node: unknown, key: string) {
  if (node instanceof HTMLElement) {
    if (rowElements.get(key) === node) return;
    rowElements.set(key, node);
    virtualizer.value.measureElement(node);
  } else {
    const previous = rowElements.get(key);
    if (previous && !previous.isConnected) rowElements.delete(key);
  }
}

async function measureSettledImage(key: string) {
  await nextTick();
  const element = rowElements.get(key);
  if (!element?.isConnected) return;
  const index = Number(element.dataset.index);
  if (rows.value[index]?.key === key)
    virtualizer.value.resizeItem(
      index,
      measureReaderRow(element, undefined, virtualizer.value),
    );
}

function documentUnit(unitId: string): UnitUpdate | undefined {
  return props.session.units[unitId];
}

function localLookupRange(
  unit: AnalysisUnit,
  document: NonNullable<UnitUpdate["document"]>,
): [number, number] {
  const offset = unit.context_range[0];
  return [
    Math.max(0, unit.anchor.char_range[0] - offset),
    Math.min(document.characters, unit.anchor.char_range[1] - offset),
  ];
}

async function loadTargets(
  unitPlan: (typeof props.session.plan.units)[number],
  unit: UnitUpdate,
) {
  if (!unit.document || unit.stage !== "complete") return;
  const sessionId = props.session.session_id;
  const generation = props.session.generation;
  const key = `${sessionId}:${generation}:${unit.unit_id}:${unit.artifact_revision}`;
  if (
    groups.value.has(key) ||
    pendingTargets.has(key) ||
    targetErrors.value.has(key)
  )
    return;
  if (unit.lookup) {
    groups.value = new Map(groups.value).set(
      key,
      createUnitLookup(unitPlan, unit, unit.lookup as LookupGroup),
    );
    return;
  }
  pendingTargets.add(key);
  try {
    const group = await nlpRequest<LookupGroup>({
      command: "lookup_document",
      session_id: props.session.session_id,
      text_version: props.session.text_version,
      generation: props.session.generation,
      unit_id: unit.unit_id,
      artifact_revision: unit.artifact_revision,
      range: localLookupRange(unitPlan, unit.document),
    });
    if (
      disposed ||
      !matchesSessionGeneration(props.session, sessionId, generation) ||
      props.session.units[unit.unit_id]?.artifact_revision !==
        unit.artifact_revision ||
      !props.session.units[unit.unit_id]?.document
    )
      return;
    groups.value = new Map(groups.value).set(
      key,
      createUnitLookup(unitPlan, unit, group),
    );
    if (targetErrors.value.has(key)) {
      const errors = new Map(targetErrors.value);
      errors.delete(key);
      targetErrors.value = errors;
    }
  } catch (error) {
    if (
      !disposed &&
      matchesSessionGeneration(props.session, sessionId, generation) &&
      props.session.units[unit.unit_id]?.artifact_revision ===
        unit.artifact_revision
    ) {
      if (isSessionGenerationError(error)) {
        emit("sync");
        return;
      }
      targetErrors.value = new Map(targetErrors.value).set(
        key,
        error instanceof Error ? error.message : String(error),
      );
    }
  } finally {
    pendingTargets.delete(key);
  }
}

let pendingRequestedRange = "";

const readyUnitIds = computed(() => {
  const ids = new Set<string>();
  for (const lookup of groups.value.values()) {
    ids.add(lookup.unit.unit_id);
  }
  return ids;
});

function rowAnalysisState(
  row: ReaderTextRow,
): { kind: "ready" } | { kind: "analyzing" } | { kind: "failed"; unitId: string; error: string } {
  const [pStart, pEnd] = row.paragraph.charRange;
  const readyIds = readyUnitIds.value;
  let allReady = true;
  let hasOverlap = false;
  for (const unitPlan of props.session.plan.units) {
    const [uStart, uEnd] = unitPlan.anchor.char_range;
    if (uEnd <= pStart || uStart >= pEnd) continue;
    hasOverlap = true;
    const unit = documentUnit(unitPlan.id);
    if (unit?.stage === "failed") {
      return {
        kind: "failed",
        unitId: unit.unit_id,
        error: unit.error || "分析失败",
      };
    }
    if (!readyIds.has(unitPlan.id)) {
      allReady = false;
    }
  }
  return hasOverlap && !allReady ? { kind: "analyzing" } : { kind: "ready" };
}

const visibleRowStates = computed(() => {
  const map = new Map<
    string,
    { kind: "ready" } | { kind: "analyzing" } | { kind: "failed"; unitId: string; error: string }
  >();
  for (const { row } of visibleRows.value) {
    if (row.kind === "text") {
      map.set(row.key, rowAnalysisState(row));
    }
  }
  return map;
});

function retryFailedRow(rowKey: string) {
  const state = visibleRowStates.value.get(rowKey);
  if (state?.kind === "failed") {
    emit("retry", state.unitId);
  }
}

async function tryFulfillPendingLookup() {
  const pending = pendingLookupRequest.value;
  if (!pending || disposed) return;
  const [vStart, vEnd] = visibleRange.value;
  if (pending.charOffset < vStart || pending.charOffset >= vEnd) {
    pendingLookupRequest.value = null;
    return;
  }
  const coveringUnit = props.session.plan.units.find(
    (unit) => unit.anchor.char_range[0] <= pending.charOffset && pending.charOffset < unit.anchor.char_range[1],
  );
  if (!coveringUnit || !readyUnitIds.value.has(coveringUnit.id)) return;
  await nextTick();
  if (disposed || pendingLookupRequest.value?.charOffset !== pending.charOffset) return;
  const capsules = visibleCapsules.value.get(pending.rowKey) ?? [];
  const rowParts = capsules.flatMap((c) => c.parts);
  const part =
    rowParts.find(
      (p) =>
        p.range[0] <= pending.charOffset
        && pending.charOffset < p.range[1]
        && p.hit
        && (p.hit.target.decision !== "grammar" || builtinParticle(p.hit)),
    )
    ?? rowParts.find(
      (p) =>
        p.hit
        && (p.hit.target.decision !== "grammar" || builtinParticle(p.hit))
        && Math.abs(p.range[0] - pending.charOffset) <= 8,
    );
  pendingLookupRequest.value = null;
  if (!part?.hit) return;
  const sourceEl = scrollElement.value?.querySelector<HTMLElement>(
    `[data-part-key="${CSS.escape(part.key)}"]`,
  );
  if (sourceEl) {
    openLookup(part.hit, sourceEl, part.range, part.detail);
  }
}

async function syncTargets(retry = false) {
  if (retry) targetErrors.value = new Map();
  if (targetErrors.value.size) {
    const validKeys = new Set(
      Object.values(props.session.units)
        .filter((unit) => unit.stage === "complete" && unit.document)
        .map(
          (unit) =>
            `${props.session.session_id}:${props.session.generation}:${unit.unit_id}:${unit.artifact_revision}`,
        ),
    );
    const errors = new Map(
      [...targetErrors.value].filter(([key]) => validKeys.has(key)),
    );
    if (errors.size !== targetErrors.value.size) targetErrors.value = errors;
  }
  const [vStart, vEnd] = visibleRange.value;
  const sessionId = props.session.session_id;
  const generation = props.session.generation;
  // 前端独立有界 64 单元投影 LRU：同会话重世代次（retry）时保留未变动已完成单元，防止气泡闪烁。
  const retained = new Map<string, UnitLookup>();
  let groupsMutated = false;
  for (const [, lookup] of groups.value) {
    if (lookup.sessionId !== sessionId) {
      groupsMutated = true;
      continue;
    }
    const current = documentUnit(lookup.unit.unit_id);
    if (current && current.stage === "failed") {
      groupsMutated = true;
      continue;
    }
    if (current && current.artifact_revision !== lookup.unit.artifact_revision) {
      groupsMutated = true;
      continue;
    }
    const adoptedLookup =
      lookup.generation === generation ? lookup : { ...lookup, generation };
    if (adoptedLookup !== lookup) groupsMutated = true;
    const key = `${sessionId}:${generation}:${lookup.unit.unit_id}:${lookup.unit.artifact_revision}`;
    retained.set(key, adoptedLookup);
  }

  // 合并视口及邻近预热窗口（前 3072 字、后 4608 字）内已随会话到达的 lookup 单元，单次响应式提交。
  const prefetchStart = Math.max(0, vStart - 3072);
  const prefetchEnd = vEnd + 4608;
  const asyncTasks: Promise<void>[] = [];

  for (const unitPlan of props.session.plan.units) {
    const [uStart, uEnd] = unitPlan.anchor.char_range;
    if (uEnd <= prefetchStart || uStart >= prefetchEnd) continue;
    const unit = documentUnit(unitPlan.id);
    if (!unit || unit.stage !== "complete" || !unit.document) continue;
    const key = `${sessionId}:${generation}:${unit.unit_id}:${unit.artifact_revision}`;
    const inVisible = uEnd > vStart && uStart < vEnd;
    const existing = retained.get(key);
    if (existing) {
      if (inVisible) {
        // 刷新当前视口单元在 LRU 中的近度，确保不被淘汰。
        retained.delete(key);
        retained.set(key, existing);
      }
      continue;
    }
    if (unit.lookup) {
      retained.set(
        key,
        createUnitLookup(unitPlan, unit, unit.lookup as LookupGroup),
      );
      groupsMutated = true;
    } else if (inVisible) {
      asyncTasks.push(loadTargets(unitPlan, unit));
    }
  }

  while (retained.size > FRONTEND_UNIT_LRU_LIMIT) {
    let evicted = false;
    for (const [key, lookup] of retained) {
      if (lookup.range[1] <= vStart || lookup.range[0] >= vEnd) {
        retained.delete(key);
        groupsMutated = true;
        evicted = true;
        break;
      }
    }
    if (!evicted) break;
  }

  if (groupsMutated || retained.size !== groups.value.size) {
    groups.value = retained;
  }
  if (asyncTasks.length) {
    await Promise.all(asyncTasks);
  }
  if (pendingLookupRequest.value) {
    void tryFulfillPendingLookup();
  }
}

function requestVisibleUnits(immediate = false, overrideRange?: [number, number]) {
  if (props.session.paused) return;
  if (!overrideRange && !visibleRows.value.length && offsetRestored.value) return;
  const [vStart, vEnd] = overrideRange ?? coreViewportRange.value;
  const visible = props.session.plan.units.filter(
    (unit) =>
      unit.anchor.char_range[1] > vStart &&
      unit.anchor.char_range[0] < vEnd,
  );
  if (!visible.length) return;
  const sessionId = props.session.session_id;
  const generation = props.session.generation;
  const needsEvictedReload = visible.some((unitPlan) => {
    const unit = documentUnit(unitPlan.id);
    if (!unit || unit.stage !== "complete" || unit.document) return false;
    const key = `${sessionId}:${generation}:${unit.unit_id}:${unit.artifact_revision}`;
    return !groups.value.has(key);
  });
  const key = `${sessionId}:${generation}:${visible[0].id}:${visible[visible.length - 1].id}`;
  // 若目标视口范围未变且无缺失已淘汰单元，绝不因后台 revision 推进重置正在计时的 rangeTimer。
  if (!needsEvictedReload && (key === requestedRange || (!immediate && key === pendingRequestedRange))) return;
  clearTimeout(rangeTimer);
  const fire = () => {
    rangeTimer = undefined;
    pendingRequestedRange = "";
    requestedRange = key;
    emit("range", [
      visible[0].anchor.char_range[0],
      visible[visible.length - 1].anchor.char_range[1],
    ]);
  };
  if (immediate || !requestedRange || needsEvictedReload) {
    fire();
  } else {
    pendingRequestedRange = key;
    rangeTimer = setTimeout(fire, 80);
  }
}

function unitLookups(): UnitLookup[] {
  return [...groups.value.values()];
}

function lookupIsCurrent(lookup: UnitLookup): boolean {
  const current = props.session.units[lookup.unit.unit_id];
  return (
    !disposed &&
    matchesSessionGeneration(
      props.session,
      lookup.sessionId,
      lookup.generation,
    ) &&
    current?.stage === "complete" &&
    current.artifact_revision === lookup.unit.artifact_revision &&
    Boolean(current.document || lookup.unit.document)
  );
}

function hitsForBlock(
  block: ReaderTextBlock,
  lookups = unitLookups(),
): TargetHit[] {
  const hits: TargetHit[] = [];
  for (const lookup of lookups) {
    for (const target of lookup.group.outer_targets) {
      const range: [number, number] = [
        target.char_range[0] + lookup.contextOffset,
        target.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1])
        continue;
      const children = lookup.group.inner_targets
        .filter((child) => child.parent_outer_id === target.id)
        .map((child) => ({
          ...child,
          char_range: [
            child.char_range[0] + lookup.contextOffset,
            child.char_range[1] + lookup.contextOffset,
          ] as [number, number],
        }));
      hits.push({
        key: `${lookup.unit.unit_id}:${target.id}`,
        unit: lookup,
        target,
        range,
        children,
      });
    }
    for (const grammar of lookup.group.grammar_targets) {
      const range: [number, number] = [
        grammar.char_range[0] + lookup.contextOffset,
        grammar.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1])
        continue;
      const target: LookupTarget = {
        id: `grammar:${lookup.unit.unit_id}:${grammar.char_range[0]}:${grammar.char_range[1]}`,
        parent_outer_id: null,
        char_range: grammar.char_range,
        surface: grammar.display_form,
        morpheme_ids: [],
        lexical_core_ids: [],
        source_formation_ids: [],
        lookup_forms: [],
        reading_evidence: [],
        decision: "grammar",
        reason: grammar.normalized_form,
      };
      hits.push({
        key: `${lookup.unit.unit_id}:${target.id}`,
        unit: lookup,
        target,
        range,
        children: [],
      });
    }
  }
  return hits.sort(
    (left, right) =>
      left.range[0] - right.range[0] || right.range[1] - left.range[1],
  );
}

function partsFor(row: ReaderTextRow, lookups: UnitLookup[]): TextPart[] {
  const block = row.paragraph;
  const outerHits = hitsForBlock(block, lookups);
  const hits = outerHits;
  const selection =
    mergedHit.value &&
    mergedHit.value.range[0] < block.charRange[1] &&
    mergedHit.value.range[1] > block.charRange[0]
      ? mergedHit.value
      : null;
  if (selection) hits.unshift(selection);
  const details = lookups
    .flatMap((lookup) => lookup.morphology.map((hit) => ({ ...hit, lookup })))
    .filter(
      (item) =>
        item.range[0] < block.charRange[1] &&
        item.range[1] > block.charRange[0],
    )
    .filter(
      (item) =>
        !selection ||
        item.range[1] <= selection.range[0] ||
        item.range[0] >= selection.range[1],
    )
    .map((item) => ({
      ...item,
      hit:
        hits.find(
          (hit) => hit.unit === item.lookup && hit.target.id === item.targetId,
        ) ??
        hits.find(
          (hit) =>
            hit.unit === item.lookup &&
            hit.target.decision === "grammar" &&
            hit.range[0] < item.range[1] &&
            hit.range[1] > item.range[0],
        ) ??
        null,
    }))
    .filter((item) => item.hit)
    .sort(
      (left, right) =>
        left.range[1] - left.range[0] - (right.range[1] - right.range[0]),
    );
  if (selection?.selectionDocument)
    details.unshift(
      ...readerMorphologyHits(
        [selection.target],
        selection.selectionDocument,
      ).map((item) => ({
        ...item,
        range: [
          item.range[0] + selection.range[0],
          item.range[1] + selection.range[0],
        ] as [number, number],
        lookup: selection.unit,
        hit: selection,
      })),
    );
  const boundaries = new Set<number>([block.charRange[0], block.charRange[1]]);
  const highlight = highlightedRange.value;
  if (
    highlight &&
    highlight[0] < block.charRange[1] &&
    highlight[1] > block.charRange[0]
  ) {
    boundaries.add(Math.max(block.charRange[0], highlight[0]));
    boundaries.add(Math.min(block.charRange[1], highlight[1]));
  }
  const findHighlights = findMatches.value.filter(
    (match) =>
      match.start < block.charRange[1] && match.end > block.charRange[0],
  );
  for (const match of findHighlights) {
    boundaries.add(Math.max(block.charRange[0], match.start));
    boundaries.add(Math.min(block.charRange[1], match.end));
  }
  const capsules = lookups
    .flatMap((lookup) => lookup.capsules)
    .filter(
      (capsule) =>
        capsule.range[0] < block.charRange[1] &&
        capsule.range[1] > block.charRange[0],
    );
  if (selection)
    capsules.unshift({ key: selection.key, range: selection.range });
  const componentRanges = outerHits.flatMap((outer) =>
    outer.children.map((child) => ({ range: child.char_range })),
  );
  for (const hit of [...hits, ...componentRanges, ...details, ...capsules]) {
    if (
      hit.range[0] >= block.charRange[1] ||
      hit.range[1] <= block.charRange[0]
    )
      continue;
    boundaries.add(Math.max(block.charRange[0], hit.range[0]));
    boundaries.add(Math.min(block.charRange[1], hit.range[1]));
  }
  const validations = lookups.flatMap((lookup) =>
    lookup.unit.document!.ruby_validations.map((validation) => ({
      ...validation,
      char_range: [
        validation.char_range[0] + lookup.contextOffset,
        validation.char_range[1] + lookup.contextOffset,
      ] as [number, number],
      candidate_char_range: [
        validation.candidate_char_range[0] + lookup.contextOffset,
        validation.candidate_char_range[1] + lookup.contextOffset,
      ] as [number, number],
    })),
  );
  const rubyMode = props.appearance.rubyMode;
  const rawAnnotations = paragraphAnnotationsMap.value.get(row.key) ?? [];
  const authorAnnotations = rubyMode === "none"
    ? []
    : rawAnnotations.length
      ? readerRubyAnnotations(rawAnnotations, validations).filter(
          (annotation) =>
            annotation.char_range[0] >= block.charRange[0] &&
            annotation.char_range[1] <= block.charRange[1],
        )
      : [];
  const annotations = [...authorAnnotations];
  if (rubyMode === "all") {
    const KANJI_RE = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〇]/;
    for (const lookup of lookups) {
      const ctx = lookup.contextOffset;
      const [uStart, uEnd] = lookup.range;
      for (const tok of lookup.unit.document?.morphemes ?? []) {
        if (!tok.reading || tok.reading === tok.surface || !KANJI_RE.test(tok.surface)) continue;
        const absRange: [number, number] = [tok.char_range[0] + ctx, tok.char_range[1] + ctx];
        if (absRange[0] < uStart || absRange[1] > uEnd) continue;
        if (absRange[0] < block.charRange[0] || absRange[1] > block.charRange[1]) continue;
        if (authorAnnotations.some((a) => a.char_range[0] < absRange[1] && a.char_range[1] > absRange[0])) continue;
        for (const seg of kanjiRubySegments({ base: tok.surface, reading: tok.reading, char_range: absRange })) {
          if (!annotations.some((a) => a.char_range[0] < seg.char_range[1] && a.char_range[1] > seg.char_range[0])) {
            annotations.push(seg);
          }
        }
      }
    }
    annotations.sort((a, b) => a.char_range[0] - b.char_range[0]);
  }
  for (const annotation of annotations) {
    boundaries.add(annotation.char_range[0]);
    boundaries.add(annotation.char_range[1]);
  }
  const points = [...boundaries].sort((left, right) => left - right);
  return points
    .slice(0, -1)
    .map((start, index) => {
      const end = points[index + 1];
      const detail = details.find(
        (candidate) => candidate.range[0] <= start && end <= candidate.range[1],
      );
      const candidateHit =
        selection && selection.range[0] <= start && end <= selection.range[1]
          ? selection
          : (detail?.hit ??
            hits.find(
              (candidate) =>
                candidate.range[0] <= start && end <= candidate.range[1],
            ) ??
            null);
      const hit =
        candidateHit?.target.decision === "grammar" && !detail && !builtinParticle(candidateHit)
          ? null
          : candidateHit;
      const annotation = annotations.find(
        (annotation) =>
          annotation.char_range[0] <= start && end <= annotation.char_range[1],
      );
      const capsule = capsules.find(
        (candidate) => candidate.range[0] <= start && end <= candidate.range[1],
      );
      return {
        key: `${block.id}:${start}`,
        text: preparedCharacters.value.slice(start, end).join(""),
        annotation,
        range: [start, end] as [number, number],
        hit,
        detail: detail?.detail ?? null,
        detailRole: detail?.role,
        detailRange: detail?.range,
        capsuleKey: capsule?.key ?? null,
      };
    })
    .filter((part) => part.text.length > 0);
}


let rowProjectionCache = new Map<
  ReaderTextRow,
  {
    lookups: UnitLookup[];
    prepared: typeof prepared.value;
    selection: TargetHit | null;
    highlight: string;
    findKey: string;
    rubyMode: ReaderAppearance["rubyMode"];
    capsules: TextCapsule[];
  }
>();
let lastVisibleCapsulesResult = new Map<string, TextCapsule[]>();
const visibleCapsules = computed(() => {
  const lookups = unitLookups();
  const matches = findMatches.value;
  const rubyMode = props.appearance.rubyMode;
  const next: typeof rowProjectionCache = new Map();
  const result = new Map<string, TextCapsule[]>();
  for (const { row } of visibleRows.value) {
    if (row.kind !== "text") continue;
    const relevant = lookups.filter(
      (lookup) =>
        lookup.range[0] < row.paragraph.charRange[1] &&
        lookup.range[1] > row.paragraph.charRange[0],
    );
    const selection =
      mergedHit.value &&
      mergedHit.value.range[0] < row.paragraph.charRange[1] &&
      mergedHit.value.range[1] > row.paragraph.charRange[0]
        ? mergedHit.value
        : null;
    const range = highlightedRange.value;
    const highlight =
      range &&
      range[0] < row.paragraph.charRange[1] &&
      range[1] > row.paragraph.charRange[0]
        ? range.join(":")
        : "";
    let findKey = "";
    if (matches.length) {
      for (const m of matches) {
        if (m.start < row.paragraph.charRange[1] && m.end > row.paragraph.charRange[0]) {
          findKey += `${m.start}-${m.end},`;
        }
      }
    }
    let entry = rowProjectionCache.get(row);
    if (
      !entry ||
      entry.prepared !== prepared.value ||
      entry.selection !== selection ||
      entry.highlight !== highlight ||
      entry.findKey !== findKey ||
      entry.rubyMode !== rubyMode ||
      entry.lookups.length !== relevant.length ||
      entry.lookups.some((lookup, index) => lookup !== relevant[index])
    ) {
      entry = {
        lookups: relevant,
        prepared: prepared.value,
        selection,
        highlight,
        findKey,
        rubyMode,
        capsules: capsulesForParts(partsFor(row, relevant)),
      };
    }
    next.set(row, entry);
    result.set(row.key, entry.capsules);
  }
  rowProjectionCache = next;
  // 窗口缩放或后台远端单元推进未改变当前可见文本行与胶囊数组引用时，复用上次 Map 引用以阻断 visibleParts 与胶囊子树重渲染。
  if (result.size === lastVisibleCapsulesResult.size) {
    let identical = true;
    for (const [key, capsules] of result) {
      if (lastVisibleCapsulesResult.get(key) !== capsules) {
        identical = false;
        break;
      }
    }
    if (identical) return lastVisibleCapsulesResult;
  }
  lastVisibleCapsulesResult = result;
  return result;
});

const visibleParts = computed(() => {
  const map = new Map(
    [...visibleCapsules.value.values()]
      .flatMap((capsules) => capsules.flatMap((capsule) => capsule.parts))
      .map((part) => [part.key, part]),
  );
  if (activeDiagramSplit.value) {
    for (const capsule of [...activeDiagramSplit.value.before, ...activeDiagramSplit.value.after]) {
      for (const part of capsule.parts) {
        map.set(part.key, part);
      }
    }
  }
  return map;
});
const touchBrush = useTouchBrush("[data-touch-brush]", (element, key) => {
  const part = visibleParts.value.get(key);
  if (part?.hit) openLookup(part.hit, element, part.range, part.detail);
});
const mergeRange = computed<[number, number] | null>(() => {
  const drag = mergeDrag.value;
  if (!drag?.moved) return null;
  const start = capsuleRange(drag.start);
  const end = capsuleRange(drag.end);
  const range: [number, number] = drag.free
    ? [Math.min(drag.anchor, drag.focus), Math.max(drag.anchor, drag.focus)]
    : [
        Math.max(drag.block.charRange[0], Math.min(start[0], end[0])),
        Math.min(drag.block.charRange[1], Math.max(start[1], end[1])),
      ];
  const excluded = unitLookups().flatMap((lookup) =>
    selectionExcludedRanges(lookup.unit.document!, lookup.contextOffset),
  );
  return constrainMergeRange(
    preparedCharacters.value,
    range,
    drag.free
      ? drag.focus < drag.anchor
        ? drag.anchor - 1
        : drag.anchor
      : drag.start.range[0],
    excluded,
  );
});
const highlightedRange = computed(
  () => mergeRange.value ?? mergedHit.value?.range ?? null,
);

function findMatchClass(range: [number, number]): string {
  const matches = findMatches.value;
  if (!matches.length) return "";
  const active = matches[findActiveIndex.value];
  if (active && range[0] < active.end && range[1] > active.start)
    return "reader-find-match--active";
  return matches.some((match) => range[0] < match.end && range[1] > match.start)
    ? "reader-find-match"
    : "";
}

function openFind() {
  showFind.value = true;
  closeLookup();
  void nextTick().then(() => {
    findInput.value?.focus();
    findInput.value?.select();
    revealFindMatch();
  });
}

function closeFind() {
  showFind.value = false;
  findQuery.value = "";
  findActiveIndex.value = 0;
  findInput.value?.blur();
}

function clearFind() {
  findQuery.value = "";
  findActiveIndex.value = 0;
  void nextTick().then(() => findInput.value?.focus());
}

function revealFindMatch() {
  const matches = findMatches.value;
  if (!matches.length) return;
  const match = matches[findActiveIndex.value];
  const rowIndex = rowIndexForOffset(rows.value, match.start);
  virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
  currentOffset.value = match.start;
  requestVisibleUnits(true, [
    match.start,
    Math.min(preparedCharacters.value.length, match.end + 1024),
  ]);
  void nextTick().then(() => {
    const active = scrollElement.value?.querySelector<HTMLElement>(
      "[data-find-active='true']",
    );
    active?.scrollIntoView({ block: "center", behavior: "auto" });
  });
}

function navigateFind(direction: 1 | -1) {
  const matches = findMatches.value;
  if (!matches.length) return;
  findActiveIndex.value =
    (findActiveIndex.value + direction + matches.length) % matches.length;
  revealFindMatch();
}

function capsuleRange(part: TextPart): [number, number] {
  return (
    part.hit?.unit.capsules.find((capsule) => capsule.key === part.capsuleKey)
      ?.range ??
    part.hit?.range ??
    part.range
  );
}

function pointerTextOffset(event: { clientX: number; clientY: number }): number | null {
  const caret = (
    document as Document & {
      caretRangeFromPoint(x: number, y: number): Range | null;
    }
  ).caretRangeFromPoint(event.clientX, event.clientY);
  return caret
    ? selectionOffset(caret.startContainer, caret.startOffset)
    : null;
}

function startMerge(
  part: TextPart,
  block: ReaderTextBlock,
  event: PointerEvent,
) {
  suppressPartClick = false;
  if (event.button !== 0 || !event.isPrimary || event.pointerType === "touch")
    return;
  if (
    mergedHit.value &&
    part.hit?.key === mergedHit.value.key &&
    !event.shiftKey
  )
    return;
  const unit =
    part.hit?.unit ??
    (event.shiftKey
      ? unitLookups().find(
          (lookup) =>
            lookup.range[0] <= part.range[0] && part.range[0] < lookup.range[1],
        )
      : undefined);
  if (!unit || !lookupIsCurrent(unit)) return;
  const anchor = event.shiftKey ? pointerTextOffset(event) : part.range[0];
  if (anchor === null) return;
  const excluded = selectionExcludedRanges(
    unit.unit.document!,
    unit.contextOffset,
  );
  if (
    !constrainMergeRange(
      preparedCharacters.value,
      part.range,
      Math.min(anchor, part.range[1] - 1),
      excluded,
    )
  )
    return;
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
  if (
    !drag.moved &&
    Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5
  )
    return;
  event.preventDefault();
  const element = document
    .elementFromPoint(event.clientX, event.clientY)
    ?.closest<HTMLElement>("[data-part-key]");
  const part = element
    ? visibleParts.value.get(element.dataset.partKey!)
    : undefined;
  if (
    !part ||
    element?.closest<HTMLElement>("[data-block-id]")?.dataset.blockId !==
      drag.block.id
  )
    return;
  const focus = drag.free ? pointerTextOffset(event) : part.range[1];
  if (focus === null) return;
  if (!drag.moved) {
    closeLookup();
    clearPendingSelection();
    scrollElement.value?.setPointerCapture(event.pointerId);
  }
  if (!drag.moved || part.key !== drag.end.key || focus !== drag.focus)
    mergeDrag.value = { ...drag, end: part, focus, moved: true };
}

function cancelMerge() {
  const drag = mergeDrag.value;
  if (drag?.moved) suppressPartClick = true;
  mergeDrag.value = null;
  if (drag && scrollElement.value?.hasPointerCapture(drag.pointerId))
    scrollElement.value.releasePointerCapture(drag.pointerId);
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
  if (!lookupIsCurrent(drag.unit)) return;
  const source =
    document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>("[data-part-key]") ?? drag.source;
  activeCapsule = source.closest<HTMLElement>(".reader-capsule") ?? source;
  positionLookupAt(snapshotRect(source.getBoundingClientRect()));
  const target: LookupTarget = {
    id: `selection:${range[0]}:${range[1]}`,
    parent_outer_id: null,
    char_range: [0, range[1] - range[0]],
    reason: "selection",
    surface: preparedCharacters.value.slice(...range).join(""),
    decision: "selection",
    morpheme_ids: [],
    lexical_core_ids: [],
    source_formation_ids: [],
    lookup_forms: [],
    reading_evidence: [],
  };
  componentHit.value = null;
  componentQuery.value = null;
  ++componentGeneration;
  const hit: TargetHit = {
    key: `${drag.unit.unit.unit_id}:${target.id}`,
    unit: drag.unit,
    target,
    range,
    children: [],
  };
  mergedHit.value = hit;
  void queryTarget(hit);
  void nextTick().then(() => {
    const element = scrollElement.value?.querySelector<HTMLElement>(
      `[data-lookup-key="${hit.key}"]`,
    );
    if (mergedHit.value?.key === hit.key && element)
      activeCapsule =
        element.closest<HTMLElement>(".reader-capsule") ?? element;
  });
}

let lastParagraphTap: { blockId: string; part: TextPart; range: CharRange; time: number } | null = null;
let lastDoubleClickAt = 0;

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
    lastParagraphTap = {
      blockId: row.paragraph.id,
      part,
      range: part.range,
      time: performance.now(),
    };
  }
  if (part.hit && (part.hit.target.decision !== "grammar" || builtinParticle(part.hit))) {
    event.stopPropagation();
    openLookup(part.hit, event.currentTarget as HTMLElement, part.range, part.detail);
  } else if (part.hit && part.detail) {
    if (syntaxEnabled.value && syntaxCorpus.value) {
      event.stopPropagation();
      syntaxFocusRange.value = part.range;
      activePartRange.value = part.range;
    }
    scheduleLookup(part.hit, event, part.detail);
  } else if ((morphologyLayout.docked.value || syntaxEnabled.value) && syntaxCorpus.value) {
    // 无词典目标的标点/纯功能词在固定侧栏或句法激活态下点击时，切换 L7 焦点与精简语法面板
    const focus = resolveL7Focus(syntaxCorpus.value, part.range);
    if (focus) {
      event.stopPropagation();
      syntaxFocusRange.value = part.range;
      activeHit.value = null;
      activePartRange.value = part.range;
      activeDetail.value = null;
      activeQuery.value = null;
      componentHit.value = null;
      componentQuery.value = null;
      if (morphologyLayout.docked.value) {
        morphologyLayout.active.value = true;
        morphologyLayout.contentKey.value = `syntax:${part.range[0]}:${part.range[1]}`;
      }
    }
  }
}

function handleParagraphMouseDown(row: ReaderTextRow, event: MouseEvent) {
  if (event.button !== 0) return;
  if (event.detail === 1 && event.target instanceof Element) {
    const hitEl = event.target.closest<HTMLElement>("[data-char-start][data-char-end]");
    const part = hitEl?.dataset.partKey ? visibleParts.value.get(hitEl.dataset.partKey) : undefined;
    if (part) {
      lastParagraphTap = {
        blockId: row.paragraph.id,
        part,
        range: part.range,
        time: performance.now(),
      };
    }
  } else if (event.detail >= 2 && !event.shiftKey) {
    // 阻止双击/多击正文时触发浏览器原生文本选中，保留单次按下或 Shift 自由选区能力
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
  if (rowAnalysisState(row).kind !== "analyzing") return;
  event.stopPropagation();
  const clickedOffset = pointerTextOffset(event);
  const charOffset =
    clickedOffset !== null
    && clickedOffset >= row.paragraph.charRange[0]
    && clickedOffset < row.paragraph.charRange[1]
      ? clickedOffset
      : row.paragraph.charRange[0];
  pendingLookupRequest.value = { charOffset, rowKey: row.key };
  requestVisibleUnits(true, row.paragraph.charRange);
}

function resolveRowDoubleClickTarget(
  row: ReaderTextRow,
  event: MouseEvent,
): { part: TextPart | null; range: CharRange | null; sourceEl: HTMLElement | null } {
  const capsules = visibleCapsules.value.get(row.key) ?? [];
  const rowParts = capsules.flatMap((c) => c.parts);

  const hitEl =
    event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-char-start][data-char-end]")
      : null;
  if (hitEl) {
    const start = Number(hitEl.dataset.charStart);
    const end = Number(hitEl.dataset.charEnd);
    if (Number.isFinite(start) && Number.isFinite(end) && end > start) {
      const part =
        (hitEl.dataset.partKey ? visibleParts.value.get(hitEl.dataset.partKey) : undefined)
        ?? rowParts.find((p) => p.range[0] <= start && start < p.range[1])
        ?? null;
      return { part, range: part?.range ?? [start, end], sourceEl: hitEl };
    }
  }

  const caret = (
    document as Document & {
      caretRangeFromPoint(x: number, y: number): Range | null;
    }
  ).caretRangeFromPoint(event.clientX, event.clientY);
  const caretOffset = caret ? selectionOffset(caret.startContainer, caret.startOffset) : null;
  if (
    caretOffset !== null
    && caretOffset >= row.paragraph.charRange[0]
    && caretOffset < row.paragraph.charRange[1]
  ) {
    const part =
      rowParts.find((p) => p.range[0] <= caretOffset && caretOffset < p.range[1])
      ?? rowParts.find((p) => p.range[0] <= caretOffset && caretOffset <= p.range[1])
      ?? null;
    const sourceEl = part
      ? scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null
      : null;
    return {
      part,
      range: part?.range ?? [caretOffset, Math.min(row.paragraph.charRange[1], caretOffset + 1)],
      sourceEl,
    };
  }

  // 若首击撑开留白或打开右侧栏引起版心移动导致第二次点击落入空白处，回退至本次双击首击或当前段激活区间
  const tap =
    lastParagraphTap
    && lastParagraphTap.blockId === row.paragraph.id
    && performance.now() - lastParagraphTap.time < 650
      ? lastParagraphTap
      : null;
  const fallbackRange = tap?.range ?? activePartRange.value ?? syntaxFocusRange.value;
  if (
    fallbackRange
    && fallbackRange[0] < row.paragraph.charRange[1]
    && fallbackRange[1] > row.paragraph.charRange[0]
  ) {
    const part =
      tap?.part
      ?? rowParts.find((p) => p.range[0] < fallbackRange[1] && p.range[1] > fallbackRange[0])
      ?? null;
    const sourceEl = part
      ? scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null
      : null;
    return { part, range: part?.range ?? fallbackRange, sourceEl };
  }

  return { part: null, range: null, sourceEl: null };
}

function handleParagraphDoubleClick(row: ReaderTextRow, event: MouseEvent) {
  if (!syntaxCorpus.value) return;
  if (event.target instanceof Element && event.target.closest("[data-syntax-diagram]")) return;
  event.stopPropagation();
  cancelMerge();
  clearTimeout(hoverTimer);
  pendingSelection.value = null;
  window.getSelection()?.removeAllRanges();
  const now = performance.now();
  if (now - lastDoubleClickAt < 120) return;

  const { part, range, sourceEl } = resolveRowDoubleClickTarget(row, event);
  if (!range) return;

  const focus = resolveL7Focus(syntaxCorpus.value, range);
  if (!focus?.logicalSentence) return;
  lastDoubleClickAt = now;

  if (part?.hit && sourceEl && (part.hit.target.decision !== "grammar" || builtinParticle(part.hit))) {
    openLookup(part.hit, sourceEl, part.range, part.detail);
  } else {
    syntaxFocusRange.value = range;
    activePartRange.value = range;
    if (morphologyLayout.docked.value) {
      morphologyLayout.active.value = true;
      morphologyLayout.contentKey.value = `syntax:${range[0]}:${range[1]}`;
    }
  }
  // 取消句下全宽内联结构图，改由右侧固定竖栏/抽屉统一承接语法解说并自动滚动定位。
  scrollGrammarPanelIntoView();
}

function scrollGrammarPanelIntoView() {
  void nextTick(() => {
    requestAnimationFrame(() => {
      const el = document.getElementById("reader-grammar-panel");
      if (el) el.scrollIntoView({ block: "nearest", behavior: "smooth" });
    });
  });
}

async function selectGrammarEntity(payload: { grammarKey: string; range: CharRange }) {
  pinnedGrammarKey.value = payload.grammarKey;
  syntaxFocusRange.value = payload.range;
  activePartRange.value = payload.range;
  if (morphologyLayout.docked.value) {
    morphologyLayout.active.value = true;
    morphologyLayout.contentKey.value = `grammar:${payload.grammarKey}`;
  }
  await focusSyntaxRange(payload.range, { scrollIntoView: false });
  pinnedGrammarKey.value = payload.grammarKey;
  scrollGrammarPanelIntoView();
}

function selectMorphologyGroup(groupId: string) {
  const unitId = activeHit.value?.unit.unit.unit_id;
  const globalKey = unitId ? `${unitId}:${groupId}` : groupId;
  const mg = syntaxCorpus.value?.morphologyGroupByKey?.get(globalKey)
    ?? syntaxCorpus.value?.morphologyGroups?.find((item) => item.id === groupId || item.globalKey === globalKey);
  if (!mg) return;
  void selectGrammarEntity({ grammarKey: mg.globalKey, range: mg.charRange });
}

function isRangeInsideActiveSentence(range: CharRange, row: ReaderTextRow): boolean {
  const activeSentence = activeDiagramSentence.value ?? activeSyntaxFocus.value?.logicalSentence ?? null;
  const slice = visibleSyntaxSlices.value.get(row.key);
  if (!activeSentence || !slice) return false;
  return Boolean(
    resolveSentenceHoverPreviewRange({
      activeSentence,
      slice,
      partRange: range,
    }),
  );
}

function handlePartPointerEnter(part: TextPart, event: PointerEvent, row: ReaderTextRow) {
  if (hoveredSyntaxEdgeKey.value) {
    hoveredSyntaxEdgeKey.value = null;
  }
  const syntaxActive = hasActiveSyntaxDecoration(syntaxOptions.value) || activeDiagram.value?.rowKey === row.key;
  let insideActiveSentence = true;
  if (syntaxActive) {
    const slice = visibleSyntaxSlices.value.get(row.key);
    const activeSentence = activeDiagramSentence.value ?? activeSyntaxFocus.value?.logicalSentence ?? null;
    const bRange = resolveSentenceHoverPreviewRange({
      activeSentence,
      slice,
      partRange: part.range,
    });
    insideActiveSentence = Boolean(bRange);
    if (!bRange) {
      clearBodySyntaxHover();
    } else {
      const prev = hoveredSyntaxRanges.value?.[0];
      if (hoveredSyntaxRanges.value?.length !== 1 || !prev || prev[0] !== bRange[0] || prev[1] !== bRange[1]) {
        hoveredSyntaxRanges.value = [bRange];
      }
    }
  }
  if (syntaxEnabled.value && !insideActiveSentence) {
    // 激活语法显示下仅可悬浮查看本句，切换下一句需要新点击
    return;
  }
  if (part.hit) {
    scheduleLookup(part.hit, event, part.detail, row);
  } else {
    scheduleCloseLookup(event);
  }
}

function handlePartPointerLeave() {
  leavePart();
}

function clearBodySyntaxHover(event?: PointerEvent) {
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".l7-overlay-svg")) {
    return;
  }
  if (hoveredSyntaxRanges.value) {
    hoveredSyntaxRanges.value = null;
  }
  if (hoveredSyntaxEdgeKey.value) {
    hoveredSyntaxEdgeKey.value = null;
  }
}

/** 根据全局字符区间定位虚拟行与正文片段，完成查词、L7 焦点与必要自动滚动。 */
async function focusSyntaxRange(
  range: CharRange,
  options: { scrollIntoView?: boolean } = {},
) {
  const scrollIntoView = options.scrollIntoView ?? true;
  const rowIndex = rowIndexForOffset(rows.value, range[0]);
  const targetRow = rows.value[rowIndex];
  if (!targetRow || targetRow.kind !== "text") {
    syntaxFocusRange.value = range;
    return;
  }

  let rowEl = rowElements.get(targetRow.key);
  if (scrollIntoView && !rowEl?.isConnected) {
    virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
    await nextTick();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    rowEl = rowElements.get(targetRow.key);
  }

  const capsules = visibleCapsules.value.get(targetRow.key) ?? [];
  const parts = capsules.flatMap((c) => c.parts);
  const matched =
    parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1] && p.hit)
    ?? parts.find((p) => p.range[0] < range[1] && range[0] < p.range[1] && p.hit)
    ?? parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1]);

  if (matched) {
    const sourceEl = scrollElement.value?.querySelector<HTMLElement>(
      `[data-part-key="${CSS.escape(matched.key)}"]`,
    );
    if (matched.hit && sourceEl && (matched.hit.target.decision !== "grammar" || builtinParticle(matched.hit))) {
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
      virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
    }
  }

  syntaxFocusRange.value = range;
  activePartRange.value = range;
  if (morphologyLayout.docked.value) {
    morphologyLayout.active.value = true;
  }
}

function preventCapsuleTextSelection(event: Event) {
  const target = event.target instanceof Element ? event.target : event.target instanceof Node ? event.target.parentElement : null;
  if (target?.closest(".reader-capsule")) event.preventDefault();
}

function activeRangesForCapsule(capsule: TextCapsule): CapsuleActiveRange[] {
  if (!activeHit.value) return EMPTY_ACTIVE_RANGES;
  const query = componentHit.value ?? activeHit.value;
  if (!capsule.parts.some((part) => part.hit?.unit.unit.unit_id === query.unit.unit.unit_id)) return EMPTY_ACTIVE_RANGES;
  if (query.target.decision === "grammar") {
    const grammarRanges = capsule.parts.flatMap((part) =>
      part.hit?.unit.unit.unit_id === query.unit.unit.unit_id && part.range[0] < query.range[1] && part.range[1] > query.range[0]
        ? [{ range: part.range, tone: "grammar" as const, group: query.target.id }]
        : []);
    return grammarRanges.length ? grammarRanges : EMPTY_ACTIVE_RANGES;
  }
  if (activeDetail.value) {
    const outerTargetId = activeHit.value.target.id;
    const related = capsule.parts.filter((part) => part.hit?.unit.unit.unit_id === query.unit.unit.unit_id
      && (part.hit.target.id === query.target.id || part.hit.target.id === outerTargetId));
    const selected = related.filter((part) => part.detail?.id === activeDetail.value!.id);
    if (!selected.length) return EMPTY_ACTIVE_RANGES;
    const clicked = selected.find((part) => activePartRange.value
      && part.range[0] < activePartRange.value[1] && part.range[1] > activePartRange.value[0]) ?? selected[0];
    if (clicked.detail?.highlight) {
      const offset = query.selectionDocument ? query.range[0] : query.unit.contextOffset;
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
    if (part.hit?.unit.unit.unit_id !== query.unit.unit.unit_id || part.range[0] >= query.range[1] || part.range[1] <= query.range[0]) return [];
    return [{ range: part.range, tone: part.detailRole === "grammar" || query.target.decision === "grammar" ? "grammar" as const : "blue" as const, group: query.target.id }];
  });
  return matchedRanges.length ? matchedRanges : EMPTY_ACTIVE_RANGES;
}

let preserveConnectionScrollUntil = 0;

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

async function anchorDockedConnection(beforeTop: number | null) {
  if (beforeTop === null || !morphologyLayout.docked.value) return;
  await nextTick();
  await nextTick();
  const scroll = sheetElement.value?.querySelector<HTMLElement>("[data-explanation-scroll]");
  const conn = document.getElementById("reader-morphology-connection");
  if (!scroll || !conn) return;
  const delta = conn.getBoundingClientRect().top - beforeTop;
  if (Math.abs(delta) >= 1) scroll.scrollTop += delta;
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
  if (!localRange) {
    hoveredSyntaxRanges.value = null;
    return;
  }
  const hit = activeHit.value;
  if (!hit) return;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  hoveredSyntaxRanges.value = [[localRange[0] + offset, localRange[1] + offset]];
}

function selectConnectionPart(id: string) {
  const localRange = activeDetail.value?.connection?.sentence.find((part) => part.id === id)?.range;
  const hit = activeHit.value;
  if (!localRange || !hit) return;
  const unitId = hit.unit.unit.unit_id;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  const range: [number, number] = [localRange[0] + offset, localRange[1] + offset];
  let parts = [...visibleCapsules.value.values()].flat().flatMap((capsule) => capsule.parts).filter((item) =>
    item.hit?.unit.unit.unit_id === unitId && item.range[0] < range[1] && item.range[1] > range[0]);
  if (!parts.length) {
    const targetRow = rows.value.find((row): row is ReaderTextRow =>
      row.kind === "text" && row.paragraph.charRange[0] < range[1] && row.paragraph.charRange[1] > range[0]);
    if (targetRow) {
      parts = partsFor(targetRow, [hit.unit]).filter((item) =>
        item.hit?.unit.unit.unit_id === unitId && item.range[0] < range[1] && item.range[1] > range[0]);
    }
  }
  const part = parts.find((item) => item.detail && item.range[0] === range[0] && item.range[1] === range[1])
    ?? parts.find((item) => item.detailRole === "grammar" && item.detail)
    ?? parts.find((item) => item.detail)
    ?? parts.find((item) => item.range[0] === range[0] && item.range[1] === range[1])
    ?? parts[0];
  const source = part ? scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`) ?? null : null;
  if (part?.hit && (source || morphologyLayout.docked.value)) {
    openLookup(part.hit, source, part.range, part.detail ?? null, { preserveScroll: true, detailRole: part.detailRole });
  }
}

function selectionOffset(node: Node, offset: number): number | null {
  const element =
    node.nodeType === Node.ELEMENT_NODE
      ? (node as Element)
      : node.parentElement;
  if (element?.closest("rt, rp")) return null;
  const part = element?.closest<HTMLElement>("[data-char-start]");
  if (!part || !scrollElement.value?.contains(part)) return null;
  const start = Number(part.dataset.charStart);
  if (!Number.isFinite(start)) return null;
  const prefix = document.createRange();
  prefix.selectNodeContents(part);
  prefix.setEnd(node, offset);
  const content = prefix.cloneContents();
  content.querySelectorAll("rt, rp").forEach((reading) => reading.remove());
  return start + Array.from(content.textContent ?? "").length;
}

function selectedRange(): [number, number] | null {
  const selection = window.getSelection();
  if (
    !selection ||
    selection.isCollapsed ||
    !scrollElement.value ||
    !selection.rangeCount
  )
    return null;
  const range = selection.getRangeAt(0);
  if (!scrollElement.value.contains(range.commonAncestorContainer)) return null;
  const anchor = selectionOffset(range.startContainer, range.startOffset);
  const focus = selectionOffset(range.endContainer, range.endOffset);
  return anchor === null || focus === null
    ? null
    : [Math.min(anchor, focus), Math.max(anchor, focus)];
}

function copySelection(event: ClipboardEvent) {
  const range = selectedRange();
  if (!range || range[0] === range[1] || !event.clipboardData) return;
  event.clipboardData.setData(
    "text/plain",
    preparedCharacters.value.slice(...range).join(""),
  );
  event.preventDefault();
}

function captureSelection() {
  pendingSelection.value = null;
  const range = selectedRange();
  if (!range) return;
  let [start, end] = range;
  while (start < end && /\s/u.test(preparedCharacters.value[start])) start++;
  while (end > start && /\s/u.test(preparedCharacters.value[end - 1])) end--;
  const surface = preparedCharacters.value.slice(start, end).join("");
  if (!surface) return;
  const block =
    props.readerDocument.blocks.find(
      (item): item is ReaderTextBlock =>
        item.kind !== "image" &&
        item.charRange[0] <= start &&
        start < item.charRange[1],
    ) ||
    props.readerDocument.blocks.find(
      (item): item is ReaderTextBlock => item.kind !== "image",
    );
  if (!block) return;
  const hit = hitsForBlock(block);
  const form = hit.find(
    (item) => item.range[0] <= start && start < item.range[1],
  )?.target.lookup_forms[0];
  pendingSelection.value = {
    start,
    end,
    surface,
    baseForm: form?.form || "",
    reading: form?.reading || "",
  };
}

function clearPendingSelection() {
  pendingSelection.value = null;
  window.getSelection()?.removeAllRanges();
}

function savePendingSelection() {
  if (!pendingSelection.value) return;
  emit("saveSelection", pendingSelection.value);
  clearPendingSelection();
}

async function lookupPendingSelection() {
  const selection = pendingSelection.value;
  if (!selection) return;
  const word = selection.baseForm || selection.surface;
  const domSelection = window.getSelection();
  const rect = domSelection && domSelection.rangeCount > 0
    ? domSelection.getRangeAt(0).getBoundingClientRect()
    : null;
  closeLookup({ preserveDiagram: true });
  clearPendingSelection();
  if (rect && (rect.width > 0 || rect.height > 0)) {
    positionLookupAt(snapshotRect(rect));
  }
  if (morphologyLayout.docked.value) {
    morphologyLayout.active.value = true;
    morphologyLayout.contentKey.value = `selection:${word}`;
  }
  const generation = ++quickSearchGeneration;
  quickSearch.value = { surface: selection.surface, query: null, busy: true, error: "" };
  try {
    const result = await nlpRequest<QueryOutput>({ command: "search", word });
    if (generation !== quickSearchGeneration || disposed) return;
    relatedSearch.value = result;
    relatedWord.value = "";
    quickSearch.value = {
      surface: selection.surface,
      query: orderedLookup({
        ...dictionaryLookupFromSearch(result, word),
        observed_form: selection.surface,
      }),
      busy: false,
      error: "",
    };
  } catch (error) {
    if (generation !== quickSearchGeneration || disposed) return;
    quickSearch.value = {
      surface: selection.surface,
      query: null,
      busy: false,
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

function updateSelection(selection: SavedSelection, note: string) {
  emit("updateSelection", selection, note);
}

function exportSelections() {
  emit("exportSelections");
}

function intrinsicLookupPanelSize(panelId: string, fallback: Size): Size {
  const panel = document.getElementById(panelId);
  return panel ? measureIntrinsicPanel(panel) : fallback;
}

function activeDictionaryPanelId(kind: "main" | "component") {
  if (kind === "main") {
    return activeParticle.value ? "reader-particle-dictionary" : "reader-dictionary";
  }
  return componentParticle.value
    ? "reader-component-particle-dictionary"
    : "reader-component-dictionary";
}

function refreshLookupPosition() {
  if (morphologyLayout.docked.value) return;
  const anchor = lookupAnchor.value;
  if (!anchor) return;
  const companion = lookupCompanion.value;
  const width = explanationPanelWidth(window.innerWidth, Boolean(companion));
  const dictionaryWidth =
    companion === "component" ? Math.min(365, width) : width;
  const dictionarySize = intrinsicLookupPanelSize(activeDictionaryPanelId("main"), {
    width: dictionaryWidth,
    height: 420,
  });
  if (companion === "detail" && activeDetail.value?.connection) {
    const placement = placeMorphologyPanels(anchor,
      activeDetail.value.entryVisible === false ? null
        : intrinsicLookupPanelSize("reader-morphology-detail", { width: Math.min(340, width), height: 230 }),
      intrinsicLookupPanelSize("reader-morphology-connection", { width: Math.min(340, width), height: 300 }),
      dictionarySize, { width: window.innerWidth, height: window.innerHeight });
    const position = (panel: typeof placement.entry) => ({ x: panel.left, y: panel.top, width: panel.width, maxHeight: panel.maxHeight });
    detailPosition.value = position(placement.entry);
    connectionPosition.value = position(placement.connection);
    lookupPosition.value = position(placement.dictionary);
    return;
  }
  const companionSize =
    companion === "component"
      ? intrinsicLookupPanelSize(activeDictionaryPanelId("component"), {
          width: dictionaryWidth,
          height: 420,
        })
      : companion === "detail"
        ? intrinsicLookupPanelSize("reader-morphology-detail", {
            width: Math.min(310, width),
            height: 240,
          })
        : undefined;
  const placement = placeExplanationPanels(
    anchor,
    anchor,
    companionSize ?? dictionarySize,
    { width: window.innerWidth, height: window.innerHeight },
    companion ? dictionarySize : undefined,
  );
  const dictionary = companion ? placement.whole! : placement.component;
  lookupPosition.value = {
    x: dictionary.left,
    y: dictionary.top,
    width: dictionary.width,
    maxHeight: dictionary.maxHeight,
  };
  if (companion) {
    const detail = placement.component;
    componentPosition.value = {
      x: detail.left,
      y: detail.top,
      width: detail.width,
      maxHeight: detail.maxHeight,
    };
    detailPosition.value = componentPosition.value;
  }
}

function observeLookupPosition() {
  lookupPositionObserver?.disconnect();
  const dictionaryIds = [
    "reader-dictionary",
    "reader-particle-dictionary",
    "reader-component-dictionary",
    "reader-component-particle-dictionary",
  ];
  const elements = [
    ...dictionaryIds.map((id) => document.getElementById(id)),
    ...dictionaryIds.map((id) => document.querySelector(`[data-explanation-content="${id}"]`)),
    document.getElementById("reader-morphology-detail"),
    document.getElementById("reader-morphology-connection"),
  ].filter((element): element is Element => Boolean(element));
  if (!elements.length) return;
  lookupPositionObserver = new ResizeObserver(refreshLookupPosition);
  elements.forEach((element) => lookupPositionObserver?.observe(element));
}

function positionLookupAt(
  anchor: ReturnType<typeof snapshotRect>,
  companion: "component" | "detail" | null = null,
) {
  lookupAnchor.value = anchor;
  lookupCompanion.value = companion;
  refreshLookupPosition();
  void nextTick().then(() => {
    refreshLookupPosition();
    observeLookupPosition();
  });
}

function orderedLookup(lookup: DictionaryLookup): DictionaryLookup {
  dictionaryNames.value = [
    ...new Set([...dictionaryNames.value, ...lookup.dictionary_names]),
  ];
  return {
    ...lookup,
    dictionary_names: [
      ...dictionaryOrder.value.filter((name) =>
        lookup.dictionary_names.includes(name),
      ),
      ...lookup.dictionary_names.filter(
        (name) => !dictionaryOrder.value.includes(name),
      ),
    ],
  };
}

function updateDictionaryOrder(order: string[]) {
  dictionaryOrder.value = order;
  localStorage.setItem("readux.reader.dictionaryOrder", JSON.stringify(order));
  if (activeQuery.value) activeQuery.value = orderedLookup(activeQuery.value);
  if (componentQuery.value)
    componentQuery.value = orderedLookup(componentQuery.value);
}

let unsubscribeWebDictionaries: (() => void) | null = null;

function refreshWebDictionaryNames() {
  if (!isWebWasmMode) return;
  const mounted = getMountedDictsSnapshot().map((item) => item.display_name);
  dictionaryNames.value = [...new Set([...mounted, ...dictionaryNames.value.filter((name) => mounted.includes(name))])];
  lookupResultCache.clear();
  if (activeHit.value) void queryTarget(activeHit.value);
  if (componentHit.value) void queryComponent(componentHit.value);
}

function componentForHit(
  hit: TargetHit,
  range: [number, number],
  detail: ReaderMorphologyDetail | null,
): TargetHit | null {
  const outer = outerForHit(hit);
  if (detail || outer.target.decision === "selection") return null;
  const child = componentForRange(outer.children, range);
  return child
    ? {
        key: `${outer.key}:${child.id}`,
        unit: outer.unit,
        target: child,
        range: child.char_range,
        children: [],
      }
    : null;
}

function openLookup(
  hit: TargetHit,
  source: HTMLElement | null,
  range: [number, number],
  detail: ReaderMorphologyDetail | null,
  options: { preserveSyntaxFocus?: boolean; preserveScroll?: boolean; detailRole?: "stem" | "grammar" } = {},
) {
  clearTimeout(closeTimer);
  closeTimer = undefined;
  pendingLookupRequest.value = null;
  quickSearch.value = null;
  if (!options.preserveSyntaxFocus) {
    pinnedGrammarKey.value = null;
  }
  ++quickSearchGeneration;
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
  morphologyLayout.contentKey.value = `${hit.key}:${range.join(':')}`;
  activePartRange.value = range;
  if (!options.preserveSyntaxFocus) {
    syntaxFocusRange.value = range;
  }
  if (mergedHit.value?.key === hit.key) detail ??= activeDetail.value;
  const outer = outerForHit(hit);
  const component = componentForHit(hit, range, detail);
  activeCapsule = source ? (source.closest<HTMLElement>(".reader-capsule") ?? source) : null;
  if (source) {
    positionLookupAt(
      snapshotRect(source.getBoundingClientRect()),
      component ? "component" : detail ? "detail" : null,
    );
  }
  activeDetail.value = detail;
  activeDetailRole.value = (source?.dataset.detailRole as "stem" | "grammar" | undefined) ?? options.detailRole;
  if (options.preserveScroll) void anchorDockedConnection(beforeConnTop);
  else if (detail && activeDetailRole.value === "grammar") void scrollMorphologyToTop();
  if (activeHit.value?.key !== outer.key || relatedWord.value)
    void queryTarget(outer);
  if (componentHit.value?.key !== component?.key) {
    componentHit.value = component;
    componentQuery.value = null;
    componentError.value = "";
    componentWord.value = "";
    componentSearch.value = null;
    componentHistory.value = [];
    if (component) void queryComponent(component);
    else ++componentGeneration;
  }
}

function builtinParticle(hit: TargetHit) {
  const morpheme = hit.unit.unit.document?.morphemes.find((item) =>
    hit.target.morpheme_ids.includes(item.id) && ["助詞", "助動詞"].includes(item.pos[0] ?? "") && item.surface === hit.target.surface);
  return morpheme ? grammarMorphemeLookup(morpheme, hit.unit.unit.document ?? undefined) : null;
}

function lookupCacheKeyForHit(hit: TargetHit, selectedForm?: string): string {
  const forms = hit.target.lookup_forms
    .map((f) => `${f.kind}:${f.form}:${f.reading ?? ""}`)
    .join("|");
  const readings = (hit.target.reading_evidence ?? []).join(",");
  return `${hit.target.surface}\u001f${forms}\u001f${readings}\u001f${selectedForm ?? ""}`;
}

async function fetchLookupDocumentCached(
  hit: TargetHit,
  selectedForm?: string,
): Promise<DictionaryLookup> {
  const cacheKey = lookupCacheKeyForHit(hit, selectedForm);
  const cached = getCachedLookupResult(cacheKey);
  if (cached) return cached;
  let inflight = inflightLookupMap.get(cacheKey);
  if (!inflight) {
    inflight = nlpRequest<DictionaryLookup>({
      command: "query_lookup_document",
      session_id: props.session.session_id,
      text_version: props.session.text_version,
      generation: props.session.generation,
      unit_id: hit.unit.unit.unit_id,
      artifact_revision: hit.unit.unit.artifact_revision,
      target_id: hit.target.id,
      selected_form: selectedForm || null,
    })
      .catch(async (err) => {
        const message = err instanceof Error ? err.message : String(err);
        if (message.includes("正文范围已释放") && hasLocalNlpRuntime) {
          emit("range", hit.unit.range);
          const word =
            selectedForm || hit.target.lookup_forms[0]?.form || hit.target.surface;
          const fallback = await nlpRequest<QueryOutput>({ command: "search", word });
          return {
            ...dictionaryLookupFromSearch(fallback, word),
            observed_form: hit.target.surface,
          };
        }
        throw err;
      })
      .then((res) => {
        setCachedLookupResult(cacheKey, res);
        return res;
      })
      .finally(() => {
        if (inflightLookupMap.get(cacheKey) === inflight) {
          inflightLookupMap.delete(cacheKey);
        }
      });
    inflightLookupMap.set(cacheKey, inflight);
  }
  return inflight;
}

async function queryComponent(hit: TargetHit, selectedForm?: string) {
  const generation = ++componentGeneration;
  const builtin = builtinParticle(hit);
  if (builtin) {
    componentError.value = "";
    componentBusy.value = false;
    componentQuery.value = orderedLookup(builtin);
    return;
  }
  const cacheKey = lookupCacheKeyForHit(hit, selectedForm);
  const cached = getCachedLookupResult(cacheKey);
  if (cached) {
    componentError.value = "";
    componentBusy.value = false;
    componentQuery.value = orderedLookup(cached);
    return;
  }
  componentBusy.value = true;
  componentError.value = "";
  try {
    const result = await fetchLookupDocumentCached(hit, selectedForm);
    if (generation === componentGeneration && lookupIsCurrent(hit.unit))
      componentQuery.value = orderedLookup(result);
  } catch (error) {
    if (generation === componentGeneration)
      componentError.value =
        error instanceof Error ? error.message : String(error);
  } finally {
    if (generation === componentGeneration) componentBusy.value = false;
  }
}

function scheduleLookup(
  hit: TargetHit,
  event: MouseEvent,
  detail: ReaderMorphologyDetail | null,
  row?: ReaderTextRow,
) {
  if (morphologyLayout.docked.value) return;
  if (
    mergedHit.value ||
    mergeDrag.value ||
    event.buttons !== 0 ||
    !lookupIsCurrent(hit.unit) ||
    (hit.target.decision === "grammar" && !detail && !builtinParticle(hit)) ||
    window.getSelection()?.isCollapsed === false
  )
    return;
  const source = event.currentTarget as HTMLElement;
  const range: [number, number] = [
    Number(source.dataset.charStart),
    Number(source.dataset.charEnd),
  ];
  if (syntaxEnabled.value) {
    if (!activeSyntaxFocus.value?.logicalSentence) return;
    if (row && !isRangeInsideActiveSentence(range, row)) return;
  }
  cancelCloseLookup();
  clearTimeout(hoverTimer);
  pendingCapsule = null;
  const capsule = source.closest<HTMLElement>(".reader-capsule") ?? source;
  const anchor = snapshotRect(source.getBoundingClientRect());
  const outer = outerForHit(hit);
  const component = componentForHit(hit, range, detail);
  if (
    activeHit.value?.key === outer.key &&
    componentHit.value?.key === component?.key &&
    !relatedWord.value
  ) {
    activeCapsule = capsule;
    activePartRange.value = range;
    activeDetail.value = detail;
    positionLookupAt(
      anchor,
      component ? "component" : detail ? "detail" : null,
    );
    return;
  }
  const open = () => {
    if (
      !capsule.isConnected ||
      !lookupIsCurrent(hit.unit) ||
      window.getSelection()?.isCollapsed === false
    )
      return;
    if (syntaxEnabled.value && (!activeSyntaxFocus.value?.logicalSentence || (row && !isRangeInsideActiveSentence(range, row)))) {
      return;
    }
    pendingCapsule = null;
    activeCapsule = capsule;
    if (hit.target.decision !== "grammar" || builtinParticle(hit))
      openLookup(hit, source, range, detail, { preserveSyntaxFocus: syntaxEnabled.value });
    else {
      ++queryGeneration;
      ++componentGeneration;
      componentHit.value = null;
      wordState.value = null;
      relatedWord.value = "";
      relatedSearch.value = null;
      lookupHistory.value = [];
    }
  };
  pendingCapsule = capsule;
  hoverTimer = setTimeout(open, 100);
}

function scheduleCloseLookup(event?: PointerEvent) {
  if (morphologyLayout.docked.value) return;
  if (mergedHit.value || quickSearch.value) return;
  if (event) pointerPosition = { x: event.clientX, y: event.clientY };
  if (
    event &&
    insideLookupRegion(event.relatedTarget, event.clientX, event.clientY)
  )
    return;
  if (closeTimer !== undefined) return;
  closeTimer = setTimeout(() => {
    if (
      pointerPosition &&
      insideLookupRegion(
        document.elementFromPoint(pointerPosition.x, pointerPosition.y),
        pointerPosition.x,
        pointerPosition.y,
      )
    ) {
      cancelCloseLookup();
      return;
    }
    closeLookup({ preserveDiagram: true, preserveSyntaxFocus: syntaxEnabled.value });
  }, EXPLANATION_CLOSE_GRACE_MS);
}

function cancelCloseLookup() {
  clearTimeout(closeTimer);
  closeTimer = undefined;
}

function insideLookupRegion(
  target: EventTarget | null,
  _x?: number,
  _y?: number,
): boolean {
  const part =
    target instanceof Element
      ? target.closest<HTMLElement>("[data-lookup-key]")
      : null;
  if (part && part.dataset.lookupKey === activeHit.value?.key) {
    activeCapsule = part.closest<HTMLElement>(".reader-capsule") ?? part;
    return true;
  }
  if (target instanceof Element && target.closest("[data-explanation-panel]"))
    return true;
  if (target instanceof Element && target.closest("[data-syntax-diagram]"))
    return true;
  if (target instanceof Element && target.closest(".l7-overlay-svg"))
    return true;
  const insideElement =
    target instanceof Node &&
    Boolean(
      activeCapsule?.contains(target) ||
      document.getElementById("reader-dictionary")?.contains(target) ||
      document.getElementById("reader-particle-dictionary")?.contains(target) ||
      document
        .getElementById("reader-component-dictionary")
        ?.contains(target) ||
      document
        .getElementById("reader-component-particle-dictionary")
        ?.contains(target) ||
      document.getElementById("reader-morphology-detail")?.contains(target) ||
      document.getElementById("reader-morphology-connection")?.contains(target) ||
      (target instanceof Element && Boolean(target.closest("[data-explanation-flow], .reader-view__sheet-handle, .reader-syntax-panel"))),
    );
  return insideElement;
}

let pointerMonitorRaf: number | null = null;
let lastPointerEvent: PointerEvent | null = null;

function monitorLookupPointer(event: PointerEvent) {
  pointerPosition = { x: event.clientX, y: event.clientY };
  if (!activeHit.value || mergedHit.value || quickSearch.value || morphologyLayout.docked.value) return;
  lastPointerEvent = event;
  if (pointerMonitorRaf !== null) return;
  pointerMonitorRaf = requestAnimationFrame(() => {
    pointerMonitorRaf = null;
    const ev = lastPointerEvent;
    if (!ev || !activeHit.value || mergedHit.value || quickSearch.value || morphologyLayout.docked.value) return;
    const target = document.elementFromPoint(ev.clientX, ev.clientY);
    if (insideLookupRegion(target, ev.clientX, ev.clientY))
      cancelCloseLookup();
    else scheduleCloseLookup(ev);
  });
}

function leaveCapsule(event: PointerEvent) {
  if (pendingCapsule === event.currentTarget) {
    clearTimeout(hoverTimer);
    pendingCapsule = null;
  }
  if (
    activeHit.value &&
    !insideLookupRegion(event.relatedTarget, event.clientX, event.clientY)
  )
    scheduleCloseLookup(event);
}

function leavePart() {
  clearTimeout(hoverTimer);
  pendingCapsule = null;
}

function outerForHit(hit: TargetHit): TargetHit {
  if (!hit.target.parent_outer_id) return hit;
  const parent = hit.unit.group.outer_targets.find(
    (target) => target.id === hit.target.parent_outer_id,
  );
  if (!parent) return hit;
  return {
    key: `${hit.unit.unit.unit_id}:${parent.id}`,
    unit: hit.unit,
    target: parent,
    range: [
      parent.char_range[0] + hit.unit.contextOffset,
      parent.char_range[1] + hit.unit.contextOffset,
    ],
    children: hit.unit.group.inner_targets
      .filter((target) => target.parent_outer_id === parent.id)
      .map((target) => ({
        ...target,
        char_range: [
          target.char_range[0] + hit.unit.contextOffset,
          target.char_range[1] + hit.unit.contextOffset,
        ] as [number, number],
      })),
  };
}

async function queryTarget(hit: TargetHit, selectedForm?: string) {
  if (!lookupIsCurrent(hit.unit)) return;
  const generation = ++queryGeneration;
  activeHit.value = hit;
  wordState.value = null;
  relatedWord.value = "";
  relatedSearch.value = null;
  lookupHistory.value = [];
  queryError.value = "";

  // 并行启动词汇熟悉度刷新与曝光上报，绝不阻塞主词典释义展示（解除 queryBusy 串行等待）。
  const fireWordTracking = (targetHit: TargetHit) => {
    const form = targetHit.target.lookup_forms[0];
    if (!form) return;
    void refreshWord(form.form, form.reading || "", generation);
    if (!exposedTargets.has(targetHit.key)) {
      exposedTargets.add(targetHit.key);
      void readerRequest("reader_expose", {
        base: form.form,
        reading: form.reading || "",
      }).catch(() => undefined);
    }
  };

  if (hit.target.decision !== "selection") {
    const builtin = builtinParticle(hit);
    const cached = builtin ?? getCachedLookupResult(lookupCacheKeyForHit(hit, selectedForm));
    if (cached) {
      activeQuery.value = orderedLookup(cached);
      queryBusy.value = false;
      fireWordTracking(hit);
      return;
    }
  }

  activeQuery.value = null;
  queryBusy.value = true;
  if (hit.target.decision !== "selection") {
    fireWordTracking(hit);
  }
  try {
    if (hit.target.decision === "selection") {
      if (!hit.selectionDocument && hasLocalNlpRuntime) {
        const document = await nlpRequest<UnifiedDocument>({
          command: "analyze_routed",
          text: hit.target.surface,
          policy:
            hit.unit.unit.document?.routing.selected ??
            props.session.plan.routing.requested,
        });
        if (generation !== queryGeneration || !lookupIsCurrent(hit.unit))
          return;
        hit = {
          ...hit,
          target: { ...hit.target, ...mergedLookupTarget(document) },
          selectionDocument: document,
        };
        mergedHit.value = hit;
        activeHit.value = hit;
        activeDetail.value =
          readerMorphologyHits([hit.target], document)[0]?.detail ?? null;
        if (lookupAnchor.value)
          positionLookupAt(
            lookupAnchor.value,
            activeDetail.value ? "detail" : null,
          );
      }
      fireWordTracking(hit);
      const word =
        selectedForm || hit.target.lookup_forms[0]?.form || hit.target.surface;
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (generation !== queryGeneration || !lookupIsCurrent(hit.unit)) return;
      relatedSearch.value = result;
      activeQuery.value = orderedLookup({
        ...dictionaryLookupFromSearch(result, word),
        observed_form: hit.target.surface,
      });
    } else {
      const result = await fetchLookupDocumentCached(hit, selectedForm);
      if (generation !== queryGeneration || !lookupIsCurrent(hit.unit)) return;
      activeQuery.value = orderedLookup(result);
    }
  } catch (error) {
    if (generation === queryGeneration) {
      if (isSessionGenerationError(error)) {
        closeLookup();
        emit("sync");
      } else
        queryError.value =
          error instanceof Error ? error.message : String(error);
    }
  } finally {
    if (generation === queryGeneration) queryBusy.value = false;
  }
}

function closeLookup(options: { preserveDiagram?: boolean; preserveSyntaxFocus?: boolean } = {}) {
  ++queryGeneration;
  ++componentGeneration;
  ++quickSearchGeneration;
  clearTimeout(hoverTimer);
  clearTimeout(closeTimer);
  closeTimer = undefined;
  lookupPositionObserver?.disconnect();
  lookupAnchor.value = null;
  lookupCompanion.value = null;
  activeCapsule = null;
  pendingCapsule = null;
  pointerPosition = null;
  activeHit.value = null;
  activePartRange.value = null;
  quickSearch.value = null;
  pendingLookupRequest.value = null;
  if (!options.preserveSyntaxFocus && !(options.preserveDiagram && activeDiagram.value)) {
    syntaxFocusRange.value = null;
    hoveredSyntaxRanges.value = null;
    hoveredSyntaxEdgeKey.value = null;
    for (const key of Object.keys(paragraphSyntaxMetrics)) {
      const m = paragraphSyntaxMetrics[key];
      if (m.topPadding || m.bottomPadding || m.minLineHeightPx || m.lineStruts) {
        paragraphSyntaxMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
        syncRowMeasurement(key);
      }
    }
  }
  if (!options.preserveDiagram) {
    const prevDiagramRow = activeDiagram.value?.rowKey;
    const prevSentenceKey = activeDiagram.value?.sentenceKey;
    activeDiagram.value = null;
    if (prevDiagramRow) {
      delete diagramHeights[prevDiagramRow];
      pushLayoutProbe({
        kind: "diagram",
        rowKey: prevDiagramRow,
        detail: { action: "closeLookup", sentenceKey: prevSentenceKey },
      });
      syncRowMeasurement(prevDiagramRow);
    }
  }
  morphologyLayout.active.value = false;
  mergedHit.value = null;
  activeDetail.value = null;
  componentHit.value = null;
  componentQuery.value = null;
  componentBusy.value = false;
  componentError.value = "";
  componentWord.value = "";
  componentSearch.value = null;
  componentHistory.value = [];
  activeQuery.value = null;
  relatedSearch.value = null;
  relatedWord.value = "";
  lookupHistory.value = [];
  queryBusy.value = false;
  wordState.value = null;
}

function selectLookupForm(formId: string) {
  if (quickSearch.value) {
    if (!relatedSearch.value) return;
    const updated = orderedLookup({
      ...dictionaryLookupFromSearch(
        relatedSearch.value,
        relatedWord.value || quickSearch.value.query?.query || quickSearch.value.surface,
        formId,
      ),
      observed_form: relatedWord.value || quickSearch.value.surface,
    });
    quickSearch.value = { ...quickSearch.value, query: updated };
    return;
  }
  const form = activeQuery.value?.forms.find((item) => item.form_id === formId);
  if (!form || !activeHit.value) return;
  if (relatedSearch.value)
    activeQuery.value = orderedLookup({
      ...dictionaryLookupFromSearch(
        relatedSearch.value,
        relatedWord.value || activeQuery.value!.query,
        formId,
      ),
      observed_form: relatedWord.value || activeHit.value.target.surface,
    });
  else void queryTarget(activeHit.value, form.display_form);
}

function selectComponentForm(formId: string) {
  const form = componentQuery.value?.forms.find(
    (item) => item.form_id === formId,
  );
  if (!form || !componentHit.value) return;
  if (componentSearch.value)
    componentQuery.value = orderedLookup(
      dictionaryLookupFromSearch(
        componentSearch.value,
        componentWord.value,
        formId,
      ),
    );
  else void queryComponent(componentHit.value, form.display_form);
}

async function navigateComponent(word: string) {
  if (!componentQuery.value) return;
  const previous = {
    query: componentQuery.value,
    word: componentWord.value,
    search: componentSearch.value,
  };
  const generation = ++componentGeneration;
  componentBusy.value = true;
  componentError.value = "";
  try {
    const result = await nlpRequest<QueryOutput>({ command: "search", word });
    if (generation !== componentGeneration) return;
    componentHistory.value = [...componentHistory.value, previous];
    componentWord.value = word;
    componentSearch.value = result;
    componentQuery.value = orderedLookup(
      dictionaryLookupFromSearch(result, word),
    );
  } catch (error) {
    if (generation === componentGeneration)
      componentError.value =
        error instanceof Error ? error.message : String(error);
  } finally {
    if (generation === componentGeneration) componentBusy.value = false;
  }
}

function backComponent() {
  const previous = componentHistory.value[componentHistory.value.length - 1];
  if (!previous) return;
  ++componentGeneration;
  componentHistory.value = componentHistory.value.slice(0, -1);
  componentQuery.value = orderedLookup(previous.query);
  componentWord.value = previous.word;
  componentSearch.value = previous.search;
  componentError.value = "";
  componentBusy.value = false;
}

async function navigateLookup(word: string) {
  const currentQuery = quickSearch.value?.query ?? activeQuery.value;
  if (!currentQuery) return;
  const previous = {
    query: currentQuery,
    word: relatedWord.value,
    search: relatedSearch.value,
  };
  if (quickSearch.value) {
    const generation = ++quickSearchGeneration;
    quickSearch.value = { ...quickSearch.value, busy: true, error: "" };
    try {
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (generation !== quickSearchGeneration || disposed || !quickSearch.value) return;
      lookupHistory.value = [...lookupHistory.value, previous];
      relatedWord.value = word;
      relatedSearch.value = result;
      quickSearch.value = {
        ...quickSearch.value,
        query: orderedLookup(dictionaryLookupFromSearch(result, word)),
        busy: false,
      };
    } catch (error) {
      if (generation === quickSearchGeneration && quickSearch.value) {
        quickSearch.value = {
          ...quickSearch.value,
          busy: false,
          error: error instanceof Error ? error.message : String(error),
        };
      }
    }
    return;
  }
  const generation = ++queryGeneration;
  queryBusy.value = true;
  queryError.value = "";
  try {
    const result = await nlpRequest<QueryOutput>({ command: "search", word });
    if (generation !== queryGeneration) return;
    lookupHistory.value = [...lookupHistory.value, previous];
    relatedWord.value = word;
    relatedSearch.value = result;
    activeQuery.value = orderedLookup(dictionaryLookupFromSearch(result, word));
  } catch (error) {
    if (generation === queryGeneration)
      queryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (generation === queryGeneration) queryBusy.value = false;
  }
}

function backLookup() {
  const previous = lookupHistory.value[lookupHistory.value.length - 1];
  if (!previous) return;
  if (quickSearch.value) {
    ++quickSearchGeneration;
    lookupHistory.value = lookupHistory.value.slice(0, -1);
    relatedWord.value = previous.word;
    relatedSearch.value = previous.search;
    quickSearch.value = {
      ...quickSearch.value,
      query: orderedLookup(previous.query),
      busy: false,
      error: "",
    };
    return;
  }
  ++queryGeneration;
  lookupHistory.value = lookupHistory.value.slice(0, -1);
  activeQuery.value = orderedLookup(previous.query);
  relatedWord.value = previous.word;
  relatedSearch.value = previous.search;
  queryError.value = "";
  queryBusy.value = false;
}

async function refreshWord(
  baseForm: string,
  reading: string,
  generation: number,
) {
  try {
    const result = await readerRequest<{ known: boolean; exposures: number }>(
      "reader_word",
      { base: baseForm, reading },
    );
    if (generation === queryGeneration) wordState.value = result;
  } catch {
    if (generation === queryGeneration) wordState.value = null;
  }
}

async function markWord(known: boolean) {
  const generation = queryGeneration;
  const form = activeHit.value?.target.lookup_forms[0];
  if (!form || relatedWord.value) return;
  try {
    const result = await readerRequest<{ known: boolean; exposures: number }>(
      "reader_mark",
      { base: form.form, reading: form.reading || "", known },
    );
    if (generation === queryGeneration) wordState.value = result;
  } catch (error) {
    if (generation === queryGeneration)
      queryError.value = error instanceof Error ? error.message : String(error);
  }
}

let scrollOffsetRaf: number | null = null;

function handleScroll() {
  const element = scrollElement.value;
  if (!element) return;
  cancelMerge();
  if (mergedHit.value || quickSearch.value) handleLookupResize();
  else if (!morphologyLayout.docked.value) closeLookup({ preserveDiagram: true });
  if (scrollOffsetRaf === null) {
    scrollOffsetRaf = requestAnimationFrame(() => {
      scrollOffsetRaf = null;
      const el = scrollElement.value;
      if (!el) return;
      scrollViewportTop.value = el.scrollTop;
      scrollViewportHeight.value = el.clientHeight;
      const firstVisible = virtualizer.value
        .getVirtualItems()
        .find((item) => item.end > el.scrollTop);
      if (firstVisible)
        currentOffset.value = rowCharacterOffset(rows.value[firstVisible.index]);
      if (pendingLookupRequest.value) {
        const [vStart, vEnd] = visibleRange.value;
        if (
          pendingLookupRequest.value.charOffset < vStart
          || pendingLookupRequest.value.charOffset >= vEnd
        ) {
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
    emit("progress", currentOffset.value, currentChapter.value, seconds);
  }, 700);
}

let lookupResizeRaf: number | null = null;

function handleLookupResize() {
  if (lookupResizeRaf !== null) return;
  lookupResizeRaf = requestAnimationFrame(() => {
    lookupResizeRaf = null;
    if (disposed) return;
    if (scrollElement.value) {
      scrollViewportTop.value = scrollElement.value.scrollTop;
      scrollViewportHeight.value = scrollElement.value.clientHeight;
    }
    if (
      hasActiveSyntaxDecoration(syntaxOptions.value)
      || activeDiagram.value
      || hoveredSyntaxRanges.value?.length
    ) {
      syntaxLayoutVersion.value += 1;
    }
    if (morphologyLayout.docked.value) {
      if (activeHit.value && lookupAnchor.value) refreshLookupPosition();
      return;
    }
    if (!mergedHit.value) {
      if (activeHit.value) closeLookup();
      return;
    }
    const element = scrollElement.value?.querySelector<HTMLElement>(
      `[data-lookup-key="${mergedHit.value.key}"]`,
    );
    if (element)
      lookupAnchor.value = snapshotRect(element.getBoundingClientRect());
    refreshLookupPosition();
  });
}

function navigate(chapter: { charOffset: number }) {
  const headingIndex = rows.value.findIndex(
    (row) =>
      row.kind === "text" && row.heading?.charOffset === chapter.charOffset,
  );
  virtualizer.value.scrollToIndex(
    headingIndex >= 0
      ? headingIndex
      : rowIndexForOffset(rows.value, chapter.charOffset),
    { align: "start" },
  );
  currentOffset.value = chapter.charOffset;
  showNavigation.value = false;
  requestVisibleUnits(true, [
    chapter.charOffset,
    Math.min(preparedCharacters.value.length, chapter.charOffset + 1536),
  ]);
  void nextTick().then(() => {
    if (scrollElement.value) {
      scrollViewportTop.value = scrollElement.value.scrollTop;
      scrollViewportHeight.value = scrollElement.value.clientHeight;
    }
  });
}

async function restoreOffset() {
  await nextTick();
  if (scrollElement.value) {
    scrollViewportTop.value = scrollElement.value.scrollTop;
    scrollViewportHeight.value = scrollElement.value.clientHeight;
  }
  if (!props.initialOffset || !scrollElement.value) {
    offsetRestored.value = true;
    void syncTargets();
    requestVisibleUnits(true);
    return;
  }
  const targetIndex = rowIndexForOffset(rows.value, props.initialOffset);
  virtualizer.value.scrollToIndex(targetIndex, { align: "start" });
  currentOffset.value = props.initialOffset;
  let lastTop = -1;
  for (let frame = 0; frame < 3; frame++) {
    await nextTick();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    if (disposed || !scrollElement.value) return;
    const currentTop = scrollElement.value.scrollTop;
    const settled = virtualizer.value
      .getVirtualItems()
      .some((item) => item.index === targetIndex);
    if (settled && Math.abs(currentTop - lastTop) < 2) break;
    lastTop = currentTop;
    virtualizer.value.scrollToIndex(targetIndex, { align: "start" });
  }
  if (scrollElement.value) {
    scrollViewportTop.value = scrollElement.value.scrollTop;
    scrollViewportHeight.value = scrollElement.value.clientHeight;
  }
  offsetRestored.value = true;
  void syncTargets();
  requestVisibleUnits(true);
}

function dismissLookup(event: PointerEvent) {
  if (mergeDrag.value) return;
  if (event.target instanceof Element && event.target.closest(".morphology-layout-toggle")) return;
  if (event.target instanceof Element && event.target.closest("[data-lookup-key]")) return;
  if (event.target instanceof Element && event.target.closest("[data-syntax-diagram]")) return;
  if (event.target instanceof Element && event.target.closest(".l7-overlay-svg")) return;
  // 若同段首击撑开留白或移动版心导致双击第二次按下落在段落留白区，仅在双击手势（detail >= 2）时保留焦点
  if (
    event.detail >= 2
    && lastParagraphTap
    && performance.now() - lastParagraphTap.time < 650
    && event.target instanceof Element
    && event.target.closest<HTMLElement>("[data-block-id]")?.dataset.blockId === lastParagraphTap.blockId
  ) {
    return;
  }
  if (!insideLookupRegion(event.target)) closeLookup();
}

function finishPanelClose() {
  if (!morphologyLayout.active.value || morphologyLayout.mode.value === "modal")
    panelExpanded.value = false;
}

function handleEscape(event: KeyboardEvent) {
  if (event.key === "Escape") {
    cancelMerge();
    closeLookup();
  }
}

function handleKeyboard(event: KeyboardEvent) {
  const modifier = event.ctrlKey || event.metaKey;
  if (modifier && event.key.toLowerCase() === "f") {
    event.preventDefault();
    openFind();
    return;
  }
  if (!showFind.value) return;
  if (event.key === "Escape") {
    event.preventDefault();
    closeFind();
    return;
  }
  if (event.key === "Enter" || event.key === "F3") {
    event.preventDefault();
    navigateFind(event.shiftKey ? -1 : 1);
  }
}

function syncActiveSyntaxCorpus() {
  const [vStart, vEnd] = visibleRange.value;
  const activeRanges: CharRange[] = [
    [Math.max(0, vStart - 1536), vEnd + 1536],
  ];
  if (syntaxFocusRange.value) {
    activeRanges.push([
      Math.max(0, syntaxFocusRange.value[0] - 1536),
      syntaxFocusRange.value[1] + 1536,
    ]);
  }
  syntaxCorpus.value = syntaxIndex.syncSession(props.session, activeRanges);
  if (syntaxIndexVersion.value !== syntaxIndex.version) {
    syntaxIndexVersion.value = syntaxIndex.version;
  }
}

watch(
  () => [
    props.session,
    props.session.session_id,
    props.session.generation,
    props.session.revision,
    visibleRange.value[0],
    visibleRange.value[1],
    syntaxFocusRange.value?.[0] ?? -1,
    syntaxFocusRange.value?.[1] ?? -1,
  ],
  () => {
    syncActiveSyntaxCorpus();
    const drag = mergeDrag.value;
    if (drag && !lookupIsCurrent(drag.unit)) cancelMerge();
    if (activeHit.value && !lookupIsCurrent(activeHit.value.unit))
      closeLookup();
  },
  { immediate: true },
);
watch(
  () => activeSyntaxFocus.value?.logicalSentence?.globalKey ?? null,
  (sentenceKey) => {
    // 焦点切换到另一逻辑句时，原句失去焦点，自动关闭原句的语法结构图
    if (activeDiagram.value && sentenceKey && sentenceKey !== activeDiagram.value.sentenceKey) {
      closeSyntaxDiagram();
    }
  },
);
watch(
  () => [
    showNavigation.value,
    showAppearance.value,
    showSyntaxMenu.value,
    showExport.value,
    showDictionarySettings.value,
  ],
  () => closeLookup(),
);

watch(
  coreViewportRange,
  (range) => {
    emit("viewportRange", range);
    requestVisibleUnits();
  },
  { immediate: true },
);

watch(
  [
    () => props.session.session_id,
    () => props.session.revision,
    () => props.session.generation,
    () => props.session.paused,
    () => visibleRows.value.length,
    () => visibleRange.value[0],
    () => visibleRange.value[1],
  ],
  ([sessionId], previous) => {
    if (!previous || sessionId !== previous[0]) {
      clearTimeout(rangeTimer);
      rangeTimer = undefined;
      requestedRange = "";
      pendingRequestedRange = "";
      groups.value = new Map();
      targetErrors.value = new Map();
      pendingLookupRequest.value = null;
    }
    void syncTargets();
    requestVisibleUnits();
  },
  { immediate: true },
);
watch(
  () => [
    props.readerDocument.analysisText,
    props.appearance.fontSize,
    props.appearance.lineHeight,
    props.appearance.contentWidth,
  ],
  () => {
    syntaxLayoutVersion.value += 1;
    remeasureMountedRows(true, "appearanceOrDocumentChange");
  },
);
watch([morphologyLayout.docked, morphologyLayout.mode, sheetHeight], () => {
  if (activeHit.value && lookupAnchor.value) refreshLookupPosition();
  if (activeHit.value && morphologyLayout.mode.value === "sheet") void keepLookupSourceAboveSheet();
}, { flush: "post" });
watch([morphologyLayout.active, morphologyLayout.mode], ([active, mode]) => {
  if (active && mode !== "modal") panelExpanded.value = true;
  else if (mode === "modal") panelExpanded.value = false;
});
watch([activeQuery, componentQuery, activeDetail, activeDetailRole], () => {
  if (activeDetailRole.value === "grammar") void scrollMorphologyToTop();
}, { flush: "post" });
watch([activeParticle, componentParticle], () => {
  if (!activeHit.value || !lookupAnchor.value || morphologyLayout.docked.value) return;
  refreshLookupPosition();
  observeLookupPosition();
}, { flush: "post" });
watch([findQuery, () => prepared.value.text], () => {
  findActiveIndex.value = 0;
  void nextTick().then(revealFindMatch);
});
function installLayoutProbe() {
  const probe = {
    startTrace: () => {
      layoutProbeState.liveLog = true;
      return "已开启排版诊断实时日志";
    },
    stopTrace: () => {
      layoutProbeState.liveLog = false;
      return "已关闭排版诊断实时日志";
    },
    clear: () => {
      layoutProbeState.entries.length = 0;
      layoutProbeState.seq = 0;
    },
    getLog: () => layoutProbeState.entries.map((item) => ({ ...item })),
    snapshot: () => {
      const mountedRows = [...rowElements.entries()]
        .filter(([, el]) => el.isConnected)
        .map(([rowKey, el]) => {
          const index = Number(el.dataset.index);
          const cachedSize = virtualizer.value.itemSizeCache.get(rowKey);
          const domHeight = Number(el.getBoundingClientRect().height.toFixed(2));
          const estimatedSize = Number.isFinite(index) ? estimateRow(index) : undefined;
          const metrics = paragraphSyntaxMetrics[rowKey];
          return {
            rowKey,
            index,
            cachedSize,
            domHeight,
            diff: cachedSize !== undefined ? Number((domHeight - cachedSize).toFixed(2)) : null,
            estimatedSize,
            topPadding: metrics?.topPadding ?? 0,
            bottomPadding: metrics?.bottomPadding ?? 0,
            strutCount: metrics?.lineStruts ? Object.keys(metrics.lineStruts).length : 0,
            hasDiagram: Boolean(el.querySelector("[data-syntax-diagram]")),
          };
        })
        .sort((a, b) => a.index - b.index);
      return {
        scrollTop: scrollElement.value?.scrollTop ?? 0,
        totalSize: virtualizer.value.getTotalSize(),
        cacheCount: virtualizer.value.itemSizeCache.size,
        activeDiagram: activeDiagram.value ? { ...activeDiagram.value } : null,
        syntaxFocusRange: syntaxFocusRange.value ? [...syntaxFocusRange.value] : null,
        syntaxOptions: { ...syntaxOptions.value },
        mountedRows,
      };
    },
    checkAlignment: () => {
      const snap = probe.snapshot();
      const mismatches = snap.mountedRows.filter(
        (r) => r.diff === null || Math.abs(r.diff) > 1,
      );
      return {
        ok: mismatches.length === 0,
        scrollTop: snap.scrollTop,
        totalSize: snap.totalSize,
        mismatchCount: mismatches.length,
        mismatches,
      };
    },
  };
  (window as unknown as Record<string, unknown>).__readuxLayoutProbe = probe;
}

onMounted(() => {
  installLayoutProbe();
  window.addEventListener("blur", cancelMerge);
  document.addEventListener("pointermove", moveMerge);
  document.addEventListener("pointerup", finishMerge);
  document.addEventListener("pointercancel", cancelMerge);
  document.addEventListener("pointermove", monitorLookupPointer);
  document.addEventListener("pointerdown", dismissLookup);
  document.addEventListener("keydown", handleEscape);
  document.addEventListener("keydown", handleKeyboard);
  window.addEventListener("resize", handleLookupResize);
  lastProgressAt = Date.now();
  try {
    const saved = JSON.parse(
      localStorage.getItem("readux.reader.dictionaryOrder") || "[]",
    );
    if (Array.isArray(saved) && saved.every((name) => typeof name === "string"))
      dictionaryOrder.value = saved;
  } catch {
    dictionaryOrder.value = [];
  }
  if (isWebWasmMode) {
    refreshWebDictionaryNames();
    unsubscribeWebDictionaries = subscribeWebDriver(() => {
      const mounted = getMountedDictsSnapshot().map((item) => item.display_name);
      dictionaryNames.value = mounted;
    });
  }
  void restoreOffset();
});
onBeforeUnmount(() => {
  const hostWindow = window as unknown as Record<string, unknown>;
  if (hostWindow.__readuxLayoutProbe) {
    delete hostWindow.__readuxLayoutProbe;
  }
  unsubscribeWebDictionaries?.();
  disposed = true;
  lookupPositionObserver?.disconnect();
  window.removeEventListener("blur", cancelMerge);
  cancelMerge();
  document.removeEventListener("pointermove", moveMerge);
  document.removeEventListener("pointerup", finishMerge);
  document.removeEventListener("pointercancel", cancelMerge);
  document.removeEventListener("pointermove", monitorLookupPointer);
  closeLookup();
  document.removeEventListener("pointerdown", dismissLookup);
  document.removeEventListener("keydown", handleEscape);
  document.removeEventListener("keydown", handleKeyboard);
  window.removeEventListener("resize", handleLookupResize);
  clearTimeout(rangeTimer);
  clearTimeout(hoverTimer);
  clearTimeout(closeTimer);
  clearTimeout(progressTimer);
  if (pointerMonitorRaf !== null) {
    cancelAnimationFrame(pointerMonitorRaf);
    pointerMonitorRaf = null;
  }
  if (scrollOffsetRaf !== null) {
    cancelAnimationFrame(scrollOffsetRaf);
    scrollOffsetRaf = null;
  }
  if (lookupResizeRaf !== null) {
    cancelAnimationFrame(lookupResizeRaf);
    lookupResizeRaf = null;
  }
  document.body.classList.remove("eink-mode");
});

function toggleEinkMode() {
  einkMode.value = !einkMode.value;
  document.body.classList.toggle("eink-mode", einkMode.value);
}
</script>

<template>
  <section class="reader-view" :class="{ 'reader-view--docked': morphologyLayout.docked.value, 'reader-view--sheet': morphologyLayout.mode.value === 'sheet' }" @selectstart="preventCapsuleTextSelection">
    <Teleport to="#reader-header-actions">
        <div class="reader-view__actions">
          <button
            type="button"
            :title="currentChapter"
            aria-label="章节"
            @click="showNavigation = true"
          >
            <ListTree :size="17" aria-hidden="true" /><span
              class="reader-view__chapter"
              >{{ currentChapter }}</span
            >
          </button>
          <button
            type="button"
            title="阅读排版"
            aria-label="阅读排版"
            @click="showAppearance = true"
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
            @click="openFind"
          >
            <Search :size="17" aria-hidden="true" />
          </button>
          <button
            type="button"
            title="词典设置"
            aria-label="词典设置"
            @click="showDictionarySettings = true"
          >
            <Settings2 :size="17" aria-hidden="true" />
          </button>
          <button
            type="button"
            :title="`选择与导出（${selections.length}）`"
            aria-label="选择与导出"
            @click="showExport = true"
          >
            <BriefcaseBusiness :size="17" aria-hidden="true" /><span
              v-if="selections.length"
              class="reader-view__count"
              >{{ selections.length }}</span
            >
          </button>
          <button
            type="button"
            title="墨水屏模式"
            aria-label="墨水屏模式"
            :aria-pressed="einkMode"
            @click="toggleEinkMode"
          >
            <Moon :size="17" aria-hidden="true" />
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
            @toggle="morphologyLayout.toggle"
          />
        </div>
    </Teleport>

    <div v-if="targetError" class="reader-view__lookup-error" role="alert">
      <span>查词加载失败：{{ targetError }}</span>
      <button type="button" @click="void syncTargets(true)">重试</button>
    </div>

    <div
      class="reader-view__workspace"
      :class="{ 'reader-view__workspace--panel': morphologyLayout.active.value && morphologyLayout.mode.value === 'panel' }"
      @transitionend="handleWorkspaceTransitionEnd"
    >
    <div
      ref="scrollElement"
      class="reader-view__scroll"
      @scroll.passive="handleScroll"
      @mouseup="captureSelection"
      @keyup="captureSelection"
      @copy="copySelection"
    >
      <main
        class="reader-view__content"
        :style="{
          '--reader-text-width': `${appearance.contentWidth}px`,
          fontSize: `${appearance.fontSize}px`,
          lineHeight: appearance.lineHeight,
          '--reader-paragraph-gap': `${appearance.paragraphGap}px`,
        }"
      >
        <div
          class="reader-row-layer"
          :style="{ height: `${virtualizer.getTotalSize()}px` }"
        >
          <section
            v-for="visible in visibleRows"
            :key="visible.row.key"
            :ref="(node) => measureRow(node, visible.row.key)"
            class="reader-row"
            :data-index="visible.item.index"
            :style="{ transform: `translateY(${visible.item.start - 42}px)` }"
            @dblclick="visible.row.kind === 'text' && handleParagraphDoubleClick(visible.row, $event)"
          >
            <div class="reader-row__body">
              <ReaderImageBlock
                v-if="visible.row.kind === 'image'"
                :items="visible.row.items"
                :layout="visible.row.layout"
                class="reader-view__image"
                @settled="measureSettledImage(visible.row.key)"
              />
              <section
                v-else
                class="reader-view__paragraph"
                :class="{
                  'reader-view__heading': visible.row.heading,
                  'reader-view__paragraph--split-before': rowAfterCapsules(visible.row).length > 0,
                  'reader-view__paragraph--analyzing': visibleRowStates.get(visible.row.key)?.kind === 'analyzing',
                  'reader-view__paragraph--failed': visibleRowStates.get(visible.row.key)?.kind === 'failed',
                }"
                :style="{
                  paddingTop: paragraphSyntaxMetrics[visible.row.key]?.topPadding
                    ? `${paragraphSyntaxMetrics[visible.row.key].topPadding + 6}px`
                    : undefined,
                  paddingBottom: paragraphSyntaxMetrics[visible.row.key]?.bottomPadding
                    ? `${paragraphSyntaxMetrics[visible.row.key].bottomPadding + 6}px`
                    : undefined,
                }"
                :data-char-start="visible.row.paragraph.charRange[0]"
                :data-block-id="visible.row.paragraph.id"
                @mousedown="handleParagraphMouseDown(visible.row, $event)"
                @click="handleParagraphClick(visible.row, $event)"
              >
                <div
                  :ref="(node) => setParagraphStageRef(visible.row.key, node)"
                  class="reader-view__paragraph-stage"
                >
                  <ParagraphSyntaxOverlay
                    v-if="syntaxCorpus && paragraphNeedsSyntaxOverlay(visible.row) && visibleSyntaxSlices.get(visible.row.key)"
                    :container="paragraphStageElements[visible.row.key] ?? null"
                    :corpus="syntaxCorpus"
                    :para-range="rowOverlayParaRange(visible.row)"
                    :slice="visibleSyntaxSlices.get(visible.row.key)!"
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
                    @metrics="updateParagraphSyntaxMetrics(visible.row.key, $event)"
                  />
                  <component
                    :is="visible.row.heading ? 'h2' : 'p'"
                    class="reader-view__paragraph-text"
                    :style="{ lineHeight: paragraphLineHeightStyle(visible.row.key) }"
                    @pointerleave="clearBodySyntaxHover($event)"
                  >
                    <template v-for="capsule in rowBeforeCapsules(visible.row)" :key="capsule.key">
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
                                  highlightedRange &&
                                  part.range[0] < highlightedRange[1] &&
                                  part.range[1] > highlightedRange[0],
                              },
                              findMatchClass(part.range),
                            ]"
                            :data-part-key="part.key"
                            :data-detail-role="part.detailRole"
                            :data-touch-brush="part.hit && part.hit.target.decision !== 'grammar' || part.detail || part.hit && builtinParticle(part.hit) ? part.key : undefined"
                            :data-char-start="part.range[0]"
                            :data-char-end="part.range[1]"
                            :data-find-active="
                              findMatchClass(part.range) ===
                              'reader-find-match--active'
                                ? 'true'
                                : undefined
                            "
                            :data-lookup-key="
                              part.hit
                                ? `${part.hit.unit.unit.unit_id}:${part.hit.target.parent_outer_id || part.hit.target.id}`
                                : undefined
                            "
                            @pointerenter="handlePartPointerEnter(part, $event, visible.row)"
                            @pointerleave="handlePartPointerLeave"
                            @pointerdown="
                              (touchBrush.start($event), startMerge(part, visible.row.paragraph, $event))
                            "
                            @click="clickPart(part, $event, visible.row)"
                            >{{ part.text }}</span
                          ></template></ReaderCapsule
                      ><span
                        v-if="capsuleStrutStyle(visible.row.key, capsule)"
                        class="reader-line-strut"
                        aria-hidden="true"
                        :style="capsuleStrutStyle(visible.row.key, capsule)"
                      />
                    </template>
                  </component>
                </div>
                <div
                  v-if="rowAfterCapsules(visible.row).length === 0 && visibleRowStates.get(visible.row.key)?.kind === 'failed'"
                  class="reader-view__paragraph-failed"
                >
                  <span>该段分析失败</span>
                  <button
                    type="button"
                    :disabled="retrying"
                    @click.stop="retryFailedRow(visible.row.key)"
                  >
                    {{ retrying ? "重试中" : "重试此段" }}
                  </button>
                </div>
              </section>
            </div>

            <!-- 已取消正文句下全宽内联结构图，语法解说统一收拢至右侧固定竖栏与底部抽屉 -->

            <!-- 若目标句后同段仍有后续语句，于结构图下方断行续排 -->
            <div
              v-if="visible.row.kind === 'text' && rowAfterCapsules(visible.row).length > 0"
              class="reader-row__body"
            >
              <section
                class="reader-view__paragraph reader-view__paragraph--split-after"
                :class="{
                  'reader-view__paragraph--analyzing': visibleRowStates.get(visible.row.key)?.kind === 'analyzing',
                  'reader-view__paragraph--failed': visibleRowStates.get(visible.row.key)?.kind === 'failed',
                }"
                :data-char-start="rowAfterCapsules(visible.row)[0]?.parts[0]?.range[0] ?? visible.row.paragraph.charRange[1]"
                :data-block-id="visible.row.paragraph.id"
                @mousedown="handleParagraphMouseDown(visible.row, $event)"
                @click="handleParagraphClick(visible.row, $event)"
              >
                <div class="reader-view__paragraph-stage">
                  <component
                    :is="visible.row.heading ? 'h2' : 'p'"
                    class="reader-view__paragraph-text"
                  >
                    <ReaderCapsule
                      v-for="capsule in rowAfterCapsules(visible.row)"
                      :key="capsule.key"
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
                                highlightedRange &&
                                part.range[0] < highlightedRange[1] &&
                                part.range[1] > highlightedRange[0],
                            },
                            findMatchClass(part.range),
                          ]"
                          :data-part-key="part.key"
                          :data-detail-role="part.detailRole"
                          :data-touch-brush="part.hit && part.hit.target.decision !== 'grammar' || part.detail || part.hit && builtinParticle(part.hit) ? part.key : undefined"
                          :data-char-start="part.range[0]"
                          :data-char-end="part.range[1]"
                          :data-find-active="
                            findMatchClass(part.range) ===
                            'reader-find-match--active'
                              ? 'true'
                              : undefined
                          "
                          :data-lookup-key="
                            part.hit
                              ? `${part.hit.unit.unit.unit_id}:${part.hit.target.parent_outer_id || part.hit.target.id}`
                              : undefined
                          "
                          @pointerenter="handlePartPointerEnter(part, $event, visible.row)"
                          @pointerleave="handlePartPointerLeave"
                          @pointerdown="
                            (touchBrush.start($event), startMerge(part, visible.row.paragraph, $event))
                          "
                          @click="clickPart(part, $event, visible.row)"
                          >{{ part.text }}</span
                        ></template></ReaderCapsule>
                  </component>
                </div>
                <div
                  v-if="visibleRowStates.get(visible.row.key)?.kind === 'failed'"
                  class="reader-view__paragraph-failed"
                >
                  <span>该段分析失败</span>
                  <button
                    type="button"
                    :disabled="retrying"
                    @click.stop="retryFailedRow(visible.row.key)"
                  >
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
    <div ref="sheetElement" class="reader-view__layout-pane"
      :class="{
        'reader-view__layout-pane--dragging': sheetDragging,
        'reader-view__layout-pane--panel': morphologyLayout.mode.value === 'panel',
        'reader-view__layout-pane--sheet': panelExpanded && morphologyLayout.mode.value === 'sheet',
      }"
      data-morphology-layout-shell="reader"
      :style="panelExpanded && morphologyLayout.mode.value === 'sheet' ? { height: `${sheetHeight}px` } : undefined"
      @pointerdown.self="morphologyLayout.docked.value && closeLookup()">
      <button v-if="morphologyLayout.active.value && morphologyLayout.mode.value === 'sheet'" type="button" class="reader-view__sheet-handle" aria-label="展开或收起词典、活用与接续面板"
        @pointerdown="startSheetDrag" @pointermove="moveSheetDrag" @pointerup="finishSheetDrag" @pointercancel="finishSheetDrag" @keydown="sheetKeydown">
        <span />
      </button>
      <Transition name="reader-dock" @after-leave="finishPanelClose">
      <div v-show="morphologyLayout.mode.value === 'modal' || morphologyLayout.active.value" class="reader-view__layout-scroll" data-explanation-scroll
        :class="{ 'reader-view__layout-scroll--modal': morphologyLayout.mode.value === 'modal' }">
      <div class="reader-view__layout-content" data-explanation-flow :class="{ 'reader-view__layout-content--modal': morphologyLayout.mode.value === 'modal' }">

    <ReaderExplanationBubble
      v-if="activeConstructionView && !morphologyLayout.docked.value && !relatedWord && !quickSearch"
      id="reader-construction-detail"
      :show="Boolean(activeHit)"
      :x="lookupPosition.x"
      :y="lookupPosition.y"
      :width="lookupPosition.width"
      :max-height="lookupPosition.maxHeight"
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
        @focus-range="void focusSyntaxRange($event, { scrollIntoView: true })"
        @hover-ranges="hoveredSyntaxRanges = $event"
      />
    </ReaderExplanationBubble>

    <TooltipPanel
      :show="((Boolean(activeHit) && !activeParticle && (activeHit?.target.decision !== 'grammar' || Boolean(activeHit && builtinParticle(activeHit)))) && (morphologyLayout.docked.value || !activeConstructionView || Boolean(relatedWord))) || Boolean(quickSearch)"
      :x="lookupPosition.x"
      :y="lookupPosition.y"
      :width="lookupPosition.width"
      :max-height="lookupPosition.maxHeight"
      :docked="morphologyLayout.docked.value"
      :token="null"
      :headword="relatedWord || quickSearch?.surface || activeHit?.target.surface"
      :lookup="quickSearch ? quickSearch.query : activeQuery"
      :source-presentation="relatedWord || quickSearch ? null : activeSourcePresentation"
      :syntax-identity="quickSearch ? null : activeSyntaxHeaderIdentity"
      :loading="quickSearch ? quickSearch.busy : queryBusy"
      :can-go-back="lookupHistory.length > 0"
      :summary-visible="!relatedWord && !quickSearch && Boolean(chainOverview)"
      panel-id="reader-dictionary"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
      @close="closeLookup"
      @back="backLookup"
      @select-form="selectLookupForm"
      @navigate="void navigateLookup($event)"
    >
      <template #summary>
        <ReaderMorphologySummary v-if="!relatedWord && !quickSearch" :chains="chainSummaries" />
      </template>
      <template #context>
        <div v-if="activeHit || quickSearch" class="reader-lookup__context">
          <div v-if="activeHit && wordState && !relatedWord" class="reader-lookup__state">
            <span
              >{{ wordState.known ? "已知" : "未标记" }} · 曝光
              {{ wordState.exposures }}</span
            >
            <button
              v-if="!wordState.known"
              type="button"
              @click="void markWord(true)"
            >
              标为已知
            </button>
            <button v-else type="button" @click="void markWord(false)">
              标为未掌握
            </button>
          </div>
          <p v-if="quickSearch?.error || queryError" class="reader-lookup__error">{{ quickSearch?.error || queryError }}</p>
        </div>
      </template>
    </TooltipPanel>
    <TooltipPanel
      v-if="componentHit"
      :show="Boolean(activeHit) && !componentParticle && !activeParticle"
      :x="componentPosition.x"
      :y="componentPosition.y"
      :width="componentPosition.width"
      :max-height="componentPosition.maxHeight"
      :docked="morphologyLayout.docked.value"
      :token="null"
      :headword="componentWord || componentHit.target.surface"
      :lookup="componentQuery"
      :source-presentation="componentWord ? null : componentSourcePresentation"
      :loading="componentBusy"
      :can-go-back="componentHistory.length > 0"
      kind-label="组分"
      panel-id="reader-component-dictionary"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
      @close="closeLookup"
      @back="backComponent"
      @select-form="selectComponentForm"
      @navigate="void navigateComponent($event)"
    >
      <template #context>
        <div
          v-if="activeDetail && !componentWord"
          class="reader-lookup__detail"
        >
          <strong>{{ activeDetail.title }}</strong>
          <span v-if="activeDetail.description">{{
            activeDetail.description
          }}</span>
          <span
            v-for="tag in activeDetail.tags"
            :key="tag"
            class="reader-lookup__tag"
            >{{ tag }}</span
          >
        </div>
        <p v-if="componentError" class="reader-lookup__error">
          {{ componentError }}
        </p>
      </template>
    </TooltipPanel>
    <ParticleGrammarPopover
      :show="Boolean(activeParticle) && !(morphologyLayout.docked.value && activeGrammarResolution.mode === 'full' && activeGrammarResolution.full?.kind === 'relation') && (morphologyLayout.docked.value || !activeConstructionView || Boolean(relatedWord))"
      :x="lookupPosition.x"
      :y="lookupPosition.y"
      :width="lookupPosition.width"
      :max-height="lookupPosition.maxHeight"
      :lookup="activeParticle"
      :syntax-identity="activeSyntaxHeaderIdentity"
      :docked="morphologyLayout.docked.value"
      panel-id="reader-particle-dictionary"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
    />
    <ParticleGrammarPopover
      v-if="componentParticle"
      :show="Boolean(activeHit) && !activeParticle"
      :x="componentPosition.x"
      :y="componentPosition.y"
      :width="componentPosition.width"
      :max-height="componentPosition.maxHeight"
      :lookup="componentParticle"
      :docked="morphologyLayout.docked.value"
      panel-id="reader-component-particle-dictionary"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
    />
    <ReaderExplanationBubble
      v-if="activeDetail && activeDetail.entryVisible !== false && !relatedWord && !componentHit"
      id="reader-morphology-detail"
      :show="Boolean(activeHit) && Boolean(activeDetail)"
      :x="detailPosition.x"
      :y="detailPosition.y"
      :width="detailPosition.width"
      :max-height="detailPosition.maxHeight"
      :docked="morphologyLayout.docked.value"
      :title="activeDetail.entry?.usage || activeDetail.title"
      label="活用词条"
      :surface="activeDetail.entry?.headword || activeDetail.surface"
      :identity="activeDetail.entry?.identity"
      :conjugation="activeDetail.entry?.conjugation || activeDetail.conjugation"
      :transition="activeDetail.entry?.transition || morphologyLocalTransition(activeDetail.description, true)"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
    >
      <ReaderMorphologyEntry :key="activeDetail.id" :detail="activeDetail" />
    </ReaderExplanationBubble>
    <ReaderExplanationBubble
      v-if="activeDetail?.connection && !relatedWord && !componentHit"
      id="reader-morphology-connection"
      :show="Boolean(activeHit)"
      :x="connectionPosition.x" :y="connectionPosition.y"
      :width="connectionPosition.width" :max-height="connectionPosition.maxHeight"
      :docked="morphologyLayout.docked.value"
      title="" surface="" label="接续方式与接续规则"
      contained v-slot="{ available }"
      @enter="cancelCloseLookup" @leave="scheduleCloseLookup"
    >
      <ReaderConnectionTree :diagram="activeDetail.connection" :max-height="morphologyLayout.docked.value ? Number.POSITIVE_INFINITY : available" :scroll-mode="morphologyLayout.docked.value ? 'flow' : 'split'" @resize="refreshLookupPosition" @select="selectConnectionPart" @select-group="selectMorphologyGroup" @hover-range="hoverConnectionPartRange" />
    </ReaderExplanationBubble>
    <ReaderGrammarPanel
      v-if="morphologyLayout.docked.value && activeGrammarResolution.mode !== 'empty' && !relatedWord"
      :resolution="activeGrammarResolution"
      @focus-range="pinnedGrammarKey = null; void focusSyntaxRange($event, { scrollIntoView: true })"
      @hover-ranges="hoveredSyntaxRanges = $event"
      @select-grammar="void selectGrammarEntity($event)"
      @clear-pin="pinnedGrammarKey = null"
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
    <div v-if="pendingSelection" class="reader-selection-action">
      <span
        >已选择 {{ pendingSelection.end - pendingSelection.start }} 字符</span
      >
      <button
        type="button"
        class="reader-selection-action__cancel"
        @click="clearPendingSelection"
      >
        取消
      </button>
      <button type="button" @click="void lookupPendingSelection()">查词</button>
      <button type="button" @click="savePendingSelection">保存选择</button>
    </div>
    <ReaderSurface
      :show="showFind"
      variant="modal"
      title="全文查找"
      label="全文查找"
      @close="closeFind"
    >
      <div class="reader-find">
        <div class="reader-find__form">
          <Search :size="17" aria-hidden="true" />
          <input
            ref="findInput"
            v-model="findQuery"
            type="search"
            autocomplete="off"
            spellcheck="false"
            aria-label="全文查找"
            placeholder="全文查找"
            @keydown.enter.prevent="navigateFind($event.shiftKey ? -1 : 1)"
          />
          <button
            v-if="findQuery"
            type="button"
            title="清除查找"
            aria-label="清除查找"
            @click="clearFind"
          >
            <X :size="16" aria-hidden="true" />
          </button>
        </div>
        <div class="reader-find__footer">
          <span aria-live="polite">{{ findStatusLabel }}</span>
          <div class="reader-find__navigation">
            <button
              type="button"
              title="上一个匹配项"
              aria-label="上一个匹配项"
              :disabled="!findMatches.length"
              @click="navigateFind(-1)"
            >
              <ChevronUp :size="17" aria-hidden="true" />
            </button>
            <button
              type="button"
              title="下一个匹配项"
              aria-label="下一个匹配项"
              :disabled="!findMatches.length"
              @click="navigateFind(1)"
            >
              <ChevronDown :size="17" aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </ReaderSurface>
    <ReaderNavigationPanel
      :show="showNavigation"
      :chapters="readerDocument.chapters"
      :current-id="
        readerDocument.chapters.find((item) => item.title === currentChapter)
          ?.id
      "
      @close="showNavigation = false"
      @navigate="navigate"
    />
    <ReaderAppearancePanel
      :show="showAppearance"
      :appearance="appearance"
      @close="showAppearance = false"
      @update="emit('updateAppearance', $event)"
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
    <DictionarySettingsPanel
      :show="showDictionarySettings"
      :settings="dictionarySettings"
      @close="showDictionarySettings = false"
      @reorder="updateDictionaryOrder"
      @dictionaries-changed="refreshWebDictionaryNames"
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
.reader-view__layout-pane {
  display: contents;
}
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
  background: #fff;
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
  background: #fff;
  touch-action: none;
  cursor: grab;
}
.reader-view__sheet-handle:focus-visible { outline: 2px solid var(--accent-color); outline-offset: -3px; }
.reader-sheet-guard { position: fixed; z-index: 1004; left: 12px; right: 12px; height: 32px; }
.reader-view__sheet-handle:active { cursor: grabbing; }
.reader-view__sheet-handle span {
  width: 36px;
  height: 4px;
  border-radius: 2px;
  background: var(--text-muted);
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
.reader-view__lookup-error {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 6px 14px;
  color: var(--novelty-high-text);
  font-size: 0.75rem;
}
.reader-view__lookup-error span {
  min-width: 0;
  overflow-wrap: anywhere;
}
.reader-view__lookup-error button {
  flex: 0 0 auto;
  border: 0;
  background: transparent;
  color: var(--accent-color);
  cursor: pointer;
}
.reader-view__chapter {
  max-width: 170px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 0.75rem;
}
.reader-view__count {
  font-size: 0.65rem;
}
.reader-find {
  display: grid;
  gap: 10px;
  padding: 8px 18px 16px;
}
.reader-find__form {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 7px;
  padding: 3px 7px;
  border: 1px solid var(--border-color);
  border-radius: var(--radius-sm);
  background: var(--bg-secondary);
  color: var(--text-muted);
}
.reader-find__form:focus-within {
  border-color: var(--accent-color);
  box-shadow: 0 0 0 2px var(--accent-light);
}
.reader-find__form input {
  min-width: 0;
  flex: 1;
  padding: 6px 2px;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text-primary);
  font: 0.92rem/1.4 var(--font-ja);
}
.reader-find__form input::-webkit-search-cancel-button {
  display: none;
}
.reader-find__form button,
.reader-find__navigation button {
  display: grid;
  width: 28px;
  height: 28px;
  flex: 0 0 auto;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.reader-find__form button:hover,
.reader-find__navigation button:hover:not(:disabled) {
  background: var(--accent-light);
  color: var(--accent-color);
}
.reader-find__navigation button:disabled {
  cursor: default;
  opacity: 0.38;
}
.reader-find__footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--text-muted);
  font-size: 0.76rem;
}
.reader-find__navigation {
  display: flex;
  gap: 2px;
}
.reader-find-match {
  border-radius: 2px;
  background: color-mix(in srgb, var(--accent-color) 18%, transparent);
}
.reader-find-match--active {
  border-radius: 2px;
  background: var(--accent-color);
  color: var(--bg-primary);
}
.reader-view__scroll {
  min-height: 0;
  flex: 1;
  overflow: auto;
  overflow-anchor: none;
  scrollbar-gutter: stable;
  padding: 42px 24px 92px;
}
.reader-view__content {
  width: 100%;
  margin: 0 auto;
  color: var(--text-primary);
  font-family: var(--font-ja);
}
.reader-row-layer {
  position: relative;
  width: 100%;
}
.reader-row {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
}
.reader-row__body {
  width: 100%;
  max-width: var(--reader-text-width);
  margin: 0 auto;
}
.reader-row__diagram {
  width: 100%;
  max-width: 100%;
  margin: 0 auto;
}
.reader-view__paragraph {
  position: relative;
  margin: 0 0 var(--reader-paragraph-gap, 20px);
}
.reader-view__paragraph--split-before {
  margin-bottom: 4px;
}
.reader-view__paragraph--split-after {
  margin-top: 0;
}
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
.reader-view__paragraph--analyzing::before {
  background: color-mix(in srgb, var(--accent-color) 42%, transparent);
  animation: reader-paragraph-pulse 1.5s ease-in-out infinite;
}
.reader-view__paragraph--failed::before {
  background: var(--novelty-high-text);
}
.reader-view__paragraph-failed {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-top: 6px;
  color: var(--novelty-high-text);
  font-size: 0.74rem;
}
.reader-view__paragraph-failed button {
  padding: 2px 8px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  color: var(--text-primary);
  cursor: pointer;
  font-size: 0.72rem;
}
.reader-view__paragraph-failed button:hover:not(:disabled) {
  border-color: var(--accent-color);
  color: var(--accent-color);
}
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
.reader-pending-lookup button {
  border: 0;
  background: transparent;
  color: var(--accent-color);
  cursor: pointer;
  font-size: 0.74rem;
}
@keyframes reader-paragraph-pulse {
  50% { opacity: 0.35; }
}
.reader-view__paragraph-stage {
  position: relative;
}
.reader-view__paragraph-text {
  position: relative;
  z-index: 1;
}
.reader-line-strut {
  display: inline-block;
  width: 0;
  overflow: hidden;
  font-size: 0;
  line-height: 0;
  pointer-events: none;
  user-select: none;
}
.reader-view__paragraph p,
.reader-view__paragraph h2 {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.reader-view__heading {
  margin-top: 34px;
}
.reader-view__heading h2 {
  margin-bottom: 18px;
  color: var(--accent-color);
  font-size: 1.25em;
  font-weight: 600;
}
.reader-view__image {
  max-width: 100%;
  margin: 24px auto;
}
.reader-capsule__part--lookup {
  cursor: pointer;
  touch-action: pan-y;
}
.reader-capsule__part--merging {
  background: var(--accent-light);
  text-decoration: underline;
  text-decoration-color: var(--accent-color);
}
.reader-capsule__part {
  white-space: pre-wrap;
}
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
.reader-selection-action button {
  padding: 5px 9px;
  border: 0;
  border-radius: 999px;
  background: var(--accent-color);
  color: #fff;
  cursor: pointer;
  font-size: 0.74rem;
}
.reader-selection-action__cancel {
  background: transparent !important;
  color: var(--text-secondary) !important;
}
.reader-lookup__context {
  padding-bottom: 6px;
}
.reader-lookup__chain-particles { display: grid; gap: 7px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-color); }
.reader-lookup__connection-tree { display: grid; gap: 6px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-color); }
.reader-lookup__rule-metadata { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 7px; color: var(--text-secondary); font-size: .68rem; }
.reader-lookup__rule-metadata span { padding: 2px 5px; border: 1px solid var(--glass-border); border-radius: 4px; }
.reader-lookup__connection-tree > strong { color: var(--accent-color); font-size: .76rem; }
.reader-lookup__tree-node { display: grid; gap: 1px; min-width: 0; padding: 5px 7px; border: 1px solid var(--glass-border); border-radius: 5px; background: #fff; color: var(--text-primary); }
.reader-lookup__tree-node small { overflow-wrap: anywhere; color: var(--text-secondary); font-size: .68rem; }
.reader-lookup__tree-node--root { margin-bottom: 1px; }
.reader-lookup__tree-branch { display: grid; grid-template-columns: 14px minmax(0, 1fr); align-items: stretch; gap: 4px; margin-left: 7px; }
.reader-lookup__tree-branch > i { position: relative; display: block; width: 10px; border-left: 1px solid var(--border-color); border-bottom: 1px solid var(--border-color); }
.reader-lookup__summary {
  display: grid;
  min-width: 0;
  gap: 2px;
  font-size: 0.75rem;
}
.reader-lookup__summary strong {
  color: var(--accent-color);
}
.reader-lookup__summary span,
.reader-lookup__summary small {
  overflow-wrap: anywhere;
  color: var(--text-secondary);
  font-family: var(--font-ja);
}
.reader-lookup__detail {
  display: grid;
  gap: 2px;
  color: var(--text-secondary);
  font-size: 0.75rem;
}
.reader-lookup__detail strong {
  color: var(--accent-color);
}
.reader-lookup__tag {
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
.reader-lookup__state {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin: 8px 0;
}
.reader-lookup__state button {
  padding: 4px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 0.75rem;
}
.reader-lookup__state button:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}
.reader-lookup__state {
  align-items: center;
  justify-content: space-between;
  color: var(--text-muted);
  font-size: 0.72rem;
}
.reader-lookup__error {
  margin: 8px 0;
  color: var(--novelty-high-text);
  font-size: 0.8rem;
}
@media (max-width: 700px) {
  .reader-view__chapter {
    display: none;
  }
  .reader-view__scroll {
    padding-inline: 16px;
  }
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
@media (prefers-reduced-motion: reduce) {
  .reader-view__workspace { transition: none; }
  .reader-view__paragraph--analyzing::before { animation: none; }
  .reader-dock-enter-active,
  .reader-dock-leave-active { transition: none; }
}
</style>
