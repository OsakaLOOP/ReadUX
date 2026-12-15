import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ReaderChapter } from "../../reader/document";
import type { LibraryBookSummary } from "../../reader/library";
import { getConstructionEntry } from "../../reader/construction/config";
import {
  adjustOptionPercent,
  analyzeOptionColumns,
  applyEqualSplit,
  applyRatioPreset,
  buildSentenceSegments,
  countLlmExportStatuses,
  dominantOptionId,
  filterLlmExportRows,
  formatLlmReadableText,
  nextRandomSeed,
  percentsToScores,
  resolveNextFocusId,
  scoresToPercents,
  sortAnnotationRows,
  toggleDistributionOption,
  type AnnotationDetail,
  type Group,
  type LlmExportScope,
  type LlmExportStatus,
  type Overview,
  type AnnotationRow,
  type Layer,
  type SortMode,
  type Status,
  type ViewMode,
} from "./model";

export const layers = { relation: "句法关系", construction: "固定构式", group: "连续活用", voice: "语态", attachment: "依存挂靠" };
export const splitNames: Record<string, string> = {
  train: "训练集",
  calibration: "校准集",
  blind_test: "盲测集",
  mixed: "书内切分",
};
export const states: Record<Status, string> = {
  pending: "待标注",
  review: "待审校",
  doubt: "存疑",
  confirmed: "已确认",
  skipped: "已跳过",
};
const patterns: Record<string, string> = { adnominal_no: "连体修饰", cross_clause: "跨分句论元", coordination: "并列中顿", quote: "引号内外", passive_potential: "れる・られる" };
export function categoryName(id: string) {
  return patterns[id] || getConstructionEntry(id)?.canonical_form || id;
}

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
  const viewMode = ref<ViewMode>(readPref("readux.annotation.viewMode") === "questionnaire" ? "questionnaire" : "detail");
  const sortMode = ref<SortMode>(readPref("readux.annotation.sortMode") === "random" ? "random" : "normal");
  const randomSeed = ref(nextRandomSeed());
  const autoConfirm = ref(readPref("readux.annotation.autoConfirm") !== "false");
  const showTableGloss = ref(readPref("readux.annotation.tableGloss") === "true");

  const rows = shallowRef<AnnotationRow[]>([]);
  const chapters = shallowRef<ReaderChapter[]>([]);
  const total = ref(0);
  const done = ref(new Set<number>());

  const opening = ref(false);
  const extracting = ref(false);
  const suggesting = ref(false);
  const exporting = ref(false);
  const savingIds = shallowRef(new Set<number>());
  const stoppingExtract = ref(false);
  const stoppingSuggest = ref(false);
  const loadingDetails = ref(false);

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
  const draftPercents = shallowRef<Map<number, Record<string, number>>>(new Map());
  const distributionOpenIds = shallowRef<Set<number>>(new Set());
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

  let disposed = false;
  let requestId = 0;
  let overviewSeq = 0;
  let inFlightDetailIds = new Set<number>();

  function call<T>(action: string, payload: Record<string, unknown> = {}) {
    const cross = queueMode.value && ["details", "detail", "review", "suggest"].includes(action);
    return invoke<T>("annotation_request", { book: cross ? "" : book.value, request: { action, ...payload } });
  }

  watch(viewMode, (v) => writePref("readux.annotation.viewMode", v));
  watch(sortMode, (v) => writePref("readux.annotation.sortMode", v));
  watch(autoConfirm, (v) => writePref("readux.annotation.autoConfirm", String(v)));
  watch(showTableGloss, (v) => writePref("readux.annotation.tableGloss", String(v)));

  const byLayer = computed(() => rows.value.filter((r) => !layer.value || r.layer === layer.value));
  const categoryCounts = computed(() => {
    const map = new Map<string, number>();
    for (const r of byLayer.value) {
      if (!status.value || r.status === status.value) {
        map.set(r.category, (map.get(r.category) ?? 0) + 1);
      }
    }
    return map;
  });
  const categories = computed(() =>
    [...new Set(byLayer.value.map((r) => r.category))].sort((a, b) => categoryName(a).localeCompare(categoryName(b), "ja")),
  );
  const scope = computed(() => {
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
    const values = { pending: 0, review: 0, doubt: 0, confirmed: 0, skipped: 0 };
    for (const row of scope.value) values[row.status]++;
    return values;
  });
  const filtered = computed(() => scope.value.filter((r) => !status.value || r.status === status.value));
  const pending = computed(() => scope.value.filter((r) => r.status === "pending"));
  const doubtInScope = computed(() => scope.value.filter((r) => r.status === "doubt"));
  const position = computed(() => filtered.value.findIndex((r) => r.id === currentId.value));
  const current = computed(() => filtered.value[position.value]);
  const currentChapter = computed(() => {
    if (queueMode.value) return books.find(b => b.id === current.value?.book_id)?.title;
    const offset = current.value?.offset ?? 0;
    const list = chapters.value.filter((c) => c.charOffset <= offset);
    return list[list.length - 1]?.title;
  });
  const queueMode = ref("");
  const syncing = ref(false);
  const noteDrafts = new Map<number, string>();
  const queueTitle = ref("");
  const overview = shallowRef<Overview>({ books: [], groups: [] });
  const busy = computed(() => syncing.value || opening.value || extracting.value || suggesting.value || exporting.value || !!savingIds.value.size);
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

  async function updateOverview() {
    const seq = ++overviewSeq;
    const next = await call<Overview>("overview");
    if (!disposed && seq === overviewSeq) overview.value = next;
  }

  function setRows(list: AnnotationRow[], focus = 0) {
    requestId++;
    inFlightDetailIds = new Set();
    if (!focus) {
      draftChoices.value = new Map();
      draftPercents.value = new Map();
      distributionOpenIds.value = new Set();
      expandedIds.value = new Set();
    } else {
      const old = detailsMap.value.get(focus);
      if (old && note.value !== old.note) noteDrafts.set(focus, note.value);
    }
    detailsMap.value = new Map();
    detail.value = undefined;
    undoStack.value = [];
    rows.value = list;
    currentId.value = list.some(r => r.id === focus) ? focus : list[0]?.id || 0;
    void ensureVisibleDetails();
  }

  async function runQueue(group: Group, mode: string, amount: number, plan?: Map<Group, number>) {
    if (busy.value) return;
    error.value = "";
    opening.value = true;
    try {
      const { category: entry, genre, split } = group;
      const batches: AnnotationRow[][] = [];
      for (const [g, n] of plan ?? new Map([[group, amount]])) {
        batches.push(await call<AnnotationRow[]>("queue", {
          category: g.category, genre: g.genre, split: g.split, mode, amount: n,
        }));
      }
      const list: AnnotationRow[] = [];
      for (let i = 0; batches.some(b => i < b.length); i++) {
        for (const b of batches) if (i < b.length) list.push(b[i]);
      }
      if (mode === "pilot") await updateOverview();
      opening.value = false;
      if (!list.length) {
        message.value = "该分组暂无待处理样本";
        return;
      }
      queueMode.value = mode;
      queueTitle.value = [categoryName(entry), plan ? "跨体裁" : genre, splitNames[split] ?? split].join(" · ");
      category.value = chapter.value = query.value = status.value = layer.value = "";
      message.value = `已加载 ${list.length} 条样本`;
      setRows(list);
      if (mode === "synthesis") {
        limit.value = list.length;
        ask(true);
      }
      return true;
    } catch (e) {
      error.value = String(e);
    } finally {
      opening.value = false;
    }
  }

  async function reloadRows(focus: number, synced: boolean) {
    const ids = queueMode.value ? rows.value.map(row => row.id) : null;
    const list = await call<AnnotationRow[]>("reload", { ids, synced });
    setRows(list, focus);
    await updateOverview();
  }

  const staleUnits = computed(() => {
    const map = new Map<string, Set<number>>();
    for (const r of rows.value) {
      if (r.stale === 2 || r.stale === 3) {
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
  const staleUnitCount = computed(() => {
    let n = 0;
    for (const set of staleUnits.value.values()) n += set.size;
    return n;
  });

  async function refreshUnit() {
    const row = current.value;
    if (!row || busy.value) return;
    syncing.value = true;
    error.value = "";
    try {
      if (row.book_id === book.value) {
        await call("extract", { index: row.unit });
      } else {
        await invoke("annotation_request", { book: row.book_id, request: {
          action: "refresh_unit", index: row.unit,
        } });
      }
      await reloadRows(row.id, false);
      message.value = "已重新分析当前文本段";
    } catch (e) {
      error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function refreshStaleUnits() {
    if (busy.value || !staleUnitCount.value) return;
    const focus = currentId.value;
    syncing.value = true;
    error.value = "";
    message.value = `正在批量刷新 ${staleUnitCount.value} 个过期文本段…`;
    try {
      const res = await invoke<{ refreshed_units: number; books: number }>("annotation_request", {
        book: book.value,
        request: { action: "refresh_stale", book_only: !queueMode.value },
      });
      if (!disposed) {
        await reloadRows(focus, false);
        message.value = `已批量刷新 ${res.refreshed_units} 个文本段`;
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function clearStale() {
    if (busy.value) return;
    const focus = currentId.value;
    syncing.value = true;
    error.value = "";
    try {
      const res = await invoke<{ cleared: number }>("annotation_request", {
        book: book.value,
        request: { action: "clear_stale", book_only: !queueMode.value },
      });
      if (!disposed) {
        await reloadRows(focus, false);
        message.value = res.cleared > 0 ? `已清零 ${res.cleared} 条过期标记` : "暂无可清零的过期标记";
      }
    } catch (e) {
      if (!disposed) error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function archiveSample(id: number) {
    if (busy.value) return;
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
      message.value = "已归档该不再命中的样本";
    } catch (e) {
      error.value = String(e);
    } finally {
      const rest = new Set(savingIds.value);
      rest.delete(id);
      savingIds.value = rest;
    }
  }

  async function sync(category?: string, tier?: string) {
    if (busy.value) return;
    const focus = currentId.value;
    syncing.value = true;
    error.value = "";
    try {
      const count = await call<number>("sync", { category, tier });
      await reloadRows(focus, true);
      message.value = `已同步规则，更新 ${count} 条样本`;
    } catch (e) {
      error.value = String(e);
    } finally {
      syncing.value = false;
    }
  }

  async function exportSets(include_synth: boolean, include_manual: boolean, include_manual_eval = false) {
    exporting.value = true;
    try {
      const result = await call<{
        train: number;
        calibration: number;
        blind_test: number;
        overlap_dropped?: { calibration: number; train: number };
        blind_test_scopes?: { in_book: number; same_author: number; cross_author: number };
      } | null>("export_sets", { include_synth, include_manual, include_manual_eval });
      if (result) {
        const dropped = (result.overlap_dropped?.calibration ?? 0) + (result.overlap_dropped?.train ?? 0);
        const btIn = result.blind_test_scopes?.in_book ?? 0;
        const btCross = (result.blind_test_scopes?.same_author ?? 0) + (result.blind_test_scopes?.cross_author ?? 0);
        const scopeSuffix = result.blind_test ? `（盲测含书中 ${btIn} / 跨书 ${btCross}）` : "";
        const dropSuffix = dropped ? `，自动剔除跨集重复句 ${dropped} 条` : "，跨集句子零重叠";
        message.value = `已导出数据集：训练集 ${result.train} 条 · 校准集 ${result.calibration} 条 · 盲测集 ${result.blind_test} 条${scopeSuffix}${dropSuffix}`;
      }
    } catch (e) {
      error.value = String(e);
    } finally {
      exporting.value = false;
    }
  }

  async function setSampleSplit(id: number, targetSplit: string | null) {
    if (busy.value) return;
    error.value = "";
    try {
      const updated = await call<AnnotationDetail>("set_sample_split", { id, split: targetSplit || null });
      replace(updated);
      await reloadRows(id, true);
      message.value = targetSplit ? `已将同句样本归入${splitNames[targetSplit] ?? targetSplit}` : "已恢复继承书籍默认分组";
    } catch (e) {
      error.value = String(e);
    }
  }

  const pageSize = 40;
  const page = computed(() => Math.max(0, Math.floor(Math.max(0, position.value) / pageSize)));
  const visible = computed(() => filtered.value.slice(page.value * pageSize, (page.value + 1) * pageSize));

  const visibleDetails = computed(() => visible.value.map((r) => detailsMap.value.get(r.id)));
  const columnSummary = computed(() => analyzeOptionColumns(visibleDetails.value));

  const statusText = computed(() => {
    if (syncing.value) return "正在同步规则…";
    if (opening.value) return "正在加载…";
    if (suggesting.value) return message.value || "正在生成模型建议…";
    if (savingIds.value.size > 0) return "正在保存…";
    if (exporting.value) return "正在导出…";
    if (extracting.value) return `正在提取文本段 ${done.value.size}/${total.value}`;
    return message.value;
  });

  function go(index: number) {
    const clamped = Math.max(0, Math.min(index, filtered.value.length - 1));
    const row = filtered.value[clamped];
    if (row) currentId.value = row.id;
  }

  function show(d: AnnotationDetail) {
    detail.value = d;
    choice.value = draftChoices.value.get(d.id) || d.selected_option_id || d.suggestion || "";
    note.value = noteDrafts.get(d.id) ?? d.note;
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
    category.value = "";
  });

  watch(filtered, (list) => {
    if (!list.some((r) => r.id === currentId.value)) {
      currentId.value = list[0]?.id || 0;
    }
  });

  watch(currentId, async (id) => {
    if (detail.value && detail.value.note !== note.value) noteDrafts.set(detail.value.id, note.value);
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
    void ensureVisibleDetails();
  });

  async function openBook() {
    if (!book.value || opening.value || extracting.value || suggesting.value) return;
    opening.value = true;
    error.value = message.value = "";
    const targetBook = book.value;
    let openedOk = false;
    try {
      writePref("readux.annotation.book", targetBook);
      queueMode.value = "";
      inFlightDetailIds = new Set();
      loadingDetails.value = false;
      rows.value = [];
      chapters.value = [];
      done.value = new Set();
      detailsMap.value = new Map();
      draftChoices.value = new Map();
      draftPercents.value = new Map();
      distributionOpenIds.value = new Set();
      expandedIds.value = new Set();
      undoStack.value = [];
      total.value = currentId.value = 0;
      detail.value = undefined;
      category.value = chapter.value = query.value = status.value = layer.value = "";
      const result = await call<{
        total: number;
        rows: AnnotationRow[];
        done: number[];
        chapters?: ReaderChapter[];
        migrated?: number;
      }>("open");
      if (disposed || book.value !== targetBook) return;
      chapters.value = result.chapters ?? [];
      total.value = result.total;
      rows.value = result.rows;
      done.value = new Set(result.done);
      if (!result.total) message.value = "该书暂无可分析正文";
      else if (result.migrated) message.value = `已从旧版迁移 ${result.migrated} 条历史标注`;
      openedOk = true;
    } catch (e) {
      error.value = String(e);
    } finally {
      opening.value = false;
    }
    if (openedOk && !disposed && book.value === targetBook) {
      void ensureVisibleDetails();
      void updateOverview().catch((e) => {
        if (!disposed && !error.value) error.value = String(e);
      });
    }
  }

  async function extract(max = Infinity) {
    if (busy.value) return;
    extracting.value = true;
    stoppingExtract.value = false;
    error.value = message.value = "";
    const activeBook = book.value;
    try {
      let syntax = true;
      const indices = Array.from({ length: total.value }, (_, i) => i).filter(i => !done.value.has(i));
      for (let i = indices.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [indices[i], indices[j]] = [indices[j], indices[i]];
      }
      for (const index of indices.slice(0, max)) {
        if (stoppingExtract.value || disposed) break;
        if (book.value !== activeBook) break;
        const part = await call<{ rows: AnnotationRow[]; syntax: boolean }>("extract", { index });
        if (disposed || book.value !== activeBook) return;
        syntax &&= part.syntax;
        rows.value = rows.value.concat(part.rows);
        const nextDone = new Set(done.value);
        nextDone.add(index);
        done.value = nextDone;
      }
      if (!disposed) await reloadRows(currentId.value, false);
      message.value = stoppingExtract.value
        ? "已暂停提取"
        : syntax
          ? "文本段提取完成"
          : "部分段落缺少句法依存结果，挂靠样本可能不完整";
    } catch (e) {
      error.value = String(e);
    } finally {
      extracting.value = false;
      stoppingExtract.value = false;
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
          if (row.stale) next.stale += delta;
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
    noteDrafts.delete(d.id);
    rows.value = rows.value.map((r) =>
      r.id === d.id ? { ...r, status: d.status, origin: d.origin, provenance: d.provenance,
        split: d.split ?? r.split, stale: d.stale, has_scores: Boolean(d.confidence_scores) } : r,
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
    return d?.selected_option_id || d?.suggestion || "";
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

  function isDistributionOpen(id: number): boolean {
    return distributionOpenIds.value.has(id);
  }

  function rowPercents(id: number): Record<string, number> {
    const draft = draftPercents.value.get(id);
    if (draft) return draft;
    const d = getDetailById(id);
    if (!d?.confidence_scores) return {};
    return scoresToPercents(
      d.confidence_scores,
      d.point.options.map((o) => o.option_id),
    );
  }

  function setRowPercents(id: number, percents: Record<string, number>) {
    const d = getDetailById(id);
    const nextMap = new Map(draftPercents.value);
    nextMap.set(id, percents);
    draftPercents.value = nextMap;
    if (d) {
      const primary = dominantOptionId(
        percents,
        d.point.options.map((o) => o.option_id),
        rowChoice(id),
      );
      if (primary) setDraftChoice(id, primary);
    }
  }

  function openDistribution(id: number, seedPercents?: Record<string, number>) {
    const d = getDetailById(id);
    if (!d) return;
    const optionIds = d.point.options.map((o) => o.option_id);
    const initial =
      seedPercents ||
      draftPercents.value.get(id) ||
      (d.confidence_scores ? scoresToPercents(d.confidence_scores, optionIds) : undefined);

    if (initial && Object.keys(initial).length > 0) {
      setRowPercents(id, initial);
    } else {
      const hint =
        rowChoice(id) ||
        d.suggestion ||
        d.point.options.find((o) => o.is_fallback)?.option_id ||
        optionIds[0];
      setRowPercents(id, hint ? { [hint]: 100 } : {});
    }
    const nextOpen = new Set(distributionOpenIds.value);
    nextOpen.add(id);
    distributionOpenIds.value = nextOpen;
  }

  function closeDistribution(id: number) {
    if (distributionOpenIds.value.has(id)) {
      const nextOpen = new Set(distributionOpenIds.value);
      nextOpen.delete(id);
      distributionOpenIds.value = nextOpen;
    }
    if (draftPercents.value.has(id)) {
      const nextMap = new Map(draftPercents.value);
      nextMap.delete(id);
      draftPercents.value = nextMap;
    }
  }

  function toggleDistributionMode(id: number) {
    currentId.value = id;
    if (isDistributionOpen(id)) {
      closeDistribution(id);
    } else {
      openDistribution(id);
    }
  }

  function applyPresetToRow(id: number, primaryRatio: number) {
    const d = getDetailById(id);
    if (!d) return;
    currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const primaryHint =
      rowChoice(id) ||
      d.suggestion ||
      d.point.options.find((o) => o.is_fallback)?.option_id ||
      optionIds[0];
    const secondaryHint =
      (d.suggestion && d.suggestion !== primaryHint ? d.suggestion : undefined) ||
      optionIds.find((oid) => oid !== primaryHint);
    const currentMap = isDistributionOpen(id) ? rowPercents(id) : scoresToPercents(d.confidence_scores, optionIds);
    const next = applyRatioPreset(currentMap, optionIds, primaryRatio, primaryHint, secondaryHint);
    openDistribution(id, next);
  }

  function applyEqualToRow(id: number) {
    const d = getDetailById(id);
    if (!d) return;
    currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id) ? rowPercents(id) : scoresToPercents(d.confidence_scores, optionIds);
    openDistribution(id, applyEqualSplit(currentMap, optionIds));
  }

  function shiftPickOption(id: number, optionId: string) {
    const d = getDetailById(id);
    if (!d) return;
    currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id)
      ? rowPercents(id)
      : d.confidence_scores
        ? scoresToPercents(d.confidence_scores, optionIds)
        : undefined;
    const primaryHint =
      rowChoice(id) ||
      d.suggestion ||
      d.point.options.find((o) => o.is_fallback)?.option_id;
    const next = toggleDistributionOption(currentMap, optionIds, optionId, primaryHint);
    openDistribution(id, next);
  }

  function adjustRowOptionPercent(id: number, optionId: string, nextValue: number) {
    const d = getDetailById(id);
    if (!d) return;
    currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id)
      ? rowPercents(id)
      : d.confidence_scores
        ? scoresToPercents(d.confidence_scores, optionIds)
        : {
            [rowChoice(id) || d.suggestion || d.point.options.find((o) => o.is_fallback)?.option_id || optionIds[0]]: 100,
          };
    const partnerHint =
      (rowChoice(id) && rowChoice(id) !== optionId ? rowChoice(id) : undefined) ||
      (d.suggestion && d.suggestion !== optionId ? d.suggestion : undefined) ||
      optionIds.find((oid) => oid !== optionId);
    const next = adjustOptionPercent(currentMap, optionIds, optionId, nextValue, partnerHint);
    openDistribution(id, next);
  }

  function nudgeRowOptionPercent(id: number, optionId: string, delta: number) {
    const cur = rowPercents(id)[optionId] ?? 0;
    adjustRowOptionPercent(id, optionId, cur + delta);
  }

  async function save(
    state: Status,
    targetId?: number,
    explicitChoice?: string,
    explicitNote?: string,
    advance = true,
    explicitScores?: Record<string, number> | null,
  ) {
    const id = targetId ?? detail.value?.id;
    if (!id || opening.value || syncing.value || savingIds.value.has(id)) return;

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

    const noteText = (explicitNote ?? (id === currentId.value ? note.value : prevDetail?.note ?? "")).trim();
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
      replace(result);
      if (advance && state !== "pending" && id === currentId.value) {
        currentId.value = resolveNextFocusId(filtered.value, id, prevPos, nextIdCandidate);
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

  function saveExpandedNote(id: number, noteText: string) {
    const d = detailsMap.value.get(id);
    if (!d) return;
    void save(d.status, id, d.selected_option_id ?? undefined, noteText, false, d.confidence_scores ?? null);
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
        status.value === "doubt" || (!pending.value.length && doubtInScope.value.length > 0)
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

  async function suggest() {
    dialog.value?.close();
    if (opening.value || suggesting.value) return;
    const targets = tasks.value;
    const batchTargetStatus = llmTargetStatus.value;
    suggesting.value = true;
    stoppingSuggest.value = false;
    error.value = message.value = "";
    const activeBook = book.value;
    try {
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
        status.value = batchTargetStatus === "doubt" ? "doubt" : "review";
        currentId.value = targets[0].id;
      }
    } catch (e) {
      error.value = String(e);
    } finally {
      suggesting.value = false;
      stoppingSuggest.value = false;
      await updateOverview();
    }
  }

  function openLlmDialog() {
    if (!rows.value.length) return;
    llmStatus.value = status.value ? status.value : "all";
    if (status.value) {
      llmScope.value = scope.value.length ? "scope" : "all";
    } else if (visible.value.length && filtered.value.length > pageSize) {
      llmScope.value = "page";
    } else if (scope.value.length) {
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

  const llmStatusCounts = computed(() => countLlmExportStatuses(llmScopeBaseRows.value));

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

  async function buildLlmExportText(): Promise<{ content: string; count: number } | null> {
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

  function rowSegments(d: AnnotationDetail) {
    const hovered = hoveredOption.value?.id === d.id ? hoveredOption.value.optionId : undefined;
    return buildSentenceSegments(d, hovered || rowChoice(d.id));
  }

  function onKey(e: KeyboardEvent) {
    if (e.isComposing || e.altKey || opening.value || syncing.value || dialog.value?.open || llmDialog.value?.open) return;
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
    } else if (/^[1-9]$/.test(e.key) || (e.shiftKey && /^Digit[1-9]$/.test(e.code))) {
      const idx = /^[1-9]$/.test(e.key) ? Number(e.key) - 1 : Number(e.code.slice(5)) - 1;
      const activeDetail = getDetailById(currentId.value);
      const item = activeDetail?.point.options[idx];
      if (!item) return;
      if (e.shiftKey) e.preventDefault();
      if (viewMode.value === "questionnaire") {
        pickRowOption(activeDetail.id, item.option_id, e.shiftKey);
      } else {
        pickDetailOption(item.option_id, e.shiftKey);
      }
    } else if ((e.key === "d" || e.key === "D") && !e.repeat && currentId.value) {
      e.preventDefault();
      toggleDistributionMode(currentId.value);
    } else if ((e.key === "q" || e.key === "Q") && !e.repeat && currentId.value) {
      e.preventDefault();
      void save("doubt", currentId.value);
    } else if ((e.key === "s" || e.key === "S") && !e.repeat) {
      e.preventDefault();
      void save("skipped", currentId.value);
    } else if ((e.key === "v" || e.key === "V") && viewMode.value === "questionnaire" && currentId.value) {
      e.preventDefault();
      toggleExpand(currentId.value);
    } else if (e.key === "Enter" && !e.repeat && !(e.target as HTMLElement)?.closest("button")) {
      e.preventDefault();
      void save("confirmed", currentId.value);
    }
  }

  onMounted(() => {
    window.addEventListener("keydown", onKey);
    void openBook();
  });
  onBeforeUnmount(() => {
    disposed = true;
    window.removeEventListener("keydown", onKey);
    if (book.value) void call("close");
  });

  return {
    queueMode, queueTitle, runQueue, busy, registry, synthesis, overview, updateOverview, call, sync, refreshUnit, refreshStaleUnits, clearStale, staleUnitCount, archiveSample, exportSets, setSampleSplit, evaluation,
    book, viewMode, sortMode, autoConfirm, showTableGloss, chapters, total, done, rows,
    opening, extracting, suggesting, exporting, savingIds, stoppingExtract, stoppingSuggest, loadingDetails,
    statusText, message, error, status, layer, category, chapter, query, key,
    dialog, llmDialog, llmTargetStatus, llmScope, llmStatus, llmStatusCounts, llmTargetRows, batch, limit, tasks, pending, doubtInScope, current, currentId, currentChapter, detail, detailsMap,
    position, page, pageSize, visible, columnSummary, scope, filtered, counts, categories, categoryCounts,
    note, choice, segments, expandedIds, hoveredOption, undoStack,
    openBook, extract, save, pickDetailOption, pickRowOption, rowChoice, rowSegments,
    isDistributionOpen, rowPercents, toggleDistributionMode, closeDistribution,
    applyPresetToRow, applyEqualToRow, adjustRowOptionPercent, nudgeRowOptionPercent,
    setSortMode, reshuffle, undoLast, toggleExpand, saveExpandedNote, ask, suggest, openLlmDialog, copyLlmExport, saveLlmExport, go,
  };
}
