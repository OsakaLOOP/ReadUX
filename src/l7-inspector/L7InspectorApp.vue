<script setup lang="ts">
import {
  BookOpen,
  ChevronDown,
  ChevronUp,
  Compass,
  Search,
  Settings2,
  Type,
  X,
} from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowReactive, shallowRef, watch } from "vue";
import ReaderCapsule from "../components/reader/ReaderCapsule.vue";
import TooltipPanel from "../components/TooltipPanel.vue";
import ReaderMorphologySummary from "../components/reader/ReaderMorphologySummary.vue";
import ReaderExplanationBubble from "../components/reader/ReaderExplanationBubble.vue";
import ReaderMorphologyEntry from "../components/reader/ReaderMorphologyEntry.vue";
import ReaderConnectionTree from "../components/reader/ReaderConnectionTree.vue";
import ParticleGrammarPopover from "../components/grammar/ParticleGrammarPopover.vue";
import ReaderAppearancePanel from "../components/reader/ReaderAppearancePanel.vue";
import DictionarySettingsPanel from "../components/dictionary/DictionarySettingsPanel.vue";
import ReaderSurface from "../components/reader/ReaderSurface.vue";
import ParagraphSyntaxOverlay from "../components/reader/syntax/ParagraphSyntaxOverlay.vue";
import SyntaxStructureDiagram from "../components/reader/syntax/SyntaxStructureDiagram.vue";
import ReaderSyntaxPanel from "../components/reader/syntax/ReaderSyntaxPanel.vue";
import L7ObservationIndex from "./L7ObservationIndex.vue";
import {
  DEFAULT_INSPECTOR_SYNTAX_OPTIONS,
  buildL7CorpusIndex,
  buildSyntaxPanelView,
  hasActiveSyntaxDecoration,
  resolveL7Focus,
  resolveSentenceHoverPreviewRange,
  sliceParagraphL7,
  type CharRange,
  type L7CorpusIndex,
  type L7FocusContext,
  type ParagraphL7Slice,
  type ParagraphSyntaxMetrics,
  type SyntaxDisplayOptions,
} from "../reader/syntax";
import { compileReaderDocumentAsync, type ReaderDocument, type ReaderTextBlock } from "../reader/document";
import { capsulesForParts, componentForRange, type LookupGroup, type LookupTarget } from "../reader/capsuleProjection";
import type { CapsuleActiveRange } from "../reader/capsuleRuns";
import {
  dictionaryLookupFromSearch,
  readerCapsuleRanges,
  readerChains,
  readerMorphologyHits,
  readerRubyAnnotations,
  readerTargetPresentation,
  type ReaderMorphologyDetail,
  type ReaderMorphologyHit,
} from "../reader/lookupPresentation";
import { morphologyLocalTransition } from "../reader/morphologyBubble";
import { grammarMorphemeLookup } from "../grammar/particleEntries";
import { findTextMatches, type FindMatch } from "../reader/find";
import { DEFAULT_READER_APPEARANCE, type ReaderAppearance } from "../reader/reading";
import type { DocumentPlan, DocumentUpdate, UnitUpdate } from "../reader/session";
import type { LibraryBook, LibraryBookSummary } from "../reader/library";
import { staticCatalog, staticReaderRequest } from "../services/staticLibrary";
import { staticNlpRequest } from "../services/staticAnalysis";
import { isWebWasmMode } from "../services/runtime";
import { readerRequest } from "../services/reader";
import { nlpRequest } from "../services/nlp";
import type { DictionaryLookup, DictionarySettings } from "../types";
import type { QueryOutput, UnifiedDocument } from "../types/nlp";
import "../styles/main.css";

const MAX_UNITS = 10;

interface UnitLookup {
  sessionId: string;
  generation: number;
  unit: UnitUpdate;
  contextOffset: number;
  group: LookupGroup;
  range: CharRange;
  capsules: { key: string; range: CharRange }[];
  morphology: ReaderMorphologyHit[];
}

interface TargetHit {
  key: string;
  unit: UnitLookup;
  target: LookupTarget;
  range: CharRange;
  children: LookupTarget[];
  selectionDocument?: UnifiedDocument;
}

interface TextPart {
  key: string;
  text: string;
  annotation?: { char_range: CharRange; reading: string };
  range: CharRange;
  hit: TargetHit | null;
  detail: ReaderMorphologyDetail | null;
  detailRole?: "stem" | "grammar";
  detailRange?: CharRange;
  capsuleKey: string | null;
}

interface TextCapsule {
  key: string;
  capsuleKey: string | null;
  parts: TextPart[];
  runs: { key: string; reading?: string; parts: TextPart[] }[];
}

interface RenderParagraph {
  block: ReaderTextBlock;
  unitIndex: number;
  startsUnit: boolean;
  capsules: TextCapsule[];
  l7Slice: ParagraphL7Slice;
}

// 加载与书籍状态
const loading = ref(true);
const loadError = ref("");
const book = shallowRef<LibraryBook | null>(null);
const readerDoc = shallowRef<ReaderDocument | null>(null);
const plan = shallowRef<DocumentPlan | null>(null);
const sessionId = ref("");
const unitLookups = shallowRef<UnitLookup[]>([]);
const corpus = shallowRef<L7CorpusIndex | null>(null);
const preparedCharacters = computed(() => Array.from(plan.value?.prepared.text ?? ""));

// 使用标准阅读行距与排版参数
const appearance = ref<ReaderAppearance>({
  ...DEFAULT_READER_APPEARANCE,
});
const layoutVersion = ref(0);
const showAppearance = ref(false);
const showDictionarySettings = ref(false);
const showIndex = ref(false);
const showFind = ref(false);
const findQuery = ref("");
const findActiveIndex = ref(0);
const findInput = ref<HTMLInputElement | null>(null);

const sidePanelOpen = ref(true);

// 仅保留「语法高亮（无 / 仅焦点）」与「结构显示（文节结构 / 从句结构）」两项选项
const overlayOptions = reactive<SyntaxDisplayOptions>({
  ...DEFAULT_INSPECTOR_SYNTAX_OPTIONS,
});

// 双击正文句子打开的全宽语法结构图（失焦、按 Esc 或点击关闭按钮后关闭）
const activeDiagram = shallowRef<{ sentenceKey: string; blockId: string } | null>(null);

// 动态记录各段落上方弧线、下方托盘与多行内部所需的最小行高，防止跨段与行间碰撞
const paragraphMetrics = reactive<Record<string, ParagraphSyntaxMetrics>>({});

function updateParagraphMetrics(
  blockId: string,
  metrics: ParagraphSyntaxMetrics,
) {
  const prev = paragraphMetrics[blockId];
  if (
    prev
    && prev.topPadding === metrics.topPadding
    && prev.bottomPadding === metrics.bottomPadding
    && prev.minLineHeightPx === metrics.minLineHeightPx
  ) return;
  paragraphMetrics[blockId] = metrics;
}

function paragraphLineHeightStyle(blockId: string): string | undefined {
  const needed = paragraphMetrics[blockId]?.minLineHeightPx ?? 0;
  if (!needed) return undefined;
  const basePx = appearance.value.fontSize * appearance.value.lineHeight;
  return needed > basePx ? `${needed}px` : undefined;
}

function setHighlightMode(mode: "off" | "focus") {
  overlayOptions.highlight = mode;
  if (!hasActiveSyntaxDecoration(overlayOptions)) {
    for (const key of Object.keys(paragraphMetrics)) {
      paragraphMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
    }
  }
  layoutVersion.value += 1;
}

function closeDiagram() {
  activeDiagram.value = null;
  hoveredHighlightRanges.value = null;
  hoveredEdgeKey.value = null;
}

// 词典与查询状态（完全复用原静态阅读器协议）
const activeHit = shallowRef<TargetHit | null>(null);
const componentHit = shallowRef<TargetHit | null>(null);
const activePartRange = shallowRef<CharRange | null>(null);
const activeDetail = ref<ReaderMorphologyDetail | null>(null);
const activeQuery = shallowRef<DictionaryLookup | null>(null);
const componentQuery = shallowRef<DictionaryLookup | null>(null);
const queryBusy = ref(false);
const componentBusy = ref(false);
const queryError = ref("");
const componentError = ref("");
const relatedWord = ref("");
const relatedSearch = shallowRef<QueryOutput | null>(null);
const componentWord = ref("");
const componentSearch = shallowRef<QueryOutput | null>(null);
const lookupHistory = ref<{ query: DictionaryLookup; word: string; search: QueryOutput | null }[]>([]);
const componentHistory = ref<{ query: DictionaryLookup; word: string; search: QueryOutput | null }[]>([]);
const dictionaryNames = ref<string[]>([]);
const dictionaryOrder = ref<string[]>([]);
let queryGeneration = 0;
let componentGeneration = 0;

// L7 焦点与双向联动状态
const activeFocusRange = shallowRef<CharRange | null>(null);
const hoveredHighlightRanges = shallowRef<CharRange[] | null>(null);
const hoveredEdgeKey = ref<string | null>(null);
const activeUnitIndex = ref(0);
const scrollElement = ref<HTMLElement | null>(null);
const paragraphRefs = new Map<string, HTMLElement>();
const stageRefs = shallowReactive<Record<string, HTMLElement>>({});
const visibleParagraphIds = ref<Set<string>>(new Set());
let visibilityObserver: IntersectionObserver | null = null;

const activeL7Focus = computed<L7FocusContext | null>(() => {
  if (!corpus.value || !activeFocusRange.value) return null;
  return resolveL7Focus(corpus.value, activeFocusRange.value);
});

const activeSyntaxView = computed(() => {
  const focus = activeL7Focus.value;
  if (!focus) return null;
  const lookup = unitLookups.value[focus.unitIndex];
  const explanations = lookup?.unit.document?.application?.explanations ?? [];
  const contextOffset = lookup?.contextOffset ?? 0;
  return buildSyntaxPanelView(focus, explanations, contextOffset, corpus.value);
});

const activeSyntaxHeaderIdentity = computed(() =>
  relatedWord.value ? null : activeSyntaxView.value?.headerIdentity ?? null,
);

const activeDiagramSentence = computed(() => {
  if (!activeDiagram.value || !corpus.value) return null;
  return corpus.value.sentenceByKey.get(activeDiagram.value.sentenceKey) ?? null;
});

const syntaxFallbackSurface = computed(() => {
  if (activeHit.value || !activeFocusRange.value) return "";
  return preparedCharacters.value.slice(...activeFocusRange.value).join("");
});

const dictionarySettings = computed<DictionarySettings>(() => ({
  available_dictionaries: dictionaryNames.value,
  dictionary_order: [
    ...dictionaryOrder.value.filter((name) => dictionaryNames.value.includes(name)),
    ...dictionaryNames.value.filter((name) => !dictionaryOrder.value.includes(name)),
  ],
  default_dictionary: dictionaryOrder.value[0] ?? dictionaryNames.value[0] ?? null,
}));

// 查找（限制在前 10 单元范围内）
const scopedText = computed(() => {
  if (!plan.value || !corpus.value) return "";
  return preparedCharacters.value.slice(0, corpus.value.endOffset).join("");
});
const findMatches = computed<FindMatch[]>(() => findTextMatches(scopedText.value, findQuery.value));
const findStatusLabel = computed(() => {
  if (!findQuery.value) return "请输入查找文本";
  if (!findMatches.value.length) return "未找到";
  return `${findActiveIndex.value + 1} / ${findMatches.value.length}`;
});

function builtinParticle(hit: TargetHit) {
  const morpheme = hit.unit.unit.document?.morphemes.find(
    (item) =>
      hit.target.morpheme_ids.includes(item.id)
      && ["助詞", "助動詞"].includes(item.pos[0] ?? "")
      && item.surface === hit.target.surface,
  );
  return morpheme ? grammarMorphemeLookup(morpheme, hit.unit.unit.document ?? undefined) : null;
}

const activeParticle = computed(() => (activeHit.value ? builtinParticle(activeHit.value) : null));
const componentParticle = computed(() => (componentHit.value ? builtinParticle(componentHit.value) : null));

function sourcePresentationForHit(hit: TargetHit | null) {
  if (!hit) return null;
  const doc = hit.selectionDocument ?? hit.unit.unit.document;
  return doc ? readerTargetPresentation(hit.target, doc) : null;
}
const activeSourcePresentation = computed(() => sourcePresentationForHit(activeHit.value));
const componentSourcePresentation = computed(() => sourcePresentationForHit(componentHit.value));

const chainSummaries = computed(() =>
  activeHit.value
    ? readerChains(activeHit.value.target, activeHit.value.selectionDocument ?? activeHit.value.unit.unit.document)
    : [],
);
const chainOverview = computed(() => {
  const chains = chainSummaries.value;
  return chains.length > 0;
});

function hitsForBlock(block: ReaderTextBlock, lookups: UnitLookup[]): TargetHit[] {
  const hits: TargetHit[] = [];
  for (const lookup of lookups) {
    for (const target of lookup.group.outer_targets) {
      const range: CharRange = [
        target.char_range[0] + lookup.contextOffset,
        target.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
      // 仅归属于本单元 anchor 范围，防止相邻单元重叠上下文产生重复命中
      if (range[0] < lookup.range[0] || range[0] >= lookup.range[1]) continue;
      const children = lookup.group.inner_targets
        .filter((child) => child.parent_outer_id === target.id)
        .map((child) => ({
          ...child,
          char_range: [
            child.char_range[0] + lookup.contextOffset,
            child.char_range[1] + lookup.contextOffset,
          ] as CharRange,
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
      const range: CharRange = [
        grammar.char_range[0] + lookup.contextOffset,
        grammar.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
      if (range[0] < lookup.range[0] || range[0] >= lookup.range[1]) continue;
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
  return hits.sort((a, b) => a.range[0] - b.range[0] || b.range[1] - a.range[1]);
}

function projectBlockCapsules(block: ReaderTextBlock, lookups: UnitLookup[]): TextCapsule[] {
  const hits = hitsForBlock(block, lookups);
  const details = lookups
    .flatMap((lookup) => lookup.morphology.map((hit) => ({ ...hit, lookup })))
    .filter((item) => item.range[0] < block.charRange[1] && item.range[1] > block.charRange[0])
    .map((item) => ({
      ...item,
      hit:
        hits.find((hit) => hit.unit === item.lookup && hit.target.id === item.targetId)
        ?? hits.find(
          (hit) =>
            hit.unit === item.lookup
            && hit.target.decision === "grammar"
            && hit.range[0] < item.range[1]
            && hit.range[1] > item.range[0],
        )
        ?? null,
    }))
    .filter((item): item is typeof item & { hit: TargetHit } => Boolean(item.hit))
    .sort((a, b) => (a.range[1] - a.range[0]) - (b.range[1] - b.range[0]));

  const boundaries = new Set<number>([block.charRange[0], block.charRange[1]]);
  const capsules = lookups
    .flatMap((lookup) => lookup.capsules)
    .filter((c) => c.range[0] < block.charRange[1] && c.range[1] > block.charRange[0]);
  const componentRanges = hits.flatMap((outer) => outer.children.map((child) => ({ range: child.char_range })));

  for (const item of [...hits, ...componentRanges, ...details, ...capsules]) {
    if (item.range[0] >= block.charRange[1] || item.range[1] <= block.charRange[0]) continue;
    boundaries.add(Math.max(block.charRange[0], item.range[0]));
    boundaries.add(Math.min(block.charRange[1], item.range[1]));
  }
  const validations = lookups.flatMap((lookup) =>
    (lookup.unit.document?.ruby_validations ?? []).map((validation) => ({
      ...validation,
      char_range: [
        validation.char_range[0] + lookup.contextOffset,
        validation.char_range[1] + lookup.contextOffset,
      ] as CharRange,
      candidate_char_range: [
        validation.candidate_char_range[0] + lookup.contextOffset,
        validation.candidate_char_range[1] + lookup.contextOffset,
      ] as CharRange,
    })),
  );
  const annotations = readerRubyAnnotations(plan.value?.prepared.annotations ?? [], validations).filter(
    (ann) => ann.char_range[0] >= block.charRange[0] && ann.char_range[1] <= block.charRange[1],
  );
  for (const ann of annotations) {
    boundaries.add(ann.char_range[0]);
    boundaries.add(ann.char_range[1]);
  }

  const points = [...boundaries].sort((a, b) => a - b);
  const parts: TextPart[] = points
    .slice(0, -1)
    .map((start, idx) => {
      const end = points[idx + 1];
      const detail = details.find((c) => c.range[0] <= start && end <= c.range[1]);
      const candidateHit =
        detail?.hit
        ?? hits.find((c) => c.range[0] <= start && end <= c.range[1])
        ?? null;
      const hit =
        candidateHit?.target.decision === "grammar" && !detail && !builtinParticle(candidateHit)
          ? null
          : candidateHit;
      const annotation = annotations.find((a) => a.char_range[0] <= start && end <= a.char_range[1]);
      const capsule = capsules.find((c) => c.range[0] <= start && end <= c.range[1]);
      return {
        key: `${block.id}:${start}`,
        text: preparedCharacters.value.slice(start, end).join(""),
        annotation,
        range: [start, end] as CharRange,
        hit,
        detail: detail?.detail ?? null,
        detailRole: detail?.role,
        detailRange: detail?.range,
        capsuleKey: capsule?.key ?? null,
      };
    })
    .filter((part) => part.text.length > 0);

  return capsulesForParts(parts);
}

// 渲染前 10 单元内的全部正文段落
const paragraphs = computed<RenderParagraph[]>(() => {
  if (!readerDoc.value || !corpus.value || !unitLookups.value.length) return [];
  const endOffset = corpus.value.endOffset;
  const textBlocks = readerDoc.value.blocks.filter(
    (b): b is ReaderTextBlock => b.kind !== "image" && b.charRange[0] < endOffset,
  );
  let lastUnit = -1;
  return textBlocks.map((block) => {
    const clippedBlock: ReaderTextBlock = block.charRange[1] > endOffset
      ? { ...block, charRange: [block.charRange[0], endOffset] }
      : block;
    const unitIndex = Math.max(
      0,
      corpus.value!.units.findIndex(
        (u) => clippedBlock.charRange[0] >= u.anchorRange[0] && clippedBlock.charRange[0] < u.anchorRange[1],
      ),
    );
    const startsUnit = unitIndex !== lastUnit;
    lastUnit = unitIndex;
    return {
      block: clippedBlock,
      unitIndex,
      startsUnit,
      capsules: projectBlockCapsules(clippedBlock, unitLookups.value),
      l7Slice: sliceParagraphL7(corpus.value!, clippedBlock.charRange),
    };
  });
});

function setParagraphRef(blockId: string, el: unknown) {
  if (el instanceof HTMLElement) {
    paragraphRefs.set(blockId, el);
    visibilityObserver?.observe(el);
  } else {
    const prev = paragraphRefs.get(blockId);
    if (prev) visibilityObserver?.unobserve(prev);
    paragraphRefs.delete(blockId);
  }
}

function setStageRef(blockId: string, el: unknown) {
  if (el instanceof HTMLElement) {
    if (stageRefs[blockId] !== el) stageRefs[blockId] = el;
  } else if (blockId in stageRefs) {
    delete stageRefs[blockId];
  }
}

function paragraphNeedsOverlay(para: RenderParagraph): boolean {
  if (!visibleParagraphIds.value.has(para.block.id)) return false;
  if (
    hoveredHighlightRanges.value?.some(
      (r) => r[0] < para.block.charRange[1] && r[1] > para.block.charRange[0],
    )
  ) {
    return true;
  }
  if (hoveredEdgeKey.value && activeDiagram.value?.blockId === para.block.id) {
    return true;
  }
  if (!hasActiveSyntaxDecoration(overlayOptions) && activeDiagram.value?.blockId !== para.block.id) {
    return false;
  }
  if (!activeL7Focus.value) return false;
  const sentRange = activeL7Focus.value.logicalSentence?.globalRange ?? activeL7Focus.value.range;
  return sentRange[0] < para.block.charRange[1] && sentRange[1] > para.block.charRange[0];
}

function activeRangesForCapsule(capsule: TextCapsule): CapsuleActiveRange[] {
  if (!activeHit.value) return [];
  const query = componentHit.value ?? activeHit.value;
  if (!capsule.parts.some((part) => part.hit?.unit.unit.unit_id === query.unit.unit.unit_id)) return [];
  if (query.target.decision === "grammar") {
    return capsule.parts.flatMap((part) =>
      part.hit?.unit.unit.unit_id === query.unit.unit.unit_id
      && part.range[0] < query.range[1]
      && part.range[1] > query.range[0]
        ? [{ range: part.range, tone: "grammar" as const, group: query.target.id }]
        : [],
    );
  }
  if (activeDetail.value) {
    const outerTargetId = activeHit.value.target.id;
    const related = capsule.parts.filter(
      (part) =>
        part.hit?.unit.unit.unit_id === query.unit.unit.unit_id
        && (part.hit.target.id === query.target.id || part.hit.target.id === outerTargetId),
    );
    const selected = related.filter((part) => part.detail?.id === activeDetail.value!.id);
    if (!selected.length) return [];
    const clicked =
      selected.find(
        (part) =>
          activePartRange.value
          && part.range[0] < activePartRange.value[1]
          && part.range[1] > activePartRange.value[0],
      ) ?? selected[0];
    if (clicked.detail?.highlight) {
      const offset = query.selectionDocument ? query.range[0] : query.unit.contextOffset;
      return clicked.detail.highlight.segments.map((segment) => ({
        ...segment,
        range: [segment.range[0] + offset, segment.range[1] + offset] as CharRange,
        group: clicked.detail!.highlight!.unit,
      }));
    }
    const detailRange = clicked.detailRange ?? clicked.range;
    return [{ range: detailRange, tone: clicked.detailRole === "stem" ? "blue" : "grammar", group: clicked.detail?.id }];
  }
  return capsule.parts.flatMap((part) => {
    if (
      part.hit?.unit.unit.unit_id !== query.unit.unit.unit_id
      || part.range[0] >= query.range[1]
      || part.range[1] <= query.range[0]
    ) return [];
    return [{
      range: part.range,
      tone: part.detailRole === "grammar" || query.target.decision === "grammar" ? "grammar" as const : "blue" as const,
      group: query.target.id,
    }];
  });
}

function orderLookupDictionaries(lookup: DictionaryLookup): DictionaryLookup {
  if (lookup.dictionary_names?.length) {
    const names = [...new Set([...dictionaryNames.value, ...lookup.dictionary_names])];
    if (names.length !== dictionaryNames.value.length) dictionaryNames.value = names;
  }
  if (!dictionaryOrder.value.length) return lookup;
  const order = (name: string) => {
    const idx = dictionaryOrder.value.indexOf(name);
    return idx >= 0 ? idx : 999;
  };
  return {
    ...lookup,
    dictionary_names: [...(lookup.dictionary_names ?? [])].sort((a, b) => order(a) - order(b)),
  };
}

async function queryTarget(hit: TargetHit, selectedForm?: string) {
  const gen = ++queryGeneration;
  queryBusy.value = true;
  queryError.value = "";
  try {
    const particle = builtinParticle(hit);
    if (particle) {
      activeQuery.value = null;
      return;
    }
    if (hit.target.decision === "grammar") {
      activeQuery.value = null;
      return;
    }
    const result = await (isWebWasmMode
      ? nlpRequest<DictionaryLookup>({
          command: "query_lookup_document",
          session_id: sessionId.value,
          unit_id: hit.unit.unit.unit_id,
          target_id: hit.target.id,
          ...(selectedForm ? { selected_form: selectedForm } : {}),
        })
      : staticNlpRequest({
          command: "query_lookup_document",
          session_id: sessionId.value,
          unit_id: hit.unit.unit.unit_id,
          target_id: hit.target.id,
          ...(selectedForm ? { selected_form: selectedForm } : {}),
        })) as DictionaryLookup;
    if (gen !== queryGeneration) return;
    activeQuery.value = orderLookupDictionaries(result);
  } catch (error) {
    if (gen !== queryGeneration) return;
    activeQuery.value = null;
    queryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (gen === queryGeneration) queryBusy.value = false;
  }
}

async function queryComponent(hit: TargetHit, selectedForm?: string) {
  const gen = ++componentGeneration;
  componentBusy.value = true;
  componentError.value = "";
  try {
    const particle = builtinParticle(hit);
    if (particle) {
      componentQuery.value = null;
      return;
    }
    const result = await (isWebWasmMode
      ? nlpRequest<DictionaryLookup>({
          command: "query_lookup_document",
          session_id: sessionId.value,
          unit_id: hit.unit.unit.unit_id,
          target_id: hit.target.id,
          ...(selectedForm ? { selected_form: selectedForm } : {}),
        })
      : staticNlpRequest({
          command: "query_lookup_document",
          session_id: sessionId.value,
          unit_id: hit.unit.unit.unit_id,
          target_id: hit.target.id,
          ...(selectedForm ? { selected_form: selectedForm } : {}),
        })) as DictionaryLookup;
    if (gen !== componentGeneration) return;
    componentQuery.value = orderLookupDictionaries(result);
  } catch (error) {
    if (gen !== componentGeneration) return;
    componentQuery.value = null;
    componentError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (gen === componentGeneration) componentBusy.value = false;
  }
}

function clearSelection() {
  activeHit.value = null;
  activePartRange.value = null;
  activeFocusRange.value = null;
  activeDetail.value = null;
  activeQuery.value = null;
  componentHit.value = null;
  componentQuery.value = null;
  hoveredHighlightRanges.value = null;
  hoveredEdgeKey.value = null;
  activeDiagram.value = null;
  relatedWord.value = "";
  relatedSearch.value = null;
  lookupHistory.value = [];
  componentWord.value = "";
  componentSearch.value = null;
  componentHistory.value = [];
  queryError.value = "";
  componentError.value = "";
  ++queryGeneration;
  ++componentGeneration;
  for (const key of Object.keys(paragraphMetrics)) {
    paragraphMetrics[key] = { topPadding: 0, bottomPadding: 0, minLineHeightPx: 0 };
  }
}

let lastInspectorTap: { blockId: string; part: TextPart; range: CharRange; time: number } | null = null;
let lastInspectorDoubleClickAt = 0;

function findPartInParagraph(para: ParagraphVm, target: EventTarget | null): TextPart | undefined {
  const hitEl =
    target instanceof Element
      ? target.closest<HTMLElement>("[data-char-start][data-char-end]")
      : null;
  if (!hitEl) return undefined;
  const parts = para.capsules.flatMap((c) => c.parts);
  const start = Number(hitEl.dataset.charStart);
  const part = hitEl.dataset.partKey ? parts.find((p) => p.key === hitEl.dataset.partKey) : undefined;
  if (part) return part;
  if (Number.isFinite(start)) {
    return parts.find((p) => p.range[0] <= start && start < p.range[1]);
  }
  return undefined;
}

function handleInspectorParaMouseDown(para: ParagraphVm, event: MouseEvent) {
  if (event.button !== 0) return;
  if (event.detail === 1) {
    const part = findPartInParagraph(para, event.target);
    if (part) {
      lastInspectorTap = {
        blockId: para.block.id,
        part,
        range: part.range,
        time: performance.now(),
      };
    }
  } else if (event.detail >= 2 && !event.shiftKey) {
    event.preventDefault();
  }
}

function handleInspectorParaClick(para: ParagraphVm, event: MouseEvent) {
  if (event.button === 0 && event.detail >= 2) {
    event.stopPropagation();
    openDiagramByDoubleClick(para, event);
    return;
  }
  if (
    lastInspectorTap
    && lastInspectorTap.blockId === para.block.id
    && performance.now() - lastInspectorTap.time < 650
  ) {
    event.stopPropagation();
  }
}

function handleInspectorPartPointerEnter(para: ParagraphVm, part: TextPart) {
  if (!hasActiveSyntaxDecoration(overlayOptions) && activeDiagram.value?.blockId !== para.block.id) {
    return;
  }
  const activeSentence = activeDiagramSentence.value ?? activeL7Focus.value?.logicalSentence ?? null;
  const bRange = resolveSentenceHoverPreviewRange({
    activeSentence,
    slice: para.l7Slice,
    partRange: part.range,
  });
  if (!bRange) {
    clearInspectorBodyHover();
    return;
  }
  const prev = hoveredHighlightRanges.value?.[0];
  if (!prev || prev[0] !== bRange[0] || prev[1] !== bRange[1]) {
    hoveredHighlightRanges.value = [bRange];
  }
}

function clearInspectorBodyHover() {
  if (hoveredHighlightRanges.value) {
    hoveredHighlightRanges.value = null;
  }
}

function handleInspectorPartClick(para: ParagraphVm, part: TextPart, event: MouseEvent) {
  if (event.button === 0 && event.detail >= 2) {
    openDiagramByDoubleClick(para, event);
    return;
  }
  lastInspectorTap = {
    blockId: para.block.id,
    part,
    range: part.range,
    time: performance.now(),
  };
  activatePart(part, true);
}

function openDiagramByDoubleClick(para: ParagraphVm, event: MouseEvent) {
  if (!corpus.value) return;
  if (event.target instanceof Element && event.target.closest("[data-syntax-diagram]")) return;
  event.stopPropagation();
  window.getSelection()?.removeAllRanges();
  const now = performance.now();
  if (now - lastInspectorDoubleClickAt < 120) return;

  const hitEl =
    event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-char-start][data-char-end]")
      : null;
  const parts = para.capsules.flatMap((c) => c.parts);
  let part: TextPart | undefined;
  let range: CharRange | null = null;
  if (hitEl) {
    const start = Number(hitEl.dataset.charStart);
    const end = Number(hitEl.dataset.charEnd);
    if (Number.isFinite(start) && Number.isFinite(end) && end > start) {
      part = parts.find((p) => p.key === hitEl.dataset.partKey) ?? parts.find((p) => p.range[0] <= start && start < p.range[1]);
      range = part?.range ?? [start, end];
    }
  }
  if (
    !range
    && lastInspectorTap
    && lastInspectorTap.blockId === para.block.id
    && now - lastInspectorTap.time < 650
  ) {
    part = lastInspectorTap.part;
    range = lastInspectorTap.range;
  }
  if (!range && activePartRange.value) {
    const [s, e] = activePartRange.value;
    if (s < para.block.charRange[1] && e > para.block.charRange[0]) {
      part = parts.find((p) => p.range[0] < e && p.range[1] > s);
      range = part?.range ?? [s, e];
    }
  }
  if (!range) return;
  lastInspectorDoubleClickAt = now;
  if (part) {
    activatePart(part, false);
  } else {
    focusByGlobalRange(range, false);
  }
  const focus = resolveL7Focus(corpus.value, range);
  if (!focus?.logicalSentence) return;
  const blockId = para.block.id;
  activeDiagram.value = {
    sentenceKey: focus.logicalSentence.globalKey,
    blockId,
  };
  void nextTick().then(() => {
    const scroll = scrollElement.value;
    const paraEl = paragraphRefs.get(blockId);
    const diagramEl = scroll?.querySelector<HTMLElement>("[data-syntax-diagram]");
    if (!scroll || !paraEl || !diagramEl) return;
    const sRect = scroll.getBoundingClientRect();
    const dRect = diagramEl.getBoundingClientRect();
    const pRect = paraEl.getBoundingClientRect();
    if (dRect.bottom > sRect.bottom - 16) {
      const maxShift = Math.max(0, pRect.top - sRect.top - 16);
      const shift = Math.min(dRect.bottom - (sRect.bottom - 16), maxShift);
      if (shift > 4) scroll.scrollBy({ top: shift, behavior: "smooth" });
    }
  });
}

function activatePart(part: TextPart, allowToggleOff = false) {
  if (
    allowToggleOff
    && activePartRange.value
    && activePartRange.value[0] === part.range[0]
    && activePartRange.value[1] === part.range[1]
  ) {
    clearSelection();
    return;
  }
  sidePanelOpen.value = true;
  activePartRange.value = part.range;
  activeFocusRange.value = part.range;
  relatedWord.value = "";
  relatedSearch.value = null;
  lookupHistory.value = [];
  componentWord.value = "";
  componentSearch.value = null;
  componentHistory.value = [];

  if (corpus.value) {
    const uIdx = corpus.value.units.findIndex(
      (u) => part.range[0] >= u.anchorRange[0] && part.range[0] < u.anchorRange[1],
    );
    if (uIdx >= 0) activeUnitIndex.value = uIdx;
  }

  if (!part.hit) {
    activeHit.value = null;
    activeDetail.value = null;
    activeQuery.value = null;
    componentHit.value = null;
    componentQuery.value = null;
    return;
  }

  const hit = part.hit;
  activeHit.value = hit;
  activeDetail.value = part.detail;

  const child = componentForRange(hit.children, part.range);
  if (child && (child.char_range[0] !== hit.range[0] || child.char_range[1] !== hit.range[1])) {
    const compHit: TargetHit = {
      key: `${hit.unit.unit.unit_id}:${child.id}`,
      unit: hit.unit,
      target: child,
      range: child.char_range,
      children: [],
    };
    componentHit.value = compHit;
    void queryComponent(compHit);
  } else {
    componentHit.value = null;
    componentQuery.value = null;
    ++componentGeneration;
  }

  void queryTarget(hit);
}

function selectLookupForm(formId: string) {
  if (relatedWord.value && relatedSearch.value) {
    activeQuery.value = orderLookupDictionaries(dictionaryLookupFromSearch(relatedWord.value, relatedSearch.value, formId));
    return;
  }
  if (!activeHit.value) return;
  const form = activeQuery.value?.forms.find((item) => item.form_id === formId);
  void queryTarget(activeHit.value, form?.display_form ?? formId);
}

function selectComponentForm(formId: string) {
  if (componentWord.value && componentSearch.value) {
    componentQuery.value = orderLookupDictionaries(dictionaryLookupFromSearch(componentWord.value, componentSearch.value, formId));
    return;
  }
  if (!componentHit.value) return;
  const form = componentQuery.value?.forms.find((item) => item.form_id === formId);
  void queryComponent(componentHit.value, form?.display_form ?? formId);
}

async function navigateLookup(word: string) {
  if (activeQuery.value) {
    lookupHistory.value.push({ query: activeQuery.value, word: relatedWord.value, search: relatedSearch.value });
  }
  queryBusy.value = true;
  queryError.value = "";
  try {
    const search = await (isWebWasmMode
      ? nlpRequest<QueryOutput>({ command: "search", session_id: sessionId.value, word })
      : staticNlpRequest({ command: "search", session_id: sessionId.value, word })) as QueryOutput;
    relatedWord.value = word;
    relatedSearch.value = search;
    activeQuery.value = orderLookupDictionaries(dictionaryLookupFromSearch(word, search));
  } catch (error) {
    queryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    queryBusy.value = false;
  }
}

function backLookup() {
  const prev = lookupHistory.value.pop();
  if (!prev) return;
  activeQuery.value = prev.query;
  relatedWord.value = prev.word;
  relatedSearch.value = prev.search;
}

async function navigateComponent(word: string) {
  if (componentQuery.value) {
    componentHistory.value.push({ query: componentQuery.value, word: componentWord.value, search: componentSearch.value });
  }
  componentBusy.value = true;
  componentError.value = "";
  try {
    const search = await (isWebWasmMode
      ? nlpRequest<QueryOutput>({ command: "search", session_id: sessionId.value, word })
      : staticNlpRequest({ command: "search", session_id: sessionId.value, word })) as QueryOutput;
    componentWord.value = word;
    componentSearch.value = search;
    componentQuery.value = orderLookupDictionaries(dictionaryLookupFromSearch(word, search));
  } catch (error) {
    componentError.value = error instanceof Error ? error.message : String(error);
  } finally {
    componentBusy.value = false;
  }
}

function backComponent() {
  const prev = componentHistory.value.pop();
  if (!prev) return;
  componentQuery.value = prev.query;
  componentWord.value = prev.word;
  componentSearch.value = prev.search;
}

function hoverConnectionPartRange(localRange: [number, number] | null) {
  if (!localRange) {
    hoveredHighlightRanges.value = null;
    return;
  }
  const hit = activeHit.value;
  if (!hit) return;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  hoveredHighlightRanges.value = [[localRange[0] + offset, localRange[1] + offset]];
}

function selectConnectionPart(id: string) {
  const localRange = activeDetail.value?.connection?.sentence.find((part) => part.id === id)?.range;
  const hit = activeHit.value;
  if (!localRange || !hit) return;
  const offset = hit.selectionDocument ? hit.range[0] : hit.unit.contextOffset;
  focusByGlobalRange([localRange[0] + offset, localRange[1] + offset], false);
}

/** 按全局字符区间定位正文胶囊并激活词典 + 活用 + L7 焦点。 */
function focusByGlobalRange(range: CharRange, scrollIntoView = true) {
  const para = paragraphs.value.find(
    (p) => p.block.charRange[0] <= range[0] && range[0] < p.block.charRange[1],
  );
  if (para) {
    const parts = para.capsules.flatMap((c) => c.parts);
    const matched =
      parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1] && p.hit)
      ?? parts.find((p) => p.range[0] < range[1] && range[0] < p.range[1] && p.hit)
      ?? parts.find((p) => p.range[0] <= range[0] && range[0] < p.range[1]);
    if (matched) {
      activatePart(matched);
      // 若跳转范围跨多个 part（如词组/小句），保留点击焦点并更新 L7 精确区间
      if (range[1] - range[0] > matched.range[1] - matched.range[0]) {
        activeFocusRange.value = matched.range;
      }
    } else {
      activeFocusRange.value = range;
      sidePanelOpen.value = true;
    }
    if (scrollIntoView) {
      const el = paragraphRefs.get(para.block.id);
      el?.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  } else {
    activeFocusRange.value = range;
    sidePanelOpen.value = true;
  }
}

function jumpToUnit(unitIndex: number) {
  activeUnitIndex.value = unitIndex;
  const para = paragraphs.value.find((p) => p.unitIndex === unitIndex);
  if (!para) return;
  const el = paragraphRefs.get(para.block.id);
  el?.scrollIntoView({ behavior: "smooth", block: "start" });
  const firstHitPart = para.capsules.flatMap((c) => c.parts).find((p) => p.hit);
  if (firstHitPart) activatePart(firstHitPart);
}

function findMatchClass(range: CharRange): string | undefined {
  if (!showFind.value || !findMatches.value.length) return undefined;
  const idx = findMatches.value.findIndex((m) => m.start < range[1] && m.end > range[0]);
  if (idx < 0) return undefined;
  return idx === findActiveIndex.value ? "reader-find-match--active" : "reader-find-match";
}

function openFind() {
  showFind.value = true;
  void nextTick(() => findInput.value?.focus());
}

function navigateFind(delta: number) {
  if (!findMatches.value.length) return;
  findActiveIndex.value = (findActiveIndex.value + delta + findMatches.value.length) % findMatches.value.length;
  const match = findMatches.value[findActiveIndex.value];
  if (match) focusByGlobalRange([match.start, match.end], true);
}

function updateDictionaryOrder(order: string[]) {
  dictionaryOrder.value = order;
  try {
    localStorage.setItem("readux.reader.dictionaryOrder", JSON.stringify(order));
  } catch { /* ignore */ }
  if (activeQuery.value) activeQuery.value = orderLookupDictionaries(activeQuery.value);
  if (componentQuery.value) componentQuery.value = orderLookupDictionaries(componentQuery.value);
}

watch(
  () => activeL7Focus.value?.logicalSentence?.globalKey ?? null,
  (sentenceKey) => {
    if (activeDiagram.value && sentenceKey && sentenceKey !== activeDiagram.value.sentenceKey) {
      closeDiagram();
    }
  },
);

function handleKeyboard(event: KeyboardEvent) {
  const mod = event.ctrlKey || event.metaKey;
  if (mod && event.key.toLowerCase() === "f") {
    event.preventDefault();
    openFind();
    return;
  }
  if (event.key === "Escape") {
    if (showFind.value) showFind.value = false;
    else if (showIndex.value) showIndex.value = false;
    else if (activeDiagram.value) closeDiagram();
    else if (activeFocusRange.value || activeHit.value) clearSelection();
  }
}

async function bootStaticBook() {
  loading.value = true;
  loadError.value = "";
  try {
    const paramBookId = new URLSearchParams(location.search).get("book");
    let openedBook: LibraryBook;
    let openedSession: { plan: DocumentPlan; update: DocumentUpdate };

    if (isWebWasmMode) {
      const lib = await readerRequest<{ books: LibraryBookSummary[] }>("reader_library");
      const targetBook = (paramBookId ? lib.books.find((b) => b.id === paramBookId) : null) ?? lib.books[0];
      if (!targetBook) throw new Error("浏览器本地书库为空，请先在主应用导入 EPUB 或 Markdown");
      openedBook = await readerRequest<LibraryBook>("reader_open_book", { id: targetBook.id });
      const compiled = await compileReaderDocumentAsync(openedBook.markdown);
      readerDoc.value = compiled;
      openedSession = await nlpRequest<{ plan: DocumentPlan; update: DocumentUpdate }>({
        command: "open_document",
        document_id: openedBook.id,
        text: compiled.analysisText,
        policy: "auto",
        initial_offset: 0,
      });
    } else {
      const catalog = await staticCatalog();
      const targetBook = (paramBookId ? catalog.books.find((b) => b.id === paramBookId) : null) ?? catalog.books[0];
      if (!targetBook) throw new Error("静态书库 catalog.json 中没有已发布书籍");
      openedBook = await staticReaderRequest("reader_open_book", { id: targetBook.id }) as LibraryBook;
      const compiled = await compileReaderDocumentAsync(openedBook.markdown);
      readerDoc.value = compiled;
      openedSession = await staticNlpRequest({
        command: "open_document",
        document_id: openedBook.id,
        initial_offset: 0,
      }) as { plan: DocumentPlan; update: DocumentUpdate };
    }

    book.value = openedBook;
    plan.value = openedSession.plan;
    sessionId.value = openedSession.update.session_id;

    const firstUnits = openedSession.plan.units.slice(0, MAX_UNITS);
    if (!firstUnits.length) throw new Error("文档计划中无可用分析单元");
    const endOffset = firstUnits[firstUnits.length - 1].anchor.char_range[1];

    const rangeUpdate = await (isWebWasmMode
      ? nlpRequest<DocumentUpdate>({
          command: "request_range",
          session_id: sessionId.value,
          range: [0, endOffset],
        })
      : staticNlpRequest({
          command: "request_range",
          session_id: sessionId.value,
          range: [0, endOffset],
        })) as DocumentUpdate;

    const updateById = new Map(rangeUpdate.changes.map((u) => [u.unit_id, u]));
    const loadedEntries = firstUnits
      .map((uPlan) => ({ plan: uPlan, update: updateById.get(uPlan.id) }))
      .filter((entry): entry is { plan: (typeof firstUnits)[number]; update: UnitUpdate } =>
        Boolean(entry.update?.document),
      );

    // 构造与正式阅读器一致的 UnitLookup
    unitLookups.value = loadedEntries.map(({ plan: uPlan, update }) => {
      const doc = update.document!;
      const group = update.lookup as LookupGroup;
      const offset = uPlan.context_range[0];
      const localStart = Math.max(0, uPlan.anchor.char_range[0] - offset);
      const localEnd = Math.min(doc.characters, uPlan.anchor.char_range[1] - offset);
      const toGlobal = (r: CharRange): CharRange => [r[0] + offset, r[1] + offset];
      return {
        sessionId: sessionId.value,
        generation: 1,
        unit: update,
        group,
        contextOffset: offset,
        range: uPlan.anchor.char_range,
        capsules: readerCapsuleRanges(group.outer_targets, doc)
          .filter((c) => c.range[0] >= localStart && c.range[1] <= localEnd)
          .map((c) => ({ key: `${update.unit_id}:${c.id}`, range: toGlobal(c.range) })),
        morphology: readerMorphologyHits(
          [
            ...group.inner_targets.filter((t) => t.decision === "queryable"),
            ...group.outer_targets,
          ],
          doc,
        )
          .filter((h) => h.range[0] >= localStart && h.range[1] <= localEnd)
          .map((h) => ({ ...h, range: toGlobal(h.range) })),
      };
    });

    corpus.value = buildL7CorpusIndex(openedSession.plan.prepared.text, loadedEntries);

    // 默认选中一个典型长句（单元 1 第 3 段「わたしは限界まで潜った水中から…」的「わたし」）作为初始观察焦点
    await nextTick();
    const initialSentencePara = paragraphs.value.find((p) => p.block.charRange[0] <= 24 && p.block.charRange[1] > 24);
    const initialPart = initialSentencePara?.capsules.flatMap((c) => c.parts).find((p) => p.range[0] === 24 && p.hit)
      ?? paragraphs.value.flatMap((p) => p.capsules.flatMap((c) => c.parts)).find((p) => p.hit);
    if (initialPart) activatePart(initialPart);
  } catch (error) {
    loadError.value = error instanceof Error ? error.message : String(error);
  } finally {
    loading.value = false;
  }
}

watch(
  () => [appearance.value.fontSize, appearance.value.lineHeight, appearance.value.contentWidth, sidePanelOpen.value],
  () => {
    layoutVersion.value += 1;
  },
);

onMounted(() => {
  try {
    const saved = JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]");
    if (Array.isArray(saved) && saved.every((x) => typeof x === "string")) dictionaryOrder.value = saved;
  } catch { /* ignore */ }

  visibilityObserver = new IntersectionObserver(
    (entries) => {
      const next = new Set(visibleParagraphIds.value);
      for (const entry of entries) {
        const id = (entry.target as HTMLElement).dataset.blockId;
        if (!id) continue;
        if (entry.isIntersecting) next.add(id);
        else next.delete(id);
      }
      visibleParagraphIds.value = next;
    },
    { rootMargin: "260px 0px" },
  );

  document.addEventListener("keydown", handleKeyboard);
  void bootStaticBook();
});

onBeforeUnmount(() => {
  visibilityObserver?.disconnect();
  document.removeEventListener("keydown", handleKeyboard);
});
</script>

<template>
  <div class="l7-app">
    <!-- 顶部主栏 -->
    <header class="l7-topbar">
      <div class="l7-topbar__brand">
        <span class="l7-brand-title">ReadUX</span>
        <span class="l7-brand-badge">L7 观察台</span>
        <span v-if="book" class="l7-book-title" :title="book.title" lang="ja">{{ book.title }}</span>
        <span v-if="corpus" class="l7-scope-pill">
          前 {{ corpus.units.length }} 单元 · {{ corpus.endOffset }} 字
        </span>
      </div>

      <div class="l7-topbar__actions">
        <button
          type="button"
          class="l7-icon-btn"
          :class="{ active: showIndex }"
          title="单元导航与 L7 现象定位"
          @click="showIndex = !showIndex"
        >
          <Compass :size="15" aria-hidden="true" />
          <span>观测索引</span>
        </button>

        <button type="button" class="l7-icon-btn" title="查找 (Ctrl+F)" aria-label="查找" @click="openFind">
          <Search :size="15" aria-hidden="true" />
        </button>

        <button type="button" class="l7-icon-btn" title="阅读排版" aria-label="阅读排版" @click="showAppearance = true">
          <Type :size="15" aria-hidden="true" />
        </button>

        <button type="button" class="l7-icon-btn" title="词典顺序设置" aria-label="词典顺序设置" @click="showDictionarySettings = true">
          <Settings2 :size="15" aria-hidden="true" />
        </button>

        <a class="l7-icon-btn l7-link-btn" href="./index.html" title="返回静态书库主入口">
          <BookOpen :size="15" aria-hidden="true" />
          <span>书库</span>
        </a>
      </div>
    </header>

    <!-- 精简控制条：仅保留「语法高亮（无 / 仅焦点）」与「结构显示（文节结构 / 从句结构）」 -->
    <div class="l7-controlbar" role="toolbar" aria-label="语法与结构显示选项">
      <div class="l7-ctl-group">
        <span class="l7-ctl-label">语法高亮</span>
        <div class="l7-mini-seg">
          <button type="button" :class="{ active: overlayOptions.highlight === 'off' }" @click="setHighlightMode('off')">无</button>
          <button type="button" :class="{ active: overlayOptions.highlight === 'focus' }" @click="setHighlightMode('focus')">仅焦点</button>
        </div>
      </div>

      <div class="l7-ctl-group">
        <span class="l7-ctl-label">结构显示</span>
        <button type="button" class="l7-pill" :class="{ on: overlayOptions.showBunsetsu }" @click="overlayOptions.showBunsetsu = !overlayOptions.showBunsetsu">
          文节结构
        </button>
        <button type="button" class="l7-pill" :class="{ on: overlayOptions.showClauses }" @click="overlayOptions.showClauses = !overlayOptions.showClauses">
          从句结构
        </button>
      </div>

      <span class="l7-ctl-hint">双击正文句子展开语法结构图</span>
    </div>

    <!-- 主工作区：左侧正文阅读 + 右侧固定词典/活用/接续/L7 解说栏 -->
    <div v-if="loading" class="l7-state-screen">正在加载静态书籍与前 10 单元 L7 分析数据…</div>
    <div v-else-if="loadError" class="l7-state-screen l7-state-screen--error">
      <strong>加载失败</strong>
      <p>{{ loadError }}</p>
    </div>

    <div v-else class="l7-workspace" :class="{ 'l7-workspace--panel': sidePanelOpen }">
      <div ref="scrollElement" class="l7-reader-scroll" @click="clearSelection">
        <!-- 单元快速定位条与成分图例 -->
        <nav v-if="corpus" class="l7-unit-ribbon" aria-label="前 10 单元快速跳转" @click.stop>
          <div class="l7-unit-ribbon__chips">
            <button
              v-for="u in corpus.units"
              :key="u.unitId"
              type="button"
              class="l7-unit-chip"
              :class="{ active: activeUnitIndex === u.index }"
              :title="`U${String(u.index + 1).padStart(2, '0')}：${u.preview}`"
              @click="jumpToUnit(u.index)"
            >
              U{{ String(u.index + 1).padStart(2, "0") }}
            </button>
          </div>
          <div class="l7-legend">
            <span><i style="background:#1d4ed8" />主语/主题</span>
            <span><i style="background:#0284c7" />直宾</span>
            <span><i style="background:#0f766e" />对象/斜格</span>
            <span><i style="background:#6d28d9" />修饰/引用</span>
            <span><i style="background:#c83e3e" />句根</span>
            <span><i style="background:#b45309" />附属</span>
            <button
              v-if="activeFocusRange || activeHit"
              type="button"
              class="l7-clear-btn"
              title="取消当前选择（也可点击空白处或按 Esc）"
              @click="clearSelection"
            >
              取消选择
            </button>
          </div>
        </nav>

        <main
          class="l7-reader-content"
          :style="{
            '--l7-text-width': `${appearance.contentWidth}px`,
            fontSize: `${appearance.fontSize}px`,
            lineHeight: appearance.lineHeight,
            '--l7-para-gap': `${appearance.paragraphGap}px`,
          }"
        >
          <template v-for="para in paragraphs" :key="para.block.id">
            <div v-if="para.startsUnit && corpus" class="l7-unit-divider l7-text-col" @click.stop>
              <span>单元 U{{ String(para.unitIndex + 1).padStart(2, "0") }}</span>
              <span class="l7-unit-divider__meta">
                {{ corpus.units[para.unitIndex].counts.bunsetsu }} 文节 ·
                {{ corpus.units[para.unitIndex].counts.clauses }} 小句 ·
                {{ corpus.units[para.unitIndex].counts.caseRelations }} 格 ·
                {{ corpus.units[para.unitIndex].counts.modifications }} 修饰
              </span>
            </div>

            <section
              :ref="(el) => setParagraphRef(para.block.id, el)"
              class="l7-paragraph l7-text-col"
              :class="{ 'l7-paragraph--heading': para.block.kind === 'heading' }"
              :style="{
                paddingTop: paragraphMetrics[para.block.id]?.topPadding
                  ? `${paragraphMetrics[para.block.id].topPadding + 6}px`
                  : undefined,
                paddingBottom: paragraphMetrics[para.block.id]?.bottomPadding
                  ? `${paragraphMetrics[para.block.id].bottomPadding + 6}px`
                  : undefined,
              }"
              :data-block-id="para.block.id"
              :data-char-start="para.block.charRange[0]"
              @mousedown="handleInspectorParaMouseDown(para, $event)"
              @click="handleInspectorParaClick(para, $event)"
              @dblclick.stop="openDiagramByDoubleClick(para, $event)"
            >
              <div
                :ref="(el) => setStageRef(para.block.id, el)"
                class="l7-paragraph__stage"
              >
                <ParagraphSyntaxOverlay
                  v-if="corpus && paragraphNeedsOverlay(para)"
                  :container="stageRefs[para.block.id] ?? null"
                  :corpus="corpus"
                  :para-range="para.block.charRange"
                  :slice="para.l7Slice"
                  :focus="activeL7Focus"
                  :hovered-highlight-ranges="hoveredHighlightRanges"
                  :external-hovered-edge-key="hoveredEdgeKey"
                  :options="overlayOptions"
                  :layout-version="layoutVersion"
                  @focus-range="focusByGlobalRange($event, false)"
                  @hover-edge="hoveredEdgeKey = $event"
                  @hover-ranges="hoveredHighlightRanges = $event"
                  @metrics="updateParagraphMetrics(para.block.id, $event)"
                />
                <component
                  :is="para.block.kind === 'heading' ? 'h2' : 'p'"
                  class="l7-paragraph__text"
                  :style="{ lineHeight: paragraphLineHeightStyle(para.block.id) }"
                  @pointerleave="clearInspectorBodyHover"
                >
                  <ReaderCapsule
                    v-for="capsule in para.capsules"
                    :key="capsule.key"
                    :grouped="Boolean(capsule.capsuleKey)"
                    :active-ranges="activeRangesForCapsule(capsule)"
                    :runs="capsule.runs"
                  >
                    <template #default="{ part }">
                      <span
                        class="reader-capsule__part"
                        :class="[
                          {
                            'reader-capsule__part--lookup': part.hit,
                            'l7-part--focused': activeFocusRange && part.range[0] < activeFocusRange[1] && part.range[1] > activeFocusRange[0],
                          },
                          findMatchClass(part.range),
                        ]"
                        :data-part-key="part.key"
                        :data-char-start="part.range[0]"
                        :data-char-end="part.range[1]"
                        @pointerenter="handleInspectorPartPointerEnter(para, part)"
                        @click.stop="handleInspectorPartClick(para, part, $event)"
                      >{{ part.text }}</span>
                    </template>
                  </ReaderCapsule>
                </component>
              </div>
            </section>

            <!-- 双击正文句子在段落下方展开全宽语法结构图（宽度最大为页面减去右侧面板，不受文档宽度限制） -->
            <div
              v-if="corpus && activeDiagram?.blockId === para.block.id && activeDiagramSentence"
              class="l7-diagram-fullwidth"
              @click.stop
            >
              <SyntaxStructureDiagram
                :show="true"
                :corpus="corpus"
                :sentence="activeDiagramSentence"
                :active-bunsetsu-key="activeL7Focus?.bunsetsu?.globalKey ?? null"
                :external-hovered-edge-key="hoveredEdgeKey"
                :external-hovered-ranges="hoveredHighlightRanges"
                @close="closeDiagram"
                @focus-range="focusByGlobalRange($event, false)"
                @hover-edge="hoveredEdgeKey = $event"
                @hover-ranges="hoveredHighlightRanges = $event"
              />
            </div>
          </template>
        </main>
      </div>

      <!-- 右侧固定解说栏：词典（含右上第三栏全中文 L7 语法身份，无结果隐藏词典选择条）+ 活用/接续 + 精简语法面板 -->
      <aside v-if="sidePanelOpen" class="l7-side-panel" aria-label="词典、活用与语法解说栏">
        <div v-if="!activeHit && !activeL7Focus" class="l7-side-empty">
          点击正文中的词条查看词典释义与语法构成；双击句子元素在下方展开全宽语法结构图。
        </div>

        <template v-else>
          <TooltipPanel
            :show="Boolean(activeHit) && !activeParticle && (activeHit?.target.decision !== 'grammar' || Boolean(activeHit && builtinParticle(activeHit)))"
            :x="0"
            :y="0"
            :docked="true"
            :token="null"
            :headword="relatedWord || activeHit?.target.surface"
            :lookup="activeQuery"
            :source-presentation="relatedWord ? null : activeSourcePresentation"
            :syntax-identity="activeSyntaxHeaderIdentity"
            :loading="queryBusy"
            :can-go-back="lookupHistory.length > 0"
            :summary-visible="!relatedWord && chainOverview"
            panel-id="l7-reader-dictionary"
            @select-form="selectLookupForm"
            @back="backLookup"
            @navigate="void navigateLookup($event)"
          >
            <template #summary>
              <ReaderMorphologySummary v-if="!relatedWord" :chains="chainSummaries" />
            </template>
            <template #context>
              <p v-if="queryError" class="l7-lookup-error">{{ queryError }}</p>
            </template>
          </TooltipPanel>

          <TooltipPanel
            v-if="componentHit"
            :show="Boolean(activeHit) && !componentParticle && !activeParticle"
            :x="0"
            :y="0"
            :docked="true"
            :token="null"
            :headword="componentWord || componentHit.target.surface"
            :lookup="componentQuery"
            :source-presentation="componentWord ? null : componentSourcePresentation"
            :loading="componentBusy"
            :can-go-back="componentHistory.length > 0"
            kind-label="组分"
            panel-id="l7-component-dictionary"
            @select-form="selectComponentForm"
            @back="backComponent"
            @navigate="void navigateComponent($event)"
          >
            <template #context>
              <p v-if="componentError" class="l7-lookup-error">{{ componentError }}</p>
            </template>
          </TooltipPanel>

          <ParticleGrammarPopover
            :show="Boolean(activeParticle)"
            :x="0"
            :y="0"
            :lookup="activeParticle"
            :syntax-identity="activeSyntaxHeaderIdentity"
            :docked="true"
          />

          <ParticleGrammarPopover
            v-if="componentParticle"
            :show="Boolean(activeHit)"
            :x="0"
            :y="0"
            :lookup="componentParticle"
            :docked="true"
          />

          <ReaderExplanationBubble
            v-if="activeDetail && activeDetail.entryVisible !== false && !relatedWord && !componentHit"
            id="l7-morphology-detail"
            :show="Boolean(activeHit) && Boolean(activeDetail)"
            :x="0"
            :y="0"
            :width="0"
            :max-height="0"
            :docked="true"
            :title="activeDetail.entry?.usage || activeDetail.title"
            label="活用词条"
            :surface="activeDetail.entry?.headword || activeDetail.surface"
            :identity="activeDetail.entry?.identity"
            :conjugation="activeDetail.entry?.conjugation || activeDetail.conjugation"
            :transition="activeDetail.entry?.transition || morphologyLocalTransition(activeDetail.description, true)"
          >
            <ReaderMorphologyEntry :key="activeDetail.id" :detail="activeDetail" />
          </ReaderExplanationBubble>

          <ReaderExplanationBubble
            v-if="activeDetail?.connection && !relatedWord && !componentHit"
            id="l7-morphology-connection"
            :show="Boolean(activeHit)"
            :x="0"
            :y="0"
            :width="0"
            :max-height="0"
            :docked="true"
            title=""
            surface=""
            label="接续方式与接续规则"
            contained
          >
            <ReaderConnectionTree
              :diagram="activeDetail.connection"
              :max-height="Number.POSITIVE_INFINITY"
              scroll-mode="flow"
              @select="selectConnectionPart"
              @hover-range="hoverConnectionPartRange"
            />
          </ReaderExplanationBubble>

          <ReaderSyntaxPanel
            v-if="activeSyntaxView && !relatedWord"
            :view="activeSyntaxView"
            :fallback-surface="syntaxFallbackSurface"
            @focus-range="focusByGlobalRange($event, true)"
            @hover-ranges="hoveredHighlightRanges = $event"
          />
        </template>
      </aside>
    </div>

    <!-- 左侧观测索引浮层 -->
    <L7ObservationIndex
      v-if="corpus"
      :show="showIndex"
      :corpus="corpus"
      :active-unit-index="activeUnitIndex"
      @close="showIndex = false"
      @jump-unit="jumpToUnit"
      @jump-range="focusByGlobalRange($event, true)"
    />

    <!-- 查找弹窗 -->
    <ReaderSurface :show="showFind" variant="modal" title="前 10 单元查找" label="查找" @close="showFind = false">
      <div class="l7-find">
        <div class="l7-find__form">
          <Search :size="16" aria-hidden="true" />
          <input
            ref="findInput"
            v-model="findQuery"
            type="search"
            placeholder="输入日文或假名查找"
            @keydown.enter.prevent="navigateFind($event.shiftKey ? -1 : 1)"
          />
          <button v-if="findQuery" type="button" aria-label="清除" @click="findQuery = ''">
            <X :size="15" aria-hidden="true" />
          </button>
        </div>
        <div class="l7-find__footer">
          <span>{{ findStatusLabel }}</span>
          <div class="l7-find__nav">
            <button type="button" :disabled="!findMatches.length" @click="navigateFind(-1)"><ChevronUp :size="16" /></button>
            <button type="button" :disabled="!findMatches.length" @click="navigateFind(1)"><ChevronDown :size="16" /></button>
          </div>
        </div>
      </div>
    </ReaderSurface>

    <!-- 排版与词典顺序面板（继承原组件） -->
    <ReaderAppearancePanel
      :show="showAppearance"
      :appearance="appearance"
      @close="showAppearance = false"
      @update="appearance = $event"
    />
    <DictionarySettingsPanel
      :show="showDictionarySettings"
      :settings="dictionarySettings"
      @close="showDictionarySettings = false"
      @reorder="updateDictionaryOrder"
    />
  </div>
</template>

<style scoped>
.l7-app {
  display: flex;
  flex-direction: column;
  width: 100vw;
  height: 100vh;
  overflow: hidden;
  background: var(--bg-primary);
  color: var(--text-primary);
}

/* 顶部栏 */
.l7-topbar {
  flex: 0 0 auto;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 14px;
  padding: 8px 16px;
  background: rgba(255, 255, 255, 0.94);
  border-bottom: 1px solid #e6e1d9;
  backdrop-filter: blur(10px);
  z-index: 30;
}
.l7-topbar__brand {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.l7-brand-title {
  font-size: 15px;
  font-weight: 700;
  color: var(--text-primary);
  letter-spacing: -0.01em;
}
.l7-brand-badge {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--accent-light);
  border: 1px solid rgba(43, 76, 126, 0.25);
  color: var(--accent-color);
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}
.l7-book-title {
  max-width: min(360px, 34vw);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-ja);
  font-size: 13px;
  color: var(--text-secondary);
}
.l7-scope-pill {
  padding: 1px 7px;
  border-radius: 6px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 11.5px;
  white-space: nowrap;
}

.l7-topbar__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.l7-preset-group {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
}
.l7-preset-group button {
  padding: 3px 9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-preset-group button.active {
  background: #ffffff;
  color: var(--accent-color);
  font-weight: 600;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06);
}
.l7-icon-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 5px 9px;
  border: 1px solid var(--border-color);
  border-radius: 7px;
  background: #ffffff;
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
  text-decoration: none;
}
.l7-icon-btn:hover:not(:disabled),
.l7-icon-btn.active {
  border-color: var(--accent-color);
  color: var(--accent-color);
  background: var(--accent-light);
}
.l7-icon-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

/* 第二层细工具条 */
.l7-controlbar {
  flex: 0 0 auto;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
  padding: 6px 16px;
  background: #f8f6f2;
  border-bottom: 1px solid #e6e1d9;
  font-size: 12px;
}
.l7-ctl-group {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}
.l7-ctl-label {
  color: var(--text-muted);
  font-size: 11px;
  font-weight: 600;
  margin-right: 2px;
  white-space: nowrap;
}
.l7-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border: 1px solid #ddd7ce;
  border-radius: 999px;
  background: #ffffff;
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-pill.on {
  border-color: var(--accent-color);
  background: rgba(43, 76, 126, 0.09);
  color: var(--accent-color);
  font-weight: 600;
}
.l7-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}
.l7-mini-seg {
  display: inline-flex;
  padding: 1px;
  border: 1px solid #ddd7ce;
  border-radius: 6px;
  background: #efece6;
}
.l7-mini-seg button {
  padding: 2px 7px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-mini-seg button.active {
  background: #ffffff;
  color: var(--accent-color);
  font-weight: 600;
}

/* 加载与错误状态 */
.l7-state-screen {
  flex: 1;
  display: grid;
  place-content: center;
  gap: 8px;
  color: var(--text-secondary);
  text-align: center;
  padding: 24px;
}
.l7-state-screen--error strong {
  color: #b91c1c;
}

/* 主双栏工作区 */
.l7-workspace {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
}
.l7-workspace--panel {
  grid-template-columns: minmax(0, 1fr) clamp(360px, 33vw, 440px);
}
@media (max-width: 960px) {
  .l7-workspace--panel {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) 44vh;
  }
}

.l7-reader-scroll {
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  padding: 14px 28px 96px;
}
.l7-unit-ribbon {
  max-width: 780px;
  margin: 0 auto 14px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
}
.l7-unit-ribbon__chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}
.l7-unit-chip {
  padding: 2px 7px;
  border: 1px solid #e2ddd4;
  border-radius: 5px;
  background: #ffffff;
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
.l7-unit-chip:hover,
.l7-unit-chip.active {
  border-color: var(--accent-color);
  background: var(--accent-color);
  color: #ffffff;
}
.l7-legend {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  color: var(--text-secondary);
  font-size: 11px;
}
.l7-legend span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}
.l7-legend i {
  display: inline-block;
  width: 7px;
  height: 7px;
  border-radius: 2px;
}
.l7-clear-btn {
  padding: 1px 8px;
  border: 1px solid #d7d1c7;
  border-radius: 999px;
  background: #ffffff;
  color: var(--text-secondary);
  font-size: 11px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-clear-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
  background: var(--accent-light);
}

.l7-ctl-hint {
  margin-left: auto;
  color: var(--text-muted);
  font-size: 11.5px;
  white-space: nowrap;
}

.l7-reader-content {
  width: 100%;
  margin: 0 auto;
  font-family: var(--font-ja);
  color: var(--text-primary);
}
.l7-text-col {
  width: 100%;
  max-width: var(--l7-text-width, 760px);
  margin-inline: auto;
}
.l7-diagram-fullwidth {
  width: 100%;
  max-width: 100%;
}
.l7-unit-divider {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin: 26px 0 18px;
  padding: 4px 10px;
  border-left: 3px solid var(--accent-color);
  border-radius: 0 6px 6px 0;
  background: #f5f2ec;
  color: var(--accent-color);
  font-family: var(--font-ui);
  font-size: 11.5px;
  font-weight: 600;
}
.l7-unit-divider:first-child {
  margin-top: 4px;
}
.l7-unit-divider__meta {
  color: var(--text-muted);
  font-weight: 400;
}

.l7-paragraph {
  position: relative;
  margin-bottom: var(--l7-para-gap, 28px);
  padding: 6px 4px;
}
.l7-paragraph__stage {
  position: relative;
}
.l7-paragraph--heading .l7-paragraph__text {
  font-size: 1.25em;
  font-weight: 700;
}
.l7-paragraph__text {
  position: relative;
  z-index: 1;
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
}
.reader-capsule__part {
  cursor: pointer;
  border-radius: 3px;
}
/* L7 叠加了半透明成分底色与底线，外围激活框比阅读器略深一点以保持清晰度 */
.l7-paragraph__text :deep(.reader-capsule--group.reader-capsule--active),
.l7-paragraph__text :deep(.reader-capsule--active) {
  outline: 1.75px solid color-mix(in srgb, var(--accent-color) 52%, var(--border-color));
}
.reader-capsule__part--lookup:hover {
  background: rgba(43, 76, 126, 0.08);
}
.l7-part--focused:not(.reader-capsule__part--lookup) {
  background: rgba(43, 76, 126, 0.08);
}
.reader-find-match {
  background: rgba(250, 204, 21, 0.35);
}
.reader-find-match--active {
  background: rgba(245, 158, 11, 0.55);
  outline: 1px solid #d97706;
}

/* 右侧固定解说栏 */
.l7-side-panel {
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  background: #ffffff;
  border-left: 1px solid #e2ddd5;
}
@media (max-width: 960px) {
  .l7-side-panel {
    border-left: 0;
    border-top: 1px solid #e2ddd5;
  }
}
.l7-side-empty {
  padding: 28px 22px;
  color: var(--text-muted);
  font-size: 13px;
  line-height: 1.7;
}
.l7-lookup-error {
  margin: 6px 0 0;
  color: #b91c1c;
  font-size: 12px;
}

/* 查找框 */
.l7-find {
  display: grid;
  gap: 10px;
}
.l7-find__form {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: #ffffff;
}
.l7-find__form input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
}
.l7-find__form button {
  border: 0;
  background: transparent;
  cursor: pointer;
  color: var(--text-muted);
}
.l7-find__footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--text-secondary);
}
.l7-find__nav {
  display: inline-flex;
  gap: 6px;
}
.l7-find__nav button {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: #ffffff;
  cursor: pointer;
}
</style>
