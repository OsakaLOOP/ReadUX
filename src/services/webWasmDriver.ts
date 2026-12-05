/**
 * 正式静态 Web 驱动层（WebWasmCloudDriver）。
 * - 双/多 Worker 职责正交隔离：
 *   1) 专用 `Dict/Interactive Worker` 独占 OPFS `.kdict` 句柄与三层侧车缓存，保障点词/搜词毫秒级响应；
 *   2) `Analysis Worker Pool`（1..3 个轻量实例）不挂载 `.kdict`，通过 `MessageChannel` 直连 Dict Worker
 *      拉取冷态缺失词元数据，实现多核并行分析与接近桌面原生的吞吐。
 * - 事件驱动微批推流 + `rangeEpoch` 视口抢占（对齐桌面 Tauri Channel，移除轮询与 1200ms 冷却锁）。
 * - IndexedDB `unit_cache` 使用浏览器原生 Gzip 流式压缩与批量单事务落盘（~160–210 KB/单元）。
 */

import type { DictEntry, DictionaryLookup, DictionarySettings } from "../types";
import type { RichBookAst } from "../reader/ast/types";
import type { LibraryBook, LibraryBookSummary, LibraryResource } from "../reader/library";
import type { DocumentPlan, DocumentUpdate, UnitUpdate } from "../reader/session";
import type { RegisterPolicy, UnifiedDocument } from "../types/nlp";
import type { SavedSelection } from "../types/reader";
import { syncPushAndPull, submitInferenceTicket, getAuthToken, type InferenceTicketRecord } from "./webBackend";

export interface ParagraphFingerprintDto {
  para_index: number;
  char_range: [number, number];
  norm_char_len: number;
  para_sha256: string;
  para_simhash_hex: string;
}

export interface SimhashAdvisoryReport {
  totalParagraphs: number;
  exactSha256Matched: number;
  simhashMatchedCount: number;
  similarityRatio: number;
  candidateHint: { bookGroupId: string; versionLabel: string; sourceHint: string } | null;
  unmatchedParagraphs: Array<{
    paraIndex: number;
    paraSha256: string;
    paraSimhashHex: string;
    normalizedText: string;
    tokenEstimate: number;
  }>;
}

export interface WebMountedDict {
  bundle_id: string;
  source_name: string;
  display_name: string;
  canonical_count: number;
  alias_count: number;
  block_count: number;
  fileName: string;
  isFallback?: boolean;
}

export interface DevResourcesSummary {
  frozenStoreAvailable: boolean;
  dicts: Array<{ name: string; size: number }>;
  unidic: Array<{ register: "cwj" | "csj"; name: string; size: number }>;
  epubs: Array<{
    id: string;
    title: string;
    author: string;
    totalCharacters: number;
    size: number;
    frozenUnits: number;
  }>;
}

interface UnitIdentityDto {
  unit_id: string;
  unit_index: number;
  text_sha256: string;
  routing_digest: string;
}

interface StoredWebBook {
  summary: LibraryBookSummary;
  markdown: string;
  chapterTitles: string[];
  warnings: string[];
  richAst?: RichBookAst;
  resources: Array<{
    href: string;
    mediaType: string;
    width?: number;
    height?: number;
    bytes: ArrayBuffer;
  }>;
  fingerprints?: ParagraphFingerprintDto[];
  advisory?: SimhashAdvisoryReport;
}

interface WebPersistedState {
  selections: SavedSelection[];
  words: Record<string, { known: boolean; exposures: number; updatedAt: string }>;
  pendingOutbox: {
    vocab: Record<string, { known: boolean; exposuresDelta: number; updatedAt: string }>;
    progress: Record<string, { offset: number; percent: number; chapter: string | null; secondsDelta: number; updatedAt: string }>;
    selections: Array<SavedSelection & { id: string; deleted?: boolean; updatedAt: string }>;
    syncCursor: string;
  };
}

interface FrozenManifest {
  version: string;
  prefixLen: number;
  sha256Base: string;
  simhashIndex?: string;
}

interface FrozenShaBucketEntry {
  packUrl: string;
  unidicKey?: string;
  externalKey?: string;
}

interface FrozenSimhashBucket {
  books: Record<string, { versionLabel: string; sourceHint: string }>;
  buckets: Record<string, Array<{ bookGroupId: string; simhashHex: string }>>;
}

interface FrozenUnitPayload {
  found: boolean;
  externalBytes: Uint8Array | null;
  externalModel: string | null;
  unidicBytes: Uint8Array | null;
}

type UnidicTier = "frozen" | "browser" | "light";

interface CachedUnitRecord {
  cacheKey: string;
  unidicTier: UnidicTier;
  usedExternal: boolean;
  accessedAt: number;
  /** v3 紧凑 Gzip 二进制载荷（~160–210 KB/单元） */
  gzipPayload?: ArrayBuffer;
  /** 兼容旧版未压缩记录 */
  unit?: UnitUpdate;
}

interface WebSession {
  id: string;
  documentId: string;
  policy: RegisterPolicy;
  plan: DocumentPlan;
  totalPreparedChars: number;
  text: string;
  unitIdentities: Map<string, UnitIdentityDto>;
  unitIndexById: Map<string, number>;
  fingerprints: ParagraphFingerprintDto[];
  frozenHits: Map<string, FrozenShaBucketEntry>;
  units: Map<string, UnitUpdate>;
  unitTiers: Map<string, UnidicTier>;
  inflightUnits: Map<string, Promise<UnitUpdate>>;
  workerPlanHandles: Map<number, string>;
  workerPlanOpening: Map<number, Promise<string>>;
  revision: number;
  range: [number, number];
  rangeEpoch: number;
  paused: boolean;
  closed: boolean;
  bgScheduled: boolean;
  bgPendingBatch: UnitUpdate[];
  bgBatchTimer: ReturnType<typeof setTimeout> | null;
}

const DB_NAME = "readux-web-vault.v1";
const DB_VERSION = 2;
const BOOK_STORE = "books";
const UNIT_CACHE_STORE = "unit_cache";
const UNIT_CACHE_SCHEMA = "wasm-unit-slim.v3";
const UNIT_CACHE_MAX_ENTRIES = 2500;
const STATE_STORAGE_KEY = "readux.web-wasm-state.v1";
const BG_PUSH_BATCH_SIZE = 4;
const BG_PUSH_FLUSH_MS = 80;
const IDB_WRITE_BATCH_SIZE = 12;
const IDB_WRITE_DEBOUNCE_MS = 400;

interface WorkerRpcSlot {
  index: number;
  worker: Worker;
  rpcSeq: number;
  pending: Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>;
  inFlightCount: number;
  ready: boolean;
}

let dictSlot: WorkerRpcSlot | null = null;
const analysisSlots: WorkerRpcSlot[] = [];
let runtimeReadyPromise: Promise<{
  status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
  dicts: WebMountedDict[];
  cachedUnidic?: { cwj: boolean; csj: boolean };
}> | null = null;

let sessionSeq = 0;
const sessions = new Map<string, WebSession>();
const sessionSubscribers = new Map<string, Set<(update: DocumentUpdate) => void>>();
const bookObjectUrls = new Map<string, string[]>();
const coverObjectUrls = new Map<string, string>();
let mountedDictsCache: WebMountedDict[] = [];
let currentDictSignatureStr = "";
let runtimeStatusCache: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean } = {
  unidic_cwj_loaded: false,
  unidic_csj_loaded: false,
};
let cachedUnidicInOpfs: { cwj: boolean; csj: boolean } = { cwj: false, csj: false };
let backgroundUnidicLoadPromise: Promise<boolean> | null = null;
let devUnidicLoadAttempted = false;
let devUnidicLoadPromise: Promise<boolean> | null = null;

const listeners = new Set<() => void>();
export function subscribeWebDriver(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
function notifyListeners() {
  for (const fn of listeners) fn();
}

/** 订阅指定会话的实时增量推流（替代轮询，直接接入前端 `enqueueChannelUpdate` 帧合并通道）。 */
export function subscribeWebSessionUpdates(
  sessionId: string,
  listener: (update: DocumentUpdate) => void,
): () => void {
  let set = sessionSubscribers.get(sessionId);
  if (!set) {
    set = new Set();
    sessionSubscribers.set(sessionId, set);
  }
  set.add(listener);
  const session = sessions.get(sessionId);
  if (session && !session.paused && !session.closed) {
    scheduleSessionPump(session);
  }
  return () => {
    const bucket = sessionSubscribers.get(sessionId);
    if (!bucket) return;
    bucket.delete(listener);
    if (bucket.size === 0) sessionSubscribers.delete(sessionId);
  };
}

function emitSessionUpdate(sessionId: string, update: DocumentUpdate) {
  const subs = sessionSubscribers.get(sessionId);
  if (!subs || subs.size === 0) return;
  for (const fn of subs) {
    try {
      fn(update);
    } catch {
      /* 单个订阅方异常不影响推流 */
    }
  }
}

function computeAnalysisPoolSize(): number {
  const cores = typeof navigator !== "undefined" ? navigator.hardwareConcurrency || 4 : 2;
  return Math.max(1, Math.min(3, Math.floor(cores / 2)));
}

function createWorkerSlot(index: number, worker: Worker): WorkerRpcSlot {
  const slot: WorkerRpcSlot = {
    index,
    worker,
    rpcSeq: 0,
    pending: new Map(),
    inFlightCount: 0,
    ready: false,
  };
  worker.onmessage = (event: MessageEvent<{ id: number; ok: boolean; result?: unknown; error?: string }>) => {
    const { id, ok, result, error } = event.data;
    const entry = slot.pending.get(id);
    if (!entry) return;
    slot.pending.delete(id);
    slot.inFlightCount = Math.max(0, slot.inFlightCount - 1);
    if (ok) entry.resolve(result);
    else entry.reject(new Error(error || "WASM Worker 执行失败"));
  };
  worker.onerror = (event) => {
    const err = new Error(event.message || "WASM Worker 异常");
    for (const [, entry] of slot.pending) {
      entry.reject(err);
    }
    slot.pending.clear();
    slot.inFlightCount = 0;
    slot.ready = false;
  };
  return slot;
}

function callSlot<T>(
  slot: WorkerRpcSlot,
  method: string,
  params: Record<string, unknown> = {},
  transfer: Transferable[] = [],
): Promise<T> {
  const id = ++slot.rpcSeq;
  slot.inFlightCount += 1;
  return new Promise<T>((resolve, reject) => {
    slot.pending.set(id, {
      resolve: resolve as (v: unknown) => void,
      reject,
    });
    try {
      slot.worker.postMessage({ id, method, params }, transfer);
    } catch (err) {
      slot.pending.delete(id);
      slot.inFlightCount = Math.max(0, slot.inFlightCount - 1);
      reject(err instanceof Error ? err : new Error(String(err)));
    }
  });
}

function ensureWorkersSpawned() {
  if (!dictSlot) {
    dictSlot = createWorkerSlot(
      -1,
      new Worker(new URL("../wasm/dict.worker.ts", import.meta.url), { type: "module" }),
    );
  }
  if (analysisSlots.length === 0) {
    const poolSize = computeAnalysisPoolSize();
    for (let i = 0; i < poolSize; i++) {
      analysisSlots.push(
        createWorkerSlot(
          i,
          new Worker(new URL("../wasm/analysis.worker.ts", import.meta.url), { type: "module" }),
        ),
      );
    }
  }
}

async function syncDictBootstrapToAnalysisPool(): Promise<void> {
  if (!dictSlot || analysisSlots.length === 0) return;
  const bootstrap = await callSlot<{
    dictNames: string[];
    dictSignature: string;
    exactIndexBytes: Uint8Array | null;
    warmMetaBytes: Uint8Array | null;
  }>(dictSlot, "get_analysis_bootstrap");

  currentDictSignatureStr = bootstrap.dictSignature || currentDictSignature();
  await Promise.all(
    analysisSlots.map((slot) => {
      const exactCopy = bootstrap.exactIndexBytes ? new Uint8Array(bootstrap.exactIndexBytes) : null;
      const warmCopy = bootstrap.warmMetaBytes ? new Uint8Array(bootstrap.warmMetaBytes) : null;
      const transfer: Transferable[] = [];
      if (exactCopy) transfer.push(exactCopy.buffer);
      if (warmCopy) transfer.push(warmCopy.buffer);
      return callSlot(
        slot,
        "configure_dict_snapshot",
        {
          dictNames: bootstrap.dictNames,
          dictSignature: bootstrap.dictSignature,
          exactIndexBytes: exactCopy,
          warmMetaBytes: warmCopy,
        },
        transfer,
      );
    }),
  );
}

export async function ensureWasmReady() {
  if (!runtimeReadyPromise) {
    ensureWorkersSpawned();
    const baseUrl = import.meta.env.BASE_URL || "/";
    const fallbackDictUrl = new URL("dicts/fallback-starter.kdict", new URL(baseUrl, location.href)).href;
    const devDictUrl = import.meta.env.DEV
      ? new URL("api/dev-resources/dict/shogakukan.kdict", new URL(baseUrl, location.href)).href
      : undefined;

    runtimeReadyPromise = (async () => {
      // 并行初始化 Dict Worker 与所有 Analysis Worker，并建立点对点 MessageChannel 直连端口
      const dictInitPromise = callSlot<{ dicts: WebMountedDict[]; dictSignature: string }>(dictSlot!, "init", {
        fallbackDictUrl,
        devDictUrl,
      });

      const analysisInitPromises = analysisSlots.map((slot) => {
        const channel = new MessageChannel();
        const attachDictPromise = dictInitPromise.then(() =>
          callSlot(dictSlot!, "attach_meta_port", { port: channel.port1 }, [channel.port1]),
        );
        const initSlotPromise = callSlot<{
          status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
          cachedUnidic?: { cwj: boolean; csj: boolean };
        }>(slot, "init", { dictPort: channel.port2, detectUnidic: slot.index === 0 }, [channel.port2]);
        return Promise.all([attachDictPromise, initSlotPromise]).then(([, res]) => {
          slot.ready = true;
          return res;
        });
      });

      const [dictRes, analysisResults] = await Promise.all([
        dictInitPromise,
        Promise.all(analysisInitPromises),
      ]);
      dictSlot!.ready = true;
      mountedDictsCache = dictRes.dicts;
      currentDictSignatureStr = dictRes.dictSignature || currentDictSignature();

      const primaryRes = analysisResults[0];
      if (primaryRes) {
        runtimeStatusCache = primaryRes.status;
        if (primaryRes.cachedUnidic) cachedUnidicInOpfs = primaryRes.cachedUnidic;
      }

      await syncDictBootstrapToAnalysisPool();
      notifyListeners();
      return {
        status: runtimeStatusCache,
        dicts: mountedDictsCache,
        cachedUnidic: cachedUnidicInOpfs,
      };
    })().catch((err) => {
      runtimeReadyPromise = null;
      throw err;
    });
  }
  return runtimeReadyPromise;
}

export function getMountedDictsSnapshot(): WebMountedDict[] {
  return mountedDictsCache;
}

export function getWasmStatusSnapshot() {
  return { ...runtimeStatusCache, dicts: mountedDictsCache };
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const arr = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
  return arr;
}

function getSavedDictionaryOrder(): string[] {
  try {
    const parsed = JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]");
    return Array.isArray(parsed) ? parsed.filter((n): n is string => typeof n === "string") : [];
  } catch {
    return [];
  }
}

// =============================
// IndexedDB 紧凑 Gzip 压缩缓存与批量写入
// =============================
const supportsCompressionStream =
  typeof CompressionStream !== "undefined" && typeof DecompressionStream !== "undefined";

async function gzipEncodeJson(value: unknown): Promise<ArrayBuffer | null> {
  if (!supportsCompressionStream) return null;
  try {
    const jsonBytes = new TextEncoder().encode(JSON.stringify(value));
    const stream = new Blob([jsonBytes]).stream().pipeThrough(new CompressionStream("gzip"));
    return await new Response(stream).arrayBuffer();
  } catch {
    return null;
  }
}

async function gzipDecodeJson<T>(buffer: ArrayBuffer): Promise<T | null> {
  if (!supportsCompressionStream) return null;
  try {
    const stream = new Blob([buffer]).stream().pipeThrough(new DecompressionStream("gzip"));
    const text = await new Response(stream).text();
    return JSON.parse(text) as T;
  } catch {
    return null;
  }
}

let idbPromise: Promise<IDBDatabase> | null = null;
let knownUnitCacheKeys: Set<string> | null = null;
let knownUnitCacheKeysPromise: Promise<Set<string>> | null = null;
let unitCacheWritesSincePrune = 0;

interface PendingUnitWrite {
  cacheKey: string;
  unidicTier: UnidicTier;
  usedExternal: boolean;
  accessedAt: number;
  unit: UnitUpdate;
}
const pendingIdbWrites = new Map<string, PendingUnitWrite>();
let idbFlushTimer: ReturnType<typeof setTimeout> | null = null;
let idbFlushing = false;

function openIdb(): Promise<IDBDatabase> {
  if (idbPromise) return idbPromise;
  idbPromise = new Promise<IDBDatabase>((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(BOOK_STORE)) {
        db.createObjectStore(BOOK_STORE, { keyPath: "summary.id" });
      }
      if (!db.objectStoreNames.contains(UNIT_CACHE_STORE)) {
        const store = db.createObjectStore(UNIT_CACHE_STORE, { keyPath: "cacheKey" });
        store.createIndex("accessedAt", "accessedAt", { unique: false });
      }
    };
    req.onsuccess = () => {
      const db = req.result;
      db.onclose = () => {
        idbPromise = null;
      };
      db.onversionchange = () => {
        db.close();
        idbPromise = null;
      };
      resolve(db);
    };
    req.onerror = () => {
      idbPromise = null;
      reject(req.error || new Error("无法打开浏览器本地书库 IndexedDB"));
    };
  });
  return idbPromise;
}

async function ensureKnownUnitCacheKeys(): Promise<Set<string>> {
  if (knownUnitCacheKeys) return knownUnitCacheKeys;
  if (knownUnitCacheKeysPromise) return knownUnitCacheKeysPromise;
  knownUnitCacheKeysPromise = (async () => {
    try {
      const db = await openIdb();
      const keys = await new Promise<IDBValidKey[]>((resolve) => {
        const tx = db.transaction(UNIT_CACHE_STORE, "readonly");
        const req = tx.objectStore(UNIT_CACHE_STORE).getAllKeys();
        req.onsuccess = () => resolve(req.result || []);
        req.onerror = () => resolve([]);
      });
      const set = new Set<string>();
      for (const k of keys) {
        if (typeof k === "string") set.add(k);
      }
      knownUnitCacheKeys = set;
      return set;
    } catch {
      knownUnitCacheKeys = new Set();
      return knownUnitCacheKeys;
    } finally {
      knownUnitCacheKeysPromise = null;
    }
  })();
  return knownUnitCacheKeysPromise;
}

function currentDictSignature(): string {
  return (
    currentDictSignatureStr ||
    mountedDictsCache
      .map((d) => d.bundle_id)
      .sort()
      .join(",")
  );
}

function buildUnitCacheKey(identity: UnitIdentityDto): string {
  return `${UNIT_CACHE_SCHEMA}|${identity.text_sha256}|${identity.routing_digest}|${currentDictSignature()}`;
}

function isCachedUnitCompatible(record: { unidicTier: UnidicTier }): boolean {
  const hasLoadedUnidic = runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded;
  if (record.unidicTier === "light" && hasLoadedUnidic) return false;
  return true;
}

async function decodeCachedUnitRecord(record: CachedUnitRecord): Promise<UnitUpdate | null> {
  if (record.gzipPayload) {
    return gzipDecodeJson<UnitUpdate>(record.gzipPayload);
  }
  return record.unit ?? null;
}

async function idbGetUnitCache(cacheKey: string): Promise<{ record: CachedUnitRecord; unit: UnitUpdate } | undefined> {
  const pending = pendingIdbWrites.get(cacheKey);
  if (pending) {
    return {
      record: {
        cacheKey: pending.cacheKey,
        unidicTier: pending.unidicTier,
        usedExternal: pending.usedExternal,
        accessedAt: pending.accessedAt,
      },
      unit: pending.unit,
    };
  }
  try {
    const keys = await ensureKnownUnitCacheKeys();
    if (!keys.has(cacheKey)) return undefined;
    const db = await openIdb();
    const record = await new Promise<CachedUnitRecord | undefined>((resolve) => {
      const tx = db.transaction(UNIT_CACHE_STORE, "readonly");
      const req = tx.objectStore(UNIT_CACHE_STORE).get(cacheKey);
      req.onsuccess = () => resolve(req.result as CachedUnitRecord | undefined);
      req.onerror = () => resolve(undefined);
    });
    if (!record || !isCachedUnitCompatible(record)) return undefined;
    const unit = await decodeCachedUnitRecord(record);
    if (!unit) return undefined;
    return { record, unit };
  } catch {
    return undefined;
  }
}

async function idbGetUnitCacheBatch(
  cacheKeys: string[],
): Promise<Map<string, { record: CachedUnitRecord; unit: UnitUpdate }>> {
  const out = new Map<string, { record: CachedUnitRecord; unit: UnitUpdate }>();
  if (cacheKeys.length === 0) return out;
  const needDb: string[] = [];
  for (const k of cacheKeys) {
    const pending = pendingIdbWrites.get(k);
    if (pending && isCachedUnitCompatible(pending)) {
      out.set(k, {
        record: {
          cacheKey: pending.cacheKey,
          unidicTier: pending.unidicTier,
          usedExternal: pending.usedExternal,
          accessedAt: pending.accessedAt,
        },
        unit: pending.unit,
      });
    } else {
      needDb.push(k);
    }
  }
  if (needDb.length === 0) return out;
  try {
    const known = await ensureKnownUnitCacheKeys();
    const hits = needDb.filter((k) => known.has(k));
    if (hits.length === 0) return out;
    const db = await openIdb();
    const rawRecords: Array<[string, CachedUnitRecord]> = [];
    await new Promise<void>((resolve) => {
      const tx = db.transaction(UNIT_CACHE_STORE, "readonly");
      const store = tx.objectStore(UNIT_CACHE_STORE);
      for (const k of hits) {
        const req = store.get(k);
        req.onsuccess = () => {
          const val = req.result as CachedUnitRecord | undefined;
          if (val && isCachedUnitCompatible(val)) rawRecords.push([k, val]);
        };
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    });
    const decoded = await Promise.all(
      rawRecords.map(async ([k, rec]) => {
        const unit = await decodeCachedUnitRecord(rec);
        return unit ? ([k, { record: rec, unit }] as const) : null;
      }),
    );
    for (const item of decoded) {
      if (item) out.set(item[0], item[1]);
    }
  } catch {
    /* ignore */
  }
  return out;
}

async function idbPruneUnitCacheIfNeeded(db: IDBDatabase): Promise<void> {
  try {
    const total = await new Promise<number>((resolve, reject) => {
      const tx = db.transaction(UNIT_CACHE_STORE, "readonly");
      const req = tx.objectStore(UNIT_CACHE_STORE).count();
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
    if (total <= UNIT_CACHE_MAX_ENTRIES) return;
    let toDelete = total - UNIT_CACHE_MAX_ENTRIES;
    await new Promise<void>((resolve) => {
      const tx = db.transaction(UNIT_CACHE_STORE, "readwrite");
      const index = tx.objectStore(UNIT_CACHE_STORE).index("accessedAt");
      const cursorReq = index.openCursor();
      cursorReq.onsuccess = () => {
        const cursor = cursorReq.result;
        if (!cursor || toDelete <= 0) return;
        if (typeof cursor.primaryKey === "string") {
          knownUnitCacheKeys?.delete(cursor.primaryKey);
        }
        cursor.delete();
        toDelete--;
        cursor.continue();
      };
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    });
  } catch {
    /* ignore */
  }
}

function enqueueIdbUnitWrite(item: PendingUnitWrite) {
  knownUnitCacheKeys?.add(item.cacheKey);
  pendingIdbWrites.set(item.cacheKey, item);
  if (pendingIdbWrites.size >= IDB_WRITE_BATCH_SIZE) {
    if (idbFlushTimer !== null) {
      clearTimeout(idbFlushTimer);
      idbFlushTimer = null;
    }
    void flushPendingIdbWrites();
    return;
  }
  if (idbFlushTimer === null) {
    idbFlushTimer = setTimeout(() => {
      idbFlushTimer = null;
      void flushPendingIdbWrites();
    }, IDB_WRITE_DEBOUNCE_MS);
  }
}

async function flushPendingIdbWrites(): Promise<void> {
  if (idbFlushing || pendingIdbWrites.size === 0) return;
  idbFlushing = true;
  try {
    while (pendingIdbWrites.size > 0) {
      const batch = [...pendingIdbWrites.values()].slice(0, IDB_WRITE_BATCH_SIZE);
      for (const item of batch) {
        pendingIdbWrites.delete(item.cacheKey);
      }
      const encoded: CachedUnitRecord[] = await Promise.all(
        batch.map(async (item) => {
          const gzipPayload = await gzipEncodeJson(item.unit);
          if (gzipPayload) {
            return {
              cacheKey: item.cacheKey,
              unidicTier: item.unidicTier,
              usedExternal: item.usedExternal,
              accessedAt: item.accessedAt,
              gzipPayload,
            };
          }
          return {
            cacheKey: item.cacheKey,
            unidicTier: item.unidicTier,
            usedExternal: item.usedExternal,
            accessedAt: item.accessedAt,
            unit: item.unit,
          };
        }),
      );
      const db = await openIdb();
      await new Promise<void>((resolve) => {
        const tx = db.transaction(UNIT_CACHE_STORE, "readwrite");
        const store = tx.objectStore(UNIT_CACHE_STORE);
        for (const rec of encoded) {
          store.put(rec);
        }
        tx.oncomplete = () => resolve();
        tx.onerror = () => resolve();
      });
      unitCacheWritesSincePrune += encoded.length;
      if (unitCacheWritesSincePrune >= 64) {
        unitCacheWritesSincePrune = 0;
        await idbPruneUnitCacheIfNeeded(db);
      }
    }
  } catch {
    /* ignore */
  } finally {
    idbFlushing = false;
  }
}

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", () => {
    void flushPendingIdbWrites();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") {
      void flushPendingIdbWrites();
      if (dictSlot?.ready) {
        void callSlot(dictSlot, "flush_warm_cache").catch(() => undefined);
      }
    }
  });
}

async function idbGetAllBooks(): Promise<StoredWebBook[]> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readonly");
    const req = tx.objectStore(BOOK_STORE).getAll();
    req.onsuccess = () => resolve((req.result as StoredWebBook[]) || []);
    req.onerror = () => reject(req.error);
  });
}

async function idbGetBook(id: string): Promise<StoredWebBook | undefined> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readonly");
    const req = tx.objectStore(BOOK_STORE).get(id);
    req.onsuccess = () => resolve(req.result as StoredWebBook | undefined);
    req.onerror = () => reject(req.error);
  });
}

async function idbPutBook(book: StoredWebBook): Promise<void> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readwrite");
    tx.objectStore(BOOK_STORE).put(book);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

async function idbDeleteBook(id: string): Promise<void> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readwrite");
    tx.objectStore(BOOK_STORE).delete(id);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

function loadState(): WebPersistedState {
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

function saveState(state: WebPersistedState) {
  localStorage.setItem(STATE_STORAGE_KEY, JSON.stringify(state));
}

function releaseBookUrls(bookId: string) {
  const prev = bookObjectUrls.get(bookId);
  if (prev) {
    for (const url of prev) URL.revokeObjectURL(url);
    bookObjectUrls.delete(bookId);
  }
  const cover = coverObjectUrls.get(bookId);
  if (cover) {
    URL.revokeObjectURL(cover);
    coverObjectUrls.delete(bookId);
  }
}

function resolveStoredCoverUrl(stored: StoredWebBook): string | null {
  const existing = coverObjectUrls.get(stored.summary.id);
  if (existing) return existing;
  const candidate =
    stored.resources.find((r) => r.mediaType.startsWith("image/") && /cover|hyoushi|表紙/i.test(r.href))
    ?? stored.resources.find((r) => r.mediaType.startsWith("image/"));
  if (!candidate) return null;
  const url = URL.createObjectURL(new Blob([candidate.bytes], { type: candidate.mediaType || "image/jpeg" }));
  coverObjectUrls.set(stored.summary.id, url);
  return url;
}

function hydrateBookSummary(stored: StoredWebBook): LibraryBookSummary {
  const coverPath = resolveStoredCoverUrl(stored);
  return {
    ...stored.summary,
    coverPath: coverPath ?? stored.summary.coverPath,
  };
}

function hydrateLibraryBook(stored: StoredWebBook): LibraryBook {
  const prev = bookObjectUrls.get(stored.summary.id);
  if (prev) {
    for (const url of prev) URL.revokeObjectURL(url);
    bookObjectUrls.delete(stored.summary.id);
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
  bookObjectUrls.set(stored.summary.id, urls);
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

function hammingHex(aHex: string, bHex: string): number {
  let x = BigInt(`0x${aHex}`) ^ BigInt(`0x${bHex}`);
  let n = 0;
  while (x > 0n) {
    n += Number(x & 1n);
    x >>= 1n;
  }
  return n;
}

let frozenManifestCache: Promise<FrozenManifest | null> | null = null;
async function loadFrozenManifest(): Promise<FrozenManifest | null> {
  if (!frozenManifestCache) {
    const base = import.meta.env.BASE_URL || "/";
    const url = new URL("frozen-v1/manifest.json", new URL(base, location.href)).href;
    frozenManifestCache = fetch(url)
      .then((res) => {
        if (!res.ok) return null;
        const ct = res.headers.get("content-type") || "";
        if (!ct.includes("application/json")) return null;
        return res.json() as Promise<FrozenManifest>;
      })
      .catch(() => null);
  }
  return frozenManifestCache;
}

const frozenPrefixCache = new Map<string, Record<string, FrozenShaBucketEntry>>();
async function fetchShaBucket(manifest: FrozenManifest, prefix: string): Promise<Record<string, FrozenShaBucketEntry>> {
  const cached = frozenPrefixCache.get(prefix);
  if (cached) return cached;
  const base = import.meta.env.BASE_URL || "/";
  const url = new URL(`${manifest.sha256Base}/${prefix}.idx.json`, new URL(base, location.href)).href;
  try {
    const res = await fetch(url);
    if (!res.ok) return {};
    const data = (await res.json()) as Record<string, FrozenShaBucketEntry>;
    frozenPrefixCache.set(prefix, data);
    return data;
  } catch {
    return {};
  }
}

async function matchFingerprintsAgainstFrozen(
  analysisText: string,
  fingerprints: ParagraphFingerprintDto[],
  unitIdentities?: UnitIdentityDto[],
): Promise<{ hits: Map<string, FrozenShaBucketEntry>; advisory: SimhashAdvisoryReport }> {
  const hits = new Map<string, FrozenShaBucketEntry>();
  const manifest = await loadFrozenManifest();
  if (manifest && fingerprints.length > 0) {
    const prefixes = [...new Set(fingerprints.map((fp) => fp.para_sha256.slice(0, manifest.prefixLen || 2)))];
    const buckets = await Promise.all(prefixes.map((p) => fetchShaBucket(manifest, p)));
    const prefixMap = new Map<string, Record<string, FrozenShaBucketEntry>>();
    prefixes.forEach((p, idx) => prefixMap.set(p, buckets[idx]));
    for (const fp of fingerprints) {
      const bucket = prefixMap.get(fp.para_sha256.slice(0, manifest.prefixLen || 2));
      const hit = bucket?.[fp.para_sha256];
      if (hit) hits.set(fp.para_sha256, hit);
    }
  }

  let unitExternalHits = 0;
  if (import.meta.env.DEV && unitIdentities && unitIdentities.length > 0) {
    try {
      const res = await fetch("/api/frozen/check", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          items: unitIdentities.slice(0, 512).map((u) => ({
            sha256: u.text_sha256,
            routing_digest: u.routing_digest,
          })),
        }),
      });
      if (res.ok) {
        const data = (await res.json()) as {
          hits?: Record<string, { hasExternal: boolean; externalModel: string | null; hasUnidic: boolean }>;
        };
        if (data.hits) {
          for (const u of unitIdentities) {
            if (data.hits[u.text_sha256]?.hasExternal) unitExternalHits++;
          }
        }
      }
    } catch {
      /* ignore */
    }
  }

  if (unitIdentities && unitIdentities.length > 0 && unitExternalHits === unitIdentities.length) {
    return {
      hits,
      advisory: {
        totalParagraphs: fingerprints.length,
        exactSha256Matched: fingerprints.length,
        simhashMatchedCount: 0,
        similarityRatio: 1,
        candidateHint: null,
        unmatchedParagraphs: [],
      },
    };
  }

  const chars = Array.from(analysisText);
  const unmatched = fingerprints.filter((fp) => !hits.has(fp.para_sha256));
  let simhashMatchedCount = 0;
  let candidateHint: SimhashAdvisoryReport["candidateHint"] = null;

  if (manifest?.simhashIndex && unmatched.length > 0) {
    try {
      const base = import.meta.env.BASE_URL || "/";
      const simRes = await fetch(new URL(manifest.simhashIndex, new URL(base, location.href)).href);
      if (simRes.ok) {
        const simIndex = (await simRes.json()) as FrozenSimhashBucket;
        const counts = new Map<string, number>();
        for (const fp of unmatched) {
          if (fp.norm_char_len < 12) continue;
          const hex = fp.para_simhash_hex.padStart(16, "0");
          const subkeys = [hex.slice(0, 4), hex.slice(4, 8), hex.slice(8, 12), hex.slice(12, 16)];
          const checkedBooks = new Set<string>();
          for (const sk of subkeys) {
            for (const entry of simIndex.buckets[sk] ?? []) {
              if (!checkedBooks.has(entry.bookGroupId) && hammingHex(hex, entry.simhashHex) <= 3) {
                checkedBooks.add(entry.bookGroupId);
                counts.set(entry.bookGroupId, (counts.get(entry.bookGroupId) ?? 0) + 1);
              }
            }
          }
          if (checkedBooks.size > 0) simhashMatchedCount++;
        }
        const best = [...counts.entries()].sort((a, b) => b[1] - a[1])[0];
        if (best && best[1] / Math.max(1, unmatched.length) >= 0.45) {
          const meta = simIndex.books[best[0]];
          if (meta) {
            candidateHint = { bookGroupId: best[0], ...meta };
          }
        }
      }
    } catch {
      /* ignore */
    }
  }

  const matchedCount = unitIdentities?.length
    ? Math.round((unitExternalHits / unitIdentities.length) * fingerprints.length)
    : hits.size;

  return {
    hits,
    advisory: {
      totalParagraphs: fingerprints.length,
      exactSha256Matched: matchedCount,
      simhashMatchedCount,
      similarityRatio: fingerprints.length ? (matchedCount + simhashMatchedCount) / fingerprints.length : 0,
      candidateHint,
      unmatchedParagraphs:
        unitIdentities?.length && unitExternalHits > 0
          ? []
          : unmatched.map((fp) => {
              const rawSlice = chars.slice(fp.char_range[0], fp.char_range[1]).join("");
              return {
                paraIndex: fp.para_index,
                paraSha256: fp.para_sha256,
                paraSimhashHex: fp.para_simhash_hex,
                normalizedText: rawSlice,
                tokenEstimate: Math.max(1, Math.ceil(fp.norm_char_len * 0.65)),
              };
            }),
    },
  };
}

const packJsonCache = new Map<string, Promise<Record<string, { unidic?: unknown; externalBase64?: string }>>>();
async function fetchPack(packUrl: string) {
  let p = packJsonCache.get(packUrl);
  if (!p) {
    const base = import.meta.env.BASE_URL || "/";
    const url = new URL(packUrl, new URL(base, location.href)).href;
    p = fetch(url)
      .then((res) => (res.ok ? res.json() : {}))
      .catch(() => ({}));
    packJsonCache.set(packUrl, p);
  }
  return p;
}

const frozenUnitCache = new Map<string, Promise<FrozenUnitPayload>>();
function frozenCacheKey(sha256: string, routingDigest: string) {
  return `${sha256}:${routingDigest}`;
}

async function prefetchFrozenUnits(items: Array<{ sha256: string; routing_digest: string }>) {
  if (!import.meta.env.DEV || !items.length) return;
  const missing = items.filter((item) => !frozenUnitCache.has(frozenCacheKey(item.sha256, item.routing_digest)));
  if (!missing.length) return;

  const resolvers = new Map<string, { resolve: (v: FrozenUnitPayload) => void }>();
  for (const item of missing) {
    const key = frozenCacheKey(item.sha256, item.routing_digest);
    frozenUnitCache.set(
      key,
      new Promise<FrozenUnitPayload>((resolve) => {
        resolvers.set(key, { resolve });
      }),
    );
  }

  try {
    for (let i = 0; i < missing.length; i += 32) {
      const batch = missing.slice(i, i + 32);
      const res = await fetch("/api/frozen/units", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ items: batch }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = (await res.json()) as {
        units?: Record<string, { found: boolean; externalBase64: string | null; externalModel: string | null; unidicBase64: string | null }>;
      };
      for (const item of batch) {
        const key = frozenCacheKey(item.sha256, item.routing_digest);
        const raw = data.units?.[item.sha256];
        const payload: FrozenUnitPayload = raw
          ? {
              found: Boolean(raw.found),
              externalBytes: raw.externalBase64 ? base64ToBytes(raw.externalBase64) : null,
              externalModel: raw.externalModel ?? null,
              unidicBytes: raw.unidicBase64 ? base64ToBytes(raw.unidicBase64) : null,
            }
          : { found: false, externalBytes: null, externalModel: null, unidicBytes: null };
        resolvers.get(key)?.resolve(payload);
      }
    }
  } catch {
    for (const item of missing) {
      const key = frozenCacheKey(item.sha256, item.routing_digest);
      resolvers.get(key)?.resolve({ found: false, externalBytes: null, externalModel: null, unidicBytes: null });
    }
  }
}

async function fetchFrozenUnit(sha256: string, routingDigest: string): Promise<FrozenUnitPayload> {
  const key = frozenCacheKey(sha256, routingDigest);
  const existing = frozenUnitCache.get(key);
  if (existing) return existing;
  if (!import.meta.env.DEV) {
    return { found: false, externalBytes: null, externalModel: null, unidicBytes: null };
  }
  await prefetchFrozenUnits([{ sha256, routing_digest: routingDigest }]);
  return frozenUnitCache.get(key) ?? { found: false, externalBytes: null, externalModel: null, unidicBytes: null };
}

/** 仅在主分析 Worker（index=0）后台异步加载 OPFS 全量 UniDic，绝不阻塞首屏与词典交互。 */
function triggerBackgroundOpfsUnidicLoad(): void {
  if (runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded) return;
  const reg: "cwj" | "csj" | null = cachedUnidicInOpfs.cwj ? "cwj" : cachedUnidicInOpfs.csj ? "csj" : null;
  if (!reg || backgroundUnidicLoadPromise || !analysisSlots[0]) return;

  backgroundUnidicLoadPromise = (async () => {
    try {
      const res = await callSlot<{
        loaded: boolean;
        status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
        cachedUnidic?: { cwj: boolean; csj: boolean };
      }>(analysisSlots[0], "ensure_cached_unidic", { register: reg });
      runtimeStatusCache = res.status;
      if (res.cachedUnidic) cachedUnidicInOpfs = res.cachedUnidic;
      notifyListeners();
      if (res.loaded) {
        void upgradeActiveLightweightUnits();
      }
      return Boolean(res.loaded);
    } catch {
      return false;
    } finally {
      backgroundUnidicLoadPromise = null;
    }
  })();
}

/** 后台 UniDic 就绪后，仅对活跃视口邻域内曾使用轻量切分的单元执行 `artifact_revision` 增量升级。 */
async function upgradeActiveLightweightUnits() {
  for (const session of sessions.values()) {
    if (session.closed || session.paused) continue;
    const [rStart, rEnd] = session.range;
    const winStart = Math.max(0, rStart - 4000);
    const winEnd = rEnd + 8000;
    const toUpgrade = session.plan.units.filter(
      (u) =>
        session.unitTiers.get(u.id) === "light"
        && u.anchor.char_range[1] > winStart
        && u.anchor.char_range[0] < winEnd,
    );
    if (toUpgrade.length === 0) continue;
    const upgraded: UnitUpdate[] = [];
    for (const u of toUpgrade) {
      if (session.closed) return;
      try {
        const next = await analyzeUnitForSession(session, u.id, { forceReanalyze: true, requirePrimaryWorker: true });
        upgraded.push(next);
      } catch {
        /* 忽略单单元升级异常 */
      }
    }
    if (upgraded.length > 0 && !session.closed) {
      flushBackgroundBatch(session);
      const baseRevision = session.revision;
      session.revision++;
      emitSessionUpdate(session.id, buildSessionDelta(session, baseRevision, upgraded));
    }
  }
}

export async function ensureDevUnidicLoaded(): Promise<boolean> {
  if (runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded) return true;
  if (!import.meta.env.DEV) return false;
  if (devUnidicLoadPromise) return devUnidicLoadPromise;
  if (devUnidicLoadAttempted) return false;

  devUnidicLoadAttempted = true;
  devUnidicLoadPromise = (async () => {
    try {
      await ensureWasmReady();
      const res = await callSlot<{ status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean } }>(
        analysisSlots[0],
        "fetch_and_load_unidic",
        { register: "cwj", url: "/api/dev-resources/unidic/cwj.dic" },
      );
      runtimeStatusCache = res.status;
      notifyListeners();
      void upgradeActiveLightweightUnits();
      return Boolean(res.status.unidic_cwj_loaded);
    } catch {
      return false;
    } finally {
      devUnidicLoadPromise = null;
    }
  })();
  return devUnidicLoadPromise;
}

export async function loadDevUnidic(register: "cwj" | "csj" = "cwj") {
  await ensureWasmReady();
  const res = await callSlot<{
    status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
    cachedUnidic?: { cwj: boolean; csj: boolean };
  }>(analysisSlots[0], "fetch_and_load_unidic", {
    register,
    url: `/api/dev-resources/unidic/${register}.dic`,
  });
  runtimeStatusCache = res.status;
  if (res.cachedUnidic) cachedUnidicInOpfs = res.cachedUnidic;
  notifyListeners();
  void upgradeActiveLightweightUnits();
  return res.status;
}

function pickAnalysisSlot(requirePrimary: boolean): WorkerRpcSlot {
  if (requirePrimary || analysisSlots.length === 1) {
    return analysisSlots[0];
  }
  let best = analysisSlots[0];
  for (let i = 1; i < analysisSlots.length; i++) {
    if (analysisSlots[i].inFlightCount < best.inFlightCount) {
      best = analysisSlots[i];
    }
  }
  return best;
}

async function ensurePlanHandleOnSlot(session: WebSession, slot: WorkerRpcSlot): Promise<string> {
  const existing = session.workerPlanHandles.get(slot.index);
  if (existing) return existing;
  const opening = session.workerPlanOpening.get(slot.index);
  if (opening) return opening;
  const p = callSlot<{ planHandle: string }>(slot, "open_plan", {
    analysisText: session.text,
    documentId: session.documentId,
    policy: session.policy,
    includePlan: false,
  })
    .then((res) => {
      session.workerPlanHandles.set(slot.index, res.planHandle);
      return res.planHandle;
    })
    .finally(() => {
      session.workerPlanOpening.delete(slot.index);
    });
  session.workerPlanOpening.set(slot.index, p);
  return p;
}

interface AnalyzeUnitOptions {
  forceReanalyze?: boolean;
  requirePrimaryWorker?: boolean;
  preferredSlot?: WorkerRpcSlot;
}

async function tryHydrateUnitFromIdb(session: WebSession, unitId: string): Promise<UnitUpdate | null> {
  const existing = session.units.get(unitId);
  if (existing && existing.stage === "complete") return existing;
  const identity = session.unitIdentities.get(unitId);
  if (!identity) return null;
  const cached = await idbGetUnitCache(buildUnitCacheKey(identity));
  if (!cached) return null;
  const hydrated: UnitUpdate = { ...cached.unit, unit_id: unitId };
  session.units.set(unitId, hydrated);
  session.unitTiers.set(unitId, cached.record.unidicTier);
  return hydrated;
}

async function analyzeUnitForSession(
  session: WebSession,
  unitId: string,
  options?: AnalyzeUnitOptions,
): Promise<UnitUpdate> {
  const forceReanalyze = Boolean(options?.forceReanalyze);

  if (!forceReanalyze) {
    const existing = session.units.get(unitId);
    if (existing && existing.stage === "complete") return existing;
  }

  const inflight = session.inflightUnits.get(unitId);
  if (inflight) return inflight;

  const task = (async (): Promise<UnitUpdate> => {
    const unitIndex = session.unitIndexById.get(unitId);
    const planUnit = unitIndex !== undefined ? session.plan.units[unitIndex] : undefined;
    const identity = session.unitIdentities.get(unitId);
    if (!planUnit || !identity) throw new Error(`未找到单元 ${unitId}`);

    const cacheKey = buildUnitCacheKey(identity);
    if (!forceReanalyze) {
      const cached = await idbGetUnitCache(cacheKey);
      if (cached) {
        const hydrated: UnitUpdate = { ...cached.unit, unit_id: unitId };
        session.units.set(unitId, hydrated);
        session.unitTiers.set(unitId, cached.record.unidicTier);
        return hydrated;
      }
    }

    let frozenUnidicBytes: Uint8Array | null = null;
    let frozenExternalBytes: Uint8Array | null = null;

    // 1. 优先从本地开发冻结库加载冻结 GiNZA 与冻结 UniDic
    const devFrozen = await fetchFrozenUnit(identity.text_sha256, identity.routing_digest);
    if (devFrozen.unidicBytes) frozenUnidicBytes = devFrozen.unidicBytes;
    if (devFrozen.externalBytes) frozenExternalBytes = devFrozen.externalBytes;

    // 2. 回退 EdgeOne 静态分片（frozen-v1）
    if (!frozenUnidicBytes && !frozenExternalBytes && session.fingerprints.length > 0) {
      const overlappingPara = session.fingerprints.find(
        (fp) => fp.char_range[1] > planUnit.anchor.char_range[0] && fp.char_range[0] < planUnit.anchor.char_range[1],
      );
      const hit = overlappingPara ? session.frozenHits.get(overlappingPara.para_sha256) : undefined;
      if (hit && overlappingPara) {
        const pack = await fetchPack(hit.packUrl);
        const entry = pack[overlappingPara.para_sha256];
        if (entry?.unidic) {
          frozenUnidicBytes = new TextEncoder().encode(JSON.stringify(entry.unidic));
        }
        if (entry?.externalBase64) {
          frozenExternalBytes = base64ToBytes(entry.externalBase64);
        }
      }
    }

    // 3. 若未命中冻结 UniDic 且 OPFS 存在离线 UniDic，在后台非阻塞触发单实例加载；当前帧立即由 Rust 轻量切分出结果
    const hasLoadedUnidic = runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded;
    if (!frozenUnidicBytes && !hasLoadedUnidic && (cachedUnidicInOpfs.cwj || cachedUnidicInOpfs.csj)) {
      triggerBackgroundOpfsUnidicLoad();
    }

    const needPrimary = Boolean(options?.requirePrimaryWorker || (!frozenUnidicBytes && hasLoadedUnidic));
    const slot = options?.preferredSlot && (!needPrimary || options.preferredSlot.index === 0)
      ? options.preferredSlot
      : pickAnalysisSlot(needPrimary);
    const planHandle = await ensurePlanHandleOnSlot(session, slot);

    const unidicTransfer = frozenUnidicBytes ? new Uint8Array(frozenUnidicBytes) : null;
    const extTransfer = frozenExternalBytes ? new Uint8Array(frozenExternalBytes) : null;
    const transfer: Transferable[] = [];
    if (unidicTransfer) transfer.push(unidicTransfer.buffer);
    if (extTransfer) transfer.push(extTransfer.buffer);

    const res = await callSlot<{
      document: UnifiedDocument;
      lookup: unknown;
      used_frozen_unidic: boolean;
      used_frozen_external: boolean;
      used_lightweight_unidic: boolean;
      external_model: string | null;
    }>(
      slot,
      "analyze_plan_unit",
      {
        planHandle,
        unitIndex: identity.unit_index,
        frozenUnidicBytes: unidicTransfer,
        frozenExternalBytes: extTransfer,
      },
      transfer,
    );

    const prevRevision = session.units.get(unitId)?.artifact_revision ?? 0;
    const update: UnitUpdate = {
      unit_id: unitId,
      stage: "complete",
      analysis_complete: true,
      analysis_runs: 1,
      cache_reads: res.used_frozen_external ? 1 : 0,
      artifact_revision: forceReanalyze ? prevRevision + 1 : 1,
      document: res.document,
      lookup: res.lookup,
      cache_hit: res.used_frozen_external,
      providers: [
        {
          id: res.used_frozen_external ? res.external_model || "ja_ginza_bert_large" : "readux-wasm",
          status: "ready",
          cache_hit: res.used_frozen_external,
        },
      ],
      timing: null,
      error: null,
    };
    const unidicTier: UnidicTier = res.used_lightweight_unidic
      ? "light"
      : res.used_frozen_unidic
        ? "frozen"
        : "browser";

    session.units.set(unitId, update);
    session.unitTiers.set(unitId, unidicTier);

    enqueueIdbUnitWrite({
      cacheKey,
      unidicTier,
      usedExternal: res.used_frozen_external,
      accessedAt: Date.now(),
      unit: update,
    });

    return update;
  })().finally(() => {
    session.inflightUnits.delete(unitId);
  });

  session.inflightUnits.set(unitId, task);
  return task;
}

function buildSessionSnapshot(session: WebSession): DocumentUpdate {
  const changes = [...session.units.values()];
  const loaded = changes.length;
  return {
    schema: "readux.document-update.v1",
    session_id: session.id,
    document_id: session.documentId,
    text_version: session.plan.text_version,
    generation: 1,
    base_revision: null,
    revision: session.revision,
    snapshot: true,
    paused: session.paused,
    progress: {
      total: session.plan.units.length,
      basic: loaded,
      complete: loaded,
      failed: 0,
      pending: Math.max(0, session.plan.units.length - loaded),
      analysis: { complete: loaded, total: session.plan.units.length },
      cache: { complete: loaded, total: session.plan.units.length },
    },
    changes,
  };
}

function buildSessionDelta(
  session: WebSession,
  baseRevision: number,
  changedUnits: UnitUpdate[],
): DocumentUpdate {
  const loaded = session.units.size;
  return {
    schema: "readux.document-update.v1",
    session_id: session.id,
    document_id: session.documentId,
    text_version: session.plan.text_version,
    generation: 1,
    base_revision: baseRevision,
    revision: session.revision,
    snapshot: false,
    paused: session.paused,
    progress: {
      total: session.plan.units.length,
      basic: loaded,
      complete: loaded,
      failed: 0,
      pending: Math.max(0, session.plan.units.length - loaded),
      analysis: { complete: loaded, total: session.plan.units.length },
      cache: { complete: loaded, total: session.plan.units.length },
    },
    changes: changedUnits,
  };
}

function flushBackgroundBatch(session: WebSession) {
  if (session.bgBatchTimer !== null) {
    clearTimeout(session.bgBatchTimer);
    session.bgBatchTimer = null;
  }
  if (session.bgPendingBatch.length === 0 || session.closed) return;
  const batch = session.bgPendingBatch;
  session.bgPendingBatch = [];
  const baseRevision = session.revision;
  session.revision++;
  emitSessionUpdate(session.id, buildSessionDelta(session, baseRevision, batch));
}

function queueBackgroundPush(session: WebSession, unit: UnitUpdate) {
  if (session.closed) return;
  session.bgPendingBatch.push(unit);
  if (session.bgPendingBatch.length >= BG_PUSH_BATCH_SIZE) {
    flushBackgroundBatch(session);
    return;
  }
  if (session.bgBatchTimer === null) {
    session.bgBatchTimer = setTimeout(() => {
      flushBackgroundBatch(session);
    }, BG_PUSH_FLUSH_MS);
  }
}

async function prefetchUnitsByIds(session: WebSession, unitIds: string[]) {
  const items: Array<{ sha256: string; routing_digest: string }> = [];
  for (const id of unitIds) {
    if (session.units.has(id)) continue;
    const ident = session.unitIdentities.get(id);
    if (ident) items.push({ sha256: ident.text_sha256, routing_digest: ident.routing_digest });
  }
  if (items.length > 0) {
    await prefetchFrozenUnits(items);
  }
}

/** 按当前阅读位置向前顺序排列待处理单元（视口附近优先，然后向后推进，最后回绕书首）。 */
function orderedPendingUnits(session: WebSession): Array<{ id: string; index: number }> {
  const units = session.plan.units;
  const [rangeStart] = session.range;
  let pivot = units.findIndex((u) => u.anchor.char_range[1] > rangeStart);
  if (pivot < 0) pivot = 0;

  const out: Array<{ id: string; index: number }> = [];
  for (let offset = 0; offset < units.length; offset++) {
    const idx = (pivot + offset) % units.length;
    const u = units[idx];
    if (!session.units.has(u.id) && !session.inflightUnits.has(u.id)) {
      out.push({ id: u.id, index: idx });
    }
  }
  return out;
}

/** 事件驱动后台并行推进循环：充分利用全部空闲 Analysis Worker，无 1200ms 冷却互锁。 */
function scheduleSessionPump(session: WebSession) {
  if (session.bgScheduled || session.paused || session.closed) return;
  session.bgScheduled = true;
  void runSessionPump(session).finally(() => {
    session.bgScheduled = false;
    if (!session.paused && !session.closed && session.units.size < session.plan.units.length) {
      // 仍有未完成单元且存在并发竞争时继续排程
      const hasIdle = analysisSlots.some((s) => s.inFlightCount === 0);
      if (hasIdle) {
        setTimeout(() => scheduleSessionPump(session), 16);
      }
    }
  });
}

async function runSessionPump(session: WebSession) {
  while (!session.paused && !session.closed) {
    const pending = orderedPendingUnits(session);
    if (pending.length === 0) {
      flushBackgroundBatch(session);
      return;
    }

    // 1. 单事务批量水合 IndexedDB 压缩缓存（不占 WASM Worker）
    const cacheWindow = pending.slice(0, 16);
    const keyMap = new Map<string, string>();
    for (const item of cacheWindow) {
      const ident = session.unitIdentities.get(item.id);
      if (ident) keyMap.set(item.id, buildUnitCacheKey(ident));
    }
    const batchRecords = await idbGetUnitCacheBatch([...keyMap.values()]);
    if (session.paused || session.closed) return;

    const hydratedHits: UnitUpdate[] = [];
    for (const item of cacheWindow) {
      if (session.units.has(item.id)) continue;
      const k = keyMap.get(item.id);
      const hit = k ? batchRecords.get(k) : undefined;
      if (!hit) continue;
      const hydrated: UnitUpdate = { ...hit.unit, unit_id: item.id };
      session.units.set(item.id, hydrated);
      session.unitTiers.set(item.id, hit.record.unidicTier);
      hydratedHits.push(hydrated);
    }
    if (hydratedHits.length > 0) {
      flushBackgroundBatch(session);
      const baseRevision = session.revision;
      session.revision++;
      emitSessionUpdate(session.id, buildSessionDelta(session, baseRevision, hydratedHits));
      continue;
    }

    // 2. 流水线异步预取后续最多 24 个单元的冻结来源（网络 I/O 与 WASM 多核计算重叠）
    void prefetchUnitsByIds(
      session,
      pending.slice(0, 24).map((p) => p.id),
    ).catch(() => undefined);

    // 3. 为每个空闲 Analysis Worker 并行派发 1 个待分析单元
    const idleSlots = analysisSlots.filter((s) => s.inFlightCount === 0);
    if (idleSlots.length === 0) {
      return;
    }

    const epochAtDispatch = session.rangeEpoch;
    const dispatchCount = Math.min(idleSlots.length, pending.length);
    const dispatchIds = pending.slice(0, dispatchCount).map((p) => p.id);
    await prefetchUnitsByIds(session, dispatchIds);
    if (session.paused || session.closed || session.rangeEpoch !== epochAtDispatch) {
      continue;
    }

    const tasks: Array<Promise<void>> = [];
    for (let i = 0; i < dispatchCount; i++) {
      const unitId = dispatchIds[i];
      const slot = idleSlots[i];
      if (session.units.has(unitId) || session.inflightUnits.has(unitId)) continue;
      const p = analyzeUnitForSession(session, unitId, { preferredSlot: slot })
        .then((analyzed) => {
          if (!session.closed) {
            queueBackgroundPush(session, analyzed);
          }
        })
        .catch(() => undefined);
      tasks.push(p);
    }

    if (tasks.length === 0) return;
    // 任意一个 Worker 空闲即刻进入下一轮补位，避免木桶效应等待最慢 Worker
    await Promise.race(tasks);
  }
}

async function loadSessionRange(
  session: WebSession,
  range: [number, number],
  asSnapshot = false,
): Promise<DocumentUpdate> {
  session.range = range;
  const myEpoch = ++session.rangeEpoch;

  const visible = session.plan.units.filter(
    (u) => u.anchor.char_range[1] > range[0] && u.anchor.char_range[0] < range[1],
  );
  const toAnalyze = visible.filter((u) => session.units.get(u.id)?.stage !== "complete");
  if (toAnalyze.length === 0) {
    scheduleSessionPump(session);
    return asSnapshot ? buildSessionSnapshot(session) : buildSessionDelta(session, session.revision, []);
  }

  // 1. 优先批量水合 IndexedDB 缓存
  const hydrated = await Promise.all(toAnalyze.map((u) => tryHydrateUnitFromIdb(session, u.id)));
  const misses = toAnalyze.filter((_, idx) => hydrated[idx] === null);

  if (misses.length > 0 && myEpoch === session.rangeEpoch) {
    // 按距离目标范围中心的远近排序，优先等待核心可视单元，其余预取单元异步微批推流
    const center = (range[0] + range[1]) / 2;
    const sortedMisses = [...misses].sort((a, b) => {
      const midA = (a.anchor.char_range[0] + a.anchor.char_range[1]) / 2;
      const midB = (b.anchor.char_range[0] + b.anchor.char_range[1]) / 2;
      return Math.abs(midA - center) - Math.abs(midB - center);
    });
    const priorityCount = asSnapshot ? sortedMisses.length : Math.min(2, sortedMisses.length);
    const priorityMisses = sortedMisses.slice(0, priorityCount);
    const deferredMisses = sortedMisses.slice(priorityCount);

    await prefetchUnitsByIds(
      session,
      priorityMisses.map((u) => u.id),
    );
    if (myEpoch === session.rangeEpoch) {
      await Promise.all(
        priorityMisses.map((u, idx) =>
          analyzeUnitForSession(session, u.id, {
            preferredSlot: analysisSlots[idx % analysisSlots.length],
          }),
        ),
      );
    }
    if (deferredMisses.length > 0 && myEpoch === session.rangeEpoch && !session.closed) {
      void prefetchUnitsByIds(
        session,
        deferredMisses.map((u) => u.id),
      ).catch(() => undefined);
      deferredMisses.forEach((u, idx) => {
        void analyzeUnitForSession(session, u.id, {
          preferredSlot: analysisSlots[(priorityCount + idx) % analysisSlots.length],
        })
          .then((unit) => {
            if (!session.closed && myEpoch === session.rangeEpoch) {
              queueBackgroundPush(session, unit);
            }
          })
          .catch(() => undefined);
      });
    }
  }

  const analyzed = toAnalyze
    .map((u) => session.units.get(u.id))
    .filter((u): u is UnitUpdate => Boolean(u));

  // 在递增 revision 返回前先冲刷后台微批，保证 revision 严格单调连续
  flushBackgroundBatch(session);
  const baseRevision = session.revision;
  session.revision++;
  const result = asSnapshot
    ? buildSessionSnapshot(session)
    : buildSessionDelta(session, baseRevision, analyzed);

  scheduleSessionPump(session);
  return result;
}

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

export async function fetchDevResourcesSummary(): Promise<DevResourcesSummary | null> {
  if (!import.meta.env.DEV) return null;
  try {
    const res = await fetch("/api/dev-resources/summary");
    if (!res.ok) return null;
    const ct = res.headers.get("content-type") || "";
    if (!ct.includes("application/json")) return null;
    return (await res.json()) as DevResourcesSummary;
  } catch {
    return null;
  }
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

function resetActiveSessionUnits() {
  for (const session of sessions.values()) {
    session.units.clear();
    session.unitTiers.clear();
    if (!session.paused && !session.closed) {
      scheduleSessionPump(session);
    }
  }
}

export async function mountDevKdict(name: string): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const res = await callSlot<{ mounted: WebMountedDict; dicts: WebMountedDict[]; dictSignature: string }>(
    dictSlot!,
    "fetch_and_mount_kdict",
    { url: `/api/dev-resources/dict/${encodeURIComponent(name)}`, fileName: name },
  );
  mountedDictsCache = res.dicts;
  currentDictSignatureStr = res.dictSignature || currentDictSignature();
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessionUnits();
  notifyListeners();
  return res.dicts;
}

export async function getBookAdvisory(bookId: string): Promise<SimhashAdvisoryReport | null> {
  const stored = await idbGetBook(bookId);
  return stored?.advisory ?? null;
}

export async function uploadKdictFile(file: File): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const bytes = new Uint8Array(await file.arrayBuffer());
  const res = await callSlot<{ mounted: WebMountedDict; dicts: WebMountedDict[]; dictSignature: string }>(
    dictSlot!,
    "upload_kdict",
    { fileName: file.name, bytes },
    [bytes.buffer],
  );
  mountedDictsCache = res.dicts;
  currentDictSignatureStr = res.dictSignature || currentDictSignature();
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessionUnits();
  notifyListeners();
  return res.dicts;
}

export async function unmountKdict(bundleId: string): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const res = await callSlot<{ dicts: WebMountedDict[]; dictSignature: string }>(dictSlot!, "unmount_kdict", {
    bundleId,
  });
  mountedDictsCache = res.dicts;
  currentDictSignatureStr = res.dictSignature || currentDictSignature();
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessionUnits();
  notifyListeners();
  return res.dicts;
}

export async function submitBookMissingToColabQueue(
  bookId: string,
  notifyEmail?: string,
): Promise<InferenceTicketRecord> {
  const stored = await idbGetBook(bookId);
  if (!stored) throw new Error("未找到对应本地书籍");
  const unmatched = stored.advisory?.unmatchedParagraphs ?? [];
  if (unmatched.length === 0) throw new Error("本书全部段落已命中预推理资源，无需提交工单");
  return submitInferenceTicket({
    bookTitleHint: stored.summary.title,
    paragraphs: unmatched,
    notifyEmail,
  });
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
    const names = mountedDictsCache.map((d) => d.display_name);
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

function findTargetInUnitLookup(lookup: unknown, targetId: string): { matrix_request?: unknown } | null {
  if (!lookup || typeof lookup !== "object") return null;
  const group = lookup as {
    outer_targets?: Array<{ id?: string; matrix_request?: unknown }>;
    inner_targets?: Array<{ id?: string; matrix_request?: unknown }>;
  };
  return (
    group.outer_targets?.find((t) => t.id === targetId) ??
    group.inner_targets?.find((t) => t.id === targetId) ??
    null
  );
}

export async function webNlpRequest(request: Record<string, unknown>): Promise<unknown> {
  const command = String(request.command);
  await ensureWasmReady();

  // 1. 纯词典/交互请求：直连专用 Dict Worker，绝不被后台整书分析阻塞
  if (command === "search") {
    const word = String(request.word || "").trim();
    const priority = getSavedDictionaryOrder();
    return callSlot(dictSlot!, "search", {
      word,
      selectedForm: typeof request.selected_form === "string" ? request.selected_form : null,
      priority,
    });
  }

  if (command === "query_entry") {
    return callSlot<DictEntry[]>(dictSlot!, "load_dict_entry", {
      entryKey: String(request.entry_key || ""),
    });
  }

  // 2. 手动选区即时分析：优先走已载入 UniDic 的主分析 Worker，否则在 Rust 原生轻量切分（< 2ms）
  if (command === "analyze_routed") {
    const text = String(request.text || "");
    const policy = (request.policy as RegisterPolicy | undefined) ?? "auto";
    const hasLoadedUnidic = runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded;
    if (!hasLoadedUnidic && (cachedUnidicInOpfs.cwj || cachedUnidicInOpfs.csj)) {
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
    const primarySlot = analysisSlots[0];
    const prep = await callSlot<{
      analysisText: string;
      planHandle: string;
      plan: DocumentPlan;
      totalPreparedChars: number;
      unitIdentities: UnitIdentityDto[];
    }>(primarySlot, "open_plan", { markdown: text, documentId, policy, includePlan: true });

    const id = `wasm:${++sessionSeq}`;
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
    sessions.set(id, session);

    const start = Math.min(Number(request.initial_offset) || 0, Math.max(0, totalPreparedChars - 1));
    const update = await loadSessionRange(session, [start, start + 1], true);
    return { plan: prep.plan, update };
  }

  if (command === "close_document") {
    const sid = String(request.session_id);
    const prev = sessions.get(sid);
    sessions.delete(sid);
    sessionSubscribers.delete(sid);
    if (prev) {
      prev.closed = true;
      if (prev.bgBatchTimer !== null) {
        clearTimeout(prev.bgBatchTimer);
        prev.bgBatchTimer = null;
      }
      for (const [slotIdx, handle] of prev.workerPlanHandles) {
        const slot = analysisSlots[slotIdx];
        if (slot) {
          void callSlot(slot, "close_plan", { planHandle: handle }).catch(() => undefined);
        }
      }
      prev.workerPlanHandles.clear();
    }
    void flushPendingIdbWrites();
    return { closed: true };
  }

  const session = request.session_id ? sessions.get(String(request.session_id)) : [...sessions.values()].pop();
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
    case "query_lookup_document": {
      const uid = String(request.unit_id);
      let unit = session.units.get(uid);
      if (!unit?.lookup) {
        unit = await analyzeUnitForSession(session, uid);
      }
      if (!unit?.lookup) throw new Error("该单元尚未完成词典目标构建");
      const targetId = String(request.target_id);
      const selectedForm = typeof request.selected_form === "string" ? request.selected_form : null;
      const priority = getSavedDictionaryOrder();
      const target = findTargetInUnitLookup(unit.lookup, targetId);
      if (!target?.matrix_request) {
        throw new Error("查词目标引用无效");
      }
      // 直接向专用 Dict Worker 发起单目标查词，彻底与后台分析隔离
      return callSlot<DictionaryLookup>(dictSlot!, "query_target_lookup", {
        target,
        selectedForm,
        priority,
      });
    }
    default:
      throw new Error(`Web WASM 驱动暂不支持命令：${command}`);
  }
}
