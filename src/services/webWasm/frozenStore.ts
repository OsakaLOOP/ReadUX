// Frozen 指纹匹配（SHA256 / SimHash）、预推理资源预取与 Colab 工单提交。

import { submitInferenceTicket, type InferenceTicketRecord } from "../webBackend";
import { base64ToBytes } from "./stateStore";
import { idbGetBook } from "./vaultStorage";
import type {
  FrozenManifest,
  FrozenShaBucketEntry,
  FrozenSimhashBucket,
  FrozenUnitPayload,
  ParagraphFingerprintDto,
  SimhashAdvisoryReport,
  UnitIdentityDto,
} from "./types";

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

export async function matchFingerprintsAgainstFrozen(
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
export async function fetchPack(packUrl: string) {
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

export async function prefetchFrozenUnits(items: Array<{ sha256: string; routing_digest: string }>) {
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

export async function fetchFrozenUnit(sha256: string, routingDigest: string): Promise<FrozenUnitPayload> {
  const key = frozenCacheKey(sha256, routingDigest);
  const existing = frozenUnitCache.get(key);
  if (existing) return existing;
  if (!import.meta.env.DEV) {
    return { found: false, externalBytes: null, externalModel: null, unidicBytes: null };
  }
  await prefetchFrozenUnits([{ sha256, routing_digest: routingDigest }]);
  return frozenUnitCache.get(key) ?? { found: false, externalBytes: null, externalModel: null, unidicBytes: null };
}


export async function getBookAdvisory(bookId: string): Promise<SimhashAdvisoryReport | null> {
  const stored = await idbGetBook(bookId);
  return stored?.advisory ?? null;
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

