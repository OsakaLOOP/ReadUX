// Web WASM 驱动层的共享数据结构与常量定义。

import type { RichBookAst } from "../../reader/ast/types";
import type { LibraryBookSummary } from "../../reader/library";
import type { DocumentPlan, UnitUpdate } from "../../reader/session";
import type { RegisterPolicy } from "../../types/nlp";
import type { SavedSelection } from "../../types/reader";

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

export interface UnitIdentityDto {
  unit_id: string;
  unit_index: number;
  text_sha256: string;
  routing_digest: string;
}

export interface StoredWebBook {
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

export interface WebPersistedState {
  selections: SavedSelection[];
  words: Record<string, { known: boolean; exposures: number; updatedAt: string }>;
  pendingOutbox: {
    vocab: Record<string, { known: boolean; exposuresDelta: number; updatedAt: string }>;
    progress: Record<string, { offset: number; percent: number; chapter: string | null; secondsDelta: number; updatedAt: string }>;
    selections: Array<SavedSelection & { id: string; deleted?: boolean; updatedAt: string }>;
    syncCursor: string;
  };
}

export interface FrozenManifest {
  version: string;
  prefixLen: number;
  sha256Base: string;
  simhashIndex?: string;
}

export interface FrozenShaBucketEntry {
  packUrl: string;
  unidicKey?: string;
  externalKey?: string;
}

export interface FrozenSimhashBucket {
  books: Record<string, { versionLabel: string; sourceHint: string }>;
  buckets: Record<string, Array<{ bookGroupId: string; simhashHex: string }>>;
}

export interface FrozenUnitPayload {
  found: boolean;
  externalBytes: Uint8Array | null;
  externalModel: string | null;
  unidicBytes: Uint8Array | null;
}

export type UnidicTier = "frozen" | "browser" | "light";

export interface CachedUnitRecord {
  cacheKey: string;
  unidicTier: UnidicTier;
  usedExternal: boolean;
  accessedAt: number;
  /** v4 紧凑 Gzip 二进制载荷（仅含 document + skeleton，脱离词典） */
  gzipPayload?: ArrayBuffer;
  /** 兼容旧版未压缩记录 */
  unit?: UnitUpdate;
  skeleton?: unknown;
}

export interface WebSession {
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
  skeletons: Map<string, unknown>;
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

export const DB_NAME = "readux-web-vault.v1";
export const DB_VERSION = 2;
export const BOOK_STORE = "books";
export const UNIT_CACHE_STORE = "unit_cache";
export const UNIT_CACHE_SCHEMA = "wasm-unit-slim.v4";
export const UNIT_CACHE_MAX_ENTRIES = 2500;
export const STATE_STORAGE_KEY = "readux.web-wasm-state.v1";
export const BG_PUSH_BATCH_SIZE = 4;
export const BG_PUSH_FLUSH_MS = 80;
export const IDB_WRITE_BATCH_SIZE = 12;
export const IDB_WRITE_DEBOUNCE_MS = 400;

export interface WorkerRpcSlot {
  index: number;
  worker: Worker;
  rpcSeq: number;
  pending: Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>;
  inFlightCount: number;
  ready: boolean;
}
