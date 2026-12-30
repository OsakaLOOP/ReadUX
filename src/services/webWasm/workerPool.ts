// Dedicated Dict Worker 与并行 Analysis Worker 池调度、UniDic/kdict 挂载管理。

import {
  emitSessionUpdate,
  notifyListeners,
  webWasmRuntime,
} from "./stateStore";
import {
  currentDictSignature,
  flushPendingIdbWrites,
} from "./vaultStorage";
import {
  getKnowledgeAnalysisCacheSignature,
  hydrateFrontendKnowledgePack,
  type FrontendKnowledgePackBundle,
} from "../../reader/knowledgePack";
import type { DocumentUpdate } from "../../reader/session";
import type { DevResourcesSummary, WebMountedDict, WorkerRpcSlot } from "./types";

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", () => {
    void flushPendingIdbWrites();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") {
      void flushPendingIdbWrites();
      if (webWasmRuntime.dictSlot?.ready) {
        void callSlot(webWasmRuntime.dictSlot, "flush_warm_cache").catch(() => undefined);
      }
    }
  });
}


function resetActiveSessions() {
  for (const session of webWasmRuntime.sessions.values()) {
    if (session.bgBatchTimer !== null) {
      clearTimeout(session.bgBatchTimer);
      session.bgBatchTimer = null;
    }
    session.bgPendingBatch = [];
    session.inflightUnits.clear();
    session.units.clear();
    session.unitTiers.clear();
    session.revision += 1;
    const total = session.plan.units.length;
    const resetSnapshot: DocumentUpdate = {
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
        total,
        basic: 0,
        complete: 0,
        failed: 0,
        pending: total,
        analysis: { complete: 0, total },
        cache: { complete: 0, total },
      },
      changes: [],
    };
    emitSessionUpdate(session.id, resetSnapshot);
    if (!session.paused && !session.closed) {
      webWasmRuntime.scheduleSessionPumpHook?.(session);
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

async function syncDictBootstrapToAnalysisPool(): Promise<void> {
  if (!webWasmRuntime.dictSlot || webWasmRuntime.analysisSlots.length === 0) return;
  const bootstrap = await callSlot<{
    dictNames: string[];
    dictSignature: string;
    exactIndexBytes: Uint8Array | null;
    warmMetaBytes: Uint8Array | null;
  }>(webWasmRuntime.dictSlot, "get_analysis_bootstrap");

  webWasmRuntime.currentDictSignatureStr = bootstrap.dictSignature || currentDictSignature();
  await Promise.all(
    webWasmRuntime.analysisSlots.map((slot) => {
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

/** 按浏览器端四级发现优先级获取 `.rkpack` 字节流并同步广播至 Dict Worker 与全部分析 Worker。 */
async function syncKnowledgePackToWorkers(baseUrl: string): Promise<void> {
  if (!webWasmRuntime.dictSlot) return;

  let packBytes: Uint8Array | null = null;
  try {
    const opfsRes = await callSlot<{ bytes: Uint8Array | null }>(
      webWasmRuntime.dictSlot,
      "read_opfs_knowledge_pack",
    );
    if (opfsRes.bytes && opfsRes.bytes.byteLength > 0) {
      packBytes = opfsRes.bytes;
    }
  } catch {
    /* 忽略 OPFS 读取失败 */
  }

  if (!packBytes) {
    const urls = [
      new URL("packs/default.rkpack", new URL(baseUrl, location.href)).href,
      ...(import.meta.env.DEV
        ? [new URL("api/dev-resources/pack/default.rkpack", new URL(baseUrl, location.href)).href]
        : []),
    ];
    for (const url of urls) {
      try {
        const res = await fetch(url);
        if (!res.ok) continue;
        const ct = res.headers.get("content-type") || "";
        if (ct.includes("text/html")) continue;
        const buf = new Uint8Array(await res.arrayBuffer());
        // 校验标准 ZIP 魔数 PK\x03\x04
        if (buf.byteLength > 32 && buf[0] === 0x50 && buf[1] === 0x4b && buf[2] === 0x03 && buf[3] === 0x04) {
          packBytes = buf;
          break;
        }
      } catch {
        /* 尝试下一个候选 URL */
      }
    }
  }

  if (!packBytes) return;

  const dictCopy = new Uint8Array(packBytes);
  const dictLoadPromise = callSlot<{
    frontendBundleJson?: string;
  }>(
    webWasmRuntime.dictSlot,
    "load_knowledge_pack",
    { bytes: dictCopy, returnFrontendBundle: true },
    [dictCopy.buffer],
  );

  const analysisLoadPromises = webWasmRuntime.analysisSlots.map((slot) => {
    const copy = new Uint8Array(packBytes!);
    return callSlot(slot, "load_knowledge_pack", { bytes: copy, returnFrontendBundle: false }, [
      copy.buffer,
    ]);
  });

  const [dictLoaded] = await Promise.all([dictLoadPromise, ...analysisLoadPromises]);
  if (dictLoaded.frontendBundleJson) {
    hydrateFrontendKnowledgePack(
      JSON.parse(dictLoaded.frontendBundleJson) as FrontendKnowledgePackBundle,
    );
    webWasmRuntime.knowledgeAnalysisSignatureStr = getKnowledgeAnalysisCacheSignature();
  }
}

/** 运行期将 `.rkpack` 字节流装载至全部 WASM Worker，校验通过后持久化至 OPFS 并刷新前端水合包。 */
export async function installWebKnowledgePackBytes(
  bytes: Uint8Array,
  persistToOpfs = true,
): Promise<void> {
  await ensureWasmReady();
  const dictCopy = new Uint8Array(bytes);
  const dictLoadPromise = callSlot<{
    frontendBundleJson?: string;
  }>(
    webWasmRuntime.dictSlot!,
    "load_knowledge_pack",
    { bytes: dictCopy, returnFrontendBundle: true },
    [dictCopy.buffer],
  );
  const analysisLoadPromises = webWasmRuntime.analysisSlots.map((slot) => {
    const copy = new Uint8Array(bytes);
    return callSlot(slot, "load_knowledge_pack", { bytes: copy, returnFrontendBundle: false }, [
      copy.buffer,
    ]);
  });
  const [dictLoaded] = await Promise.all([dictLoadPromise, ...analysisLoadPromises]);
  if (persistToOpfs && webWasmRuntime.dictSlot) {
    const saveCopy = new Uint8Array(bytes);
    await callSlot(webWasmRuntime.dictSlot, "save_opfs_knowledge_pack", { bytes: saveCopy }, [
      saveCopy.buffer,
    ]);
  }
  if (dictLoaded.frontendBundleJson) {
    hydrateFrontendKnowledgePack(
      JSON.parse(dictLoaded.frontendBundleJson) as FrontendKnowledgePackBundle,
    );
    webWasmRuntime.knowledgeAnalysisSignatureStr = getKnowledgeAnalysisCacheSignature();
  }
  resetActiveSessions();
  notifyListeners();
}

/** 清除 OPFS 自定义包并恢复默认语言知识包（优先使用部署/开发态 default.rkpack，否则回退内嵌 free.rkpack）。 */
export async function resetWebKnowledgePack(): Promise<void> {
  await ensureWasmReady();
  if (webWasmRuntime.dictSlot) {
    await callSlot(webWasmRuntime.dictSlot, "remove_opfs_knowledge_pack");
  }
  const baseUrl = import.meta.env.BASE_URL || "/";
  const beforeSummary = webWasmRuntime.knowledgeAnalysisSignatureStr;
  await syncKnowledgePackToWorkers(baseUrl);

  // 若无网络/部署 default.rkpack，回退至内嵌基线 free.rkpack。
  let hasExternal = false;
  const urls = [
    new URL("packs/default.rkpack", new URL(baseUrl, location.href)).href,
    ...(import.meta.env.DEV
      ? [new URL("api/dev-resources/pack/default.rkpack", new URL(baseUrl, location.href)).href]
      : []),
  ];
  for (const url of urls) {
    try {
      const res = await fetch(url, { method: "HEAD" });
      if (res.ok) {
        hasExternal = true;
        break;
      }
    } catch {
      /* ignore */
    }
  }
  if (!hasExternal && webWasmRuntime.dictSlot) {
    const [dictReset] = await Promise.all([
      callSlot<{ frontendBundleJson?: string }>(
        webWasmRuntime.dictSlot,
        "reset_knowledge_pack_to_default",
        { returnFrontendBundle: true },
      ),
      ...webWasmRuntime.analysisSlots.map((slot) =>
        callSlot(slot, "reset_knowledge_pack_to_default", { returnFrontendBundle: false }),
      ),
    ]);
    if (dictReset.frontendBundleJson) {
      hydrateFrontendKnowledgePack(
        JSON.parse(dictReset.frontendBundleJson) as FrontendKnowledgePackBundle,
      );
      webWasmRuntime.knowledgeAnalysisSignatureStr = getKnowledgeAnalysisCacheSignature();
    }
  }
  if (beforeSummary || webWasmRuntime.knowledgeAnalysisSignatureStr) {
    resetActiveSessions();
  }
  notifyListeners();
}

export async function ensureWasmReady() {
  if (!webWasmRuntime.runtimeReadyPromise) {
    ensureWorkersSpawned();
    const baseUrl = import.meta.env.BASE_URL || "/";
    const fallbackDictUrl = new URL("dicts/fallback-starter.kdict", new URL(baseUrl, location.href)).href;
    const devDictUrl = import.meta.env.DEV
      ? new URL("api/dev-resources/dict/shogakukan.kdict", new URL(baseUrl, location.href)).href
      : undefined;

    webWasmRuntime.runtimeReadyPromise = (async () => {
      // 并行初始化 Dict Worker 与所有 Analysis Worker，并建立点对点 MessageChannel 直连端口
      const dictInitPromise = callSlot<{ dicts: WebMountedDict[]; dictSignature: string }>(webWasmRuntime.dictSlot!, "init", {
        fallbackDictUrl,
        devDictUrl,
      });

      const analysisInitPromises = webWasmRuntime.analysisSlots.map((slot) => {
        const channel = new MessageChannel();
        const attachDictPromise = dictInitPromise.then(() =>
          callSlot(webWasmRuntime.dictSlot!, "attach_meta_port", { port: channel.port1 }, [channel.port1]),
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
      webWasmRuntime.dictSlot!.ready = true;
      webWasmRuntime.mountedDictsCache = dictRes.dicts;
      webWasmRuntime.currentDictSignatureStr = dictRes.dictSignature || currentDictSignature();

      const primaryRes = analysisResults[0];
      if (primaryRes) {
        webWasmRuntime.runtimeStatusCache = primaryRes.status;
        if (primaryRes.cachedUnidic) webWasmRuntime.cachedUnidicInOpfs = primaryRes.cachedUnidic;
      }

      await syncKnowledgePackToWorkers(baseUrl);
      await syncDictBootstrapToAnalysisPool();
      notifyListeners();
      return {
        status: webWasmRuntime.runtimeStatusCache,
        dicts: webWasmRuntime.mountedDictsCache,
        cachedUnidic: webWasmRuntime.cachedUnidicInOpfs,
      };
    })().catch((err) => {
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
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessions();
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
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessions();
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
  await syncDictBootstrapToAnalysisPool();
  resetActiveSessions();
  notifyListeners();
  return res.dicts;
}

