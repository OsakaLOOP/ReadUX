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
  GitBranch,
  ListTree,
  LoaderCircle,
  Moon,
  RotateCcw,
  Search,
  Settings2,
  Type,
  X,
} from "@lucide/vue";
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
import ReaderCapsule from "./ReaderCapsule.vue";
import ReaderMorphologySummary from "./ReaderMorphologySummary.vue";
import ParticleGrammarPopover from "../grammar/ParticleGrammarPopover.vue";
import MorphologyLayoutToggle from "../explanation/MorphologyLayoutToggle.vue";
import ParagraphSyntaxOverlay from "./syntax/ParagraphSyntaxOverlay.vue";
import SyntaxStructureDiagram from "./syntax/SyntaxStructureDiagram.vue";
import ReaderSyntaxPanel from "./syntax/ReaderSyntaxPanel.vue";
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
import { morphologyLocalTransition } from "../../reader/morphologyBubble";
import ReaderConnectionTree from "./ReaderConnectionTree.vue";
import { capsulesForParts, componentForRange } from "../../reader/capsuleProjection";
import type { CapsuleActiveRange } from "../../reader/capsuleRuns";
import { grammarMorphemeLookup } from "../../grammar/particleEntries";
import ReaderExplanationBubble from "./ReaderExplanationBubble.vue";
import ReaderImageBlock from "./ReaderImageBlock.vue";
import ReaderNavigationPanel from "./ReaderNavigationPanel.vue";
import ReaderProgressBar from "./ReaderProgressBar.vue";
import ReaderSurface from "./ReaderSurface.vue";
import { isTauri } from "@tauri-apps/api/core";
import { nlpRequest } from "../../services/nlp";
import { isStaticReader } from "../../services/staticAnalysis";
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
  estimateReaderRow,
  resolveReaderRowMeasurement,
} from "../../reader/virtualization";
import {
  dictionaryLookupFromSearch,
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
  const diagramExtra =
    row?.kind === "text" && activeDiagram.value?.rowKey === row.key
      ? (diagramHeights[row.key] ?? 220)
      : 0;
  const extraHeight =
    (metrics?.topPadding ? metrics.topPadding + 6 : 0)
    + (metrics?.bottomPadding ? metrics.bottomPadding + 6 : 0)
    + diagramExtra;
  return estimateReaderRow({
    kind: row?.kind ?? "text",
    heading: row?.kind === "text" && Boolean(row.heading),
    viewportHeight: scrollElement.value?.clientHeight ?? window.innerHeight,
    fontSize: props.appearance.fontSize,
    lineHeight: props.appearance.lineHeight,
    contentWidth: Math.min(
      props.appearance.contentWidth,
      Math.max(
        0,
        (scrollElement.value?.clientWidth ?? window.innerWidth) -
          (window.innerWidth <= 700 ? 32 : 48),
      ),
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
  const observedSize = entry?.borderBoxSize?.[0]?.blockSize;
  return resolveReaderRowMeasurement({
    kind: row?.kind ?? "text",
    imageState:
      element.querySelector<HTMLElement>("[data-image-state]")?.dataset
        .imageState,
    cachedSize: row ? instance.itemSizeCache.get(row.key) : undefined,
    estimatedSize: row?.kind === "image" ? estimateRow(index) : 0,
    observedSize,
    elementSize: observedSize ?? element.getBoundingClientRect().height,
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
) => item.end <= (instance.scrollOffset ?? 0);
const visibleRows = computed(() =>
  virtualizer.value
    .getVirtualItems()
    .map((item) => ({ item, row: rows.value[item.index] }))
    .filter((value) => value.row),
);
const visibleRange = computed<[number, number]>(() => {
  const ranges = visibleRows.value
    .map(({ row }) => (row.kind === "text" ? row.paragraph.charRange : null))
    .filter((range): range is [number, number] => Boolean(range));
  if (ranges.length === 0) return [0, 1536];
  return [
    Math.max(0, Math.min(...ranges.map((range) => range[0])) - 768),
    Math.max(...ranges.map((range) => range[1])) + 768,
  ];
});
const currentOffset = ref(props.initialOffset);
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

const activeSyntaxHeaderIdentity = computed(() =>
  relatedWord.value ? null : activeSyntaxView.value?.headerIdentity ?? null,
);

const activeDiagramSentence = computed(() => {
  if (!activeDiagram.value || !syntaxCorpus.value) return null;
  void syntaxIndexVersion.value;
  return syntaxCorpus.value.sentenceByKey.get(activeDiagram.value.sentenceKey) ?? null;
});

const syntaxFallbackSurface = computed(() => {
  if (activeHit.value || !syntaxFocusRange.value) return "";
  return preparedCharacters.value.slice(...syntaxFocusRange.value).join("");
});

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
    hoveredSyntaxRanges.value?.some(
      (r) => r[0] < paraRange[1] && r[1] > paraRange[0],
    )
  ) {
    return true;
  }
  if (hoveredSyntaxEdgeKey.value && activeDiagram.value?.rowKey === row.key) {
    return true;
  }
  if (
    !hasActiveSyntaxDecoration(syntaxOptions.value)
    && activeDiagram.value?.rowKey !== row.key
  ) {
    return false;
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

function syncRowMeasurement(rowKey: string) {
  void nextTick().then(() => {
    const element = rowElements.get(rowKey);
    if (!element?.isConnected) return;
    const index = Number(element.dataset.index);
    if (!Number.isFinite(index) || rows.value[index]?.key !== rowKey) return;
    const diagramEl = element.querySelector<HTMLElement>("[data-syntax-diagram]");
    if (diagramEl) {
      diagramHeights[rowKey] = Math.ceil(diagramEl.getBoundingClientRect().height + 26);
    } else {
      delete diagramHeights[rowKey];
    }
    const measured = measureReaderRow(element, undefined, virtualizer.value);
    virtualizer.value.resizeItem(index, measured);
  });
}

function updateParagraphSyntaxMetrics(rowKey: string, metrics: ParagraphSyntaxMetrics) {
  const prev = paragraphSyntaxMetrics[rowKey];
  if (
    prev
    && prev.topPadding === metrics.topPadding
    && prev.bottomPadding === metrics.bottomPadding
    && prev.minLineHeightPx === metrics.minLineHeightPx
  ) {
    return;
  }
  paragraphSyntaxMetrics[rowKey] = metrics;
  syncRowMeasurement(rowKey);
}

function paragraphLineHeightStyle(rowKey: string): string | undefined {
  const needed = paragraphSyntaxMetrics[rowKey]?.minLineHeightPx ?? 0;
  if (!needed) return undefined;
  const basePx = props.appearance.fontSize * props.appearance.lineHeight;
  return needed > basePx ? `${needed}px` : undefined;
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
  activeDiagram.value = null;
  hoveredSyntaxEdgeKey.value = null;
  hoveredSyntaxRanges.value = null;
  if (prevRowKey) syncRowMeasurement(prevRowKey);
}

function handleWorkspaceTransitionEnd(event: TransitionEvent) {
  if (event.propertyName === "grid-template-columns") {
    syntaxLayoutVersion.value += 1;
    virtualizer.value.measure();
  }
}

async function ensureDiagramAndFocusVisible(rowKey: string) {
  await nextTick();
  await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  syncRowMeasurement(rowKey);
  await nextTick();
  await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  const scroll = scrollElement.value;
  const rowEl = rowElements.get(rowKey);
  const diagramEl = rowEl?.querySelector<HTMLElement>("[data-syntax-diagram]");
  if (!scroll || !rowEl || !diagramEl) return;
  const scrollRect = scroll.getBoundingClientRect();
  const diagramRect = diagramEl.getBoundingClientRect();
  const rowRect = rowEl.getBoundingClientRect();
  if (diagramRect.bottom > scrollRect.bottom - 16) {
    const maxShift = Math.max(0, rowRect.top - scrollRect.top - 16);
    const needed = diagramRect.bottom - (scrollRect.bottom - 16);
    const shift = Math.min(needed, maxShift);
    if (shift > 4) {
      scroll.scrollBy({ top: shift, behavior: "smooth" });
    }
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
  // 前端独立有界 64 单元投影 LRU：仅在同一会话/代次切换或显式失效时淘汰，不再因后端 24 单元淘汰清空前端已投影缓存。
  const retained = new Map<string, UnitLookup>();
  for (const [key, lookup] of groups.value) {
    if (!matchesSessionGeneration(props.session, lookup.sessionId, lookup.generation)) continue;
    const current = documentUnit(lookup.unit.unit_id);
    if (current && current.stage === "failed") continue;
    if (current && current.artifact_revision !== lookup.unit.artifact_revision) continue;
    retained.set(key, lookup);
  }
  while (retained.size > FRONTEND_UNIT_LRU_LIMIT) {
    const oldest = retained.keys().next().value;
    if (oldest === undefined) break;
    retained.delete(oldest);
  }
  if (retained.size !== groups.value.size) groups.value = retained;
  const tasks = props.session.plan.units
    .map((unitPlan) => [unitPlan, documentUnit(unitPlan.id)] as const)
    .filter(
      (item): item is [(typeof props.session.plan.units)[number], UnitUpdate] =>
        Boolean(item[1]) &&
        item[0].anchor.char_range[1] > visibleRange.value[0] &&
        item[0].anchor.char_range[0] < visibleRange.value[1],
    )
    .map(([unitPlan, unit]) => loadTargets(unitPlan, unit));
  await Promise.all(tasks);
}

function requestVisibleUnits() {
  clearTimeout(rangeTimer);
  if (!visibleRows.value.length || props.session.paused) return;
  const visible = props.session.plan.units.filter(
    (unit) =>
      unit.anchor.char_range[1] > visibleRange.value[0] &&
      unit.anchor.char_range[0] < visibleRange.value[1],
  );
  const key = `${props.session.session_id}:${visible[0]?.id}:${visible[visible.length - 1]?.id}`;
  if (key === requestedRange || !visible.length) return;
  rangeTimer = setTimeout(() => {
    requestedRange = key;
    emit("range", [
      visible[0].anchor.char_range[0],
      visible[visible.length - 1].anchor.char_range[1],
    ]);
  }, 120);
}

function unitLookups(): UnitLookup[] {
  return [...groups.value.values()].filter(lookupIsCurrent);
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
  const rawAnnotations = paragraphAnnotationsMap.value.get(row.key) ?? [];
  const annotations = rawAnnotations.length
    ? readerRubyAnnotations(rawAnnotations, validations).filter(
        (annotation) =>
          annotation.char_range[0] >= block.charRange[0] &&
          annotation.char_range[1] <= block.charRange[1],
      )
    : [];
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
    capsules: TextCapsule[];
  }
>();
const visibleCapsules = computed(() => {
  const lookups = unitLookups();
  const matches = findMatches.value;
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
      entry.lookups.length !== relevant.length ||
      entry.lookups.some((lookup, index) => lookup !== relevant[index])
    ) {
      entry = {
        lookups: relevant,
        prepared: prepared.value,
        selection,
        highlight,
        findKey,
        capsules: capsulesForParts(partsFor(row, relevant)),
      };
    }
    next.set(row, entry);
    result.set(row.key, entry.capsules);
  }
  rowProjectionCache = next;
  return result;
});

const visibleParts = computed(
  () =>
    new Map(
      [...visibleCapsules.value.values()]
        .flatMap((capsules) => capsules.flatMap((capsule) => capsule.parts))
        .map((part) => [part.key, part]),
    ),
);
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

function pointerTextOffset(event: PointerEvent): number | null {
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
    scheduleLookup(part.hit, event, part.detail);
  } else if (morphologyLayout.docked.value && syntaxCorpus.value) {
    // 无词典目标的标点/纯功能词在固定侧栏下仍可更新 L7 焦点与精简语法面板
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
      morphologyLayout.active.value = true;
      morphologyLayout.contentKey.value = `syntax:${part.range[0]}:${part.range[1]}`;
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
  if (event.button === 0 && event.detail >= 2) {
    handleParagraphDoubleClick(row, event);
  }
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

  const prevRowKey = activeDiagram.value?.rowKey;
  activeDiagram.value = {
    sentenceKey: focus.logicalSentence.globalKey,
    rowKey: row.key,
  };
  if (prevRowKey && prevRowKey !== row.key) {
    syncRowMeasurement(prevRowKey);
  }
  void ensureDiagramAndFocusVisible(row.key);
}

function handlePartPointerEnter(part: TextPart, event: PointerEvent, row: ReaderTextRow) {
  if (hasActiveSyntaxDecoration(syntaxOptions.value) || activeDiagram.value?.rowKey === row.key) {
    const slice = visibleSyntaxSlices.value.get(row.key);
    const activeSentence = activeDiagramSentence.value ?? activeSyntaxFocus.value?.logicalSentence ?? null;
    const bRange = resolveSentenceHoverPreviewRange({
      activeSentence,
      slice,
      partRange: part.range,
    });
    if (!bRange) {
      clearBodySyntaxHover();
    } else {
      const prev = hoveredSyntaxRanges.value?.[0];
      if (!prev || prev[0] !== bRange[0] || prev[1] !== bRange[1]) {
        hoveredSyntaxRanges.value = [bRange];
      }
    }
  }
  if (part.hit) {
    scheduleLookup(part.hit, event, part.detail);
  } else {
    scheduleCloseLookup(event);
  }
}

function handlePartPointerLeave() {
  leavePart();
}

function clearBodySyntaxHover() {
  if (hoveredSyntaxRanges.value) {
    hoveredSyntaxRanges.value = null;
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
  if (scrollIntoView) {
    const scroll = scrollElement.value;
    let needsScroll = !rowEl?.isConnected;
    if (!needsScroll && scroll && rowEl) {
      const sRect = scroll.getBoundingClientRect();
      const rRect = rowEl.getBoundingClientRect();
      if (rRect.top < sRect.top + 16 || rRect.bottom > sRect.bottom - 16) {
        needsScroll = true;
      }
    }
    if (needsScroll) {
      virtualizer.value.scrollToIndex(rowIndex, { align: "center" });
      await nextTick();
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      rowEl = rowElements.get(targetRow.key);
    }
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

async function scrollMorphologyToTop() {
  if (!morphologyLayout.docked.value) return;
  await nextTick();
  await nextTick();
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

function selectConnectionPart(id: string) {
  const localRange = activeDetail.value?.connection?.sentence.find((part) => part.id === id)?.range;
  const hit = activeHit.value;
  if (!localRange || !hit) return;
  const unitId = hit.unit.unit.unit_id;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  const range: [number, number] = [localRange[0] + offset, localRange[1] + offset];
  const parts = [...visibleCapsules.value.values()].flat().flatMap((capsule) => capsule.parts).filter((item) =>
    item.hit?.unit.unit.unit_id === unitId && item.detail && item.range[0] < range[1] && item.range[1] > range[0]);
  const part = parts.find((item) => item.detailRole === "grammar") ?? parts[0];
  const source = part && scrollElement.value?.querySelector<HTMLElement>(`[data-part-key="${CSS.escape(part.key)}"]`);
  if (part?.hit && source) openLookup(part.hit, source, part.range, part.detail);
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
  source: HTMLElement,
  range: [number, number],
  detail: ReaderMorphologyDetail | null,
) {
  clearTimeout(closeTimer);
  closeTimer = undefined;
  lookupSource.value = source;
  if (morphologyLayout.mode.value === "sheet") void keepLookupSourceAboveSheet();
  morphologyLayout.active.value = true;
  morphologyLayout.contentKey.value = `${hit.key}:${range.join(':')}`;
  activePartRange.value = range;
  syntaxFocusRange.value = range;
  if (mergedHit.value?.key === hit.key) detail ??= activeDetail.value;
  const outer = outerForHit(hit);
  const component = componentForHit(hit, range, detail);
  activeCapsule = source.closest<HTMLElement>(".reader-capsule") ?? source;
  positionLookupAt(
    snapshotRect(source.getBoundingClientRect()),
    component ? "component" : detail ? "detail" : null,
  );
  activeDetail.value = detail;
  activeDetailRole.value = source.dataset.detailRole as "stem" | "grammar" | undefined;
  if (detail && source.dataset.detailRole === "grammar") void scrollMorphologyToTop();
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
  cancelCloseLookup();
  clearTimeout(hoverTimer);
  pendingCapsule = null;
  const source = event.currentTarget as HTMLElement;
  const capsule = source.closest<HTMLElement>(".reader-capsule") ?? source;
  const anchor = snapshotRect(source.getBoundingClientRect());
  const range: [number, number] = [
    Number(source.dataset.charStart),
    Number(source.dataset.charEnd),
  ];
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
    pendingCapsule = null;
    activeCapsule = capsule;
    if (hit.target.decision !== "grammar" || builtinParticle(hit))
      openLookup(hit, source, range, detail);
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
  if (mergedHit.value) return;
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
    closeLookup({ preserveDiagram: true });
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
      (target instanceof Element && Boolean(target.closest('[data-morphology-layout-shell="reader"]'))),
    );
  return insideElement;
}

let pointerMonitorRaf: number | null = null;
let lastPointerEvent: PointerEvent | null = null;

function monitorLookupPointer(event: PointerEvent) {
  pointerPosition = { x: event.clientX, y: event.clientY };
  if (!activeHit.value || mergedHit.value || morphologyLayout.docked.value) return;
  lastPointerEvent = event;
  if (pointerMonitorRaf !== null) return;
  pointerMonitorRaf = requestAnimationFrame(() => {
    pointerMonitorRaf = null;
    const ev = lastPointerEvent;
    if (!ev || !activeHit.value || mergedHit.value || morphologyLayout.docked.value) return;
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
      if (!hit.selectionDocument && !isStaticReader) {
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

function closeLookup(options: { preserveDiagram?: boolean } = {}) {
  ++queryGeneration;
  ++componentGeneration;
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
  if (!options.preserveDiagram) {
    syntaxFocusRange.value = null;
    hoveredSyntaxRanges.value = null;
    hoveredSyntaxEdgeKey.value = null;
    const prevDiagramRow = activeDiagram.value?.rowKey;
    activeDiagram.value = null;
    for (const key of Object.keys(paragraphSyntaxMetrics)) {
      const m = paragraphSyntaxMetrics[key];
      if (m.topPadding || m.bottomPadding || m.minLineHeightPx) {
        paragraphSyntaxMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
        syncRowMeasurement(key);
      }
    }
    if (prevDiagramRow) syncRowMeasurement(prevDiagramRow);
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
  if (!activeQuery.value) return;
  const previous = {
    query: activeQuery.value,
    word: relatedWord.value,
    search: relatedSearch.value,
  };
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
  if (mergedHit.value) handleLookupResize();
  else if (!morphologyLayout.docked.value) closeLookup({ preserveDiagram: true });
  if (scrollOffsetRaf === null) {
    scrollOffsetRaf = requestAnimationFrame(() => {
      scrollOffsetRaf = null;
      const el = scrollElement.value;
      if (!el) return;
      const firstVisible = virtualizer.value
        .getVirtualItems()
        .find((item) => item.end > el.scrollTop);
      if (firstVisible)
        currentOffset.value = rowCharacterOffset(rows.value[firstVisible.index]);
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

function handleLookupResize() {
  syntaxLayoutVersion.value += 1;
  if (morphologyLayout.docked.value) {
    refreshLookupPosition();
    return;
  }
  if (!mergedHit.value) {
    closeLookup();
    return;
  }
  const element = scrollElement.value?.querySelector<HTMLElement>(
    `[data-lookup-key="${mergedHit.value.key}"]`,
  );
  if (element)
    lookupAnchor.value = snapshotRect(element.getBoundingClientRect());
  refreshLookupPosition();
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
}

async function restoreOffset() {
  await nextTick();
  if (!scrollElement.value || !props.initialOffset) return;
  virtualizer.value.scrollToIndex(
    rowIndexForOffset(rows.value, props.initialOffset),
    { align: "start" },
  );
  currentOffset.value = props.initialOffset;
}

function dismissLookup(event: PointerEvent) {
  if (mergeDrag.value) return;
  if (event.target instanceof Element && event.target.closest(".morphology-layout-toggle")) return;
  if (event.target instanceof Element && event.target.closest("[data-lookup-key]")) return;
  if (event.target instanceof Element && event.target.closest("[data-syntax-diagram]")) return;
  if (event.target instanceof Element && event.target.closest(".l7-overlay-svg")) return;
  // 若同段首击撑开留白或移动版心导致双击第二次按下落在段落留白区，保留当前焦点以让双击正常完成
  if (
    lastParagraphTap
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

watch(
  () => [
    props.session,
    props.session.session_id,
    props.session.generation,
    props.session.revision,
  ],
  () => {
    syntaxCorpus.value = syntaxIndex.syncSession(props.session);
    syntaxIndexVersion.value = syntaxIndex.version;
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
  [
    () => props.session.session_id,
    () => props.session.revision,
    () => props.session.generation,
    () => visibleRange.value[0],
    () => visibleRange.value[1],
  ],
  ([sessionId, , generation], previous) => {
    if (!previous || sessionId !== previous[0] || generation !== previous[2]) {
      requestedRange = "";
      groups.value = new Map();
      targetErrors.value = new Map();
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
    virtualizer.value.measure();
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
onMounted(() => {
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
  void restoreOffset();
});
onBeforeUnmount(() => {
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
            title="语法显示"
            aria-label="语法显示"
            :aria-pressed="syntaxEnabled"
            @click="showSyntaxMenu = true"
          >
            <GitBranch :size="17" aria-hidden="true" />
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
                :class="{ 'reader-view__heading': visible.row.heading }"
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
                    :para-range="visible.row.paragraph.charRange"
                    :slice="visibleSyntaxSlices.get(visible.row.key)!"
                    :focus="activeSyntaxFocus"
                    :hovered-highlight-ranges="hoveredSyntaxRanges"
                    :external-hovered-edge-key="hoveredSyntaxEdgeKey"
                    :options="syntaxOptions"
                    :layout-version="syntaxLayoutVersion"
                    @focus-range="void focusSyntaxRange($event, { scrollIntoView: true })"
                    @hover-edge="hoveredSyntaxEdgeKey = $event"
                    @hover-ranges="hoveredSyntaxRanges = $event"
                    @metrics="updateParagraphSyntaxMetrics(visible.row.key, $event)"
                  />
                  <component
                    :is="visible.row.heading ? 'h2' : 'p'"
                    class="reader-view__paragraph-text"
                    :style="{ lineHeight: paragraphLineHeightStyle(visible.row.key) }"
                    @pointerleave="clearBodySyntaxHover"
                  >
                    <ReaderCapsule
                      v-for="capsule in visibleCapsules.get(visible.row.key) ?? []"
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
              </section>
            </div>

            <!-- 双击正文句子后在段落下方原位插入全宽语法结构图（最大宽度为页面减去右侧面板） -->
            <div
              v-if="visible.row.kind === 'text' && syntaxCorpus && activeDiagram?.rowKey === visible.row.key && activeDiagramSentence"
              class="reader-row__diagram"
            >
              <SyntaxStructureDiagram
                :show="true"
                :corpus="syntaxCorpus"
                :sentence="activeDiagramSentence"
                :active-bunsetsu-key="activeSyntaxFocus?.bunsetsu?.globalKey ?? null"
                :external-hovered-edge-key="hoveredSyntaxEdgeKey"
                :external-hovered-ranges="hoveredSyntaxRanges"
                @close="closeSyntaxDiagram"
                @focus-range="void focusSyntaxRange($event, { scrollIntoView: true })"
                @hover-edge="hoveredSyntaxEdgeKey = $event"
                @hover-ranges="hoveredSyntaxRanges = $event"
                @resized="syncRowMeasurement(visible.row.key)"
              />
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

    <TooltipPanel
      :show="Boolean(activeHit) && !activeParticle && (activeHit?.target.decision !== 'grammar' || Boolean(activeHit && builtinParticle(activeHit)))"
      :x="lookupPosition.x"
      :y="lookupPosition.y"
      :width="lookupPosition.width"
      :max-height="lookupPosition.maxHeight"
      :docked="morphologyLayout.docked.value"
      :token="null"
      :headword="relatedWord || activeHit?.target.surface"
      :lookup="activeQuery"
      :source-presentation="relatedWord ? null : activeSourcePresentation"
      :syntax-identity="activeSyntaxHeaderIdentity"
      :loading="queryBusy"
      :can-go-back="lookupHistory.length > 0"
      :summary-visible="!relatedWord && Boolean(chainOverview)"
      panel-id="reader-dictionary"
      @enter="cancelCloseLookup"
      @leave="scheduleCloseLookup"
      @close="closeLookup"
      @back="backLookup"
      @select-form="selectLookupForm"
      @navigate="void navigateLookup($event)"
    >
      <template #summary>
        <ReaderMorphologySummary v-if="!relatedWord" :chains="chainSummaries" />
      </template>
      <template #context>
        <div v-if="activeHit" class="reader-lookup__context">
          <div v-if="wordState && !relatedWord" class="reader-lookup__state">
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
          <p v-if="queryError" class="reader-lookup__error">{{ queryError }}</p>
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
      :show="Boolean(activeParticle)"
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
      <ReaderConnectionTree :key="activeDetail.connection.sentence[0]?.id ?? activeDetail.connection.id" :diagram="activeDetail.connection" :max-height="morphologyLayout.docked.value ? Number.POSITIVE_INFINITY : available" :scroll-mode="morphologyLayout.docked.value ? 'flow' : 'split'" @resize="refreshLookupPosition" @select="selectConnectionPart" />
    </ReaderExplanationBubble>
    <ReaderSyntaxPanel
      v-if="morphologyLayout.docked.value && activeSyntaxView && !relatedWord"
      :view="activeSyntaxView"
      :fallback-surface="syntaxFallbackSurface"
      @focus-range="void focusSyntaxRange($event, { scrollIntoView: true })"
      @hover-ranges="hoveredSyntaxRanges = $event"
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
  margin: 0 0 var(--reader-paragraph-gap, 20px);
}
.reader-view__paragraph-stage {
  position: relative;
}
.reader-view__paragraph-text {
  position: relative;
  z-index: 1;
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
@media (prefers-reduced-motion: reduce) {
  .reader-view__workspace { transition: none; }
  .reader-dock-enter-active,
  .reader-dock-leave-active { transition: none; }
}
</style>
