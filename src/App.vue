<script setup lang="ts">
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { computed, markRaw, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { BookMarked, ListChecks } from "@lucide/vue";
import AnnotationWorkspace from "./components/annotation/AnnotationWorkspace.vue";
import AnalysisProgressPanel from "./components/AnalysisProgressPanel.vue";
import AppHeader from "./components/common/AppHeader.vue";
import RuntimeErrorBoundary from "./components/common/RuntimeErrorBoundary.vue";
import LibraryHome from "./components/reader/LibraryHome.vue";
import ReaderHost, { type SelectionDraft } from "./components/reader/ReaderHost.vue";
import GrammarGuidePanel from "./components/grammar/GrammarGuidePanel.vue";
import ReaderOpeningMark from "./components/reader/ReaderOpeningMark.vue";
import ReaderSurface from "./components/reader/ReaderSurface.vue";
import { useDocumentSession } from "./composables/useDocumentSession";
import { compileReaderDocumentAsync, type ReaderDocument } from "./reader/document";
import { DEFAULT_READER_APPEARANCE, normalizeAppearance, type ReaderAppearance } from "./reader/reading";
import type { LibraryBook, LibraryBookSummary } from "./reader/library";
import { readerRequest } from "./services/reader";
import { isWebWasmMode } from "./services/runtime";
import { staticUrl } from "./services/staticLibrary";
import { importBookFile } from "./services/webWasmDriver";
import WebWorkspaceControls from "./components/web/WebWorkspaceControls.vue";
import type { SavedSelection } from "./types/reader";
import type { BookTurnDirection } from "./reader/markPlayback";
import { readerAnalysisProgress, readerViewportProgressStatus } from "./reader/readerProgress";
import "./styles/main.css";

type View = "library" | "reader" | "annotation";
const annotationBook = ref("");
function annotate(id = "") {
  annotationBook.value = id;
  view.value = "annotation";
}

const view = ref<View>("library");
const books = ref<LibraryBookSummary[]>([]);
const libraryPath = ref("");
const libraryLoading = ref(true);
const libraryError = ref("");
const importing = ref(false);
const openingBookId = ref<string | null>(null);
const openingSummary = ref<LibraryBookSummary | null>(null);
const currentBook = shallowRef<LibraryBook | null>(null);
const currentDocument = shallowRef<ReaderDocument | null>(null);
const webBookInput = ref<HTMLInputElement | null>(null);
let cachedAnalysisCharCount = 0;
const readerPreparing = ref(false);
const textInputOpen = ref(false);
const textDraft = ref("");
const textError = ref("");
const appearance = ref<ReaderAppearance>({ ...DEFAULT_READER_APPEARANCE });
const selections = ref<SavedSelection[]>([]);
const session = useDocumentSession();
const sessionState = session.state;
const sessionControlling = session.controlling;
const readerAnalysisError = computed(() => {
  if (session.error.value) return session.error.value;
  const state = sessionState.value;
  if (!state || !state.progress.failed) return "";
  return Object.values(state.units).find((unit) => unit.stage === "failed" && unit.error)?.error || "部分单元分析失败";
});
const readerProgress = computed(() => readerAnalysisProgress(sessionState.value, readerPreparing.value));
const readerViewportRange = shallowRef<[number, number] | null>(null);
const readerBarStatus = computed(() => readerViewportProgressStatus(sessionState.value, readerPreparing.value, readerViewportRange.value));
const readerEntered = ref(false);
const readerVisible = ref(false);
const grammarGuideOpen = ref(new URLSearchParams(window.location.search).get("view") === "grammar-guide");
const headerRef = ref<{
  playBookAnimation: (open: boolean) => Promise<void>;
  triggerPageTurn: (direction: BookTurnDirection, durationMs?: number) => void;
  scrubPageTurn: (direction: BookTurnDirection, progress: number) => void;
  settlePageTurn: (direction: BookTurnDirection, complete: boolean, durationMs?: number) => void;
} | null>(null);
const headerReading = computed(() => view.value === "reader");
const pagedChromeState = ref({ overlayMode: false, visible: true });
const bookInfoTrigger = ref(0);
const chromeHoverTick = ref<{ kind: "enter" | "leave"; seq: number } | null>(null);
let chromeHoverSeq = 0;

function notifyHeaderChromeHover(kind: "enter" | "leave") {
  chromeHoverTick.value = { kind, seq: ++chromeHoverSeq };
}

function handleHeaderTitleClick() {
  if (view.value === "reader" && readerVisible.value && appearance.value.viewMode === "paged") {
    bookInfoTrigger.value += 1;
  }
}

watch(view, (next) => {
  if (next !== "reader") {
    pagedChromeState.value = { overlayMode: false, visible: true };
  }
});
const progressTransitioning = ref(false);
const readerReady = computed(() => {
  const state = sessionState.value;
  const totalChars =
    state?.plan.prepared.mapping.origins.length
    || state?.plan.units[state.plan.units.length - 1]?.anchor.char_range[1]
    || 1;
  const offset = Math.min(currentBook.value?.progressOffset || 0, Math.max(0, totalChars - 1));
  return Boolean(currentDocument.value && state && (readerEntered.value || state.plan.units.some((unit) =>
    unit.anchor.char_range[0] <= offset && offset < unit.anchor.char_range[1]
      && state.units[unit.id]?.stage === "complete" && state.units[unit.id]?.document)));
});
watch(readerReady, (ready) => {
  if (ready) {
    clearRevealFallback();
    readerEntered.value = true;
    void revealReader();
  }
});
const readerAnalysisActive = computed(() => view.value === "reader" && (readerBarStatus.value.active || Boolean(readerAnalysisError.value)));
let openGeneration = 0;
let revealFallbackTimer: ReturnType<typeof setTimeout> | undefined;

function clearRevealFallback() {
  clearTimeout(revealFallbackTimer);
  revealFallbackTimer = undefined;
}

function scheduleRevealFallback(generation: number) {
  clearRevealFallback();
  if (readerVisible.value || readerReady.value) return;
  // 极短首屏缓存宽限（150ms）：本地命中一帧带气泡进入，冷推理超时则立即展示可读正文。
  revealFallbackTimer = window.setTimeout(() => {
    revealFallbackTimer = undefined;
    if (generation !== openGeneration || view.value !== "reader" || !currentDocument.value || !sessionState.value) return;
    readerEntered.value = true;
    void revealReader();
  }, 150);
}

async function transitionToReader() {
  view.value = "reader";
  await nextTick();
}

async function revealReader() {
  if (readerVisible.value) return;
  const generation = openGeneration;
  if (generation !== openGeneration || view.value !== "reader" || !currentDocument.value || !sessionState.value) return;
  if (!readerReady.value && !readerEntered.value) return;
  readerVisible.value = true;
}

async function loadLibrary(blocking = true) {
  if (blocking) libraryLoading.value = true;
  libraryError.value = "";
  try {
    const result = await readerRequest<{ books: LibraryBookSummary[]; path: string }>("reader_library");
    books.value = result.books;
    libraryPath.value = result.path;
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (blocking) libraryLoading.value = false;
  }
}

async function closeSession() {
  try {
    await session.close();
  } finally {
    try { await readerRequest("reader_close"); } catch { /* 宿主退出时会话已结束 */ }
  }
}

async function openBook(id: string) {
  const generation = ++openGeneration;
  clearRevealFallback();
  openingBookId.value = id;
  openingSummary.value = null;
  readerVisible.value = false;
  readerViewportRange.value = null;
  libraryError.value = "";
  const openingAnimation = window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ? Promise.resolve()
    : new Promise<void>((resolve) => window.setTimeout(resolve, 200));
  try {
    const [summary] = await Promise.all([
      readerRequest<LibraryBookSummary>("reader_book_summary", { id }),
      session.close(),
      openingAnimation,
    ]);
    if (generation !== openGeneration) return;
    readerEntered.value = false;
    openingSummary.value = summary;
    currentDocument.value = null;
    readerPreparing.value = true;
    await transitionToReader();
    if (generation !== openGeneration) return;
    const book = await readerRequest<LibraryBook>("reader_open_book", { id });
    if (generation !== openGeneration) return;
    currentBook.value = markRaw(book);
    void loadLibrary(false);
    const compiled = await compileReaderDocumentAsync(book.markdown, { richAst: book.richAst, bookId: book.id });
    if (generation !== openGeneration) return;
    cachedAnalysisCharCount = Array.from(compiled.analysisText).length;
    currentDocument.value = markRaw(compiled);
    await session.open(currentDocument.value.analysisText, "auto", book.id, book.progressOffset);
    if (generation !== openGeneration) { await session.close(); return; }
    if (!sessionState.value) throw new Error(session.error.value || "文档分析启动失败");
    if (sessionState.value.paused) void session.control("continue_document");
    void loadSelections(sessionState.value.text_version, book.id);
    readerPreparing.value = false;
    scheduleRevealFallback(generation);
  } catch (error) {
    if (generation === openGeneration) {
      clearRevealFallback();
      readerPreparing.value = false;
      openingSummary.value = null;
      view.value = "library";
      void headerRef.value?.playBookAnimation(false);
      libraryError.value = error instanceof Error ? error.message : String(error);
    }
  } finally {
    if (generation === openGeneration) openingBookId.value = null;
  }
}

function openTextInput() {
  textDraft.value = "";
  textError.value = "";
  textInputOpen.value = true;
}

async function startText() {
  if (!textDraft.value.trim()) {
    textError.value = "请输入正文";
    return;
  }
  const generation = ++openGeneration;
  clearRevealFallback();
  textError.value = "";
  try {
    await session.close();
    if (generation !== openGeneration) return;
    readerEntered.value = false;
    readerVisible.value = false;
    readerViewportRange.value = null;
    const inputText = textDraft.value;
    currentBook.value = null;
    currentDocument.value = null;
    textInputOpen.value = false;
    view.value = "reader";
    readerPreparing.value = true;
    const compiled = await compileReaderDocumentAsync(inputText);
    if (generation !== openGeneration) return;
    cachedAnalysisCharCount = Array.from(compiled.analysisText).length;
    currentDocument.value = markRaw(compiled);
    await session.open(currentDocument.value.analysisText, "auto");
    if (generation !== openGeneration) { await session.close(); return; }
    if (!sessionState.value) throw new Error(session.error.value || "文档分析启动失败");
    if (sessionState.value.paused) void session.control("continue_document");
    void loadSelections(sessionState.value.text_version, "__text__");
    readerPreparing.value = false;
    scheduleRevealFallback(generation);
  } catch (error) {
    if (generation === openGeneration) {
      clearRevealFallback();
      readerPreparing.value = false;
      readerVisible.value = false;
      textInputOpen.value = true;
      view.value = "library";
      textError.value = error instanceof Error ? error.message : String(error);
    }
  }
}

async function loadSelections(version: string, bookId = currentBook.value?.id || "__text__") {
  try {
    selections.value = await readerRequest<SavedSelection[]>("reader_selections", { book: bookId, version });
  } catch {
    selections.value = [];
  }
}

async function saveSelection(draft: SelectionDraft) {
  const version = sessionState.value?.text_version;
  if (!version) return;
  const selection: SavedSelection = {
    book_id: currentBook.value?.id || "__text__",
    text_version: version,
    start: draft.start,
    end: draft.end,
    surface: draft.surface,
    base_form: draft.baseForm,
    reading: draft.reading,
    note: draft.note ?? "",
    color: draft.color,
    kind: draft.kind,
    created_at: draft.created_at ?? new Date().toISOString(),
  };
  try {
    await readerRequest("reader_save_selection", { selection });
    await loadSelections(version, selection.book_id);
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

async function removeSelection(selection: SavedSelection) {
  try {
    await readerRequest("reader_delete_selection", { book: selection.book_id, version: selection.text_version, start: selection.start, end: selection.end });
    selections.value = selections.value.filter((item) => item.start !== selection.start || item.end !== selection.end);
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

async function clearSelections() {
  const version = sessionState.value?.text_version;
  if (!version) return;
  try {
    await readerRequest("reader_clear_selections", { book: currentBook.value?.id || "__text__", version });
    selections.value = [];
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

async function updateSelection(selection: SavedSelection, note: string) {
  const nextSelection: SavedSelection = { ...selection, note };
  try {
    await readerRequest("reader_save_selection", { selection: nextSelection });
    selections.value = selections.value.map((item) => item.start === selection.start && item.end === selection.end ? nextSelection : item);
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

function exportSelections() {
  const payload = JSON.stringify({ title: currentBook.value?.title || "文本阅读", text_version: sessionState.value?.text_version || "", selections: selections.value }, null, 2);
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([payload], { type: "application/json;charset=utf-8" }));
  link.download = `${currentBook.value?.title || "readux-selections"}.json`;
  link.click();
  URL.revokeObjectURL(link.href);
}

async function importEpub() {
  if (isWebWasmMode) {
    webBookInput.value?.click();
    return;
  }
  if (!isTauri()) {
    libraryError.value = "导入书籍需要在 ReadUX 桌面窗口中运行";
    return;
  }
  const selected = await openFile({
    multiple: false,
    filters: [
      {
        name: "电子书与文本",
        extensions: ["epub", "mobi", "azw3", "azw", "prc", "fb2", "txt", "md", "markdown", "html", "htm", "xhtml"],
      },
      { name: "EPUB", extensions: ["epub"] },
      { name: "Kindle (MOBI / AZW3 / AZW / PRC)", extensions: ["mobi", "azw3", "azw", "prc"] },
      { name: "FictionBook (FB2)", extensions: ["fb2"] },
      { name: "文本与网页 (TXT / MD / HTML)", extensions: ["txt", "md", "markdown", "html", "htm", "xhtml"] },
    ],
  });
  const path = Array.isArray(selected) ? selected[0] : selected;
  if (!path) return;
  importing.value = true;
  libraryError.value = "";
  try {
    const book = await readerRequest<LibraryBook>("reader_import", { path });
    await loadLibrary();
    await openBook(book.id);
  } catch (error) {
    readerPreparing.value = false;
    view.value = "library";
    libraryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    importing.value = false;
  }
}

async function revealLibrary() {
  if (libraryPath.value) await revealItemInDir(libraryPath.value);
}

async function revealBook(book: LibraryBookSummary) {
  if (book.coverPath) await revealItemInDir(book.coverPath);
}

async function updateOrganization(book: LibraryBookSummary, accentColor: string | null, tags: string[]) {
  try {
    await readerRequest("reader_organize", { id: book.id, color: accentColor, tags });
    await loadLibrary();
  } catch (error) {
    readerPreparing.value = false;
    view.value = "library";
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

function handleOrganization(book: LibraryBookSummary, accentColor: string | null, tags: string[]) {
  void updateOrganization(book, accentColor, tags);
}

async function resetProgress(book: LibraryBookSummary) {
  try {
    await readerRequest("reader_reset", { id: book.id });
    await loadLibrary();
  } catch (error) {
    readerPreparing.value = false;
    view.value = "library";
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

async function removeBook(book: LibraryBookSummary) {
  if (!window.confirm(`确认删除《${book.title}》？`)) return;
  try {
    await readerRequest("reader_remove", { id: book.id });
    await loadLibrary();
  } catch (error) {
    readerPreparing.value = false;
    view.value = "library";
    libraryError.value = error instanceof Error ? error.message : String(error);
  }
}

async function handleWebBookUpload(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  importing.value = true;
  libraryError.value = "";
  try {
    const imported = await importBookFile(file);
    await loadLibrary(false);
    await openBook(imported.book.id);
  } catch (error) {
    libraryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    importing.value = false;
  }
}

async function handleImportedDevBook(bookId: string) {
  await loadLibrary(false);
  await openBook(bookId);
}

function coverUrl(book: LibraryBookSummary) {
  if (!book.coverPath) return undefined;
  if (isTauri()) return convertFileSrc(book.coverPath);
  if (isWebWasmMode || book.coverPath.startsWith("blob:") || book.coverPath.startsWith("data:")) {
    return book.coverPath;
  }
  return staticUrl(book.coverPath);
}

const headerBook = computed(() => openingSummary.value || currentBook.value || books.value.find((book) => book.id === openingBookId.value) || null);
const headerCoverUrl = computed(() => headerBook.value ? coverUrl(headerBook.value) || "" : "");
const headerCoverKey = computed(() => headerBook.value ? `${headerBook.value.id}:${headerCoverUrl.value}` : "");

async function saveProgress(offset: number, chapter: string | null, seconds: number) {
  if (!currentBook.value) return;
  try {
    const summary = await readerRequest<LibraryBookSummary>("reader_progress", {
      id: currentBook.value.id,
      offset,
      total: sessionState.value?.plan.prepared.mapping.origins.length
        || sessionState.value?.plan.units[sessionState.value.plan.units.length - 1]?.anchor.char_range[1]
        || cachedAnalysisCharCount
        || currentBook.value.totalCharacters,
      chapter,
      seconds,
    });
    currentBook.value = markRaw({ ...currentBook.value, ...summary });
  } catch (error) {
    // 进度保存失败仅记录告警，避免打断当前阅读。
    console.warn("保存阅读进度失败：", error);
  }
}

async function leaveReader() {
  ++openGeneration;
  clearRevealFallback();
  view.value = "library";
  readerPreparing.value = false;
  readerVisible.value = false;
  readerViewportRange.value = null;
  progressTransitioning.value = false;
  openingBookId.value = null;
  openingSummary.value = null;
  currentBook.value = null;
  currentDocument.value = null;
  selections.value = [];
  let closeError = "";
  try { await closeSession(); }
  catch (error) { closeError = error instanceof Error ? error.message : String(error); }
  void loadLibrary(false);
  if (closeError) libraryError.value = closeError;
}

function appearanceUpdated(value: ReaderAppearance) {
  appearance.value = value;
  localStorage.setItem("readux.reader.appearance", JSON.stringify(value));
  localStorage.setItem("readux.reader.ruby-default-migrated", "1");
  localStorage.setItem("readux.reader.margin-default-migrated", "1");
}

onMounted(() => {
  try {
    const saved = localStorage.getItem("readux.reader.appearance");
    if (saved) {
      const parsed = JSON.parse(saved) as Partial<ReaderAppearance>;
      let mutated = false;
      if (!localStorage.getItem("readux.reader.ruby-default-migrated")) {
        if (parsed.rubyMode === "all") {
          parsed.rubyMode = "author";
          mutated = true;
        }
        localStorage.setItem("readux.reader.ruby-default-migrated", "1");
      }
      if (!localStorage.getItem("readux.reader.margin-default-migrated")) {
        if (parsed.pageMarginX === 56) {
          parsed.pageMarginX = DEFAULT_READER_APPEARANCE.pageMarginX;
          mutated = true;
        }
        if (parsed.pageMarginY === 44) {
          parsed.pageMarginY = DEFAULT_READER_APPEARANCE.pageMarginY;
          mutated = true;
        }
        localStorage.setItem("readux.reader.margin-default-migrated", "1");
      }
      if (mutated) {
        localStorage.setItem("readux.reader.appearance", JSON.stringify({ ...DEFAULT_READER_APPEARANCE, ...parsed }));
      }
      appearance.value = normalizeAppearance({ ...DEFAULT_READER_APPEARANCE, ...parsed });
    } else {
      localStorage.setItem("readux.reader.ruby-default-migrated", "1");
      localStorage.setItem("readux.reader.margin-default-migrated", "1");
    }
  } catch { /* 使用默认排版 */ }
  void loadLibrary();
});

onBeforeUnmount(() => {
  clearRevealFallback();
  void closeSession();
});
</script>

<template>
  <div class="reader-app">
    <AppHeader
      ref="headerRef"
      animate-identity
      taskbar-icon
      :show-back="view !== 'library'"
      :collapse-brand="headerReading"
      :reading-mode="headerReading"
      :overlay-mode="headerReading && readerVisible && appearance.viewMode === 'paged' && pagedChromeState.overlayMode"
      :overlay-hidden="headerReading && readerVisible && appearance.viewMode === 'paged' && pagedChromeState.overlayMode && !pagedChromeState.visible"
      :title-clickable="headerReading && readerVisible && appearance.viewMode === 'paged'"
      :back-label="'返回书架'"
      :title="headerReading ? openingSummary?.title || currentBook?.title || currentDocument?.metadata.title || '文本阅读' : ''"
      :description="headerReading ? currentDocument?.metadata.author || headerBook?.author || '' : '日语生肉阅读助手'"
      :cover-src="headerCoverUrl"
      :cover-key="headerCoverKey"
      @back="view === 'annotation' ? view = 'library' : void leaveReader()"
      @title-click="handleHeaderTitleClick"
      @chrome-enter="notifyHeaderChromeHover('enter')"
      @chrome-leave="notifyHeaderChromeHover('leave')"
    >
      <template #actions>
        <div id="reader-header-actions" v-show="readerVisible" />
        <WebWorkspaceControls
          v-if="isWebWasmMode"
          :active-book-id="currentBook?.id || null"
          :active-book-title="currentBook?.title || null"
          @imported-book="void handleImportedDevBook($event)"
        />
        <button v-if="isTauri() && view === 'library'" class="grammar-guide-header" type="button" :disabled="!!openingBookId" @click="annotate()">
          <ListChecks :size="16" aria-hidden="true" />消歧标注
        </button>
        <button v-if="view === 'library'" class="grammar-guide-header" type="button" @click="grammarGuideOpen = true">
          <BookMarked :size="16" aria-hidden="true" />
          <span>语法指南</span>
        </button>
      </template>
    </AppHeader>
    <input
      v-if="isWebWasmMode"
      ref="webBookInput"
      type="file"
      accept=".epub,.mobi,.azw3,.azw,.prc,.fb2,.txt,.md,.markdown,.html,.htm,.xhtml"
      style="display: none"
      @change="void handleWebBookUpload($event)"
    />
    <RuntimeErrorBoundary
      :reset-key="view"
      :can-return-home="view !== 'library'"
      @return-home="view === 'annotation' ? (view = 'library') : void leaveReader()"
    >
    <AnnotationWorkspace v-if="view === 'annotation'" :books="books" :initial-book="annotationBook" />
    <LibraryHome
      v-if="view === 'library'"
      :books="books"
      :loading="libraryLoading"
      :importing="importing"
      :opening-book-id="openingBookId"
      :error="libraryError || null"
      :library-path="libraryPath"
      :cover-url="coverUrl"
      :desktop="isTauri()"
      :can-import="isTauri() || isWebWasmMode"
      @import="void importEpub()"
      @open="void openBook($event)"
      @annotate="annotate"
      @input="openTextInput"
      @reveal="void revealLibrary()"
      @reveal-book="void revealBook($event)"
      @remove="void removeBook($event)"
      @update-organization="handleOrganization"
      @reset-progress="void resetProgress($event)"
    />

    <AnalysisProgressPanel
      v-if="view === 'reader' && readerAnalysisActive"
      compact
      :active="true"
      :progress="readerProgress"
      :status="readerBarStatus"
      :error="readerAnalysisError"
      :retrying="sessionControlling > 0"
      @continue="void session.control('continue_document')"
      @retry="void session.control('retry_document', { unit_id: null })"
    />

    <Transition name="analysis-view" :css="!progressTransitioning">
    <ReaderHost
      v-if="view === 'reader' && currentDocument && sessionState && readerVisible"
      :reader-document="currentDocument"
      :session="sessionState"
      :book="currentBook"
      :resources="currentBook?.resources || []"
      :appearance="appearance"
      :initial-offset="currentBook?.progressOffset || 0"
      :selections="selections"
      :retrying="sessionControlling > 0"
      :book-info-trigger="bookInfoTrigger"
      :chrome-hover-tick="chromeHoverTick"
      @back="void leaveReader()"
      @progress="saveProgress"
      @update-appearance="appearanceUpdated"
      @continue="void session.control('continue_document')"
      @range="void session.control('request_range', { range: $event })"
      @viewport-range="readerViewportRange = $event"
      @retry="void session.control('retry_document', { unit_id: $event || null })"
      @sync="void session.synchronize().catch(() => undefined)"
      @save-selection="saveSelection"
      @remove-selection="removeSelection"
      @clear-selections="clearSelections"
      @update-selection="updateSelection"
      @export-selections="exportSelections"
      @page-turn="(dir, dur) => headerRef?.triggerPageTurn(dir, dur)"
      @page-turn-scrub="(dir, p) => headerRef?.scrubPageTurn(dir, p)"
      @page-turn-settle="(dir, ok, dur) => headerRef?.settlePageTurn(dir, ok, dur)"
      @chrome-state-change="pagedChromeState = $event"
    />
    </Transition>

    <main v-if="view === 'reader' && !readerVisible" class="reader-preparing">
      <div class="reader-preparing__identity">
        <div v-if="openingSummary || currentBook" class="reader-preparing__cover">
          <img v-if="coverUrl((openingSummary || currentBook)!)" :src="coverUrl((openingSummary || currentBook)!)" alt="" />
          <BookMarked v-else :size="34" aria-hidden="true" />
        </div>
        <ReaderOpeningMark v-else />
        <div class="reader-preparing__copy">
          <strong>{{ openingSummary?.title || currentBook?.title || currentDocument?.metadata.title || "文本阅读" }}</strong>
          <span v-if="openingSummary?.author || currentBook?.author">{{ openingSummary?.author || currentBook?.author }}</span>
          <small v-if="openingSummary || currentBook">{{ (openingSummary || currentBook)!.chapterCount }} 章 · {{ (openingSummary || currentBook)!.totalCharacters.toLocaleString("zh-CN") }} 字</small>
        </div>
      </div>
    </main>
    </RuntimeErrorBoundary>

    <ReaderSurface :show="textInputOpen" variant="modal" title="打开文本" @close="textInputOpen = false">
      <div class="text-input-panel">
        <textarea v-model="textDraft" autofocus placeholder="粘贴日文正文或 Markdown" />
        <p v-if="textError" class="text-input-panel__error">{{ textError }}</p>
        <button type="button" @click="void startText()">开始阅读</button>
      </div>
    </ReaderSurface>
    <GrammarGuidePanel :show="grammarGuideOpen" @close="grammarGuideOpen = false" />
  </div>
</template>

<style scoped>
.reader-app { display: flex; min-height: 0; height: 100vh; flex-direction: column; overflow: hidden; background: var(--bg-primary); }
.grammar-guide-header { display: inline-flex; align-items: center; gap: 7px; min-height: 34px; padding: 0 10px; border: 1px solid var(--border-color); border-radius: 5px; background: var(--bg-primary); color: var(--text-secondary); cursor: pointer; font-size: 12px; }
.grammar-guide-header:hover { border-color: var(--accent-color); color: var(--accent-color); }
.reader-preparing { display: flex; width: 100%; min-height: 0; flex: 1; flex-direction: column; align-items: center; justify-content: center; padding: 36px 24px 64px; background: var(--bg-primary); }
.reader-preparing__identity { display: flex; align-items: center; gap: 22px; max-width: min(560px, 100%); color: var(--text-primary); }
.reader-preparing__cover { position: relative; display: grid; width: 86px; aspect-ratio: 3 / 4; flex: 0 0 auto; place-items: center; border: 1px solid var(--border-color); border-radius: 4px; background: var(--accent-light); color: var(--accent-color); view-transition-name: book-cover; }
.reader-preparing__cover::before { position: absolute; inset: -20px; border-radius: 50%; background: color-mix(in srgb, var(--accent-color) 12%, transparent); content: ""; animation: analysis-cover-halo 360ms cubic-bezier(0, 0, .2, 1) both; }
.reader-preparing__cover img { position: relative; width: 100%; height: 100%; border-radius: inherit; object-fit: cover; }
.reader-preparing__copy { display: flex; min-width: 0; flex-direction: column; animation: analysis-content-enter 220ms 60ms cubic-bezier(0, 0, .2, 1) both; }
.reader-preparing__copy > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.reader-preparing__copy strong { font-size: 1.08rem; }
.reader-preparing__copy span { color: var(--text-secondary); font-size: .82rem; }
.reader-preparing__copy small { color: var(--text-muted); font-size: .72rem; }
.analysis-view-enter-active { transition: opacity 200ms ease, transform 200ms cubic-bezier(0, 0, .2, 1); }
.analysis-view-enter-from { opacity: 0; transform: translateY(12px); }
@keyframes analysis-cover-halo { from { opacity: .7; transform: scale(.55); } to { opacity: 0; transform: scale(1); } }
@keyframes analysis-content-enter { from { opacity: 0; transform: translateY(8px); } to { opacity: 1; transform: translateY(0); } }
@media (prefers-reduced-motion: reduce) { .reader-preparing__cover::before { display: none; } .reader-preparing__copy { animation: none; } .analysis-view-enter-active { transition: none; } }
@media (max-width: 640px) { .reader-preparing__cover { width: 72px; } .reader-preparing__identity { gap: 16px; } }
.text-input-panel { display: flex; gap: 12px; padding: 6px 18px 20px; flex-direction: column; }
.text-input-panel textarea { min-height: 260px; resize: vertical; padding: 12px; border: 1px solid var(--border-color); border-radius: var(--radius-sm); background: var(--bg-secondary); color: var(--text-primary); font: 1rem/1.7 var(--font-ja); }
.text-input-panel button { align-self: flex-end; padding: 8px 15px; border: 0; border-radius: var(--radius-sm); background: var(--accent-color); color: #fff; cursor: pointer; }
.text-input-panel__error { color: var(--novelty-high-text); font-size: .8rem; }
</style>

<style>
::view-transition-old(root), ::view-transition-new(root) { animation-duration: 200ms; }
::view-transition-group(book-cover) { z-index: 40; animation-duration: 300ms; animation-timing-function: cubic-bezier(.4, 0, .2, 1); }
::view-transition-old(book-cover), ::view-transition-new(book-cover) { height: 100%; overflow: clip; border-radius: 4px; mix-blend-mode: normal; }
::view-transition-group(reader-analysis-progress) { z-index: 50; animation-duration: 300ms; animation-timing-function: cubic-bezier(.4, 0, .2, 1); }
</style>
