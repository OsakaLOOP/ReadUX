// 书籍导入、云端状态同步以及 webReaderRequest / webNlpRequest 路由分发。

import type { DictEntry, DictionaryLookup, DictionarySettings } from "../../types";
import type { RichBookAst } from "../../reader/ast/types";
import type { LibraryBookSummary } from "../../reader/library";
import type { DocumentPlan } from "../../reader/session";
import type { RegisterPolicy, UnifiedDocument } from "../../types/nlp";
import type { SavedSelection } from "../../types/reader";
import { getAuthToken, syncPushAndPull } from "../webBackend";
import { matchFingerprintsAgainstFrozen } from "./frozenStore";
import {
  analyzeUnitForSession,
  buildSessionDelta,
  buildSessionSnapshot,
  flushBackgroundBatch,
  loadSessionRange,
  resolveLookupsForUnits,
  scheduleSessionPump,
} from "./sessionManager";
import {
  getSavedDictionaryOrder,
  hydrateBookSummary,
  hydrateLibraryBook,
  loadState,
  notifyListeners,
  releaseBookUrls,
  saveState,
  webWasmRuntime,
} from "./stateStore";
import {
  flushPendingIdbWrites,
  idbDeleteBook,
  idbGetAllBooks,
  idbGetBook,
  idbPutBook,
} from "./vaultStorage";
import {
  callSlot,
  ensureAnalysisReady,
  ensureDictReady,
  ensureWasmReady,
  pickAnalysisSlot,
  triggerBackgroundOpfsUnidicLoad,
} from "./workerPool";
import type {
  ParagraphFingerprintDto,
  SimhashAdvisoryReport,
  StoredWebBook,
  UnitIdentityDto,
  WebSession,
} from "./types";

/** 导入原始字节流（EPUB 或 TXT/Markdown）至浏览器 IndexedDB，并在 WASM 侧完成结构规划与指纹匹配。 */
export async function importBookBytes(
  fileName: string,
  bytes: Uint8Array,
  fixedBookId?: string,
): Promise<{
  book: LibraryBookSummary;
  advisory: SimhashAdvisoryReport;
}> {
  await ensureWasmReady();
  const slot = pickAnalysisSlot(false);
  const lower = fileName.toLowerCase();
  const id = fixedBookId || `web-${crypto.randomUUID().slice(0, 12)}`;

  let summary: LibraryBookSummary;
  let markdown: string;
  let chapterTitles: string[];
  let warnings: string[];
  let richAst: RichBookAst | undefined;
  let resources: StoredWebBook["resources"] = [];
  let analysisText = "";
  let fingerprints: ParagraphFingerprintDto[] = [];

  if (lower.endsWith(".epub")) {
    const payloadBytes = new Uint8Array(bytes);
    const imported = await callSlot<{
      epub: {
        sourceName: string;
        title: string;
        author: string;
        language: string;
        markdown: string;
        chapterTitles: string[];
        warnings: string[];
        richAst?: RichBookAst;
      };
      analysisText: string;
      fingerprints: ParagraphFingerprintDto[];
      resources: Array<{
        href: string;
        mediaType: string;
        width: number | null;
        height: number | null;
        bytes: Uint8Array;
      }>;
    }>(slot, "import_epub", { fileName, bytes: payloadBytes }, [payloadBytes.buffer]);

    markdown = imported.epub.markdown;
    chapterTitles = imported.epub.chapterTitles;
    warnings = imported.epub.warnings;
    richAst = imported.epub.richAst;
    if (richAst && !richAst.bookId) {
      richAst = { ...richAst, bookId: id };
    }
    analysisText = imported.analysisText;
    fingerprints = imported.fingerprints;
    resources = imported.resources.map((r) => ({
      href: r.href,
      mediaType: r.mediaType,
      width: r.width ?? undefined,
      height: r.height ?? undefined,
      bytes: r.bytes.buffer.slice(r.bytes.byteOffset, r.bytes.byteOffset + r.bytes.byteLength) as ArrayBuffer,
    }));

    summary = {
      id,
      title: imported.epub.title || fileName.replace(/\.epub$/i, ""),
      author: imported.epub.author || "",
      language: imported.epub.language || "ja",
      sourceName: fileName,
      coverPath: null,
      chapterCount: chapterTitles.length,
      totalCharacters: Array.from(analysisText).length,
      progressOffset: 0,
      progressPercent: 0,
      currentChapter: chapterTitles[0] ?? null,
      createdAt: new Date().toISOString(),
      lastOpenedAt: null,
      accentColor: null,
      tags: [],
    };
  } else {
    markdown = new TextDecoder("utf-8").decode(bytes);
    const prepared = await callSlot<{
      analysisText: string;
      fingerprints: ParagraphFingerprintDto[];
    }>(slot, "prepare_text_plan", { markdown, documentId: id });
    analysisText = prepared.analysisText;
    fingerprints = prepared.fingerprints;
    chapterTitles = [];
    warnings = [];
    summary = {
      id,
      title: fileName.replace(/\.(txt|md|markdown)$/i, ""),
      author: "",
      language: "ja",
      sourceName: fileName,
      coverPath: null,
      chapterCount: 0,
      totalCharacters: Array.from(analysisText).length,
      progressOffset: 0,
      progressPercent: 0,
      currentChapter: null,
      createdAt: new Date().toISOString(),
      lastOpenedAt: null,
      accentColor: null,
      tags: [],
    };
  }

  const { advisory } = await matchFingerprintsAgainstFrozen(analysisText, fingerprints);
  const stored: StoredWebBook = {
    summary,
    markdown,
    chapterTitles,
    warnings,
    richAst,
    resources,
    fingerprints,
    advisory,
  };
  await idbPutBook(stored);
  const hydratedSummary = hydrateBookSummary(stored);
  notifyListeners();
  return { book: hydratedSummary, advisory };
}

export async function importBookFile(file: File): Promise<{
  book: LibraryBookSummary;
  advisory: SimhashAdvisoryReport;
}> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  return importBookBytes(file.name, bytes);
}


export async function importDevEpubBook(
  bookId: string,
  fileName?: string,
): Promise<{
  book: LibraryBookSummary;
  advisory: SimhashAdvisoryReport;
}> {
  const res = await fetch(`/api/dev-resources/epub/${encodeURIComponent(bookId)}`);
  if (!res.ok) throw new Error(`拉取本地示例 EPUB 失败 (${res.status})`);
  const bytes = new Uint8Array(await res.arrayBuffer());
  return importBookBytes(fileName || `${bookId}.epub`, bytes, `dev-${bookId}`);
}


export async function syncWebStateWithBackend(): Promise<{ synced: boolean; message: string }> {
  if (!getAuthToken()) return { synced: false, message: "未登录外部 OAuth 账号" };
  const state = loadState();
  const res = await syncPushAndPull({
    cursor: state.pendingOutbox.syncCursor,
    vocab: state.pendingOutbox.vocab,
    progress: state.pendingOutbox.progress,
    selections: state.pendingOutbox.selections,
    preferences: {
      dictionaryOrder: JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]"),
      updatedAt: new Date().toISOString(),
    },
  });
  for (const [key, item] of Object.entries(res.vocab)) {
    const prev = state.words[key] ?? { known: false, exposures: 0, updatedAt: "" };
    state.words[key] = {
      known: item.updatedAt >= prev.updatedAt ? item.known : prev.known,
      exposures: Math.max(prev.exposures, item.exposuresDelta),
      updatedAt: item.updatedAt > prev.updatedAt ? item.updatedAt : prev.updatedAt,
    };
  }
  state.pendingOutbox = { vocab: {}, progress: {}, selections: [], syncCursor: res.cursor };
  saveState(state);
  notifyListeners();
  return { synced: true, message: `已同步（cursor=${res.cursor}）` };
}

export async function webReaderRequest(command: string, payload: Record<string, unknown>): Promise<unknown> {
  if (command === "reader_dictionary_settings") {
    await ensureWasmReady();
    const names = webWasmRuntime.mountedDictsCache.map((d) => d.display_name);
    const savedOrder = getSavedDictionaryOrder();
    const order = [
      ...savedOrder.filter((n) => names.includes(n)),
      ...names.filter((n) => !savedOrder.includes(n)),
    ];
    return {
      available_dictionaries: names,
      dictionary_order: order,
      default_dictionary: order[0] ?? names[0] ?? null,
    } satisfies DictionarySettings;
  }

  const state = loadState();
  const id = String(payload.id ?? "");

  switch (command) {
    case "reader_library": {
      void ensureWasmReady().catch(() => undefined);
      const books = (await idbGetAllBooks()).map(hydrateBookSummary);
      books.sort((a, b) => (b.lastOpenedAt || b.createdAt).localeCompare(a.lastOpenedAt || a.createdAt));
      return { books, path: "opfs://readux/books" };
    }
    case "reader_book_summary": {
      const book = await idbGetBook(id);
      if (!book) throw new Error("书架中没有这本书");
      return hydrateBookSummary(book);
    }
    case "reader_open_book": {
      const stored = await idbGetBook(id);
      if (!stored) throw new Error("书架中没有这本书");
      stored.summary.lastOpenedAt = new Date().toISOString();
      await idbPutBook(stored);
      return hydrateLibraryBook(stored);
    }
    case "reader_organize": {
      const stored = await idbGetBook(id);
      if (!stored) throw new Error("书架中没有这本书");
      stored.summary.accentColor = (payload.color as string | null) ?? null;
      stored.summary.tags = Array.isArray(payload.tags) ? (payload.tags as string[]) : [];
      await idbPutBook(stored);
      return hydrateBookSummary(stored);
    }
    case "reader_reset": {
      const stored = await idbGetBook(id);
      if (!stored) throw new Error("书架中没有这本书");
      stored.summary.progressOffset = 0;
      stored.summary.progressPercent = 0;
      stored.summary.currentChapter = stored.chapterTitles[0] ?? null;
      await idbPutBook(stored);
      return hydrateBookSummary(stored);
    }
    case "reader_remove": {
      releaseBookUrls(id);
      await idbDeleteBook(id);
      return { removed: true };
    }
    case "reader_progress": {
      const stored = await idbGetBook(id);
      if (!stored) throw new Error("书架中没有这本书");
      const offset = Number(payload.offset ?? 0);
      const total = Math.max(1, Number(payload.total ?? stored.summary.totalCharacters ?? 1));
      const percent = Math.min(100, Math.max(0, (offset / total) * 100));
      const chapter = (payload.chapter as string | null) ?? stored.summary.currentChapter ?? null;
      const seconds = Number(payload.seconds ?? 0);
      stored.summary.progressOffset = offset;
      stored.summary.progressPercent = percent;
      stored.summary.currentChapter = chapter;
      await idbPutBook(stored);
      const now = new Date().toISOString();
      const prevProg = state.pendingOutbox.progress[id];
      state.pendingOutbox.progress[id] = {
        offset,
        percent,
        chapter,
        secondsDelta: (prevProg?.secondsDelta ?? 0) + seconds,
        updatedAt: now,
      };
      saveState(state);
      return hydrateBookSummary(stored);
    }
    case "reader_close":
      return { closed: true };
    case "reader_selections":
      return state.selections.filter((s) => s.book_id === payload.book && s.text_version === payload.version);
    case "reader_save_selection": {
      const selection = payload.selection as SavedSelection;
      const index = state.selections.findIndex(
        (s) =>
          s.book_id === selection.book_id &&
          s.text_version === selection.text_version &&
          s.start === selection.start &&
          s.end === selection.end,
      );
      if (index >= 0) state.selections[index] = selection;
      else state.selections.push(selection);
      state.pendingOutbox.selections.push({
        ...selection,
        id: `${selection.book_id}:${selection.text_version}:${selection.start}:${selection.end}`,
        updatedAt: new Date().toISOString(),
      });
      saveState(state);
      return { saved: true };
    }
    case "reader_delete_selection":
    case "reader_remove_selection": {
      state.selections = state.selections.filter(
        (s) =>
          !(
            s.book_id === payload.book &&
            s.text_version === payload.version &&
            s.start === payload.start &&
            s.end === payload.end
          ),
      );
      state.pendingOutbox.selections.push({
        id: `${payload.book}:${payload.version}:${payload.start}:${payload.end}`,
        book_id: String(payload.book),
        text_version: String(payload.version),
        start: Number(payload.start),
        end: Number(payload.end),
        surface: "",
        base_form: "",
        reading: "",
        note: "",
        deleted: true,
        updatedAt: new Date().toISOString(),
      });
      saveState(state);
      return { removed: true };
    }
    case "reader_clear_selections": {
      state.selections = state.selections.filter(
        (s) => !(s.book_id === payload.book && s.text_version === payload.version),
      );
      saveState(state);
      return { cleared: true };
    }
    case "reader_word": {
      const key = `${String(payload.base ?? "")}\u001f${String(payload.reading ?? "")}`;
      const cur = state.words[key];
      return { known: Boolean(cur?.known), exposures: cur?.exposures ?? 0 };
    }
    case "reader_mark": {
      const key = `${String(payload.base ?? "")}\u001f${String(payload.reading ?? "")}`;
      const prev = state.words[key] ?? { known: false, exposures: 0, updatedAt: "" };
      const now = new Date().toISOString();
      state.words[key] = { known: Boolean(payload.known), exposures: prev.exposures, updatedAt: now };
      const prevOut = state.pendingOutbox.vocab[key];
      state.pendingOutbox.vocab[key] = {
        known: Boolean(payload.known),
        exposuresDelta: prevOut?.exposuresDelta ?? 0,
        updatedAt: now,
      };
      saveState(state);
      return { known: Boolean(payload.known), exposures: prev.exposures };
    }
    case "reader_expose": {
      const key = `${String(payload.base ?? "")}\u001f${String(payload.reading ?? "")}`;
      const prev = state.words[key] ?? { known: false, exposures: 0, updatedAt: "" };
      const now = new Date().toISOString();
      state.words[key] = { known: prev.known, exposures: prev.exposures + 1, updatedAt: now };
      const prevOut = state.pendingOutbox.vocab[key];
      state.pendingOutbox.vocab[key] = {
        known: prev.known,
        exposuresDelta: (prevOut?.exposuresDelta ?? 0) + 1,
        updatedAt: now,
      };
      saveState(state);
      return { exposures: prev.exposures + 1 };
    }
    default:
      throw new Error(`Web 模式不支持命令：${command}`);
  }
}

function findTargetInUnitLookup(
  lookup: unknown,
  targetId: string,
): {
  surface?: string;
  lookup_forms?: unknown[];
  pos?: unknown;
  queryable?: boolean;
  matrix_request?: { observed_form?: string; lookup_forms?: unknown[]; pos_constraints?: unknown };
} | null {
  if (!lookup || typeof lookup !== "object") return null;
  const group = lookup as {
    outer_targets?: Array<Record<string, unknown>>;
    inner_targets?: Array<Record<string, unknown>>;
  };
  return (
    (group.outer_targets?.find((t) => t.id === targetId) as never) ??
    (group.inner_targets?.find((t) => t.id === targetId) as never) ??
    null
  );
}

export async function webNlpRequest(request: Record<string, unknown>): Promise<unknown> {
  const command = String(request.command);
  const needsDictNow =
    command === "search" ||
    command === "query_entry" ||
    command === "query_target_spec" ||
    command === "query_lookup_document";

  if (needsDictNow) {
    await ensureDictReady();
    if (command === "query_lookup_document") {
      await ensureAnalysisReady();
    }
  } else {
    // 会话打开与正文分析不等待 Dict Worker 挂载大词典，同时在后台提前预热词典。
    await ensureAnalysisReady();
    void ensureDictReady().catch(() => undefined);
  }

  // 1. 纯词典/交互请求：直连专用 Dict Worker，绝不被后台整书分析阻塞
  if (command === "search") {
    const word = String(request.word || "").trim();
    const priority = getSavedDictionaryOrder();
    return callSlot(webWasmRuntime.dictSlot!, "search", {
      word,
      selectedForm: typeof request.selected_form === "string" ? request.selected_form : null,
      priority,
    });
  }

  if (command === "query_entry") {
    return callSlot<DictEntry[]>(webWasmRuntime.dictSlot!, "load_dict_entry", {
      entryKey: String(request.entry_key || ""),
    });
  }

  if (command === "query_target_spec") {
    const priority = Array.isArray(request.dictionary_order) && request.dictionary_order.length > 0
      ? request.dictionary_order
      : getSavedDictionaryOrder();
    return callSlot<DictionaryLookup>(webWasmRuntime.dictSlot!, "query_target_spec", {
      spec: {
        observed_form: String(request.observed_form || ""),
        lookup_forms: Array.isArray(request.lookup_forms) ? request.lookup_forms : [],
        pos: request.pos ?? null,
      },
      selectedForm: typeof request.selected_form === "string" ? request.selected_form : null,
      priority,
    });
  }

  // 2. 手动选区即时分析：优先走已载入 UniDic 的主分析 Worker，否则在 Rust 原生轻量切分（< 2ms）
  if (command === "analyze_routed") {
    const text = String(request.text || "");
    const policy = (request.policy as RegisterPolicy | undefined) ?? "auto";
    const hasLoadedUnidic = webWasmRuntime.runtimeStatusCache.unidic_cwj_loaded || webWasmRuntime.runtimeStatusCache.unidic_csj_loaded;
    if (!hasLoadedUnidic && (webWasmRuntime.cachedUnidicInOpfs.cwj || webWasmRuntime.cachedUnidicInOpfs.csj)) {
      triggerBackgroundOpfsUnidicLoad();
    }
    const slot = pickAnalysisSlot(hasLoadedUnidic);
    return callSlot<UnifiedDocument>(slot, "analyze_selection", { text, policy });
  }

  // 3. 会话打开与关闭
  if (command === "open_document") {
    const documentId = typeof request.document_id === "string" ? request.document_id : null;
    const text = String(request.text || "");
    const policy = (request.policy as RegisterPolicy | undefined) ?? "auto";
    const primarySlot = webWasmRuntime.analysisSlots[0];
    const prep = await callSlot<{
      analysisText: string;
      planHandle: string;
      plan: DocumentPlan;
      totalPreparedChars: number;
      unitIdentities: UnitIdentityDto[];
    }>(primarySlot, "open_plan", { markdown: text, documentId, policy, includePlan: true });

    const id = `wasm:${++webWasmRuntime.sessionSeq}`;
    const identityMap = new Map<string, UnitIdentityDto>();
    const unitIndexById = new Map<string, number>();
    for (const ident of prep.unitIdentities) {
      identityMap.set(ident.unit_id, ident);
      unitIndexById.set(ident.unit_id, ident.unit_index);
    }

    const totalPreparedChars =
      prep.totalPreparedChars
      || prep.plan.units[prep.plan.units.length - 1]?.anchor.char_range[1]
      || 0;

    const session: WebSession = {
      id,
      documentId: prep.plan.id,
      policy,
      plan: prep.plan,
      totalPreparedChars,
      text: prep.plan.prepared.text,
      unitIdentities: identityMap,
      unitIndexById,
      fingerprints: [],
      frozenHits: new Map(),
      units: new Map(),
      skeletons: new Map(),
      unitTiers: new Map(),
      inflightUnits: new Map(),
      workerPlanHandles: new Map([[primarySlot.index, prep.planHandle]]),
      workerPlanOpening: new Map(),
      revision: 0,
      range: [0, 1],
      rangeEpoch: 0,
      paused: false,
      closed: false,
      bgScheduled: false,
      bgPendingBatch: [],
      bgBatchTimer: null,
    };
    webWasmRuntime.sessions.set(id, session);

    const start = Math.min(Number(request.initial_offset) || 0, Math.max(0, totalPreparedChars - 1));
    const update = await loadSessionRange(session, [start, start + 1], true);
    return { plan: prep.plan, update };
  }

  if (command === "close_document") {
    const sid = String(request.session_id);
    const prev = webWasmRuntime.sessions.get(sid);
    webWasmRuntime.sessions.delete(sid);
    webWasmRuntime.sessionSubscribers.delete(sid);
    if (prev) {
      prev.closed = true;
      if (prev.bgBatchTimer !== null) {
        clearTimeout(prev.bgBatchTimer);
        prev.bgBatchTimer = null;
      }
      for (const [slotIdx, handle] of prev.workerPlanHandles) {
        const slot = webWasmRuntime.analysisSlots[slotIdx];
        if (slot) {
          void callSlot(slot, "close_plan", { planHandle: handle }).catch(() => undefined);
        }
      }
      prev.workerPlanHandles.clear();
    }
    void flushPendingIdbWrites();
    return { closed: true };
  }

  const session = request.session_id
    ? webWasmRuntime.sessions.get(String(request.session_id))
    : [...webWasmRuntime.sessions.values()].pop();
  if (!session) throw new Error("请先打开图书");

  switch (command) {
    case "request_range":
      return loadSessionRange(session, request.range as [number, number]);
    case "sync_document":
      flushBackgroundBatch(session);
      return buildSessionSnapshot(session);
    case "continue_document":
      session.paused = false;
      scheduleSessionPump(session);
      return buildSessionDelta(session, session.revision, []);
    case "pause_document":
      session.paused = true;
      flushBackgroundBatch(session);
      return buildSessionSnapshot(session);
    case "poll_document":
      // 保留协议兼容：推流已启用时返回空增量并确保后台泵在运行
      scheduleSessionPump(session);
      return buildSessionDelta(session, session.revision, []);
    case "retry_document": {
      const unitId = typeof request.unit_id === "string" ? request.unit_id : null;
      if (unitId) {
        session.units.delete(unitId);
        session.unitTiers.delete(unitId);
        const unit = session.plan.units.find((u) => u.id === unitId);
        if (unit) return loadSessionRange(session, unit.anchor.char_range);
      }
      return loadSessionRange(session, session.range);
    }
    case "lookup_document": {
      const uid = String(request.unit_id || "");
      const existing = session.units.get(uid);
      if (existing?.lookup) return existing.lookup;
      if (webWasmRuntime.dictSlot?.ready && session.skeletons.has(uid)) {
        const resolved = await resolveLookupsForUnits(session, [uid]);
        const lookup = resolved.get(uid);
        if (lookup && existing) {
          session.units.set(uid, {
            ...existing,
            lookup,
            lookup_revision: (existing.lookup_revision ?? 0) + 1,
          });
          return lookup;
        }
      }
      // Dict Worker 仍在冷启时返回空同构结构，就绪后由 refreshActiveSessionsLookup 推送更新。
      return {
        schema: "readux.lookup-targets.v1",
        source_revision: "",
        anchor_range: Array.isArray(request.range) ? request.range : [0, 0],
        outer_targets: [],
        inner_targets: [],
        grammar_targets: [],
        excluded_ranges: [],
      };
    }
    case "query_lookup_document": {
      const uid = String(request.unit_id);
      let unit = session.units.get(uid);
      if (!unit) {
        unit = await analyzeUnitForSession(session, uid);
      }
      if (!unit?.lookup && session.skeletons.has(uid)) {
        const resolved = await resolveLookupsForUnits(session, [uid]);
        const lookup = resolved.get(uid);
        if (lookup && unit) {
          unit = { ...unit, lookup, lookup_revision: (unit.lookup_revision ?? 0) + 1 };
          session.units.set(uid, unit);
        }
      }
      if (!unit?.lookup) throw new Error("该单元尚未完成词典目标构建");
      const targetId = String(request.target_id);
      const selectedForm = typeof request.selected_form === "string" ? request.selected_form : null;
      const priority = getSavedDictionaryOrder();
      const target = findTargetInUnitLookup(unit.lookup, targetId);
      if (!target || (!target.queryable && !target.matrix_request)) {
        throw new Error("查词目标引用无效");
      }
      const spec = {
        observed_form: target.matrix_request?.observed_form || target.surface || "",
        lookup_forms:
          (target.matrix_request?.lookup_forms?.length ? target.matrix_request.lookup_forms : target.lookup_forms) ?? [],
        pos: target.matrix_request?.pos_constraints ?? target.pos ?? null,
      };
      return callSlot<DictionaryLookup>(webWasmRuntime.dictSlot!, "query_target_spec", {
        spec,
        selectedForm,
        priority,
      });
    }
    default:
      throw new Error(`Web WASM 驱动暂不支持命令：${command}`);
  }
}
