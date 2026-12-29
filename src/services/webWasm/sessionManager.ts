// 文本单元分析、IDB 缓存水合、事件驱动微批推流与视口抢占调度。

import type { DocumentUpdate, UnitUpdate } from "../../reader/session";
import type { UnifiedDocument } from "../../types/nlp";
import { fetchFrozenUnit, fetchPack, prefetchFrozenUnits } from "./frozenStore";
import {
  base64ToBytes,
  emitSessionUpdate,
  registerRefreshActiveSessionsLookupHook,
  registerSessionPumpHook,
  registerUpgradeLightweightUnitsHook,
  webWasmRuntime,
} from "./stateStore";
import {
  buildUnitCacheKey,
  enqueueIdbUnitWrite,
  idbGetUnitCache,
  idbGetUnitCacheBatch,
} from "./vaultStorage";
import { callSlot, pickAnalysisSlot, triggerBackgroundOpfsUnidicLoad } from "./workerPool";
import {
  BG_PUSH_BATCH_SIZE,
  BG_PUSH_FLUSH_MS,
  type UnidicTier,
  type WebSession,
  type WorkerRpcSlot,
} from "./types";

/** 后台 UniDic 就绪后，仅对活跃视口邻域内曾使用轻量切分的单元执行 `artifact_revision` 增量升级。 */
export async function upgradeActiveLightweightUnits() {
  for (const session of webWasmRuntime.sessions.values()) {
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

/** 计算单元在自身上下文内的锚点字符范围。 */
function unitLocalAnchorRange(session: WebSession, unitId: string): [number, number] | null {
  const idx = session.unitIndexById.get(unitId);
  if (idx === undefined) return null;
  const u = session.plan.units[idx];
  if (!u) return null;
  return [
    u.anchor.char_range[0] - u.context_range[0],
    u.anchor.char_range[1] - u.context_range[0],
  ];
}

/** 批量调用 Dict Worker 执行 Stage 2 `resolve_skeletons_batch`，返回按顺序对齐的 `LookupTargetGroup[]`。 */
export async function resolveLookupsForUnits(
  session: WebSession,
  unitIds: string[],
): Promise<Map<string, unknown>> {
  const out = new Map<string, unknown>();
  if (!webWasmRuntime.dictSlot?.ready || unitIds.length === 0) return out;
  const items: Array<{ skeleton: unknown; anchor_range: [number, number] }> = [];
  const validIds: string[] = [];
  for (const id of unitIds) {
    const skeleton = session.skeletons.get(id);
    const anchor = unitLocalAnchorRange(session, id);
    if (!skeleton || !anchor) continue;
    items.push({ skeleton, anchor_range: anchor });
    validIds.push(id);
  }
  if (items.length === 0) return out;
  try {
    const groups = await callSlot<unknown[]>(webWasmRuntime.dictSlot, "resolve_skeletons_batch", {
      items,
    });
    for (let i = 0; i < validIds.length && i < groups.length; i++) {
      out.set(validIds[i], groups[i]);
    }
  } catch {
    /* 合并失败不影响正文与句法展示 */
  }
  return out;
}

/** 增删词典后仅对活跃会话内已加载单元重算 `lookup` 并递增 `lookup_revision`，零重析。 */
export async function refreshActiveSessionsLookup(): Promise<void> {
  for (const session of webWasmRuntime.sessions.values()) {
    if (session.closed) continue;
    const loadedIds = [...session.skeletons.keys()].filter((id) => session.units.has(id));
    if (loadedIds.length === 0) continue;
    const resolved = await resolveLookupsForUnits(session, loadedIds);
    const changed: UnitUpdate[] = [];
    for (const [id, lookup] of resolved) {
      const prev = session.units.get(id);
      if (!prev) continue;
      const updated: UnitUpdate = {
        ...prev,
        lookup,
        lookup_revision: (prev.lookup_revision ?? 0) + 1,
      };
      session.units.set(id, updated);
      changed.push(updated);
    }
    if (changed.length > 0 && !session.closed) {
      flushBackgroundBatch(session);
      const baseRevision = session.revision;
      session.revision++;
      emitSessionUpdate(session.id, buildSessionDelta(session, baseRevision, changed));
    }
  }
}

async function tryHydrateUnitFromIdb(session: WebSession, unitId: string): Promise<UnitUpdate | null> {
  const existing = session.units.get(unitId);
  if (existing && existing.stage === "complete") return existing;
  const identity = session.unitIdentities.get(unitId);
  if (!identity) return null;
  const cached = await idbGetUnitCache(buildUnitCacheKey(identity));
  if (!cached) return null;
  if (cached.skeleton) {
    session.skeletons.set(unitId, cached.skeleton);
  }
  const hydrated: UnitUpdate = { ...cached.unit, unit_id: unitId };
  session.units.set(unitId, hydrated);
  session.unitTiers.set(unitId, cached.record.unidicTier);
  return hydrated;
}

export async function analyzeUnitForSession(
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
        if (cached.skeleton) {
          session.skeletons.set(unitId, cached.skeleton);
        }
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
    const hasLoadedUnidic = webWasmRuntime.runtimeStatusCache.unidic_cwj_loaded || webWasmRuntime.runtimeStatusCache.unidic_csj_loaded;
    if (!frozenUnidicBytes && !hasLoadedUnidic && (webWasmRuntime.cachedUnidicInOpfs.cwj || webWasmRuntime.cachedUnidicInOpfs.csj)) {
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
      skeleton: unknown;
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

    const prev = session.units.get(unitId);
    const prevRevision = prev?.artifact_revision ?? 0;
    const prevLookupRev = prev?.lookup_revision ?? 0;
    session.skeletons.set(unitId, res.skeleton);
    const update: UnitUpdate = {
      unit_id: unitId,
      stage: "complete",
      analysis_complete: true,
      analysis_runs: 1,
      cache_reads: res.used_frozen_external ? 1 : 0,
      artifact_revision: forceReanalyze ? prevRevision + 1 : 1,
      lookup_revision: prevLookupRev,
      document: res.document,
      lookup: null,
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
      skeleton: res.skeleton,
    });

    return update;
  })().finally(() => {
    session.inflightUnits.delete(unitId);
  });

  session.inflightUnits.set(unitId, task);
  return task;
}

export function buildSessionSnapshot(session: WebSession): DocumentUpdate {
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

export function buildSessionDelta(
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

export function flushBackgroundBatch(session: WebSession) {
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
export function scheduleSessionPump(session: WebSession) {
  if (session.bgScheduled || session.paused || session.closed) return;
  session.bgScheduled = true;
  void runSessionPump(session).finally(() => {
    session.bgScheduled = false;
    if (!session.paused && !session.closed && session.units.size < session.plan.units.length) {
      // 仍有未完成单元且存在并发竞争时继续排程
      const hasIdle = webWasmRuntime.analysisSlots.some((s) => s.inFlightCount === 0);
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
      if (hit.skeleton) {
        session.skeletons.set(item.id, hit.skeleton);
      }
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
    const idleSlots = webWasmRuntime.analysisSlots.filter((s) => s.inFlightCount === 0);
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

export async function loadSessionRange(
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
            preferredSlot: webWasmRuntime.analysisSlots[idx % webWasmRuntime.analysisSlots.length],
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
          preferredSlot: webWasmRuntime.analysisSlots[(priorityCount + idx) % webWasmRuntime.analysisSlots.length],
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

  // 对当前可视区间缺失 lookup 的单元单次批量调用 Dict Worker 合并（冷态零阻塞）
  const needLookupIds = visible
    .filter((u) => session.skeletons.has(u.id) && !session.units.get(u.id)?.lookup)
    .map((u) => u.id);
  if (needLookupIds.length > 0 && myEpoch === session.rangeEpoch) {
    const resolved = await resolveLookupsForUnits(session, needLookupIds);
    for (const [id, lookup] of resolved) {
      const prev = session.units.get(id);
      if (!prev) continue;
      session.units.set(id, {
        ...prev,
        lookup,
        lookup_revision: (prev.lookup_revision ?? 0) + 1,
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


registerSessionPumpHook(scheduleSessionPump);
registerUpgradeLightweightUnitsHook(upgradeActiveLightweightUnits);
registerRefreshActiveSessionsLookupHook(refreshActiveSessionsLookup);
