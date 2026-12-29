import { ref, shallowRef } from "vue";
import { grammarMorphemeLookup } from "../../grammar/particleEntries";
import type { LookupTarget } from "../../reader/capsuleProjection";
import {
  dictionaryLookupFromSearch,
  readerMorphologyHits,
  readerTargetPresentation,
  type ReaderMorphologyDetail,
  type ReaderTargetPresentation,
} from "../../reader/lookupPresentation";
import { mergedLookupTarget } from "../../reader/mergeLookup";
import { nlpRequest } from "../../services/nlp";
import { readerRequest } from "../../services/reader";
import { hasLocalNlpRuntime, isWebWasmMode } from "../../services/runtime";
import { subscribeWebDriver } from "../../services/webWasmDriver";
import type { DictionaryLookup, DictionarySettings } from "../../types";
import type { QueryOutput, RegisterPolicy, UnifiedDocument } from "../../types/nlp";

const MAX_LOOKUP_CACHE = 512;

export interface ActiveLookupState {
  key: string;
  targetId: string;
  surface: string;
  range: [number, number];
  partRange?: [number, number];
  detailRange?: [number, number];
  contextOffset?: number;
  unitId: string;
  anchorRect: DOMRect | null;
  target?: LookupTarget;
  detailRole?: "stem" | "grammar";
  selectedForm?: string;
  isSelection?: boolean;
}

export interface LookupHistoryEntry {
  lookup: DictionaryLookup;
  word: string;
  search: QueryOutput | null;
}

export interface UseReaderLookupOptions {
  onRangeEvicted?: (range: [number, number]) => void;
  onSessionGenerationError?: () => void;
  onSelectionResolved?: () => void;
}

/**
 * 视图无关的阅读器查词状态、LRU 缓存、并发去重、组分联查与词汇曝光跟踪层。
 * 供 `PagedReaderView` 与 `ReaderDocumentView` 共享调用。
 */
export function useReaderLookup(options: UseReaderLookupOptions = {}) {
  const activeState = shallowRef<ActiveLookupState | null>(null);
  const activeLookup = shallowRef<DictionaryLookup | null>(null);
  const activeParticle = shallowRef<DictionaryLookup | null>(null);
  const activeDetail = shallowRef<ReaderMorphologyDetail | null>(null);
  const activeDocument = shallowRef<UnifiedDocument | null>(null);
  const activeSourcePresentation = shallowRef<ReaderTargetPresentation | null>(null);
  const lookupLoading = ref(false);
  const lookupError = ref("");

  const relatedWord = ref("");
  const relatedSearch = shallowRef<QueryOutput | null>(null);
  const lookupHistory = ref<LookupHistoryEntry[]>([]);

  const componentHit = shallowRef<{
    key: string;
    target: LookupTarget;
    range: [number, number];
    unitId: string;
    artifactRevision: number;
  } | null>(null);
  const componentLookup = shallowRef<DictionaryLookup | null>(null);
  const componentParticle = shallowRef<DictionaryLookup | null>(null);
  const componentSourcePresentation = shallowRef<ReaderTargetPresentation | null>(null);
  const componentBusy = ref(false);
  const componentError = ref("");
  const componentWord = ref("");
  const componentSearch = shallowRef<QueryOutput | null>(null);
  const componentHistory = ref<LookupHistoryEntry[]>([]);

  const wordState = ref<{ known: boolean; exposures: number } | null>(null);
  const availableDictionaries = ref<string[]>([]);
  const dictionaryOrder = ref<string[]>([]);

  const cache = new Map<string, DictionaryLookup>();
  const inflight = new Map<string, Promise<DictionaryLookup>>();
  const exposedTargets = new Set<string>();

  let querySeq = 0;
  let componentSeq = 0;
  let sessionCtx: {
    sessionId: string;
    textVersion: string;
    generation: number;
    unitId: string;
    artifactRevision: number;
    document?: UnifiedDocument | null;
  } | null = null;

  function cacheKey(target: LookupTarget, selectedForm?: string): string {
    const forms = target.lookup_forms
      .map((f) => `${f.kind}:${f.form}:${f.reading ?? ""}`)
      .join("|");
    const readings = (target.reading_evidence ?? []).join(",");
    return `${target.surface}\u001f${forms}\u001f${readings}\u001f${selectedForm ?? ""}`;
  }

  function remember(key: string, value: DictionaryLookup) {
    if (cache.has(key)) cache.delete(key);
    cache.set(key, value);
    while (cache.size > MAX_LOOKUP_CACHE) {
      const oldest = cache.keys().next().value;
      if (oldest === undefined) break;
      cache.delete(oldest);
    }
  }

  function orderedLookup(lookup: DictionaryLookup): DictionaryLookup {
    const order = dictionaryOrder.value;
    if (!order.length) return lookup;
    const rank = new Map(order.map((name, i) => [name, i]));
    const sortName = (a: string, b: string) =>
      (rank.get(a) ?? Number.MAX_SAFE_INTEGER) - (rank.get(b) ?? Number.MAX_SAFE_INTEGER);
    return {
      ...lookup,
      dictionary_names: [...lookup.dictionary_names].sort(sortName),
      entries: [...lookup.entries].sort((a, b) => sortName(a.dict_name, b.dict_name)),
    };
  }

  async function refreshDictionaryOrder() {
    try {
      const settings = await readerRequest<DictionarySettings>("reader_dictionary_settings");
      if (Array.isArray(settings?.available_dictionaries)) {
        availableDictionaries.value = settings.available_dictionaries;
      }
      if (Array.isArray(settings?.dictionary_order)) {
        dictionaryOrder.value = settings.dictionary_order;
      }
    } catch {
      // 忽略词典排序读取失败
    }
  }

  function setDictionaryOrder(order: string[]) {
    dictionaryOrder.value = order;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("readux.reader.dictionaryOrder", JSON.stringify(order));
    }
    if (activeLookup.value) activeLookup.value = orderedLookup(activeLookup.value);
    if (componentLookup.value) componentLookup.value = orderedLookup(componentLookup.value);
  }

  function builtinParticleForTarget(
    target: LookupTarget,
    document?: UnifiedDocument | null,
  ): DictionaryLookup | null {
    if (!document) return null;
    const morpheme = document.morphemes.find(
      (item) =>
        target.morpheme_ids.includes(item.id)
        && ["助詞", "助動詞"].includes(item.pos[0] ?? "")
        && item.surface === target.surface,
    );
    return morpheme ? grammarMorphemeLookup(morpheme, document) : null;
  }

  function fireWordTracking(targetKey: string, target: LookupTarget, seq: number) {
    const form = target.lookup_forms[0];
    if (!form) return;
    void readerRequest<{ known: boolean; exposures: number }>("reader_word", {
      base: form.form,
      reading: form.reading || "",
    })
      .then((res) => {
        if (seq === querySeq) wordState.value = res;
      })
      .catch(() => {
        if (seq === querySeq) wordState.value = null;
      });
    if (!exposedTargets.has(targetKey)) {
      exposedTargets.add(targetKey);
      void readerRequest("reader_expose", {
        base: form.form,
        reading: form.reading || "",
      }).catch(() => undefined);
    }
  }

  async function fetchLookupDocument(params: {
    sessionId: string;
    textVersion: string;
    generation: number;
    unitId: string;
    artifactRevision: number;
    target: LookupTarget;
    range?: [number, number];
    selectedForm?: string;
  }): Promise<DictionaryLookup> {
    const { sessionId, textVersion, generation, unitId, artifactRevision, target, range, selectedForm } = params;
    const key = cacheKey(target, selectedForm);
    const cached = cache.get(key);
    if (cached) return cached;

    let promise = inflight.get(key);
    if (!promise) {
      const requestPromise = hasLocalNlpRuntime && (target.queryable !== false || target.lookup_forms.length > 0)
        ? nlpRequest<DictionaryLookup>({
            command: "query_target_spec",
            observed_form: target.surface,
            lookup_forms: target.lookup_forms,
            pos: target.pos ?? null,
            selected_form: selectedForm || null,
            dictionary_order: dictionaryOrder.value,
          })
        : nlpRequest<DictionaryLookup>({
            command: "query_lookup_document",
            session_id: sessionId,
            text_version: textVersion,
            generation,
            unit_id: unitId,
            artifact_revision: artifactRevision,
            target_id: target.id,
            selected_form: selectedForm || null,
          }).catch(async (err) => {
            const message = err instanceof Error ? err.message : String(err);
            if (message.includes("正文范围已释放") && hasLocalNlpRuntime) {
              if (range) options.onRangeEvicted?.(range);
              const word = selectedForm || target.lookup_forms[0]?.form || target.surface;
              const fallback = await nlpRequest<QueryOutput>({ command: "search", word });
              return {
                ...dictionaryLookupFromSearch(fallback, word),
                observed_form: target.surface,
              };
            }
            throw err;
          });
      promise = requestPromise
        .then((res) => {
          remember(key, res);
          return res;
        })
        .finally(() => {
          if (inflight.get(key) === promise) inflight.delete(key);
        });
      inflight.set(key, promise);
    }
    return promise;
  }

  async function queryComponentTarget(params: {
    sessionId: string;
    textVersion: string;
    generation: number;
    unitId: string;
    artifactRevision: number;
    target: LookupTarget;
    range: [number, number];
    document?: UnifiedDocument | null;
    selectedForm?: string;
  }) {
    const seq = ++componentSeq;
    const key = `${params.unitId}:${params.target.id}`;
    componentHit.value = {
      key,
      target: params.target,
      range: params.range,
      unitId: params.unitId,
      artifactRevision: params.artifactRevision,
    };
    componentWord.value = "";
    componentSearch.value = null;
    componentHistory.value = [];
    componentError.value = "";
    componentSourcePresentation.value = params.document
      ? readerTargetPresentation(params.target, params.document)
      : null;

    const builtin = builtinParticleForTarget(params.target, params.document);
    if (builtin) {
      componentParticle.value = orderedLookup(builtin);
      componentLookup.value = null;
      componentBusy.value = false;
      return;
    }
    componentParticle.value = null;
    componentLookup.value = null;
    componentBusy.value = true;
    try {
      const result = await fetchLookupDocument(params);
      if (seq === componentSeq) {
        componentLookup.value = orderedLookup(result);
      }
    } catch (error) {
      if (seq === componentSeq) {
        componentError.value = error instanceof Error ? error.message : String(error);
      }
    } finally {
      if (seq === componentSeq) componentBusy.value = false;
    }
  }

  async function queryTarget(params: {
    sessionId: string;
    textVersion: string;
    generation: number;
    unitId: string;
    artifactRevision: number;
    target: LookupTarget;
    range: [number, number];
    partRange?: [number, number];
    detailRange?: [number, number];
    contextOffset?: number;
    anchorRect: DOMRect | null;
    document?: UnifiedDocument | null;
    detail?: ReaderMorphologyDetail | null;
    detailRole?: "stem" | "grammar";
    component?: { target: LookupTarget; range: [number, number] } | null;
    selectedForm?: string;
  }): Promise<DictionaryLookup | null> {
    const seq = ++querySeq;
    const key = `${params.unitId}:${params.target.id}`;
    sessionCtx = {
      sessionId: params.sessionId,
      textVersion: params.textVersion,
      generation: params.generation,
      unitId: params.unitId,
      artifactRevision: params.artifactRevision,
      document: params.document,
    };

    activeState.value = {
      key,
      targetId: params.target.id,
      surface: params.target.surface,
      range: params.range,
      partRange: params.partRange,
      detailRange: params.detailRange,
      contextOffset: params.contextOffset,
      unitId: params.unitId,
      anchorRect: params.anchorRect,
      target: params.target,
      detailRole: params.detailRole,
      selectedForm: params.selectedForm,
    };
    activeDetail.value = params.detail ?? null;
    activeDocument.value = params.document ?? null;
    activeSourcePresentation.value = params.document
      ? readerTargetPresentation(params.target, params.document)
      : null;
    relatedWord.value = "";
    relatedSearch.value = null;
    lookupHistory.value = [];
    lookupError.value = "";
    wordState.value = null;

    if (params.component) {
      void queryComponentTarget({
        sessionId: params.sessionId,
        textVersion: params.textVersion,
        generation: params.generation,
        unitId: params.unitId,
        artifactRevision: params.artifactRevision,
        target: params.component.target,
        range: params.component.range,
        document: params.document,
      });
    } else {
      ++componentSeq;
      componentHit.value = null;
      componentLookup.value = null;
      componentParticle.value = null;
      componentSourcePresentation.value = null;
      componentError.value = "";
      componentBusy.value = false;
    }

    const builtin = builtinParticleForTarget(params.target, params.document);
    if (builtin) {
      const ordered = orderedLookup(builtin);
      activeParticle.value = ordered;
      activeLookup.value = null;
      lookupLoading.value = false;
      fireWordTracking(key, params.target, seq);
      return ordered;
    }

    activeParticle.value = null;
    const cached = cache.get(cacheKey(params.target, params.selectedForm));
    if (cached) {
      const ordered = orderedLookup(cached);
      activeLookup.value = ordered;
      lookupLoading.value = false;
      fireWordTracking(key, params.target, seq);
      return ordered;
    }

    activeLookup.value = null;
    lookupLoading.value = true;
    fireWordTracking(key, params.target, seq);

    try {
      const result = await fetchLookupDocument(params);
      const ordered = orderedLookup(result);
      if (seq === querySeq) {
        activeLookup.value = ordered;
        lookupLoading.value = false;
      }
      return ordered;
    } catch (error) {
      if (seq === querySeq) {
        const message = error instanceof Error ? error.message : String(error);
        if (message.includes("会话") && message.includes("已过期")) {
          clearLookup();
          options.onSessionGenerationError?.();
          return null;
        }
        lookupError.value = message;
        lookupLoading.value = false;
      }
      return null;
    }
  }

  /** 对 5px 拖选合并或自由选区执行动态路线分析并查词。 */
  async function querySelection(params: {
    surface: string;
    range: [number, number];
    unitId: string;
    anchorRect: DOMRect | null;
    routingPolicy?: RegisterPolicy;
  }): Promise<DictionaryLookup | null> {
    const seq = ++querySeq;
    ++componentSeq;
    componentHit.value = null;
    componentLookup.value = null;
    componentParticle.value = null;
    componentSourcePresentation.value = null;

    const target: LookupTarget = {
      id: `selection:${params.range[0]}:${params.range[1]}`,
      parent_outer_id: null,
      char_range: [0, params.range[1] - params.range[0]],
      reason: "selection",
      surface: params.surface,
      decision: "selection",
      morpheme_ids: [],
      lexical_core_ids: [],
      source_formation_ids: [],
      lookup_forms: [],
      reading_evidence: [],
    };
    const key = `${params.unitId}:${target.id}`;
    activeState.value = {
      key,
      targetId: target.id,
      surface: params.surface,
      range: params.range,
      unitId: params.unitId,
      anchorRect: params.anchorRect,
      target,
      isSelection: true,
    };
    activeParticle.value = null;
    activeDetail.value = null;
    activeDocument.value = null;
    activeSourcePresentation.value = null;
    activeLookup.value = null;
    relatedWord.value = "";
    relatedSearch.value = null;
    lookupHistory.value = [];
    lookupError.value = "";
    wordState.value = null;
    lookupLoading.value = true;

    try {
      let resolvedTarget = target;
      if (hasLocalNlpRuntime) {
        const doc = await nlpRequest<UnifiedDocument>({
          command: "analyze_routed",
          text: params.surface,
          policy: params.routingPolicy ?? { kind: "auto" },
        });
        if (seq !== querySeq) return null;
        resolvedTarget = { ...target, ...mergedLookupTarget(doc) };
        activeDocument.value = doc;
        activeState.value = activeState.value
          ? { ...activeState.value, target: resolvedTarget }
          : null;
        activeDetail.value = readerMorphologyHits([resolvedTarget], doc)[0]?.detail ?? null;
        options.onSelectionResolved?.();
      }
      fireWordTracking(key, resolvedTarget, seq);
      const word = resolvedTarget.lookup_forms[0]?.form || params.surface;
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (seq !== querySeq) return null;
      relatedSearch.value = result;
      const ordered = orderedLookup({
        ...dictionaryLookupFromSearch(result, word),
        observed_form: params.surface,
      });
      activeLookup.value = ordered;
      lookupLoading.value = false;
      return ordered;
    } catch (error) {
      if (seq === querySeq) {
        const message = error instanceof Error ? error.message : String(error);
        if (message.includes("会话") && message.includes("已过期")) {
          clearLookup();
          options.onSessionGenerationError?.();
          return null;
        }
        lookupError.value = message;
        lookupLoading.value = false;
      }
      return null;
    }
  }

  async function searchWord(
    word: string,
    anchorRect: DOMRect | null = null,
    range: [number, number] = [0, 0],
    selectedForm?: string,
    searchOptions?: { surface?: string; observedForm?: string },
  ): Promise<DictionaryLookup | null> {
    const seq = ++querySeq;
    ++componentSeq;
    componentHit.value = null;
    componentLookup.value = null;
    componentParticle.value = null;
    activeParticle.value = null;
    activeDetail.value = null;
    activeDocument.value = null;
    activeSourcePresentation.value = null;
    relatedWord.value = "";
    lookupHistory.value = [];
    const displaySurface = searchOptions?.surface ?? word;
    activeState.value = {
      key: `search:${word}`,
      targetId: `search:${word}`,
      surface: displaySurface,
      range,
      unitId: "",
      anchorRect,
      selectedForm,
    };
    lookupLoading.value = true;
    lookupError.value = "";
    try {
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (seq !== querySeq) return null;
      relatedSearch.value = result;
      const baseLookup = dictionaryLookupFromSearch(result, word, selectedForm);
      const ordered = orderedLookup(
        searchOptions?.observedForm
          ? { ...baseLookup, observed_form: searchOptions.observedForm }
          : baseLookup,
      );
      activeLookup.value = ordered;
      lookupLoading.value = false;
      return ordered;
    } catch (error) {
      if (seq === querySeq) {
        const message = error instanceof Error ? error.message : String(error);
        if (message.includes("会话") && message.includes("已过期")) {
          clearLookup();
          options.onSessionGenerationError?.();
          return null;
        }
        lookupError.value = message;
        lookupLoading.value = false;
      }
      return null;
    }
  }

  function selectForm(formId: string) {
    const current = activeLookup.value;
    const state = activeState.value;
    if (!current || !state) return;
    const form = current.forms.find((item) => item.form_id === formId);
    if (!form) return;
    if (relatedSearch.value) {
      activeLookup.value = orderedLookup({
        ...dictionaryLookupFromSearch(
          relatedSearch.value,
          relatedWord.value || current.query,
          formId,
        ),
        observed_form: relatedWord.value || state.surface,
      });
      return;
    }
    if (state.target && sessionCtx) {
      const comp = componentHit.value;
      void queryTarget({
        ...sessionCtx,
        target: state.target,
        range: state.range,
        partRange: state.partRange,
        detailRange: state.detailRange,
        contextOffset: state.contextOffset,
        anchorRect: state.anchorRect,
        detail: activeDetail.value,
        detailRole: state.detailRole,
        component: comp ? { target: comp.target, range: comp.range } : null,
        selectedForm: form.display_form,
      });
    }
  }

  function selectComponentForm(formId: string) {
    const comp = componentHit.value;
    const current = componentLookup.value;
    if (!comp || !current) return;
    const form = current.forms.find((item) => item.form_id === formId);
    if (!form) return;
    if (componentSearch.value) {
      componentLookup.value = orderedLookup(
        dictionaryLookupFromSearch(componentSearch.value, componentWord.value, formId),
      );
      return;
    }
    if (sessionCtx) {
      void queryComponentTarget({
        ...sessionCtx,
        unitId: comp.unitId,
        artifactRevision: comp.artifactRevision,
        target: comp.target,
        range: comp.range,
        selectedForm: form.display_form,
      });
    }
  }

  async function navigateWord(word: string) {
    if (!activeLookup.value) return;
    const previous: LookupHistoryEntry = {
      lookup: activeLookup.value,
      word: relatedWord.value,
      search: relatedSearch.value,
    };
    const seq = ++querySeq;
    lookupLoading.value = true;
    lookupError.value = "";
    try {
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (seq !== querySeq) return;
      lookupHistory.value = [...lookupHistory.value, previous];
      relatedWord.value = word;
      relatedSearch.value = result;
      activeLookup.value = orderedLookup(dictionaryLookupFromSearch(result, word));
    } catch (error) {
      if (seq === querySeq) {
        lookupError.value = error instanceof Error ? error.message : String(error);
      }
    } finally {
      if (seq === querySeq) lookupLoading.value = false;
    }
  }

  function goBack() {
    const previous = lookupHistory.value[lookupHistory.value.length - 1];
    if (!previous) return;
    ++querySeq;
    lookupHistory.value = lookupHistory.value.slice(0, -1);
    activeLookup.value = orderedLookup(previous.lookup);
    relatedWord.value = previous.word;
    relatedSearch.value = previous.search;
    lookupError.value = "";
    lookupLoading.value = false;
  }

  async function navigateComponent(word: string) {
    if (!componentLookup.value) return;
    const previous: LookupHistoryEntry = {
      lookup: componentLookup.value,
      word: componentWord.value,
      search: componentSearch.value,
    };
    const seq = ++componentSeq;
    componentBusy.value = true;
    componentError.value = "";
    try {
      const result = await nlpRequest<QueryOutput>({ command: "search", word });
      if (seq !== componentSeq) return;
      componentHistory.value = [...componentHistory.value, previous];
      componentWord.value = word;
      componentSearch.value = result;
      componentLookup.value = orderedLookup(dictionaryLookupFromSearch(result, word));
    } catch (error) {
      if (seq === componentSeq) {
        componentError.value = error instanceof Error ? error.message : String(error);
      }
    } finally {
      if (seq === componentSeq) componentBusy.value = false;
    }
  }

  function backComponent() {
    const previous = componentHistory.value[componentHistory.value.length - 1];
    if (!previous) return;
    ++componentSeq;
    componentHistory.value = componentHistory.value.slice(0, -1);
    componentLookup.value = orderedLookup(previous.lookup);
    componentWord.value = previous.word;
    componentSearch.value = previous.search;
    componentError.value = "";
    componentBusy.value = false;
  }

  async function markWord(known: boolean) {
    const seq = querySeq;
    const form = activeState.value?.target?.lookup_forms[0];
    if (!form || relatedWord.value) return;
    try {
      const result = await readerRequest<{ known: boolean; exposures: number }>("reader_mark", {
        base: form.form,
        reading: form.reading || "",
        known,
      });
      if (seq === querySeq) wordState.value = result;
    } catch (error) {
      if (seq === querySeq) {
        lookupError.value = error instanceof Error ? error.message : String(error);
      }
    }
  }

  function clearLookup() {
    querySeq += 1;
    componentSeq += 1;
    activeState.value = null;
    activeLookup.value = null;
    activeParticle.value = null;
    activeDetail.value = null;
    activeDocument.value = null;
    activeSourcePresentation.value = null;
    relatedWord.value = "";
    relatedSearch.value = null;
    lookupHistory.value = [];
    lookupLoading.value = false;
    lookupError.value = "";
    componentHit.value = null;
    componentLookup.value = null;
    componentParticle.value = null;
    componentSourcePresentation.value = null;
    componentBusy.value = false;
    componentError.value = "";
    componentWord.value = "";
    componentSearch.value = null;
    componentHistory.value = [];
    wordState.value = null;
  }

  function clearCache() {
    cache.clear();
    inflight.clear();
  }

  void refreshDictionaryOrder();
  let lastDictListKey = "";
  if (isWebWasmMode) {
    subscribeWebDriver(() => {
      void refreshDictionaryOrder().then(() => {
        const nextKey = [...availableDictionaries.value].sort().join("|");
        if (nextKey !== lastDictListKey) {
          lastDictListKey = nextKey;
          clearCache();
          const current = activeState.value;
          if (current?.target && sessionCtx) {
            void queryTarget({
              ...sessionCtx,
              target: current.target,
              range: current.range,
              selectedForm: current.selectedForm,
              anchorRect: current.anchorRect,
            });
          }
        }
      });
    });
  }

  return {
    activeState,
    activeLookup,
    activeParticle,
    activeDetail,
    activeDocument,
    activeSourcePresentation,
    lookupLoading,
    lookupError,
    relatedWord,
    lookupHistory,
    componentHit,
    componentLookup,
    componentParticle,
    componentSourcePresentation,
    componentBusy,
    componentError,
    componentWord,
    componentHistory,
    wordState,
    availableDictionaries,
    dictionaryOrder,
    queryTarget,
    querySelection,
    searchWord,
    selectForm,
    selectComponentForm,
    navigateWord,
    goBack,
    navigateComponent,
    backComponent,
    markWord,
    refreshDictionaryOrder,
    setDictionaryOrder,
    clearLookup,
    clearCache,
  };
}
