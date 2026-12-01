/**
 * 正式静态 Web 驱动层（WebWasmCloudDriver）。
 * - 使用独立 Web Worker 运行 `readux-wasm`，通过 OPFS 存储用户自备书籍与 `.kdict` 词典。
 * - 原有 `staticLibrary.ts` / `staticAnalysis.ts` 保持独立仅供测试静态快照使用。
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

interface WebSession {
  id: string;
  documentId: string;
  plan: DocumentPlan;
  text: string;
  fingerprints: ParagraphFingerprintDto[];
  frozenHits: Map<string, FrozenShaBucketEntry>;
  units: Map<string, UnitUpdate>;
  revision: number;
  range: [number, number];
}

const DB_NAME = "readux-web-vault.v1";
const DB_VERSION = 1;
const BOOK_STORE = "books";
const STATE_STORAGE_KEY = "readux.web-wasm-state.v1";

let worker: Worker | null = null;
let workerReady: Promise<{ status: unknown; dicts: WebMountedDict[] }> | null = null;
let rpcSeq = 0;
const pendingRpc = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();

let sessionSeq = 0;
const sessions = new Map<string, WebSession>();
const bookObjectUrls = new Map<string, string[]>();
let mountedDictsCache: WebMountedDict[] = [];
let runtimeStatusCache: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean } = {
  unidic_cwj_loaded: false,
  unidic_csj_loaded: false,
};

const listeners = new Set<() => void>();
export function subscribeWebDriver(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
function notifyListeners() {
  for (const fn of listeners) fn();
}

function getWorker(): Worker {
  if (!worker) {
    worker = new Worker(new URL("../wasm/readuxWasm.worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent<{ id: number; ok: boolean; result?: unknown; error?: string }>) => {
      const { id, ok, result, error } = event.data;
      const entry = pendingRpc.get(id);
      if (!entry) return;
      pendingRpc.delete(id);
      if (ok) entry.resolve(result);
      else entry.reject(new Error(error || "WASM Worker 执行失败"));
    };
    worker.onerror = (event) => {
      for (const [, entry] of pendingRpc) {
        entry.reject(new Error(event.message || "WASM Worker 异常"));
      }
      pendingRpc.clear();
      workerReady = null;
    };
  }
  return worker;
}

function callWorker<T>(method: string, params: Record<string, unknown> = {}, transfer: Transferable[] = []): Promise<T> {
  const id = ++rpcSeq;
  const w = getWorker();
  return new Promise<T>((resolve, reject) => {
    pendingRpc.set(id, { resolve: resolve as (v: unknown) => void, reject });
    w.postMessage({ id, method, params }, transfer);
  });
}

export async function ensureWasmReady() {
  if (!workerReady) {
    const baseUrl = import.meta.env.BASE_URL || "/";
    const fallbackDictUrl = new URL("dicts/fallback-starter.kdict", new URL(baseUrl, location.href)).href;
    workerReady = callWorker<{ status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean }; dicts: WebMountedDict[] }>(
      "init",
      { fallbackDictUrl },
    ).then((res) => {
      runtimeStatusCache = res.status;
      mountedDictsCache = res.dicts;
      notifyListeners();
      return res;
    });
  }
  return workerReady;
}

export function getMountedDictsSnapshot(): WebMountedDict[] {
  return mountedDictsCache;
}

export function getWasmStatusSnapshot() {
  return { ...runtimeStatusCache, dicts: mountedDictsCache };
}

function openIdb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(BOOK_STORE)) {
        db.createObjectStore(BOOK_STORE, { keyPath: "summary.id" });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error || new Error("无法打开浏览器本地书库 IndexedDB"));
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
}

function hydrateLibraryBook(stored: StoredWebBook): LibraryBook {
  releaseBookUrls(stored.summary.id);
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
  return {
    ...stored.summary,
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
      .then((res) => (res.ok ? (res.json() as Promise<FrozenManifest>) : null))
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
      /* ignore simhash index errors */
    }
  }

  return {
    hits,
    advisory: {
      totalParagraphs: fingerprints.length,
      exactSha256Matched: hits.size,
      simhashMatchedCount,
      similarityRatio: fingerprints.length ? (hits.size + simhashMatchedCount) / fingerprints.length : 0,
      candidateHint,
      unmatchedParagraphs: unmatched.map((fp) => {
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

const FIELD_NAMES = [
  "pos1", "pos2", "pos3", "pos4", "cType", "cForm", "lForm", "lemma", "orth", "pron", "orthBase",
  "pronBase", "goshu", "iType", "iForm", "fType", "fForm", "iConType", "fConType", "type",
  "kana", "kanaBase", "form", "formBase", "aType", "aConType", "aModType", "lid", "lemma_id",
];

/**
 * 轻量日文字符类切分回退：仅在单元未命中云端冻结 UniDic 且用户未在 OPFS 加载本地 UniDic 时使用，
 * 保证无阻塞即时开读与手动选区查词可用。
 */
function buildLightweightJapaneseSource(text: string): unknown {
  const chars = Array.from(text);
  const tokens: unknown[] = [];
  let charPos = 0;
  let bytePos = 0;

  const charClass = (ch: string) => {
    if (/^\s$/u.test(ch)) return "space";
    if (/^[。、．，！？!?「」『』（）()【】…・—―\-]$/u.test(ch)) return "punct";
    if (/^[\p{Script=Han}々〆〻]$/u.test(ch)) return "kanji";
    if (/^[\p{Script=Katakana}ー]$/u.test(ch)) return "kata";
    if (/^[はがをにへでとからまでもやのよなねか]$/u.test(ch)) return "particle";
    if (/^[\p{Script=Hiragana}]$/u.test(ch)) return "hira";
    return "ascii";
  };

  let i = 0;
  while (i < chars.length) {
    const ch = chars[i];
    const cls = charClass(ch);
    if (cls === "space") {
      const bLen = new TextEncoder().encode(ch).length;
      charPos += 1;
      bytePos += bLen;
      i += 1;
      continue;
    }
    let j = i + 1;
    if (cls === "kanji") {
      while (j < chars.length && charClass(chars[j]) === "kanji") j++;
      // 简单吸附常见送假名动词/形容词尾（最多 2 个平假名）
      let kanaTail = 0;
      while (j < chars.length && kanaTail < 2 && charClass(chars[j]) === "hira") {
        j++;
        kanaTail++;
      }
    } else if (cls === "kata" || cls === "ascii") {
      while (j < chars.length && charClass(chars[j]) === cls) j++;
    } else if (cls === "hira") {
      while (j < chars.length && charClass(chars[j]) === "hira") j++;
    }
    const surface = chars.slice(i, j).join("");
    const bLen = new TextEncoder().encode(surface).length;
    const pos1 = cls === "punct" ? "補助記号" : cls === "particle" ? "助詞" : "名詞";
    const pos2 = cls === "punct" ? "一般" : cls === "particle" ? "格助詞" : "普通名詞";
    const cols = [pos1, pos2, "*", "*", "*", "*", surface, surface, surface, surface, surface, surface, "和", ...Array(16).fill("*")];
    tokens.push({
      index: tokens.length,
      surface,
      char_range: [charPos, charPos + (j - i)],
      byte_range: [bytePos, bytePos + bLen],
      lexicon_type: "User",
      left_id: 0,
      right_id: 0,
      word_cost: 0,
      total_cost: 0,
      raw_feature: cols.join(","),
      fields: FIELD_NAMES.map((name, idx) => ({
        index: idx,
        name,
        label: name,
        raw: cols[idx],
        value: cols[idx] !== "*" ? cols[idx] : null,
      })),
    });
    charPos += j - i;
    bytePos += bLen;
    i = j;
  }

  return {
    runs: [
      {
        provider: {
          id: "readux-wasm-lightweight",
          version: "1.0",
          dictionary_sha256: "lightweight",
          field_schema: "unidic-node-29.v1",
          max_grouping_length: 10,
          ignore_space: true,
        },
        char_range: [0, charPos],
        token_range: [0, tokens.length],
      },
    ],
    tokens,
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

async function analyzeUnitForSession(session: WebSession, unitId: string): Promise<UnitUpdate> {
  const existing = session.units.get(unitId);
  if (existing && existing.stage === "complete") return existing;

  const planUnit = session.plan.units.find((u) => u.id === unitId);
  if (!planUnit) throw new Error(`未找到单元 ${unitId}`);

  const chars = Array.from(session.text);
  const ctxText = chars.slice(planUnit.context_range[0], planUnit.context_range[1]).join("");
  const localAnchorStart = Math.max(0, planUnit.anchor.char_range[0] - planUnit.context_range[0]);
  const localAnchorEnd = Math.min(Array.from(ctxText).length, planUnit.anchor.char_range[1] - planUnit.context_range[0]);

  // 尝试依据单元范围内的段落指纹拉取 EdgeOne 静态冻结产物
  let frozenUnidicJson: string | null = null;
  let frozenExternalBytes: Uint8Array | null = null;
  const overlappingPara = session.fingerprints.find(
    (fp) => fp.char_range[1] > planUnit.anchor.char_range[0] && fp.char_range[0] < planUnit.anchor.char_range[1],
  );
  const hit = overlappingPara ? session.frozenHits.get(overlappingPara.para_sha256) : undefined;
  if (hit && overlappingPara) {
    const pack = await fetchPack(hit.packUrl);
    const entry = pack[overlappingPara.para_sha256];
    if (entry?.unidic) frozenUnidicJson = JSON.stringify(entry.unidic);
    if (entry?.externalBase64) {
      const bin = atob(entry.externalBase64);
      const arr = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
      frozenExternalBytes = arr;
    }
  }

  if (!frozenUnidicJson && !runtimeStatusCache.unidic_cwj_loaded && !runtimeStatusCache.unidic_csj_loaded) {
    frozenUnidicJson = JSON.stringify(buildLightweightJapaneseSource(ctxText));
  }

  const res = await callWorker<{
    document: UnifiedDocument;
    lookup: unknown;
    used_frozen_unidic: boolean;
    used_frozen_external: boolean;
  }>("analyze_unit", {
    text: ctxText,
    policy: session.plan.routing.requested,
    frozenUnidicJson,
    frozenExternalBytes,
    anchorStart: localAnchorStart,
    anchorEnd: localAnchorEnd,
  });

  const update: UnitUpdate = {
    unit_id: unitId,
    stage: "complete",
    analysis_complete: true,
    analysis_runs: 1,
    cache_reads: res.used_frozen_external ? 1 : 0,
    artifact_revision: 1,
    document: res.document,
    lookup: res.lookup,
    cache_hit: res.used_frozen_external,
    providers: [
      {
        id: res.used_frozen_external ? "ginza-frozen-static" : "readux-wasm",
        status: "ready",
        cache_hit: res.used_frozen_external,
      },
    ],
    timing: null,
    error: null,
  };
  session.units.set(unitId, update);
  return update;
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
    paused: false,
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

async function loadSessionRange(session: WebSession, range: [number, number]): Promise<DocumentUpdate> {
  session.range = range;
  const visible = session.plan.units.filter(
    (u) => u.anchor.char_range[1] > range[0] && u.anchor.char_range[0] < range[1],
  );
  await Promise.all(visible.map((u) => analyzeUnitForSession(session, u.id)));
  session.revision++;
  return buildSessionSnapshot(session);
}

/** 导入用户本地 EPUB 或 TXT/Markdown 文件至浏览器 IndexedDB，并返回指纹匹配结果。 */
export async function importBookFile(file: File): Promise<{
  book: LibraryBookSummary;
  advisory: SimhashAdvisoryReport;
}> {
  await ensureWasmReady();
  const bytes = new Uint8Array(await file.arrayBuffer());
  const lower = file.name.toLowerCase();
  const id = `web-${crypto.randomUUID().slice(0, 12)}`;

  let summary: LibraryBookSummary;
  let markdown: string;
  let chapterTitles: string[];
  let warnings: string[];
  let richAst: RichBookAst | undefined;
  let resources: StoredWebBook["resources"] = [];
  let analysisText = "";
  let fingerprints: ParagraphFingerprintDto[] = [];

  if (lower.endsWith(".epub")) {
    const imported = await callWorker<{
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
    }>("import_epub", { fileName: file.name, bytes }, [bytes.buffer]);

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
      title: imported.epub.title || file.name.replace(/\.epub$/i, ""),
      author: imported.epub.author || "",
      language: imported.epub.language || "ja",
      sourceName: file.name,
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
    const prepared = await callWorker<{ analysisText: string; fingerprints: ParagraphFingerprintDto[] }>(
      "prepare_text_plan",
      { markdown, documentId: id },
    );
    analysisText = prepared.analysisText;
    fingerprints = prepared.fingerprints;
    chapterTitles = [];
    warnings = [];
    summary = {
      id,
      title: file.name.replace(/\.(txt|md|markdown)$/i, ""),
      author: "",
      language: "ja",
      sourceName: file.name,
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
  await idbPutBook({
    summary,
    markdown,
    chapterTitles,
    warnings,
    richAst,
    resources,
    fingerprints,
    advisory,
  });
  notifyListeners();
  return { book: summary, advisory };
}

export async function getBookAdvisory(bookId: string): Promise<SimhashAdvisoryReport | null> {
  const stored = await idbGetBook(bookId);
  return stored?.advisory ?? null;
}

export async function uploadKdictFile(file: File): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const bytes = new Uint8Array(await file.arrayBuffer());
  const res = await callWorker<{ mounted: WebMountedDict; dicts: WebMountedDict[] }>(
    "upload_kdict",
    { fileName: file.name, bytes },
    [bytes.buffer],
  );
  mountedDictsCache = res.dicts;
  notifyListeners();
  return res.dicts;
}

export async function unmountKdict(bundleId: string): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const res = await callWorker<{ dicts: WebMountedDict[] }>("unmount_kdict", { bundleId });
  mountedDictsCache = res.dicts;
  notifyListeners();
  return res.dicts;
}

export async function submitBookMissingToColabQueue(bookId: string, notifyEmail?: string): Promise<InferenceTicketRecord> {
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
  await ensureWasmReady();
  const state = loadState();
  const id = String(payload.id ?? "");

  switch (command) {
    case "reader_library": {
      const books = (await idbGetAllBooks()).map((b) => b.summary);
      books.sort((a, b) => (b.lastOpenedAt || b.createdAt).localeCompare(a.lastOpenedAt || a.createdAt));
      return { books, path: "opfs://readux/books" };
    }
    case "reader_book_summary": {
      const book = await idbGetBook(id);
      if (!book) throw new Error("书架中没有这本书");
      return book.summary;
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
      return stored.summary;
    }
    case "reader_reset": {
      const stored = await idbGetBook(id);
      if (!stored) throw new Error("书架中没有这本书");
      stored.summary.progressOffset = 0;
      stored.summary.progressPercent = 0;
      stored.summary.currentChapter = stored.chapterTitles[0] ?? null;
      await idbPutBook(stored);
      return stored.summary;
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
      return stored.summary;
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
    case "reader_dictionary_settings": {
      const names = mountedDictsCache.map((d) => d.display_name);
      const savedOrder: string[] = JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]");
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
    default:
      throw new Error(`Web 模式不支持命令：${command}`);
  }
}

export async function webNlpRequest(request: Record<string, unknown>): Promise<unknown> {
  await ensureWasmReady();
  const command = String(request.command);

  if (command === "open_document") {
    const documentId = typeof request.document_id === "string" ? request.document_id : null;
    const text = String(request.text || "");
    const policy = (request.policy as RegisterPolicy | undefined) ?? "auto";
    const prep = await callWorker<{
      analysisText: string;
      plan: DocumentPlan;
      fingerprints: ParagraphFingerprintDto[];
    }>("prepare_text_plan", { markdown: text, documentId });
    if (request.policy) {
      prep.plan.routing.requested = policy;
    }
    const { hits } = await matchFingerprintsAgainstFrozen(prep.analysisText, prep.fingerprints);
    const id = `wasm:${++sessionSeq}`;
    const session: WebSession = {
      id,
      documentId: prep.plan.id,
      plan: prep.plan,
      text: prep.analysisText,
      fingerprints: prep.fingerprints,
      frozenHits: hits,
      units: new Map(),
      revision: 0,
      range: [0, 1],
    };
    sessions.set(id, session);
    const start = Math.min(Number(request.initial_offset) || 0, Math.max(0, prep.plan.prepared.mapping.origins.length - 1));
    const update = await loadSessionRange(session, [start, start + 1]);
    return { plan: prep.plan, update };
  }

  if (command === "close_document") {
    sessions.delete(String(request.session_id));
    return { closed: true };
  }

  if (command === "analyze_routed") {
    const text = String(request.text || "");
    const policy = (request.policy as RegisterPolicy | undefined) ?? "auto";
    if (runtimeStatusCache.unidic_cwj_loaded || runtimeStatusCache.unidic_csj_loaded) {
      return callWorker<UnifiedDocument>("analyze_selection", { text, policy });
    }
    // 未加载全量 UniDic 时使用 WASM 轻量词法切分 + L4 活用还原，立即恢复手动范围选区查词
    const lightSource = JSON.stringify(buildLightweightJapaneseSource(text));
    const analyzed = await callWorker<{ document: UnifiedDocument }>("analyze_unit", {
      text,
      policy,
      frozenUnidicJson: lightSource,
    });
    return analyzed.document;
  }

  if (command === "search") {
    const word = String(request.word || "").trim();
    const priority: string[] = JSON.parse(localStorage.getItem("readux.reader.dictionaryOrder") || "[]");
    return callWorker("search", {
      word,
      selectedForm: typeof request.selected_form === "string" ? request.selected_form : null,
      priority,
    });
  }

  if (command === "query_entry") {
    const entries = await callWorker<DictEntry[]>("load_dict_entry", {
      entryKey: String(request.entry_key || ""),
    });
    return entries;
  }

  const session = request.session_id ? sessions.get(String(request.session_id)) : [...sessions.values()].pop();
  if (!session) throw new Error("请先打开图书");

  switch (command) {
    case "request_range":
      return loadSessionRange(session, request.range as [number, number]);
    case "sync_document":
    case "continue_document":
    case "poll_document":
      return buildSessionSnapshot(session);
    case "retry_document": {
      const unitId = typeof request.unit_id === "string" ? request.unit_id : null;
      if (unitId) {
        session.units.delete(unitId);
        const unit = session.plan.units.find((u) => u.id === unitId);
        if (unit) return loadSessionRange(session, unit.anchor.char_range);
      }
      return loadSessionRange(session, session.range);
    }
    case "query_lookup_document": {
      const unit = session.units.get(String(request.unit_id));
      if (!unit?.lookup) throw new Error("该单元尚未完成词典目标构建");
      return callWorker<DictionaryLookup>("query_lookup_group", {
        group: unit.lookup,
        targetId: String(request.target_id),
        selectedForm: typeof request.selected_form === "string" ? request.selected_form : null,
      });
    }
    default:
      throw new Error(`Web WASM 驱动暂不支持命令：${command}`);
  }
}
