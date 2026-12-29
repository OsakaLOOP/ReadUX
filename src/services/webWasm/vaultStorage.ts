// IndexedDB 书籍仓储与 Gzip 压缩单元缓存管理。

import type { UnitUpdate } from "../../reader/session";
import { webWasmRuntime } from "./stateStore";
import {
  BOOK_STORE,
  DB_NAME,
  DB_VERSION,
  IDB_WRITE_BATCH_SIZE,
  IDB_WRITE_DEBOUNCE_MS,
  UNIT_CACHE_MAX_ENTRIES,
  UNIT_CACHE_SCHEMA,
  UNIT_CACHE_STORE,
  type CachedUnitRecord,
  type StoredWebBook,
  type UnidicTier,
  type UnitIdentityDto,
} from "./types";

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
  skeleton?: unknown;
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

export function currentDictSignature(): string {
  return (
    webWasmRuntime.currentDictSignatureStr ||
    webWasmRuntime.mountedDictsCache
      .map((d) => d.bundle_id)
      .sort()
      .join(",")
  );
}

export function buildUnitCacheKey(identity: UnitIdentityDto): string {
  return `${UNIT_CACHE_SCHEMA}|${identity.text_sha256}|${identity.routing_digest}`;
}

function isCachedUnitCompatible(record: { unidicTier: UnidicTier }): boolean {
  const hasLoadedUnidic = webWasmRuntime.runtimeStatusCache.unidic_cwj_loaded || webWasmRuntime.runtimeStatusCache.unidic_csj_loaded;
  if (record.unidicTier === "light" && hasLoadedUnidic) return false;
  return true;
}

interface EncodedUnitPayload {
  unit: UnitUpdate;
  skeleton?: unknown;
}

async function decodeCachedUnitRecord(
  record: CachedUnitRecord,
): Promise<{ unit: UnitUpdate; skeleton?: unknown } | null> {
  if (record.gzipPayload) {
    const decoded = await gzipDecodeJson<EncodedUnitPayload | UnitUpdate>(record.gzipPayload);
    if (!decoded) return null;
    if ("unit" in decoded && decoded.unit && typeof decoded.unit === "object") {
      return { unit: decoded.unit, skeleton: decoded.skeleton };
    }
    return { unit: decoded as UnitUpdate, skeleton: record.skeleton };
  }
  if (!record.unit) return null;
  return { unit: record.unit, skeleton: record.skeleton };
}

export async function idbGetUnitCache(
  cacheKey: string,
): Promise<{ record: CachedUnitRecord; unit: UnitUpdate; skeleton?: unknown } | undefined> {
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
      skeleton: pending.skeleton,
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
    const decoded = await decodeCachedUnitRecord(record);
    if (!decoded) return undefined;
    return { record, unit: decoded.unit, skeleton: decoded.skeleton };
  } catch {
    return undefined;
  }
}

export async function idbGetUnitCacheBatch(
  cacheKeys: string[],
): Promise<Map<string, { record: CachedUnitRecord; unit: UnitUpdate; skeleton?: unknown }>> {
  const out = new Map<string, { record: CachedUnitRecord; unit: UnitUpdate; skeleton?: unknown }>();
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
        skeleton: pending.skeleton,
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
        const item = await decodeCachedUnitRecord(rec);
        return item ? ([k, { record: rec, unit: item.unit, skeleton: item.skeleton }] as const) : null;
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

export function enqueueIdbUnitWrite(item: PendingUnitWrite) {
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

export async function flushPendingIdbWrites(): Promise<void> {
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
          // 缓存层仅落盘闭包产物（document + skeleton），不持久化词典合并结果 lookup。
          const slimUnit: UnitUpdate = { ...item.unit, lookup: null };
          const payload: EncodedUnitPayload = { unit: slimUnit, skeleton: item.skeleton };
          const gzipPayload = await gzipEncodeJson(payload);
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
            unit: slimUnit,
            skeleton: item.skeleton,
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


export async function idbGetAllBooks(): Promise<StoredWebBook[]> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readonly");
    const req = tx.objectStore(BOOK_STORE).getAll();
    req.onsuccess = () => resolve((req.result as StoredWebBook[]) || []);
    req.onerror = () => reject(req.error);
  });
}

export async function idbGetBook(id: string): Promise<StoredWebBook | undefined> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readonly");
    const req = tx.objectStore(BOOK_STORE).get(id);
    req.onsuccess = () => resolve(req.result as StoredWebBook | undefined);
    req.onerror = () => reject(req.error);
  });
}

export async function idbPutBook(book: StoredWebBook): Promise<void> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readwrite");
    tx.objectStore(BOOK_STORE).put(book);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function idbDeleteBook(id: string): Promise<void> {
  const db = await openIdb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(BOOK_STORE, "readwrite");
    tx.objectStore(BOOK_STORE).delete(id);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

