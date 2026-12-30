// Dedicated Dict Worker 与并行 Analysis Worker 池调度、UniDic/kdict 挂载管理。

import {
  notifyListeners,
  webWasmRuntime,
} from "./stateStore";
import {
  currentDictSignature,
  flushPendingIdbWrites,
} from "./vaultStorage";
import type { DevResourcesSummary, WebMountedDict, WorkerRpcSlot } from "./types";

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", () => {
    void flushPendingIdbWrites();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") {
      void flushPendingIdbWrites();
    }
  });
}

function notifyDictOverlayChanged() {
  void webWasmRuntime.refreshActiveSessionsLookupHook?.();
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

export function callSlot<T>(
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
  if (!webWasmRuntime.dictSlot) {
    webWasmRuntime.dictSlot = createWorkerSlot(
      -1,
      new Worker(new URL("../../wasm/dict.worker.ts", import.meta.url), { type: "module" }),
    );
  }
  if (webWasmRuntime.analysisSlots.length === 0) {
    const poolSize = computeAnalysisPoolSize();
    for (let i = 0; i < poolSize; i++) {
      webWasmRuntime.analysisSlots.push(
        createWorkerSlot(
          i,
          new Worker(new URL("../../wasm/analysis.worker.ts", import.meta.url), { type: "module" }),
        ),
      );
    }
  }
}

/** 仅初始化纯闭包 Analysis Worker 池，不等待 Dict Worker 或 OPFS 词典挂载。 */
export async function ensureAnalysisReady() {
  if (!webWasmRuntime.analysisReadyPromise) {
    ensureWorkersSpawned();
    webWasmRuntime.analysisReadyPromise = (async () => {
      const analysisResults = await Promise.all(
        webWasmRuntime.analysisSlots.map((slot) =>
          callSlot<{
            status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
            cachedUnidic?: { cwj: boolean; csj: boolean };
          }>(slot, "init", { detectUnidic: slot.index === 0 }).then((res) => {
            slot.ready = true;
            return res;
          }),
        ),
      );
      const primaryRes = analysisResults[0];
      if (primaryRes) {
        webWasmRuntime.runtimeStatusCache = primaryRes.status;
        if (primaryRes.cachedUnidic) webWasmRuntime.cachedUnidicInOpfs = primaryRes.cachedUnidic;
      }
      notifyListeners();
      return {
        status: webWasmRuntime.runtimeStatusCache,
        cachedUnidic: webWasmRuntime.cachedUnidicInOpfs,
      };
    })().catch((err) => {
      webWasmRuntime.analysisReadyPromise = null;
      throw err;
    });
  }
  return webWasmRuntime.analysisReadyPromise;
}

/** 独立初始化 Dict Worker（OPFS `.kdict` 与 `.kmeta.bin`）；就绪后自动刷新活跃会话的 `lookup_revision`。 */
export async function ensureDictReady() {
  if (!webWasmRuntime.dictReadyPromise) {
    ensureWorkersSpawned();
    const baseUrl = import.meta.env.BASE_URL || "/";
    const fallbackDictUrl = new URL("dicts/fallback-starter.kdict", new URL(baseUrl, location.href)).href;
    const devDictUrl = import.meta.env.DEV
      ? new URL("api/dev-resources/dict/shogakukan.kdict", new URL(baseUrl, location.href)).href
      : undefined;

    webWasmRuntime.dictReadyPromise = (async () => {
      const dictRes = await callSlot<{ dicts: WebMountedDict[]; dictSignature: string }>(
        webWasmRuntime.dictSlot!,
        "init",
        { fallbackDictUrl, devDictUrl },
      );
      webWasmRuntime.dictSlot!.ready = true;
      webWasmRuntime.mountedDictsCache = dictRes.dicts;
      webWasmRuntime.currentDictSignatureStr = dictRes.dictSignature || currentDictSignature();
      notifyListeners();
      void webWasmRuntime.refreshActiveSessionsLookupHook?.();
      return { dicts: webWasmRuntime.mountedDictsCache };
    })().catch((err) => {
      webWasmRuntime.dictReadyPromise = null;
      throw err;
    });
  }
  return webWasmRuntime.dictReadyPromise;
}

export async function ensureWasmReady() {
  if (!webWasmRuntime.runtimeReadyPromise) {
    webWasmRuntime.runtimeReadyPromise = Promise.all([
      ensureAnalysisReady(),
      ensureDictReady(),
    ])
      .then(([analysisRes, dictRes]) => ({
        status: analysisRes.status,
        dicts: dictRes.dicts,
        cachedUnidic: analysisRes.cachedUnidic,
      }))
      .catch((err) => {
        webWasmRuntime.runtimeReadyPromise = null;
        throw err;
      });
  }
  return webWasmRuntime.runtimeReadyPromise;
}


/** 仅在主分析 Worker（index=0）后台异步加载 OPFS 全量 UniDic，绝不阻塞首屏与词典交互。 */
export function triggerBackgroundOpfsUnidicLoad(): void {
  if (webWasmRuntime.runtimeStatusCache.unidic_cwj_loaded || webWasmRuntime.runtimeStatusCache.unidic_csj_loaded) return;
  const reg: "cwj" | "csj" | null = webWasmRuntime.cachedUnidicInOpfs.cwj ? "cwj" : webWasmRuntime.cachedUnidicInOpfs.csj ? "csj" : null;
  if (!reg || webWasmRuntime.backgroundUnidicLoadPromise || !webWasmRuntime.analysisSlots[0]) return;

  webWasmRuntime.backgroundUnidicLoadPromise = (async () => {
    try {
      const res = await callSlot<{
        loaded: boolean;
        status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
        cachedUnidic?: { cwj: boolean; csj: boolean };
      }>(webWasmRuntime.analysisSlots[0], "ensure_cached_unidic", { register: reg });
      webWasmRuntime.runtimeStatusCache = res.status;
      if (res.cachedUnidic) webWasmRuntime.cachedUnidicInOpfs = res.cachedUnidic;
      notifyListeners();
      if (res.loaded) {
        void webWasmRuntime.upgradeLightweightUnitsHook?.();
      }
      return Boolean(res.loaded);
    } catch {
      return false;
    } finally {
      webWasmRuntime.backgroundUnidicLoadPromise = null;
    }
  })();
}


export async function ensureDevUnidicLoaded(): Promise<boolean> {
  if (webWasmRuntime.runtimeStatusCache.unidic_cwj_loaded || webWasmRuntime.runtimeStatusCache.unidic_csj_loaded) return true;
  if (!import.meta.env.DEV) return false;
  if (webWasmRuntime.devUnidicLoadPromise) return webWasmRuntime.devUnidicLoadPromise;
  if (webWasmRuntime.devUnidicLoadAttempted) return false;

  webWasmRuntime.devUnidicLoadAttempted = true;
  webWasmRuntime.devUnidicLoadPromise = (async () => {
    try {
      await ensureWasmReady();
      const res = await callSlot<{ status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean } }>(
        webWasmRuntime.analysisSlots[0],
        "fetch_and_load_unidic",
        { register: "cwj", url: "/api/dev-resources/unidic/cwj.dic" },
      );
      webWasmRuntime.runtimeStatusCache = res.status;
      notifyListeners();
      void webWasmRuntime.upgradeLightweightUnitsHook?.();
      return Boolean(res.status.unidic_cwj_loaded);
    } catch {
      return false;
    } finally {
      webWasmRuntime.devUnidicLoadPromise = null;
    }
  })();
  return webWasmRuntime.devUnidicLoadPromise;
}

export async function loadDevUnidic(register: "cwj" | "csj" = "cwj") {
  await ensureWasmReady();
  const res = await callSlot<{
    status: { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
    cachedUnidic?: { cwj: boolean; csj: boolean };
  }>(webWasmRuntime.analysisSlots[0], "fetch_and_load_unidic", {
    register,
    url: `/api/dev-resources/unidic/${register}.dic`,
  });
  webWasmRuntime.runtimeStatusCache = res.status;
  if (res.cachedUnidic) webWasmRuntime.cachedUnidicInOpfs = res.cachedUnidic;
  notifyListeners();
  void webWasmRuntime.upgradeLightweightUnitsHook?.();
  return res.status;
}

export function pickAnalysisSlot(requirePrimary: boolean): WorkerRpcSlot {
  if (requirePrimary || webWasmRuntime.analysisSlots.length === 1) {
    return webWasmRuntime.analysisSlots[0];
  }
  let best = webWasmRuntime.analysisSlots[0];
  for (let i = 1; i < webWasmRuntime.analysisSlots.length; i++) {
    if (webWasmRuntime.analysisSlots[i].inFlightCount < best.inFlightCount) {
      best = webWasmRuntime.analysisSlots[i];
    }
  }
  return best;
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


export async function mountDevKdict(name: string): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const res = await callSlot<{ mounted: WebMountedDict; dicts: WebMountedDict[]; dictSignature: string }>(
    webWasmRuntime.dictSlot!,
    "fetch_and_mount_kdict",
    { url: `/api/dev-resources/dict/${encodeURIComponent(name)}`, fileName: name },
  );
  webWasmRuntime.mountedDictsCache = res.dicts;
  webWasmRuntime.currentDictSignatureStr = res.dictSignature || currentDictSignature();
  notifyDictOverlayChanged();
  notifyListeners();
  return res.dicts;
}


export async function uploadKdictFile(file: File): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const bytes = new Uint8Array(await file.arrayBuffer());
  const res = await callSlot<{ mounted: WebMountedDict; dicts: WebMountedDict[]; dictSignature: string }>(
    webWasmRuntime.dictSlot!,
    "upload_kdict",
    { fileName: file.name, bytes },
    [bytes.buffer],
  );
  webWasmRuntime.mountedDictsCache = res.dicts;
  webWasmRuntime.currentDictSignatureStr = res.dictSignature || currentDictSignature();
  notifyDictOverlayChanged();
  notifyListeners();
  return res.dicts;
}

export async function unmountKdict(bundleId: string): Promise<WebMountedDict[]> {
  await ensureWasmReady();
  const res = await callSlot<{ dicts: WebMountedDict[]; dictSignature: string }>(webWasmRuntime.dictSlot!, "unmount_kdict", {
    bundleId,
  });
  webWasmRuntime.mountedDictsCache = res.dicts;
  webWasmRuntime.currentDictSignatureStr = res.dictSignature || currentDictSignature();
  notifyDictOverlayChanged();
  notifyListeners();
  return res.dicts;
}

