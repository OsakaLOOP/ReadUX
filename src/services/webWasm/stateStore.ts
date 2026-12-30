// Web WASM 驱动层的运行时共享状态、本地持久化状态与书库资源 URL 映射。

import type { LibraryBook, LibraryBookSummary, LibraryResource } from "../../reader/library";
import type { DocumentUpdate } from "../../reader/session";
import {
  STATE_STORAGE_KEY,
  type StoredWebBook,
  type WebMountedDict,
  type WebPersistedState,
  type WebSession,
  type WorkerRpcSlot,
} from "./types";

export const webWasmRuntime = {
  dictSlot: null as WorkerRpcSlot | null,
  analysisSlots: [] as WorkerRpcSlot[],
  analysisReadyPromise: null as Promise<{
    status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
    cachedUnidic?: { cwj: boolean; csj: boolean };
  }> | null,
  dictReadyPromise: null as Promise<{
    dicts: WebMountedDict[];
  }> | null,
  runtimeReadyPromise: null as Promise<{
    status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
    dicts: WebMountedDict[];
    cachedUnidic?: { cwj: boolean; csj: boolean };
  }> | null,
  sessionSeq: 0,
  sessions: new Map<string, WebSession>(),
  sessionSubscribers: new Map<string, Set<(update: DocumentUpdate) => void>>(),
  bookObjectUrls: new Map<string, string[]>(),
  coverObjectUrls: new Map<string, string>(),
  mountedDictsCache: [] as WebMountedDict[],
  currentDictSignatureStr: "",
  runtimeStatusCache: { unidic_cwj_loaded: false, unidic_csj_loaded: false },
  cachedUnidicInOpfs: { cwj: false, csj: false },
  backgroundUnidicLoadPromise: null as Promise<boolean> | null,
  devUnidicLoadAttempted: false,
  devUnidicLoadPromise: null as Promise<boolean> | null,
  scheduleSessionPumpHook: null as ((session: WebSession) => void) | null,
  upgradeLightweightUnitsHook: null as (() => Promise<void>) | null,
  refreshActiveSessionsLookupHook: null as (() => Promise<void>) | null,
};

export function registerSessionPumpHook(fn: (session: WebSession) => void): void {
  webWasmRuntime.scheduleSessionPumpHook = fn;
}

export function registerUpgradeLightweightUnitsHook(fn: () => Promise<void>): void {
  webWasmRuntime.upgradeLightweightUnitsHook = fn;
}

export function registerRefreshActiveSessionsLookupHook(fn: () => Promise<void>): void {
  webWasmRuntime.refreshActiveSessionsLookupHook = fn;
}

const listeners = new Set<() => void>();
export function subscribeWebDriver(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
export function notifyListeners() {
  for (const fn of listeners) fn();
}

/** 订阅指定会话的实时增量推流（替代轮询，直接接入前端 `enqueueChannelUpdate` 帧合并通道）。 */
export function subscribeWebSessionUpdates(
  sessionId: string,
  listener: (update: DocumentUpdate) => void,
): () => void {
  let set = webWasmRuntime.sessionSubscribers.get(sessionId);
  if (!set) {
    set = new Set();
    webWasmRuntime.sessionSubscribers.set(sessionId, set);
  }
  set.add(listener);
  const session = webWasmRuntime.sessions.get(sessionId);
  if (session && !session.paused && !session.closed) {
    webWasmRuntime.scheduleSessionPumpHook?.(session);
  }
  return () => {
    const bucket = webWasmRuntime.sessionSubscribers.get(sessionId);
    if (!bucket) return;
    bucket.delete(listener);
    if (bucket.size === 0) webWasmRuntime.sessionSubscribers.delete(sessionId);
  };
}

export function emitSessionUpdate(sessionId: string, update: DocumentUpdate) {
  const subs = webWasmRuntime.sessionSubscribers.get(sessionId);
  if (!subs || subs.size === 0) return;
  for (const fn of subs) {
    try {
      fn(update);
    } catch {
      /* 单个订阅方异常不影响推流 */
    }
  }
}

export function getMountedDictsSnapshot(): WebMountedDict[] {
  return webWasmRuntime.mountedDictsCache;
}

export function getWasmStatusSnapshot() {
  return { ...webWasmRuntime.runtimeStatusCache, dicts: webWasmRuntime.mountedDictsCache };
}

export function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const arr = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
  return arr;
}

export function getSavedDictionaryOrder(): string[] {
  try {
    const parsed = JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]");
    return Array.isArray(parsed) ? parsed.filter((n): n is string => typeof n === "string") : [];
  } catch {
    return [];
  }
}


export function loadState(): WebPersistedState {
  try {
    const raw = localStorage.getItem(STATE_STORAGE_KEY);
    if (raw) return JSON.parse(raw) as WebPersistedState;
  } catch {
    /* ignore */
  }
  return {
    selections: [],
    words: {},
    pendingOutbox: { vocab: {}, progress: {}, selections: [], syncCursor: "0" },
  };
}

export function saveState(state: WebPersistedState) {
  localStorage.setItem(STATE_STORAGE_KEY, JSON.stringify(state));
}

export function releaseBookUrls(bookId: string) {
  const prev = webWasmRuntime.bookObjectUrls.get(bookId);
  if (prev) {
    for (const url of prev) URL.revokeObjectURL(url);
    webWasmRuntime.bookObjectUrls.delete(bookId);
  }
  const cover = webWasmRuntime.coverObjectUrls.get(bookId);
  if (cover) {
    URL.revokeObjectURL(cover);
    webWasmRuntime.coverObjectUrls.delete(bookId);
  }
}

export function resolveStoredCoverUrl(stored: StoredWebBook): string | null {
  const existing = webWasmRuntime.coverObjectUrls.get(stored.summary.id);
  if (existing) return existing;
  const candidate =
    stored.resources.find((r) => r.mediaType.startsWith("image/") && /cover|hyoushi|表紙/i.test(r.href))
    ?? stored.resources.find((r) => r.mediaType.startsWith("image/"));
  if (!candidate) return null;
  const url = URL.createObjectURL(new Blob([candidate.bytes], { type: candidate.mediaType || "image/jpeg" }));
  webWasmRuntime.coverObjectUrls.set(stored.summary.id, url);
  return url;
}

export function hydrateBookSummary(stored: StoredWebBook): LibraryBookSummary {
  const coverPath = resolveStoredCoverUrl(stored);
  return {
    ...stored.summary,
    coverPath: coverPath ?? stored.summary.coverPath,
  };
}

export function hydrateLibraryBook(stored: StoredWebBook): LibraryBook {
  const prev = webWasmRuntime.bookObjectUrls.get(stored.summary.id);
  if (prev) {
    for (const url of prev) URL.revokeObjectURL(url);
    webWasmRuntime.bookObjectUrls.delete(stored.summary.id);
  }
  const urls: string[] = [];
  const resources: LibraryResource[] = stored.resources.map((res) => {
    const url = URL.createObjectURL(new Blob([res.bytes], { type: res.mediaType || "application/octet-stream" }));
    urls.push(url);
    return {
      href: res.href,
      path: url,
      mediaType: res.mediaType,
      width: res.width,
      height: res.height,
    };
  });
  webWasmRuntime.bookObjectUrls.set(stored.summary.id, urls);
  const summary = hydrateBookSummary(stored);
  return {
    ...summary,
    markdown: stored.markdown,
    chapterTitles: stored.chapterTitles,
    resources,
    warnings: stored.warnings,
    libraryPath: "opfs://readux/books",
    richAst: stored.richAst,
  };
}

