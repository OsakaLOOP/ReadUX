import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ReaderChapter } from "../../reader/document";
import type { LibraryBookSummary } from "../../reader/library";
import { categoryName, layers, splitNames, states } from "./constants";
import { useDistribution } from "./useDistribution";
import { useNoteDrafts } from "./useNoteDrafts";
import {
  analyzeOptionColumns,
  buildSentenceSegments,
  countLlmExportStatuses,
  dominantOptionId,
  emptyAnnotationFacets,
  filterLlmExportRows,
  formatLlmReadableText,
  nextRandomSeed,
  normalizePageQueryResponse,
  percentsToScores,
  resolveNextFocusId,
  sortAnnotationRows,
  type AnnotationDetail,
  type AnnotationEnvInfo,
  type AnnotationFacets,
  type AnnotationProgressPayload,
  type BackgroundTaskState,
  type BookVersionStatus,
  type Group,
  type LlmExportScope,
  type LlmExportStatus,
  type OpenPagePayload,
  type Overview,
  type AnnotationRow,
  type Layer,
  type PageQueryResponse,
  type SortMode,
  type Status,
  type AuditVerdict,
  type ModelFilterMode,
  type OnnxModelInfo,
  type OnnxModelSummary,
  type OnnxRuntimeInfo,
  type OnnxSamplePred,
  type ViewMode,
} from "./model";

export { categoryName, layers, splitNames, states };

interface UndoSnapshot {
  id: number;
  status: Status;
  choice: string | null;
  scores: Record<string, number> | null;
  note: string;
}

function readPref(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writePref(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 忽略本地存储写入异常
  }
}

export function useAnnotation(books: LibraryBookSummary[], initial: string) {
  const previous = initial || readPref("readux.annotation.book");
  const book = ref(books.find((b) => b.id === previous)?.id || books[0]?.id || "");
  const savedViewMode = readPref("readux.annotation.viewMode");
  const viewMode = ref<ViewMode>(
    savedViewMode === "questionnaire" || savedViewMode === "audit" ? savedViewMode : "detail",
  );
  const sortMode = ref<SortMode>(readPref("readux.annotation.sortMode") === "random" ? "random" : "normal");
  const randomSeed = ref(nextRandomSeed());
  const autoConfirm = ref(readPref("readux.annotation.autoConfirm") !== "false");
  const showTableGloss = ref(readPref("readux.annotation.tableGloss") === "true");

  const rows = shallowRef<AnnotationRow[]>([]);
  const chapters = shallowRef<ReaderChapter[]>([]);
  const total = ref(0);
  const done = ref(new Set<number>());
  const serverPage = ref(0);
  const serverTotal = ref(0);
  const serverFacets = shallowRef<AnnotationFacets>(emptyAnnotationFacets());
  const bookTotalSamples = ref(0);
  const knownCategories = shallowRef<string[]>([]);

  const opening = ref(false);
  const backgroundTask = shallowRef<BackgroundTaskState | null>(null);
  const extracting = computed(() => backgroundTask.value?.kind === "extract");
  const suggesting = ref(false);
  const exporting = ref(false);
  const savingIds = shallowRef(new Set<number>());
  const stoppingSuggest = ref(false);
  const loadingDetails = ref(false);
  const bookVersionStatus = shallowRef<BookVersionStatus | null>(null);
  const envInfo = shallowRef<AnnotationEnvInfo | null>(null);
  const writeProtection = computed(() => envInfo.value?.write_protection ?? { mode: "writable" as const });
  const isReadOnlyProtected = computed(() => writeProtection.value.mode === "read_only_protected");
  const readOnlyReason = computed(() =>
    writeProtection.value.mode === "read_only_protected" ? writeProtection.value.reason : "",
  );
  function guardWritable(): boolean {
    if (!isReadOnlyProtected.value) return true;
    error.value = readOnlyReason.value || "当前标注库处于只读保护模式";
    return false;
  }

  const error = ref("");
  const message = ref("");
  const status = ref<Status | "">("");
  const layer = ref<Layer | "">("");
  const category = ref("");
  const chapter = ref("");
  const query = ref("");
  const currentId = ref(0);
  const detail = shallowRef<AnnotationDetail>();
  const detailsMap = shallowRef<Map<number, AnnotationDetail>>(new Map());
  const draftChoices = shallowRef<Map<number, string>>(new Map());
  const expandedIds = shallowRef<Set<number>>(new Set());
  const hoveredOption = ref<{ id: number; optionId: string } | null>(null);
  const undoStack = shallowRef<UndoSnapshot[]>([]);

  const choice = ref("");
  const note = ref("");
  const key = ref("");
  const limit = ref(10);
  const batch = ref(false);
  const dialog = ref<HTMLDialogElement>();
  const llmDialog = ref<HTMLDialogElement>();
  const llmTargetStatus = ref<"pending" | "doubt">("pending");
  const llmScope = ref<LlmExportScope>("scope");
  const llmStatus = ref<LlmExportStatus>("all");

  // 本地 ONNX 模型、推理缓存、核查与两版对比状态
  const onnxModels = shallowRef<OnnxModelInfo[]>([]);
  const onnxRuntime = shallowRef<OnnxRuntimeInfo | null>(null);
  const activeModelSha = ref(readPref("readux.annotation.activeModelSha") || "");
  const compareModelSha = ref(readPref("readux.annotation.compareModelSha") || "");
  const modelFilter = ref<ModelFilterMode>("");
  const modelThreshold = ref(Number(readPref("readux.annotation.modelThreshold")) || 0.85);
  const onnxPreds = shallowRef<Record<string, OnnxSamplePred>>({});
  const onnxSummary = shallowRef<OnnxModelSummary | null>(null);
  const onnxSummarySplit = ref("all");
  const loadingOnnxSummary = ref(false);
  const auditingIds = shallowRef(new Set<number>());
  let onnxPredSeq = 0;

  watch(activeModelSha, (v) => {
    writePref("readux.annotation.activeModelSha", v);
    if (!v && viewMode.value === "audit") viewMode.value = "questionnaire";
  });
  watch(compareModelSha, (v) => writePref("readux.annotation.compareModelSha", v));
  watch(modelThreshold, (v) => {
    if (Number.isFinite(v) && v >= 0.5 && v <= 0.99) {
      writePref("readux.annotation.modelThreshold", String(v));
    }
  });

  let disposed = false;
  let requestId = 0;
  let overviewSeq = 0;
  let pageSeq = 0;
  let queryTimer: ReturnType<typeof setTimeout> | null = null;
  let suppressFilterWatch = false;
  let inFlightDetailIds = new Set<number>();
  let unlistenProgress: UnlistenFn | null = null;

  function call<T>(action: string, payload: Record<string, unknown> = {}) {
    const cross =
      queueMode.value &&
      ["details", "detail", "review", "suggest", "set_sample_split", "model_audit", "model_predictions"].includes(action);
    return invoke<T>("annotation_request", { book: cross ? "" : book.value, request: { action, ...payload } });
  }

  watch(viewMode, (v) => writePref("readux.annotation.viewMode", v));
  watch(sortMode, (v) => writePref("readux.annotation.sortMode", v));
  watch(autoConfirm, (v) => writePref("readux.annotation.autoConfirm", String(v)));
  watch(showTableGloss, (v) => writePref("readux.annotation.tableGloss", String(v)));

  const queueMode = ref("");
  const browsing = computed(() => queueMode.value === "browse");
  const dataset = ref<Record<string, unknown>>({});
  const datasetCounts = ref({ pending: 0, confirmed: 0, review: 0, doubt: 0, skipped: 0 });
  const datasetPage = ref(0);
  let browseSeq = 0;
  let browseTimer: ReturnType<typeof setTimeout> | null = null;
  async function browse(
    index = 0,
    opts: { focusId?: number; focusOffset?: number; preserveUndo?: boolean } = {},
  ) {
    const seq = ++browseSeq;
    const draw = {
      ...dataset.value,
      mode: "browse",
      amount: pageSize,
      offset: index * pageSize,
      status: status.value,
      category: category.value,
      keyword: query.value.trim(),
      layer: layer.value,
      modelSha: activeModelSha.value,
      compareSha: compareModelSha.value,
      modelFilterMode: modelFilter.value,
      modelThreshold: modelThreshold.value,
      includeDetails: true,
    };
    loadingDetails.value = true;
    try {
      const result = await call<{
        rows: AnnotationRow[];
        details?: AnnotationDetail[];
        counts: typeof datasetCounts.value;
      }>("training_draw", { draw });
      if (disposed || !browsing.value || seq !== browseSeq) return;
      datasetCounts.value = result.counts;
      datasetPage.value = index;
      if (!result.rows.length && index > 0) return void browse(index - 1, opts);
      setRows(result.rows, opts.focusId ?? 0, result.details ?? [], {
        preserveUndo: opts.preserveUndo,
        focusOffset: opts.focusOffset,
      });
    } catch (e) {
      if (seq === browseSeq) error.value = String(e);
    } finally {
      if (seq === browseSeq) loadingDetails.value = false;
    }
  }
  function showDataset(filters: Record<string, unknown>, entry: string, state: Status | "", index = 0) {
    queueMode.value = "browse";
    queueTitle.value = splitNames[String(filters.split)] ?? "全部数据集";
    dataset.value = { ...filters };
    category.value = entry;
    chapter.value = "";
    status.value = state;
    datasetPage.value = index;
  }
  watch([dataset, category, query, status, layer, activeModelSha, compareModelSha, modelFilter, modelThreshold], ([next], [prev]) => {
    if (!browsing.value) return;
    ++browseSeq;
    if (browseTimer) clearTimeout(browseTimer);
    browseTimer = setTimeout(() => void browse(next !== prev ? datasetPage.value : 0), query.value ? 160 : 0);
  });
  const syncing = ref(false);
  const {
    noteFor,
    rememberDraft,
    cancelPendingNote,
    clearSavedNoteDraft,
    saveExpandedNote,
    flushAllNotes,
  } = useNoteDrafts({
    detail,
    note,
    error,
    getDetailById,
  });
  const queueTitle = ref("");
  const overview = shallowRef<Overview>({ books: [], groups: [] });
  // 仅覆盖切换书籍、全库同步/导出等互斥状态；后台抽取/刷新及单条保存不阻塞日常浏览与标注。
  const busy = computed(() => syncing.value || opening.value || exporting.value);
  const registry = computed(() => overview.value.books.find(b => b.book === book.value));
  const synthesis = computed(() => queueMode.value === "synthesis");
  const activeBookId = computed(() => current.value?.book_id || book.value);
  const evaluation = computed(() => {
    const activeSplit =
      current.value?.split ??
      detail.value?.split ??
      overview.value.books.find(b => b.book === activeBookId.value)?.split;
    return activeSplit === "calibration" || activeSplit === "blind_test";
  });

  const byLayer = computed(() => rows.value.filter((r) => !layer.value || r.layer === layer.value));
  const categoryCounts = computed(() => {
    if (!queueMode.value) {
      const map = new Map<string, number>();
      for (const item of serverFacets.value.categories) {
        map.set(item.category, item.count);
      }
      return map;
    }
    const map = new Map<string, number>();
    for (const r of byLayer.value) {
      if (!status.value || r.status === status.value) {
        map.set(r.category, (map.get(r.category) ?? 0) + 1);
      }
    }
    return map;
  });
  const categories = computed(() => {
    if (!queueMode.value) {
      return serverFacets.value.categories
        .map((c) => c.category)
        .sort((a, b) => categoryName(a).localeCompare(categoryName(b), "ja"));
    }
    return [...new Set(byLayer.value.map((r) => r.category))].sort((a, b) =>
      categoryName(a).localeCompare(categoryName(b), "ja"),
    );
  });
  const scope = computed(() => {
    if (browsing.value) return rows.value;
    const index = chapters.value.findIndex((c) => c.id === chapter.value);
    const from = chapters.value[index]?.charOffset ?? 0;
    const end = index < 0 ? Infinity : chapters.value[index + 1]?.charOffset ?? Infinity;
    const text = query.value.trim();
    const list = byLayer.value.filter(
      (r) =>
        (!category.value || r.category === category.value) &&
        r.offset >= from &&
        r.offset < end &&
        (!text || r.excerpt.includes(text) || categoryName(r.category).includes(text)),
    );
    return queueMode.value ? list : sortAnnotationRows(list, sortMode.value, randomSeed.value);
  });
  const counts = computed(() => {
    if (browsing.value) return datasetCounts.value;
    if (!queueMode.value) {
      const sc = serverFacets.value.status_counts;
      return {
        pending: sc.pending,
        review: sc.review,
        doubt: sc.doubt,
        confirmed: sc.confirmed,
        skipped: sc.skipped,
      };
    }
    const values = { pending: 0, review: 0, doubt: 0, confirmed: 0, skipped: 0 };
    for (const row of scope.value) values[row.status]++;
    return values;
  });
  const scopeTotal = computed(() =>
    browsing.value ? Object.values(datasetCounts.value).reduce((a,b) => a+b,0) :
    queueMode.value ? scope.value.length : serverFacets.value.status_counts.total,
  );
  const filtered = computed(() =>
    queueMode.value && !browsing.value ? scope.value.filter((r) => !status.value || r.status === status.value) : rows.value,
  );
  const filteredTotal = computed(() =>
    browsing.value ? (status.value ? datasetCounts.value[status.value] : scopeTotal.value) :
    queueMode.value ? filtered.value.length : serverTotal.value,
  );
  const hasAnySamples = computed(() =>
    browsing.value ? true : queueMode.value
      ? rows.value.length > 0
      : bookTotalSamples.value > 0 || serverTotal.value > 0 || rows.value.length > 0,
  );
  const pendingCount = computed(() => counts.value.pending);
  const doubtCount = computed(() => counts.value.doubt);
  const pending = computed(() => filtered.value.filter((r) => r.status === "pending"));
  const doubtInScope = computed(() => filtered.value.filter((r) => r.status === "doubt"));
  const position = computed(() => {
    if (browsing.value) return datasetPage.value * pageSize + Math.max(0, rows.value.findIndex(r => r.id === currentId.value));
    if (queueMode.value) {
      return filtered.value.findIndex((r) => r.id === currentId.value);
    }
    const idx = rows.value.findIndex((r) => r.id === currentId.value);
    return idx >= 0 ? serverPage.value * pageSize + idx : 0;
  });
  const current = computed(() =>
    queueMode.value && !browsing.value
      ? filtered.value[position.value]
      : rows.value.find((r) => r.id === currentId.value),
  );
  const currentChapter = computed(() => {
    if (queueMode.value) return books.find(b => b.id === current.value?.book_id)?.title;
    const offset = current.value?.offset ?? 0;
    const list = chapters.value.filter((c) => c.charOffset <= offset);
    return list[list.length - 1]?.title;
  });

  async function updateOverview() {
    const seq = ++overviewSeq;
    const next = await call<Overview>("overview");
    if (!disposed && seq === overviewSeq) overview.value = next;
  }

  function buildPageQuery(targetPage: number, overrides: Record<string, unknown> = {}) {
    const chIdx = chapters.value.findIndex((c) => c.id === chapter.value);
    const chStart = chIdx >= 0 ? chapters.value[chIdx].charOffset : null;
    const chEnd = chIdx >= 0 && chIdx + 1 < chapters.value.length ? chapters.value[chIdx + 1].charOffset : null;
    const qText = query.value.trim();
    const matchingCategories = qText
      ? knownCategories.value.filter((id) => categoryName(id).includes(qText))
      : [];
    return {
      layer: layer.value,
      category: category.value,
      status: status.value,
      chapter_start: chStart,
      chapter_end: chEnd,
      query: qText,
      matching_categories: matchingCategories,
      sort_mode: sortMode.value,
      random_seed: randomSeed.value,
      page: targetPage,
      page_size: pageSize,
      include_details: true,
      exclude_stale_2: false,
      model_sha: activeModelSha.value,
      compare_sha: compareModelSha.value,
      model_filter: modelFilter.value,
      model_threshold: modelThreshold.value,
      ...overrides,
    };
  }

  function applyPageResponse(
    res: OpenPagePayload,
    focusId = 0,
    focusOffsetInPage = 0,
    fallbackFacets?: AnnotationFacets,
  ) {
    const normalized = normalizePageQueryResponse(res, fallbackFacets);
    requestId++;
    inFlightDetailIds = new Set();
    if (!focusId) {
      draftChoices.value = new Map();
      resetDistributionState();
      expandedIds.value = new Set();
    }
    serverPage.value = normalized.page;
    serverTotal.value = normalized.total;
    serverFacets.value = normalized.facets;
    if (!layer.value && !category.value && !chapter.value && !query.value.trim()) {
      bookTotalSamples.value = normalized.facets.status_counts.total;
      knownCategories.value = normalized.facets.categories.map((c) => c.category);
    }
    const nextDetails = new Map<number, AnnotationDetail>();
    for (const d of normalized.details) {
      nextDetails.set(d.id, d);
    }
    detailsMap.value = nextDetails;
    detail.value = undefined;
    rows.value = normalized.rows;
    const nextId =
      (focusId && normalized.rows.some((r) => r.id === focusId) ? focusId : 0) ||
      normalized.rows[focusOffsetInPage]?.id ||
      normalized.rows[0]?.id ||
      0;
    currentId.value = nextId;
    if (nextId) {
      const d = nextDetails.get(nextId);
      if (d) show(d);
    }
    void fetchOnnxPredsForRows(normalized.rows);
  }

  async function fetchPage(targetPage: number, focusOffsetInPage = 0, focusId = 0) {
    if (!book.value || queueMode.value) return;
    const seq = ++pageSeq;
    const targetBook = book.value;
    loadingDetails.value = true;
    try {
      const res = await call<PageQueryResponse>("query_page", {
        ...buildPageQuery(targetPage),
      });
      if (disposed || seq !== pageSeq || book.value !== targetBook || queueMode.value) return;
      applyPageResponse(res, focusId, focusOffsetInPage);
    } catch (e) {
      if (!disposed && seq === pageSeq && book.value === targetBook) {
        error.value = String(e);
      }
    } finally {
      if (seq === pageSeq) loadingDetails.value = false;
    }
  }

  function setRows(
    list: AnnotationRow[],
    focus = 0,
    details: AnnotationDetail[] = [],
    opts: { preserveUndo?: boolean; focusOffset?: number } = {},
  ) {
    requestId++;
    inFlightDetailIds = new Set();
    if (!focus) {
      draftChoices.value = new Map();
      resetDistributionState();
      expandedIds.value = new Set();
    } else {
      const old = detailsMap.value.get(focus);
      if (old && note.value !== old.note) rememberDraft(focus, note.value);
    }
    const nextDetails = new Map(details.map((d) => [d.id, d]));
    detailsMap.value = nextDetails;
    detail.value = undefined;
    if (!opts.preserveUndo) undoStack.value = [];
    rows.value = list;
    const nextId =
      (focus && list.some((r) => r.id === focus) ? focus : 0) ||
      (opts.focusOffset != null ? list[Math.max(0, Math.min(opts.focusOffset, list.length - 1))]?.id : 0) ||
      list[0]?.id ||
      0;
    currentId.value = nextId;
    if (nextId) {
      const cached = nextDetails.get(nextId);
      if (cached) show(cached);
    }
    void ensureVisibleDetails();
    void fetchOnnxPredsForRows(list);
  }

  async function runQueue(group: Pick<Group, "category" | "genre" | "split">, mode: string, amount: number, plan?: Map<Group, number>, prepared?: AnnotationRow[], details?: AnnotationDetail[]) {
    if (opening.value || backgroundTask.value) return;
    error.value = "";
    opening.value = true;
    try {
      const { category: entry, genre, split } = group;
      const batches: AnnotationRow[][] = [];
      if (prepared) batches.push(prepared);
      else for (const [g, n] of plan ?? new Map([[group, amount]])) {
        batches.push(await call<AnnotationRow[]>("queue", {
          category: g.category, genre: g.genre, split: g.split, mode, amount: n,
        }));
      }
      const list: AnnotationRow[] = [];
      for (let i = 0; batches.some(b => i < b.length); i++) {
        for (const b of batches) if (i < b.length) list.push(b[i]);
      }
      if (mode === "pilot" && !prepared) await updateOverview();
      opening.value = false;
      if (!list.length) {
        message.value = "该分组暂无待处理样本";
        return;
      }
      suppressFilterWatch = true;
      queueMode.value = mode === "browse" ? "queue" : mode;
      queueTitle.value = [categoryName(entry), plan ? "跨体裁" : genre, splitNames[split] ?? split].join(" · ");
      category.value = chapter.value = query.value = status.value = layer.value = "";
      suppressFilterWatch = false;
      message.value = `已加载 ${list.length} 条样本`;
      setRows(list, 0, details);
      if (mode === "synthesis") {
        limit.value = list.length;
        ask(true);
      }
      return true;
    } catch (e) {
      error.value = String(e);
    } finally {
      suppressFilterWatch = false;
      opening.value = false;
    }
  }

  async function reloadRows(focus: number, synced: boolean) {
    if (browsing.value) {
      await browse(datasetPage.value, { focusId: focus, preserveUndo: true });
    } else if (queueMode.value) {
      const ids = rows.value.map(row => row.id);
      const list = await call<AnnotationRow[]>("reload", { ids, synced });
      setRows(list, focus, [], { preserveUndo: true });
    } else {
      await fetchPage(serverPage.value, 0, focus);
    }
    await updateOverview();
  }

  const staleUnits = computed(() => {
    const map = new Map<string, Set<number>>();
    for (const r of rows.value) {
      if (r.stale === 2) {
        let set = map.get(r.book_id);
        if (!set) {
          set = new Set();
          map.set(r.book_id, set);
        }
        set.add(r.unit);
      }
    }
    return map;
  });
  const staleUnitCount = computed(() =>
    queueMode.value
      ? [...staleUnits.value.values()].reduce((acc, s) => acc + s.size, 0)
      : serverFacets.value.stale_unit_count,
  );

  async function refreshUnit() {
    const row = current.value;
    if (!row || opening.value || backgroundTask.value || savingIds.value.has(row.id) || !guardWritable()) return;
    syncing.value = true;
    error.value = "";
    try {
      await invoke("annotation_request", {
        book: row.book_id,
        request: { action: "refresh_unit", index: row.unit },
      });
      await reloadRows(row.id, false);
      message.value = "已绕过缓存重析当前文本段";
    } catch (e) {
      error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function cancelBackgroundTask() {
    if (!backgroundTask.value || backgroundTask.value.cancelling) return;
    backgroundTask.value = { ...backgroundTask.value, cancelling: true };
    try {
      await call("cancel_batch");
    } catch {
      // 忽略取消指令传递中的瞬时错误
    }
  }

  async function refreshTargeted(scope: "category" | "page" | "stale" | "all") {
    if (!book.value || opening.value || backgroundTask.value || !guardWritable()) return;
    if (scope === "stale" && queueMode.value) {
      await refreshStaleUnits();
      return;
    }
    if (bookVersionStatus.value?.stale) {
      error.value = "书籍正文已更新，请先点击顶部「重锚坐标至新版正文」";
      return;
    }
    const targetCategory = scope === "category" ? (category.value || current.value?.category || "") : "";
    const targetLayer = scope === "category" && !targetCategory ? layer.value : scope === "category" && category.value ? "" : layer.value;
    const pageUnits = scope === "page" ? Array.from(new Set(visible.value.map((r) => r.unit))) : null;
    if (scope === "category" && !targetCategory && !targetLayer) return;
    if (scope === "page" && (!pageUnits || pageUnits.length === 0)) return;
    if (scope === "stale" && !staleUnitCount.value) return;
    if (scope === "all" && !total.value) return;

    const focus = currentId.value;
    error.value = "";
    backgroundTask.value = {
      kind: "refresh",
      doneUnits: 0,
      totalUnits:
        scope === "all"
          ? total.value
          : scope === "page" && pageUnits
            ? pageUnits.length
            : scope === "stale"
              ? staleUnitCount.value
              : 0,
      decisions: 0,
      cancelling: false,
    };
    const activeBook = book.value;
    try {
      const res = await call<{
        refreshed_units: number;
        target_units: number;
        decisions: number;
        cancelled: boolean;
      }>("refresh_targeted", {
        layer: scope === "category" ? targetLayer : "",
        category: scope === "category" ? targetCategory : "",
        unit_indices: pageUnits,
        all_units: scope === "all",
      });
      if (disposed || book.value !== activeBook) return;
      await reloadRows(focus, false);
      message.value = res.cancelled
        ? `已暂停刷新（完成 ${res.refreshed_units}/${res.target_units} 段）`
        : `已并行重析 ${res.refreshed_units} 个文本段（产出 ${res.decisions} 条裁决点）`;
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      if (backgroundTask.value?.kind === "refresh") {
        backgroundTask.value = null;
      }
    }
  }

  async function refreshStaleUnits() {
    if (opening.value || backgroundTask.value || !staleUnitCount.value || !guardWritable()) return;
    if (!queueMode.value) {
      await refreshTargeted("stale");
      return;
    }
    const focus = currentId.value;
    error.value = "";
    backgroundTask.value = {
      kind: "refresh",
      doneUnits: 0,
      totalUnits: staleUnitCount.value,
      decisions: 0,
      cancelling: false,
    };
    try {
      const res = await invoke<{
        refreshed_units: number;
        target_units?: number;
        books: number;
        decisions?: number;
        cancelled?: boolean;
      }>("annotation_request", {
        book: book.value,
        request: { action: "refresh_stale", book_only: false },
      });
      if (!disposed) {
        await reloadRows(focus, false);
        message.value = res.cancelled
          ? `已暂停刷新（完成 ${res.refreshed_units}/${res.target_units ?? staleUnitCount.value} 段）`
          : `已批量重析 ${res.refreshed_units} 个文本段`;
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      if (backgroundTask.value?.kind === "refresh") {
        backgroundTask.value = null;
      }
    }
  }

  async function reanchorBook() {
    if (!book.value || opening.value || backgroundTask.value) return;
    error.value = "";
    opening.value = true;
    try {
      const res = await call<{
        version: string;
        migrated: number;
        unmatched: number;
        deleted_pending: number;
      }>("reanchor");
      if (disposed) return;
      opening.value = false;
      await openBook();
      if (!disposed) {
        message.value = `重锚完成：迁移 ${res.migrated} 条已标注样本`
          + (res.unmatched ? `，未匹配置旧 ${res.unmatched} 条` : "")
          + (res.deleted_pending ? `，清理旧版待标注 ${res.deleted_pending} 条` : "");
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
      opening.value = false;
    }
  }

  async function keepUnmatched(id: number) {
    if (opening.value || savingIds.value.has(id) || !guardWritable()) return;
    const nextSaving = new Set(savingIds.value);
    nextSaving.add(id);
    savingIds.value = nextSaving;
    error.value = "";
    try {
      const updated = await call<AnnotationDetail>("review", {
        id,
        status: "keep_unmatched",
        choice: null,
        scores: null,
        note: "",
      });
      if (disposed) return;
      replace(updated);
      await reloadRows(id, true);
      message.value = "已保留该样本标注";
    } catch (e) {
      error.value = String(e);
    } finally {
      const rest = new Set(savingIds.value);
      rest.delete(id);
      savingIds.value = rest;
    }
  }

  async function archiveSample(id: number) {
    if (opening.value || savingIds.value.has(id) || !guardWritable()) return;
    const prevPos = filtered.value.findIndex((r) => r.id === id);
    const nextIdCandidate = prevPos >= 0 ? filtered.value[prevPos + 1]?.id : undefined;
    const nextSaving = new Set(savingIds.value);
    nextSaving.add(id);
    savingIds.value = nextSaving;
    error.value = "";
    try {
      await call("review", { id, status: "archived", choice: null, scores: null, note: "" });
      if (disposed) return;
      const focus = id === currentId.value
        ? resolveNextFocusId(filtered.value, id, prevPos, nextIdCandidate)
        : currentId.value;
      await reloadRows(focus, true);
      message.value = "已归档该样本";
    } catch (e) {
      error.value = String(e);
    } finally {
      const rest = new Set(savingIds.value);
      rest.delete(id);
      savingIds.value = rest;
    }
  }

  async function sync(category?: string, tier?: string) {
    if (opening.value || syncing.value || backgroundTask.value) return;
    const focus = currentId.value;
    syncing.value = true;
    error.value = "";
    try {
      const res = await call<{
        reloaded?: boolean;
        catalog_revision?: string;
        env?: AnnotationEnvInfo;
      }>("sync", { category, tier });
      if (res?.env) envInfo.value = res.env;
      await reloadRows(focus, true);
      message.value = res?.catalog_revision
        ? `已重载规则目录 (${res.catalog_revision.slice(0, 8)})`
        : "已重载最新规则目录";
    } catch (e) {
      error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function exportSets(include_synth: boolean, include_manual: boolean, include_manual_eval = false, colab?: string) {
    exporting.value = true;
    try {
      if (colab) {
        const output = await call<{ path: string } | null>("export_sets", { include_synth, include_manual, include_manual_eval, colab });
        if (output) message.value = `已导出 round1.zip 和 round1.ipynb 至 ${output.path}`;
        return;
      }
      const result = await call<{
        train: number;
        calibration: number;
        blind_test: number;
        skipped?: { option_missing: number; unmatched: number };
        overlap_dropped?: { calibration: number; train: number };
        blind_test_scopes?: { in_book: number; same_author: number; cross_author: number };
      } | null>("export_sets", { include_synth, include_manual, include_manual_eval });
      if (result) {
        const dropped = (result.overlap_dropped?.calibration ?? 0) + (result.overlap_dropped?.train ?? 0);
        const optMissing = result.skipped?.option_missing ?? 0;
        const unmatched = result.skipped?.unmatched ?? 0;
        const btIn = result.blind_test_scopes?.in_book ?? 0;
        const btCross = (result.blind_test_scopes?.same_author ?? 0) + (result.blind_test_scopes?.cross_author ?? 0);
        const scopeSuffix = result.blind_test ? `（盲测含书中 ${btIn} / 跨书 ${btCross}）` : "";
        const dropSuffix = dropped ? `，剔除跨集重复句 ${dropped} 条` : "，跨集句子零重叠";
        const skipParts: string[] = [];
        if (optMissing) skipParts.push(`选项失效 ${optMissing} 条`);
        if (unmatched) skipParts.push(`规则未命中 ${unmatched} 条`);
        const skipSuffix = skipParts.length ? `，跳过${skipParts.join("、")}` : "";
        message.value = `已导出数据集：训练集 ${result.train} 条 · 校准集 ${result.calibration} 条 · 盲测集 ${result.blind_test} 条${scopeSuffix}${dropSuffix}${skipSuffix}`;
      }
    } catch (e) {
      error.value = String(e);
    } finally {
      exporting.value = false;
    }
  }

  async function setSampleSplit(id: number, targetSplit: string | null) {
    if (opening.value || savingIds.value.has(id) || !guardWritable()) return;
    error.value = "";
    try {
      const updated = await call<AnnotationDetail>("set_sample_split", { id, split: targetSplit || null });
      replace(updated);
      await updateOverview();
      message.value = targetSplit ? `已将同句样本归入${splitNames[targetSplit] ?? targetSplit}` : "已恢复继承书籍默认分组";
    } catch (e) {
      error.value = String(e);
    }
  }

  const pageSize = 40;
  const page = computed(() =>
    browsing.value ? datasetPage.value :
    queueMode.value ? Math.max(0, Math.floor(Math.max(0, position.value) / pageSize)) : serverPage.value,
  );
  const visible = computed(() =>
    queueMode.value && !browsing.value ? filtered.value.slice(page.value * pageSize, (page.value + 1) * pageSize) : rows.value,
  );

  const visibleDetails = computed(() => visible.value.map((r) => detailsMap.value.get(r.id)));
  const columnSummary = computed(() => analyzeOptionColumns(visibleDetails.value));

  const statusText = computed(() => {
    if (syncing.value) return "正在同步规则…";
    if (opening.value) return "正在加载…";
    if (suggesting.value) return message.value || "正在生成模型建议…";
    if (savingIds.value.size > 0) return "正在保存…";
    if (exporting.value) return "正在导出…";
    if (backgroundTask.value) {
      const label = backgroundTask.value.kind === "extract" ? "并行抽取" : "并行刷新";
      const suffix = backgroundTask.value.totalUnits ? `${backgroundTask.value.doneUnits}/${backgroundTask.value.totalUnits} 段` : "准备中";
      return `正在${label} ${suffix}`;
    }
    return message.value;
  });

  function go(index: number) {
    const totalCount = filteredTotal.value;
    if (totalCount <= 0) return;
    const clamped = Math.max(0, Math.min(index, totalCount - 1));
    if (browsing.value) {
      const target = Math.floor(clamped / pageSize);
      const offsetInPage = clamped % pageSize;
      if (target === datasetPage.value) currentId.value = rows.value[offsetInPage]?.id ?? 0;
      else void browse(target, { focusOffset: offsetInPage, preserveUndo: true });
      return;
    }
    if (queueMode.value) {
      const row = filtered.value[clamped];
      if (row) currentId.value = row.id;
      return;
    }
    const targetPage = Math.floor(clamped / pageSize);
    const offsetInPage = clamped % pageSize;
    if (targetPage === serverPage.value && rows.value[offsetInPage]) {
      currentId.value = rows.value[offsetInPage].id;
    } else {
      void fetchPage(targetPage, offsetInPage);
    }
  }

  function validOptionOrEmpty(d: AnnotationDetail, candidate: string | null | undefined): string {
    if (!candidate) return "";
    return d.point.options.some((o) => o.option_id === candidate) ? candidate : "";
  }

  function show(d: AnnotationDetail) {
    detail.value = d;
    const draft = draftChoices.value.get(d.id);
    choice.value =
      (draft && validOptionOrEmpty(d, draft)) ||
      validOptionOrEmpty(d, d.selected_option_id) ||
      validOptionOrEmpty(d, d.suggestion) ||
      "";
    note.value = noteFor(d);
  }

  function cacheDetail(d: AnnotationDetail) {
    const next = new Map(detailsMap.value);
    next.set(d.id, d);
    detailsMap.value = next;
  }

  async function ensureVisibleDetails() {
    if (opening.value || !book.value) return;
    const missing = visible.value
      .map((r) => r.id)
      .filter((id) => !detailsMap.value.has(id) && !inFlightDetailIds.has(id));
    if (!missing.length) return;
    const activeBook = book.value;
    const cache = inFlightDetailIds;
    for (const id of missing) cache.add(id);
    loadingDetails.value = true;
    try {
      const list = await call<AnnotationDetail[]>("details", { ids: missing });
      if (disposed || book.value !== activeBook || cache !== inFlightDetailIds) return;
      const next = new Map(detailsMap.value);
      for (const item of list) {
        const valid = new Set(item.point.options.map(o => o.option_id));
        if (!valid.has(draftChoices.value.get(item.id) ?? "")) clearDraftChoice(item.id);
        if (Object.keys(draftPercents.value.get(item.id) ?? {}).some(id => !valid.has(id))) closeDistribution(item.id);
        next.set(item.id, item);
        if (item.id === currentId.value && !detail.value) show(item);
      }
      detailsMap.value = next;
    } catch (e) {
      if (!disposed && book.value === activeBook) error.value = String(e);
    } finally {
      for (const id of missing) cache.delete(id);
      loadingDetails.value = inFlightDetailIds.size > 0;
    }
  }

  watch(layer, () => {
    const hadCategory = !browsing.value && category.value !== "";
    if (hadCategory) {
      suppressFilterWatch = true;
      category.value = "";
      suppressFilterWatch = false;
    }
    if (!queueMode.value && !opening.value) {
      void fetchPage(0);
    }
  });

  watch([category, chapter, status, sortMode, randomSeed], () => {
    if (suppressFilterWatch || queueMode.value || opening.value) return;
    void fetchPage(0);
  });

  watch(query, () => {
    if (suppressFilterWatch || queueMode.value || opening.value) return;
    if (queryTimer) clearTimeout(queryTimer);
    queryTimer = setTimeout(() => {
      if (!disposed && !queueMode.value && !opening.value) {
        void fetchPage(0);
      }
    }, 180);
  });

  watch(filtered, (list) => {
    if (queueMode.value && !list.some((r) => r.id === currentId.value)) {
      currentId.value = list[0]?.id || 0;
    }
  });

  watch(currentId, async (id) => {
    if (detail.value && detail.value.note !== note.value) rememberDraft(detail.value.id, note.value);
    const token = ++requestId;
    if (!id) {
      detail.value = undefined;
      return;
    }
    const cached = detailsMap.value.get(id);
    if (cached) {
      show(cached);
      return;
    }
    detail.value = undefined;
    try {
      const d = await call<AnnotationDetail>("detail", { id });
      if (disposed || token !== requestId) return;
      cacheDetail(d);
      show(d);
    } catch (e) {
      if (token === requestId) error.value = String(e);
    }
  });

  watch([viewMode, visible], () => {
    if (queueMode.value) {
      void ensureVisibleDetails();
    }
  });

  async function openBook() {
    if (!book.value || opening.value || backgroundTask.value || suggesting.value) return;
    opening.value = true;
    error.value = message.value = "";
    const targetBook = book.value;
    let openedOk = false;
    try {
      flushAllNotes();
      writePref("readux.annotation.book", targetBook);
      suppressFilterWatch = true;
      if (queryTimer) {
        clearTimeout(queryTimer);
        queryTimer = null;
      }
      if (browseTimer) {
        clearTimeout(browseTimer);
        browseTimer = null;
      }
      queueMode.value = "";
      bookVersionStatus.value = null;
      inFlightDetailIds = new Set();
      loadingDetails.value = false;
      rows.value = [];
      chapters.value = [];
      done.value = new Set();
      detailsMap.value = new Map();
      draftChoices.value = new Map();
      resetDistributionState();
      expandedIds.value = new Set();
      undoStack.value = [];
      serverPage.value = 0;
      serverTotal.value = 0;
      bookTotalSamples.value = 0;
      knownCategories.value = [];
      serverFacets.value = emptyAnnotationFacets();
      total.value = currentId.value = 0;
      detail.value = undefined;
      category.value = chapter.value = query.value = status.value = layer.value = "";
      suppressFilterWatch = false;
      const result = await call<{
        total: number;
        done: number[];
        chapters?: ReaderChapter[];
        migrated?: number;
        book_version_status?: BookVersionStatus;
        env?: AnnotationEnvInfo;
        facets?: AnnotationFacets;
        page: OpenPagePayload;
      }>("open");
      if (disposed || book.value !== targetBook) return;
      chapters.value = result.chapters ?? [];
      total.value = result.total;
      done.value = new Set(result.done);
      bookVersionStatus.value = result.book_version_status ?? null;
      if (result.env) envInfo.value = result.env;
      applyPageResponse(result.page, 0, 0, result.facets);
      if (!result.total) message.value = "该书暂无可分析正文";
      else if (result.migrated) message.value = `已从旧版迁移 ${result.migrated} 条历史标注`;
      openedOk = true;
    } catch (e) {
      error.value = String(e);
    } finally {
      suppressFilterWatch = false;
      opening.value = false;
    }
    if (openedOk && !disposed && book.value === targetBook) {
      void updateOverview().catch((e) => {
        if (!disposed && !error.value) error.value = String(e);
      });
    }
  }

  async function extract(max?: number) {
    if (!book.value || opening.value || backgroundTask.value) return;
    if (bookVersionStatus.value?.stale) {
      error.value = "书籍正文已更新，请先点击顶部「重锚坐标至新版正文」";
      return;
    }
    const remainingUnits = Math.max(0, total.value - done.value.size);
    if (!remainingUnits) return;
    const targetUnits = max != null ? Math.min(max, remainingUnits) : remainingUnits;
    error.value = message.value = "";
    backgroundTask.value = {
      kind: "extract",
      doneUnits: 0,
      totalUnits: targetUnits,
      decisions: 0,
      cancelling: false,
    };
    const activeBook = book.value;
    try {
      const res = await call<{
        done: number[];
        done_count: number;
        total: number;
        processed_units: number;
        decisions: number;
        cancelled: boolean;
      }>("extract_batch", {
        max_units: max != null && Number.isFinite(max) ? max : null,
        mode: "pending",
      });
      if (disposed || book.value !== activeBook) return;
      done.value = new Set(res.done);
      await reloadRows(currentId.value, false);
      message.value = res.cancelled
        ? `已暂停提取（本轮处理 ${res.processed_units} 段）`
        : `已完成 ${res.processed_units} 个文本段提取（产出 ${res.decisions} 条裁决点）`;
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      if (backgroundTask.value?.kind === "extract") {
        backgroundTask.value = null;
      }
    }
  }

  function replace(d: AnnotationDetail) {
    const prev = rows.value.find(r => r.id === d.id);
    if (prev && !suggesting.value) {
      const source = overview.value.books.find(b => b.book === prev.book_id);
      const effectiveSplit = d.split ?? prev.split ?? source?.split;
      const group = overview.value.groups.find(g => g.category === prev.category &&
        g.genre === source?.genre && g.split === effectiveSplit);
      if (group) {
        const next = { ...group };
        for (const row of [prev, d]) {
          const delta = row === prev ? -1 : 1;
          if (row.status === "doubt") next.doubt += delta;
          if (row.stale === 2) next.stale += delta;
          else if (row.status === "confirmed") {
            next.confirmed += delta;
            if (row.origin === "random" && row.provenance === "human") next.pilot += delta;
            if (row.origin === "manual" || row.origin === "legacy") next.manual += delta;
            if (row.provenance === "llm_verified") next.verified += delta;
            if (row.provenance === "llm_corrected") next.corrected += delta;
          } else if (row.status === "pending") {
            if (!row.origin || row.origin === "random") next.todo += delta;
            if (row.origin === "random") next.reserved += delta;
            if (!row.origin || row.origin === "synthesis") next.available += delta;
          } else if (row.status === "review" && row.provenance === "llm_synth") next.review += delta;
        }
        overview.value = { ...overview.value, groups: overview.value.groups.map(g => g === group ? next : g) };
      }
    }
    if (prev && browsing.value && prev.status !== d.status) {
      datasetCounts.value = {
        ...datasetCounts.value,
        [prev.status]: Math.max(0, datasetCounts.value[prev.status] - 1),
        [d.status]: datasetCounts.value[d.status] + 1,
      };
    }
    if (prev && !queueMode.value && prev.status !== d.status) {
      const sc = { ...serverFacets.value.status_counts };
      sc[prev.status] = Math.max(0, sc[prev.status] - 1);
      sc[d.status] += 1;
      serverFacets.value = { ...serverFacets.value, status_counts: sc };
    }
    clearSavedNoteDraft(d);
    rows.value = rows.value.map((r) =>
      r.id === d.id ? { ...r, status: d.status, origin: d.origin, provenance: d.provenance,
        split: d.split ?? r.split, stale: d.stale, unmatched: d.unmatched, option_missing: d.option_missing,
        has_scores: Boolean(d.confidence_scores) } : r,
    );
    cacheDetail(d);
    if (d.id === currentId.value) show(d);
  }

  function getDetailById(id: number): AnnotationDetail | undefined {
    return (detail.value?.id === id ? detail.value : undefined) || detailsMap.value.get(id);
  }

  function rowChoice(id: number): string {
    if (id === currentId.value && detail.value?.id === id && choice.value) return choice.value;
    const draft = draftChoices.value.get(id);
    if (draft) return draft;
    const d = detailsMap.value.get(id);
    if (!d) return "";
    return validOptionOrEmpty(d, d.selected_option_id) || validOptionOrEmpty(d, d.suggestion) || "";
  }

  function setDraftChoice(id: number, optionId: string) {
    const next = new Map(draftChoices.value);
    next.set(id, optionId);
    draftChoices.value = next;
    if (id === currentId.value) choice.value = optionId;
  }

  function clearDraftChoice(id: number) {
    if (!draftChoices.value.has(id)) return;
    const next = new Map(draftChoices.value);
    next.delete(id);
    draftChoices.value = next;
  }

  const {
    draftPercents,
    isDistributionOpen,
    rowPercents,
    closeDistribution,
    resetDistributionState,
    toggleDistributionMode,
    applyPresetToRow,
    applyEqualToRow,
    shiftPickOption,
    adjustRowOptionPercent,
    nudgeRowOptionPercent,
  } = useDistribution({
    currentId,
    visible,
    detailsMap,
    getDetailById,
    rowChoice,
    setDraftChoice,
  });

  async function save(
    state: Status,
    targetId?: number,
    explicitChoice?: string,
    explicitNote?: string,
    advance = true,
    explicitScores?: Record<string, number> | null,
  ) {
    const id = targetId ?? detail.value?.id;
    if (!id || opening.value || syncing.value || savingIds.value.has(id) || !guardWritable()) return;

    const prevDetail = getDetailById(id);
    if (!prevDetail) return;
    const activeScores =
      explicitScores !== undefined
        ? explicitScores
        : state === "confirmed" && isDistributionOpen(id)
          ? percentsToScores(rowPercents(id))
          : null;
    const chosen =
      explicitChoice ??
      (activeScores && prevDetail
        ? dominantOptionId(
            rowPercents(id),
            prevDetail.point.options.map((o) => o.option_id),
            rowChoice(id),
          )
        : id === detail.value?.id
          ? choice.value
          : rowChoice(id));
    if (state === "confirmed" && !chosen && !activeScores) return;

    const noteText = explicitNote ?? noteFor(prevDetail);
    cancelPendingNote(id);
    const prevPos = filtered.value.findIndex((r) => r.id === id);
    const nextIdCandidate = prevPos >= 0 ? filtered.value[prevPos + 1]?.id : undefined;

    const nextSaving = new Set(savingIds.value);
    nextSaving.add(id);
    savingIds.value = nextSaving;
    error.value = "";
    try {
      const result = await call<AnnotationDetail>("review", {
        id,
        status: state,
        choice: chosen || null,
        scores: activeScores ?? null,
        note: noteText,
      });
      if (disposed) return;
      if (prevDetail) {
        undoStack.value = [
          ...undoStack.value.slice(-29),
          {
            id: prevDetail.id,
            status: prevDetail.status,
            choice: prevDetail.selected_option_id,
            scores: prevDetail.confidence_scores ?? null,
            note: prevDetail.note,
          },
        ];
      }
      clearDraftChoice(id);
      closeDistribution(id);
      const statusMismatch = Boolean(status.value && status.value !== result.status);
      replace(result);
      if ((!queueMode.value || browsing.value) && statusMismatch) {
        rows.value = rows.value.filter((r) => r.id !== id);
        if (!browsing.value) {
          serverTotal.value = Math.max(0, serverTotal.value - 1);
        }
        const remainingTotal = browsing.value ? filteredTotal.value : serverTotal.value;
        if (rows.value.length > 0) {
          if (advance && state !== "pending" && id === currentId.value) {
            const idx = Math.max(0, Math.min(prevPos, rows.value.length - 1));
            currentId.value = rows.value[idx].id;
          }
        } else if (remainingTotal > 0) {
          const curPage = browsing.value ? datasetPage.value : serverPage.value;
          const lastPage = Math.max(0, Math.ceil(remainingTotal / pageSize) - 1);
          const nextPage = Math.min(curPage, lastPage);
          if (browsing.value) {
            void browse(nextPage, { focusOffset: 0, preserveUndo: true });
          } else {
            void fetchPage(nextPage, 0);
          }
        } else {
          currentId.value = 0;
        }
      } else if (advance && state !== "pending" && id === currentId.value) {
        if (!queueMode.value || browsing.value) {
          if (prevPos >= 0 && prevPos + 1 < rows.value.length) {
            currentId.value = rows.value[prevPos + 1].id;
          } else {
            const curPage = browsing.value ? datasetPage.value : serverPage.value;
            const totalItems = browsing.value ? filteredTotal.value : serverTotal.value;
            if ((curPage + 1) * pageSize < totalItems) {
              if (browsing.value) {
                void browse(curPage + 1, { focusOffset: 0, preserveUndo: true });
              } else {
                void fetchPage(curPage + 1, 0);
              }
            }
          }
        } else {
          currentId.value = resolveNextFocusId(filtered.value, id, prevPos, nextIdCandidate);
        }
      }
      message.value = activeScores ? "已保存概率分布" : states[state];
    } catch (e) {
      error.value = String(e);
    } finally {
      const rest = new Set(savingIds.value);
      rest.delete(id);
      savingIds.value = rest;
    }
  }

  function pickDetailOption(optionId: string, shift = false) {
    const id = detail.value?.id;
    if (!id) return;
    if (shift || isDistributionOpen(id)) {
      shiftPickOption(id, optionId);
      return;
    }
    choice.value = optionId;
    if (autoConfirm.value) {
      void save("confirmed", id, optionId, undefined, true, null);
    }
  }

  function pickRowOption(rowId: number, optionId: string, shift = false) {
    currentId.value = rowId;
    if (shift || isDistributionOpen(rowId)) {
      shiftPickOption(rowId, optionId);
      return;
    }
    if (autoConfirm.value) {
      void save("confirmed", rowId, optionId, undefined, true, null);
    } else {
      setDraftChoice(rowId, optionId);
    }
  }

  async function undoLast() {
    const snap = undoStack.value[undoStack.value.length - 1];
    if (!snap || opening.value || savingIds.value.has(snap.id)) return;
    cancelPendingNote(snap.id);
    const nextSaving = new Set(savingIds.value);
    nextSaving.add(snap.id);
    savingIds.value = nextSaving;
    error.value = "";
    try {
      const result = await call<AnnotationDetail>("review", {
        id: snap.id,
        status: snap.status,
        choice: snap.choice,
        scores: snap.scores,
        note: snap.note,
      });
      if (disposed) return;
      undoStack.value = undoStack.value.slice(0, -1);
      clearDraftChoice(snap.id);
      closeDistribution(snap.id);
      replace(result);
      if (status.value && status.value !== result.status) {
        status.value = result.status;
      }
      currentId.value = snap.id;
      message.value = "已撤销上一条操作";
    } catch (e) {
      error.value = String(e);
    } finally {
      const rest = new Set(savingIds.value);
      rest.delete(snap.id);
      savingIds.value = rest;
    }
  }

  function toggleExpand(id: number) {
    const next = new Set(expandedIds.value);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    expandedIds.value = next;
  }



  function setSortMode(mode: SortMode) {
    if (mode === "random" && sortMode.value !== "random") {
      randomSeed.value = nextRandomSeed(randomSeed.value);
    }
    sortMode.value = mode;
  }

  function reshuffle() {
    sortMode.value = "random";
    randomSeed.value = nextRandomSeed(randomSeed.value);
  }

  function ask(many: boolean) {
    if (evaluation.value || syncing.value) return;
    batch.value = many;
    if (many) {
      llmTargetStatus.value =
        status.value === "doubt" || (!pendingCount.value && doubtCount.value > 0)
          ? "doubt"
          : "pending";
    }
    dialog.value?.showModal();
  }

  const batchPool = computed(() =>
    llmTargetStatus.value === "doubt" ? doubtInScope.value : pending.value,
  );
  const tasks = computed(() =>
    batch.value
      ? batchPool.value.filter(r => r.stale !== 2).slice(0, Math.max(1, Math.floor(limit.value || 1)))
      : current.value
        ? [current.value]
        : [],
  );
  const taskCount = computed(() => {
    if (!batch.value) return current.value ? 1 : 0;
    if (queueMode.value) return tasks.value.length;
    const avail = llmTargetStatus.value === "doubt" ? doubtCount.value : pendingCount.value;
    return Math.min(avail, Math.max(1, Math.floor(limit.value || 1)));
  });

  async function suggest() {
    dialog.value?.close();
    if (opening.value || suggesting.value) return;
    const batchTargetStatus = llmTargetStatus.value;
    suggesting.value = true;
    stoppingSuggest.value = false;
    error.value = message.value = "";
    const activeBook = book.value;
    try {
      let targets = tasks.value;
      if (batch.value && !queueMode.value) {
        const requested = Math.max(1, Math.floor(limit.value || 1));
        const res = await call<PageQueryResponse>(
          "query_page",
          buildPageQuery(0, {
            status: batchTargetStatus,
            page_size: requested,
            include_details: false,
            exclude_stale_2: true,
          }),
        );
        if (disposed || book.value !== activeBook) return;
        targets = res.rows;
      }
      let n = 0;
      for (const target of targets) {
        if (disposed || stoppingSuggest.value || book.value !== activeBook) break;
        message.value = `模型标注中 · ${n + 1} / ${targets.length}`;
        const result = await call<AnnotationDetail>("suggest", {
          id: target.id, key: key.value, synthesis: batch.value && synthesis.value && target.status === "pending",
        });
        if (disposed || book.value !== activeBook) return;
        replace(result);
        n++;
      }
      message.value = `已生成 ${n} 条模型建议`;
      if (n && batch.value) {
        status.value = batchTargetStatus === "doubt" ? "doubt" : "confirmed";
        if (!queueMode.value) {
          await fetchPage(0, 0, targets[0].id);
        } else {
          currentId.value = targets[0].id;
        }
      }
    } catch (e) {
      error.value = String(e);
    } finally {
      suggesting.value = false;
      stoppingSuggest.value = false;
    }
  }

  function openLlmDialog() {
    if (!hasAnySamples.value) return;
    llmStatus.value = status.value ? status.value : "all";
    if (status.value) {
      llmScope.value = scopeTotal.value ? "scope" : "all";
    } else if (visible.value.length && filteredTotal.value > pageSize) {
      llmScope.value = "page";
    } else if (scopeTotal.value) {
      llmScope.value = "scope";
    } else {
      llmScope.value = "all";
    }
    llmDialog.value?.showModal();
  }

  const llmScopeBaseRows = computed(() => {
    if (llmScope.value === "current") return current.value ? [current.value] : [];
    if (llmScope.value === "page") return visible.value;
    if (llmScope.value === "scope") return scope.value;
    return rows.value;
  });

  const llmStatusCounts = computed(() => {
    if (!queueMode.value && llmScope.value === "scope") {
      const sc = serverFacets.value.status_counts;
      return {
        all: sc.total,
        annotated: sc.confirmed + sc.doubt,
        pending: sc.pending,
        review: sc.review,
        doubt: sc.doubt,
        confirmed: sc.confirmed,
        skipped: sc.skipped,
      };
    }
    if (!queueMode.value && llmScope.value === "all") {
      if (!layer.value && !category.value && !chapter.value && !query.value.trim()) {
        const sc = serverFacets.value.status_counts;
        return {
          all: sc.total,
          annotated: sc.confirmed + sc.doubt,
          pending: sc.pending,
          review: sc.review,
          doubt: sc.doubt,
          confirmed: sc.confirmed,
          skipped: sc.skipped,
        };
      }
      return {
        all: bookTotalSamples.value,
        annotated: 0,
        pending: 0,
        review: 0,
        doubt: 0,
        confirmed: 0,
        skipped: 0,
      };
    }
    return countLlmExportStatuses(llmScopeBaseRows.value);
  });

  const llmTargetRows = computed(() =>
    filterLlmExportRows({
      scope: llmScope.value,
      status: llmStatus.value,
      current: current.value,
      visible: visible.value,
      filteredByScope: scope.value,
      all: rows.value,
    }),
  );

  const llmTargetCount = computed(() => {
    if (llmScope.value === "current") return current.value ? 1 : 0;
    if (llmScope.value === "page" || queueMode.value) return llmTargetRows.value.length;
    if (llmScope.value === "scope") return llmStatusCounts.value[llmStatus.value];
    return llmStatus.value === "all" ? bookTotalSamples.value : llmStatusCounts.value[llmStatus.value] || bookTotalSamples.value;
  });

  async function buildLlmExportText(): Promise<{ content: string; count: number } | null> {
    if (browsing.value && (llmScope.value === "scope" || llmScope.value === "all")) {
      const statusParam = llmStatus.value === "all" || llmStatus.value === "annotated" ? "" : llmStatus.value;
      const res = await call<{ rows: AnnotationRow[]; details?: AnnotationDetail[] }>("training_draw", {
        draw: {
          ...dataset.value,
          mode: "browse",
          amount: 2000,
          offset: 0,
          status: statusParam,
          category: llmScope.value === "all" ? "" : category.value,
          keyword: llmScope.value === "all" ? "" : query.value.trim(),
          layer: llmScope.value === "all" ? "" : layer.value,
          includeDetails: true,
        },
      });
      if (disposed) return null;
      const detailById = new Map((res.details ?? []).map((d) => [d.id, d]));
      const filteredRows =
        llmStatus.value === "annotated"
          ? res.rows.filter((r) => r.status === "confirmed" || r.status === "doubt")
          : res.rows;
      const items = filteredRows
        .map((row) => {
          const d = detailById.get(row.id);
          return d ? { row, detail: d } : null;
        })
        .filter((x): x is { row: AnnotationRow; detail: AnnotationDetail } => Boolean(x));
      if (!items.length) return null;
      const content = formatLlmReadableText(items, {
        category: categoryName,
        layer: (l) => layers[l],
        status: (s) => states[s],
      });
      return { content, count: items.length };
    }

    if (!queueMode.value && (llmScope.value === "scope" || llmScope.value === "all")) {
      const clearScope = llmScope.value === "all";
      const statusParam = llmStatus.value === "all" || llmStatus.value === "annotated" ? "" : llmStatus.value;
      const res = await call<PageQueryResponse>(
        "query_page",
        buildPageQuery(0, {
          ...(clearScope
            ? {
                layer: "",
                category: "",
                chapter_start: null,
                chapter_end: null,
                query: "",
                matching_categories: [],
              }
            : {}),
          status: statusParam,
          page_size: 2000,
          include_details: true,
        }),
      );
      if (disposed) return null;
      const detailById = new Map(res.details.map((d) => [d.id, d]));
      const filteredRows =
        llmStatus.value === "annotated"
          ? res.rows.filter((r) => r.status === "confirmed" || r.status === "doubt")
          : res.rows;
      const items = filteredRows
        .map((row) => {
          const d = detailById.get(row.id);
          return d ? { row, detail: d } : null;
        })
        .filter((x): x is { row: AnnotationRow; detail: AnnotationDetail } => Boolean(x));
      if (!items.length) return null;
      const content = formatLlmReadableText(items, {
        category: categoryName,
        layer: (l) => layers[l],
        status: (s) => states[s],
      });
      return { content, count: items.length };
    }

    const targets = llmTargetRows.value;
    if (!targets.length) return null;
    const missing = targets.map((r) => r.id).filter((id) => !detailsMap.value.has(id));
    if (missing.length) {
      const fetched = await call<AnnotationDetail[]>("details", { ids: missing });
      if (disposed) return null;
      const next = new Map(detailsMap.value);
      for (const item of fetched) next.set(item.id, item);
      detailsMap.value = next;
    }
    const items = targets
      .map((row) => {
        const d = getDetailById(row.id);
        return d ? { row, detail: d } : null;
      })
      .filter((x): x is { row: AnnotationRow; detail: AnnotationDetail } => Boolean(x));
    if (!items.length) return null;
    const content = formatLlmReadableText(items, {
      category: categoryName,
      layer: (l) => layers[l],
      status: (s) => states[s],
    });
    return { content, count: items.length };
  }

  async function copyLlmExport() {
    if (opening.value || exporting.value) return;
    exporting.value = true;
    error.value = "";
    try {
      const built = await buildLlmExportText();
      if (!built) return;
      await navigator.clipboard.writeText(built.content);
      llmDialog.value?.close();
      message.value = `已复制 ${built.count} 条简版样本`;
    } catch (e) {
      error.value = String(e);
    } finally {
      exporting.value = false;
    }
  }

  async function saveLlmExport() {
    if (opening.value || exporting.value) return;
    exporting.value = true;
    error.value = "";
    try {
      const built = await buildLlmExportText();
      if (!built) return;
      const suffix =
        llmScope.value === "current"
          ? "current"
          : llmStatus.value === "all"
            ? "all"
            : llmStatus.value;
      const saved = await call<boolean>("export_text", {
        content: built.content,
        default_name: `readux-annotations-${suffix}.txt`,
        ext: "txt",
      });
      if (saved) {
        llmDialog.value?.close();
        message.value = `已保存 ${built.count} 条简版样本`;
      }
    } catch (e) {
      error.value = String(e);
    } finally {
      exporting.value = false;
    }
  }

  const segments = computed(() => {
    const d = detail.value;
    return d ? buildSentenceSegments(d, choice.value) : [];
  });

  // 缓存当前页所有行的静态句段切分；仅在鼠标悬停单行选项时即时重算该行，避免全表重切分。
  const rowSegmentsMap = computed(() => {
    const map = new Map<number, ReturnType<typeof buildSentenceSegments>>();
    const details = detailsMap.value;
    for (const r of visible.value) {
      const d = details.get(r.id);
      if (d) map.set(r.id, buildSentenceSegments(d, rowChoice(r.id)));
    }
    return map;
  });

  function rowSegments(d: AnnotationDetail) {
    if (hoveredOption.value?.id === d.id) {
      return buildSentenceSegments(d, hoveredOption.value.optionId || rowChoice(d.id));
    }
    return rowSegmentsMap.value.get(d.id) ?? buildSentenceSegments(d, rowChoice(d.id));
  }


  async function loadOnnxRuntime() {
    try {
      const info = await invoke<OnnxRuntimeInfo>("annotation_request", {
        book: "",
        request: { action: "model_runtime_get" },
      });
      if (!disposed) onnxRuntime.value = info;
    } catch {
      // 忽略运行时状态探测失败
    }
  }

  async function pickOnnxRuntime() {
    error.value = "";
    try {
      const info = await invoke<OnnxRuntimeInfo>("annotation_request", {
        book: "",
        request: { action: "model_runtime_set", clear: false },
      });
      if (!disposed) {
        onnxRuntime.value = info;
        if (info.saved_path) message.value = `已保存 ONNX 运行时路径：${info.saved_path}`;
      }
    } catch (e) {
      error.value = String(e);
    }
  }

  async function clearOnnxRuntime() {
    error.value = "";
    try {
      const info = await invoke<OnnxRuntimeInfo>("annotation_request", {
        book: "",
        request: { action: "model_runtime_set", clear: true },
      });
      if (!disposed) {
        onnxRuntime.value = info;
        message.value = "已清除手动指定的 ONNX 运行时路径";
      }
    } catch (e) {
      error.value = String(e);
    }
  }

  async function loadOnnxModels() {
    try {
      const list = await invoke<OnnxModelInfo[]>("annotation_request", {
        book: "",
        request: { action: "model_list" },
      });
      if (disposed) return;
      onnxModels.value = list;
      if (activeModelSha.value && !list.some((m) => m.model_sha256 === activeModelSha.value)) {
        activeModelSha.value = list[0]?.model_sha256 || "";
      } else if (!activeModelSha.value && list.length) {
        activeModelSha.value = list[0].model_sha256;
      }
      if (compareModelSha.value && !list.some((m) => m.model_sha256 === compareModelSha.value)) {
        compareModelSha.value = "";
      }
      if (activeModelSha.value && rows.value.length) {
        void fetchOnnxPredsForRows(rows.value);
      }
    } catch {
      // 忽略初始模型列表读取失败
    }
  }

  async function importOnnxModel() {
    if (!guardWritable()) return;
    error.value = "";
    try {
      const created = await invoke<OnnxModelInfo | null>("annotation_request", {
        book: "",
        request: { action: "model_import" },
      });
      if (!created || disposed) return;
      await loadOnnxModels();
      activeModelSha.value = created.model_sha256;
      message.value = `已导入本地模型：${created.name}（${created.resolver_id}）`;
    } catch (e) {
      error.value = String(e);
    }
  }

  async function deleteOnnxModel(sha256: string) {
    if (!guardWritable()) return;
    error.value = "";
    try {
      await invoke("annotation_request", {
        book: "",
        request: { action: "model_delete", sha256 },
      });
      if (activeModelSha.value === sha256) activeModelSha.value = "";
      if (compareModelSha.value === sha256) compareModelSha.value = "";
      onnxPreds.value = {};
      onnxSummary.value = null;
      await loadOnnxModels();
      message.value = "已移除该模型及其推理缓存";
    } catch (e) {
      error.value = String(e);
    }
  }

  async function renameOnnxModel(sha256: string, name: string) {
    if (!guardWritable()) return false;
    const trimmed = name.trim();
    if (!trimmed) return false;
    error.value = "";
    try {
      await invoke("annotation_request", {
        book: "",
        request: { action: "model_rename", sha256, name: trimmed },
      });
      await loadOnnxModels();
      message.value = `已将模型重命名为「${trimmed}」`;
      return true;
    } catch (e) {
      error.value = String(e);
      return false;
    }
  }

  async function scanOnnxModel(opts: {
    scope?: "confirmed" | "all";
    bookOnly?: boolean;
    category?: string;
    force?: boolean;
  } = {}) {
    if (!activeModelSha.value || backgroundTask.value) return;
    if (!guardWritable()) return;
    error.value = "";
    backgroundTask.value = {
      kind: "scan",
      doneUnits: 0,
      totalUnits: 0,
      decisions: 0,
      cancelling: false,
    };
    try {
      const res = await invoke<{
        scanned_sentences: number;
        total_sentences: number;
        scored: number;
        cancelled: boolean;
      }>("annotation_request", {
        book: opts.bookOnly ? book.value : "",
        request: {
          action: "model_scan",
          sha256: activeModelSha.value,
          scope: opts.scope ?? "confirmed",
          category: opts.category ?? "",
          book_only: Boolean(opts.bookOnly),
          force: Boolean(opts.force),
        },
      });
      if (disposed) return;
      message.value = res.cancelled
        ? `已停止扫描：完成 ${res.scanned_sentences}/${res.total_sentences} 句（${res.scored} 条）`
        : res.total_sentences === 0
          ? "当前范围内样本均已推理，无需重复扫描"
          : `ONNX 扫描完成：${res.scanned_sentences} 句，共写入 ${res.scored} 条预测`;
      await loadOnnxModels();
      await fetchOnnxPredsForRows(rows.value);
      if (onnxSummary.value) {
        void loadOnnxSummary();
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      if (!disposed) backgroundTask.value = null;
    }
  }

  async function loadOnnxSummary(split?: string) {
    if (!activeModelSha.value) {
      onnxSummary.value = null;
      return;
    }
    if (split !== undefined) onnxSummarySplit.value = split;
    loadingOnnxSummary.value = true;
    try {
      const res = await invoke<OnnxModelSummary>("annotation_request", {
        book: "",
        request: {
          action: "model_summary",
          sha256: activeModelSha.value,
          compare_sha256: compareModelSha.value || null,
          split: onnxSummarySplit.value,
          threshold: modelThreshold.value,
        },
      });
      if (!disposed) onnxSummary.value = res;
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      if (!disposed) loadingOnnxSummary.value = false;
    }
  }

  async function fetchOnnxPredsForRows(rowList: AnnotationRow[]) {
    if (!activeModelSha.value || !rowList.length) {
      onnxPreds.value = {};
      return;
    }
    const seq = ++onnxPredSeq;
    const ids = rowList.map((r) => r.id);
    try {
      const res = await invoke<Record<string, OnnxSamplePred>>("annotation_request", {
        book: "",
        request: {
          action: "model_predictions",
          sha256: activeModelSha.value,
          compare_sha256: compareModelSha.value || null,
          ids,
        },
      });
      if (!disposed && seq === onnxPredSeq) {
        onnxPreds.value = res;
      }
    } catch {
      // 忽略静默拉取失败
    }
  }

  async function auditOnnxSample(
    sampleId: number,
    verdict: AuditVerdict,
    newChoice?: string | null,
    auditNote = "",
  ) {
    if (!activeModelSha.value || auditingIds.value.has(sampleId)) return;
    if (!guardWritable()) return;
    const nextAuditing = new Set(auditingIds.value);
    nextAuditing.add(sampleId);
    auditingIds.value = nextAuditing;
    error.value = "";
    try {
      const res = await call<{
        sample: AnnotationDetail;
        audit: OnnxSamplePred["audit"];
      }>("model_audit", {
        sha256: activeModelSha.value,
        sample_id: sampleId,
        verdict,
        choice: newChoice ?? null,
        note: auditNote,
      });
      if (disposed) return;
      // 同步本地样本详情与行状态
      const updated = res.sample;
      if (updated) {
        const nextDetails = new Map(detailsMap.value);
        nextDetails.set(updated.id, updated);
        detailsMap.value = nextDetails;
        if (currentId.value === updated.id) show(updated);
        rows.value = rows.value.map((r) =>
          r.id === updated.id
            ? {
                ...r,
                status: updated.status,
                provenance: updated.provenance ?? r.provenance,
                stale: updated.stale,
              }
            : r,
        );
      }
      // 刷新该条预测的核查状态与一致性
      const prevPred = onnxPreds.value[String(sampleId)];
      if (prevPred) {
        const nextPreds = { ...onnxPreds.value };
        nextPreds[String(sampleId)] = {
          ...prevPred,
          disagree_label:
            verdict === "label_error" && res.audit?.label_after
              ? prevPred.pred_option !== res.audit.label_after
              : prevPred.disagree_label,
          audit: res.audit,
        };
        onnxPreds.value = nextPreds;
      }
      const verdictText: Record<AuditVerdict, string> = {
        model_error: "已记为「模型错」",
        label_error: "已修正标注并记为「标错已修」",
        ambiguous: "已记为「语境模糊」",
        rule_issue: "已记为「规则/准则问题」",
      };
      message.value = verdictText[verdict];
      void loadOnnxModels();
      if (autoConfirm.value) {
        const idxInPage = visible.value.findIndex((r) => r.id === sampleId);
        const curPos = idxInPage >= 0 ? page.value * pageSize + idxInPage : position.value;
        if (curPos + 1 < filteredTotal.value) {
          go(curPos + 1);
        }
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      const doneSet = new Set(auditingIds.value);
      doneSet.delete(sampleId);
      auditingIds.value = doneSet;
    }
  }

  watch([activeModelSha, compareModelSha, modelFilter, modelThreshold], () => {
    if (!queueMode.value && book.value) {
      void fetchPage(0, 0);
    } else if (rows.value.length) {
      void fetchOnnxPredsForRows(rows.value);
    }
  });

  function onKey(e: KeyboardEvent) {
    if (
      e.isComposing ||
      e.altKey ||
      opening.value ||
      syncing.value ||
      dialog.value?.open ||
      llmDialog.value?.open ||
      Boolean(document.querySelector("dialog[open], .side-drawer.open, .more-menu-panel"))
    ) {
      return;
    }
    if ((e.target as HTMLElement)?.closest("input,textarea,select")) return;

    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
      e.preventDefault();
      void undoLast();
      return;
    }
    if (e.ctrlKey || e.metaKey) return;

    if (e.key === "ArrowDown" || e.key === "j" || e.key === "J") {
      e.preventDefault();
      go(position.value + 1);
    } else if (e.key === "ArrowUp" || e.key === "k" || e.key === "K") {
      e.preventDefault();
      go(position.value - 1);
    } else if (viewMode.value === "audit" && currentId.value && !e.repeat && /^[mlarMLAR]$/.test(e.key)) {
      const id = currentId.value;
      const pred = onnxPreds.value[String(id)];
      if (!pred) return;
      const k = e.key.toLowerCase();
      const curNote = noteFor(getDetailById(id));
      e.preventDefault();
      if (k === "m") {
        void auditOnnxSample(id, "model_error", null, curNote);
      } else if (k === "l" && pred.disagree_label) {
        void auditOnnxSample(id, "label_error", pred.pred_option, curNote);
      } else if (k === "a") {
        void auditOnnxSample(id, "ambiguous", null, curNote);
      } else if (k === "r") {
        void auditOnnxSample(id, "rule_issue", null, curNote);
      }
    } else if (/^[1-9]$/.test(e.key) || (e.shiftKey && /^Digit[1-9]$/.test(e.code))) {
      const idx = /^[1-9]$/.test(e.key) ? Number(e.key) - 1 : Number(e.code.slice(5)) - 1;
      const activeDetail = getDetailById(currentId.value);
      const item = activeDetail?.point.options[idx];
      if (!item) return;
      if (e.shiftKey) e.preventDefault();
      if (viewMode.value === "audit" && activeModelSha.value && onnxPreds.value[String(activeDetail.id)]) {
        void auditOnnxSample(activeDetail.id, "label_error", item.option_id, noteFor(activeDetail));
      } else if (viewMode.value === "questionnaire") {
        pickRowOption(activeDetail.id, item.option_id, e.shiftKey);
      } else {
        pickDetailOption(item.option_id, e.shiftKey);
      }
    } else if ((e.key === "d" || e.key === "D") && !e.repeat && currentId.value && viewMode.value !== "audit") {
      e.preventDefault();
      toggleDistributionMode(currentId.value);
    } else if ((e.key === "q" || e.key === "Q") && !e.repeat && currentId.value && viewMode.value !== "audit") {
      e.preventDefault();
      void save("doubt", currentId.value);
    } else if ((e.key === "s" || e.key === "S") && !e.repeat && viewMode.value !== "audit") {
      e.preventDefault();
      void save("skipped", currentId.value);
    } else if ((e.key === "v" || e.key === "V") && (viewMode.value === "questionnaire" || viewMode.value === "audit") && currentId.value) {
      e.preventDefault();
      toggleExpand(currentId.value);
    } else if (e.key === "Enter" && !e.repeat && !(e.target as HTMLElement)?.closest("button")) {
      e.preventDefault();
      void save("confirmed", currentId.value);
    }
  }

  onMounted(async () => {
    window.addEventListener("keydown", onKey);
    try {
      unlistenProgress = await listen<AnnotationProgressPayload>("annotation:progress", (event) => {
        if (disposed || !backgroundTask.value) return;
        if (event.payload.kind !== "scan" && event.payload.book !== book.value) return;
        const p = event.payload;
        if (p.kind !== backgroundTask.value.kind) return;
        backgroundTask.value = {
          ...backgroundTask.value,
          doneUnits: p.done_units,
          totalUnits: p.total_units || backgroundTask.value.totalUnits,
          decisions: p.decisions,
        };
        if (p.kind === "extract" && rows.value.length === 0 && p.decisions > 0) {
          void fetchPage(0, 0);
        }
      });
    } catch {
      // 非 Tauri 运行环境下忽略事件订阅
    }
    void loadOnnxModels();
    void openBook();
  });
  onBeforeUnmount(() => {
    disposed = true;
    if (queryTimer) {
      clearTimeout(queryTimer);
      queryTimer = null;
    }
    if (browseTimer) {
      clearTimeout(browseTimer);
      browseTimer = null;
    }
    flushAllNotes();
    window.removeEventListener("keydown", onKey);
    unlistenProgress?.();
    unlistenProgress = null;
    if (book.value) void call("close");
  });

  return {
    browsing, showDataset, datasetPage,
    queueMode, queueTitle, runQueue, busy, registry, synthesis, overview, updateOverview, call, sync, refreshUnit, refreshTargeted, refreshStaleUnits, reanchorBook, bookVersionStatus, envInfo, writeProtection, isReadOnlyProtected, readOnlyReason, backgroundTask, cancelBackgroundTask, keepUnmatched, staleUnitCount, archiveSample, exportSets, setSampleSplit, evaluation,
    book, viewMode, sortMode, autoConfirm, showTableGloss, chapters, total, done, rows,
    opening, extracting, syncing, suggesting, exporting, savingIds, stoppingSuggest, loadingDetails,
    statusText, message, error, status, layer, category, chapter, query, key,
    dialog, llmDialog, llmTargetStatus, llmScope, llmStatus, llmStatusCounts, llmTargetRows, llmTargetCount, batch, limit, tasks, taskCount, pending, pendingCount, doubtInScope, doubtCount, hasAnySamples, bookTotalSamples, current, currentId, currentChapter, detail, detailsMap,
    position, page, pageSize, visible, columnSummary, scope, scopeTotal, filtered, filteredTotal, counts, categories, categoryCounts,
    note, noteFor, choice, segments, expandedIds, hoveredOption, undoStack,
    openBook, extract, save, pickDetailOption, pickRowOption, rowChoice, rowSegments,
    isDistributionOpen, rowPercents, toggleDistributionMode, closeDistribution,
    applyPresetToRow, applyEqualToRow, adjustRowOptionPercent, nudgeRowOptionPercent,
    setSortMode, reshuffle, undoLast, toggleExpand, saveExpandedNote, ask, suggest, openLlmDialog, copyLlmExport, saveLlmExport, go,
    onnxModels, onnxRuntime, activeModelSha, compareModelSha, modelFilter, modelThreshold, onnxPreds, onnxSummary, onnxSummarySplit, loadingOnnxSummary, auditingIds,
    loadOnnxModels, loadOnnxRuntime, pickOnnxRuntime, clearOnnxRuntime, importOnnxModel, deleteOnnxModel, renameOnnxModel, scanOnnxModel, loadOnnxSummary, fetchOnnxPredsForRows, auditOnnxSample,
  };
}
