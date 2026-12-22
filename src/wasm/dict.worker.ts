/// <reference lib="webworker" />
/**
 * 专用词典与前台交互 Worker（Dict / Interactive Worker）。
 * - 独占持有 OPFS `/dicts/*.kdict` 的 `FileSystemSyncAccessHandle`，不加载 377MB UniDic，不执行后台整书分析。
 * - 持久化三层二进制侧车：`<file>.kidx.bin`、`exact-index.v1.bin`、`target-meta-warm.v1.gz`，将冷启动压至百毫秒级。
 * - 通过 `MessageChannel` 直连 Analysis Worker 池，零主线程中转地批量供给冷态缺失词 `TargetMeta`。
 */
import initWasm, { ReaduxWasm } from "./pkg/readux_wasm.js";

interface RpcRequest {
  id: number;
  method: string;
  params: Record<string, unknown>;
}

interface MountedDictMeta {
  bundle_id: string;
  source_name: string;
  display_name: string;
  canonical_count: number;
  alias_count: number;
  block_count: number;
  fileName: string;
  fileSize: number;
  lastModified: number;
  isFallback?: boolean;
}

interface MetaPortRequest {
  reqId: number;
  words: string[];
}

let wasm: ReaduxWasm | null = null;
const opfsDictHandles = new Map<string, FileSystemSyncAccessHandle>();
const opfsDictByBundleId = new Map<string, MountedDictMeta>();
let rootDirHandle: FileSystemDirectoryHandle | null = null;
let currentJointSignature = "";
let cachedExactIndexBytes: Uint8Array | null = null;
let cachedWarmMetaBytes: Uint8Array | null = null;
let warmFlushTimer: ReturnType<typeof setTimeout> | null = null;
let idleTrimTimer: ReturnType<typeof setTimeout> | null = null;
let lastInitDictUrls: { devDictUrl: string; fallbackDictUrl: string } = {
  devDictUrl: "",
  fallbackDictUrl: "/dicts/fallback-starter.kdict",
};

const WARM_FLUSH_MIN_DIRTY = 96;
const WARM_FLUSH_DEBOUNCE_MS = 1200;
const IDLE_TRIM_DELAY_MS = 8000;
const IDLE_BLOCK_CACHE_KEEP = 48;

async function ensureDir(parent: FileSystemDirectoryHandle, name: string): Promise<FileSystemDirectoryHandle> {
  return parent.getDirectoryHandle(name, { create: true });
}

async function getReaduxOpfsRoot(): Promise<FileSystemDirectoryHandle> {
  if (!rootDirHandle) {
    const root = await navigator.storage.getDirectory();
    rootDirHandle = await ensureDir(root, "readux");
  }
  return rootDirHandle;
}

function readSyncSlice(handle: FileSystemSyncAccessHandle, offset: number, length: number): Uint8Array {
  const buf = new Uint8Array(length);
  const read = handle.read(buf, { at: offset });
  return read === length ? buf : buf.subarray(0, read);
}

async function readOpfsFileBytes(dir: FileSystemDirectoryHandle, fileName: string): Promise<Uint8Array | null> {
  try {
    const fh = await dir.getFileHandle(fileName);
    const file = await fh.getFile();
    return new Uint8Array(await file.arrayBuffer());
  } catch {
    return null;
  }
}

async function writeOpfsFile(
  dir: FileSystemDirectoryHandle,
  fileName: string,
  bytes: Uint8Array,
): Promise<FileSystemFileHandle | null> {
  try {
    const fh = await dir.getFileHandle(fileName, { create: true });
    const syncHandle = await (
      fh as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
    ).createSyncAccessHandle();
    try {
      syncHandle.truncate(0);
      syncHandle.write(bytes, { at: 0 });
      syncHandle.flush();
    } finally {
      syncHandle.close();
    }
    return fh;
  } catch {
    return null;
  }
}

function fileSignature(fileName: string, size: number, lastModified: number): string {
  return `${fileName}:${size}:${lastModified}`;
}

function computeJointSignature(): string {
  return [...opfsDictByBundleId.values()]
    .sort((a, b) => a.bundle_id.localeCompare(b.bundle_id))
    .map((d) => `${d.bundle_id}:${d.fileSize}:${d.lastModified}`)
    .join("|");
}

function kidxFileName(kdictName: string): string {
  return `${kdictName}.kidx.bin`;
}

function scheduleWarmFlushAndIdleTrim() {
  if (!wasm) return;
  if (wasm.dirty_target_meta_inserts() >= WARM_FLUSH_MIN_DIRTY && warmFlushTimer === null) {
    warmFlushTimer = setTimeout(() => {
      warmFlushTimer = null;
      void flushWarmMetaSnapshot();
    }, WARM_FLUSH_DEBOUNCE_MS);
  }
  if (idleTrimTimer !== null) clearTimeout(idleTrimTimer);
  idleTrimTimer = setTimeout(() => {
    idleTrimTimer = null;
    if (wasm) {
      wasm.trim_dict_caches(IDLE_BLOCK_CACHE_KEEP);
      if (wasm.dirty_target_meta_inserts() > 0) {
        void flushWarmMetaSnapshot();
      }
    }
  }, IDLE_TRIM_DELAY_MS);
}

async function flushWarmMetaSnapshot() {
  if (!wasm || !currentJointSignature) return;
  try {
    const warmBytes = wasm.export_target_meta_warm(currentJointSignature, 16384);
    cachedWarmMetaBytes = warmBytes;
    const root = await getReaduxOpfsRoot();
    const dictsDir = await ensureDir(root, "dicts");
    await writeOpfsFile(dictsDir, "target-meta-warm.v1.gz", warmBytes);
  } catch {
    /* 忽略热身快照落盘异常 */
  }
}

async function mountKdictBytesInMemory(
  fileName: string,
  bytes: Uint8Array,
  isFallback = false,
): Promise<MountedDictMeta> {
  if (!wasm) throw new Error("Dict WASM 运行时尚未初始化");
  const infoJson = wasm.mount_kdict_bytes(bytes, null);
  const info = JSON.parse(infoJson) as Omit<MountedDictMeta, "fileName" | "fileSize" | "lastModified" | "isFallback">;
  const meta: MountedDictMeta = {
    ...info,
    fileName,
    fileSize: bytes.byteLength,
    lastModified: 0,
    isFallback,
  };
  opfsDictByBundleId.set(info.bundle_id, meta);
  return meta;
}

async function mountOpfsDictHandle(
  dictsDir: FileSystemDirectoryHandle,
  fileName: string,
  fileHandle: FileSystemFileHandle,
  deferRebuild: boolean,
  isFallback = false,
): Promise<MountedDictMeta> {
  if (!wasm) throw new Error("Dict WASM 运行时尚未初始化");
  const existingHandle = opfsDictHandles.get(fileName);
  if (existingHandle) {
    existingHandle.close();
    opfsDictHandles.delete(fileName);
  }

  const fileMeta = await fileHandle.getFile().catch(() => null);
  const lastModified = fileMeta?.lastModified ?? 0;

  let syncHandle: FileSystemSyncAccessHandle;
  try {
    syncHandle = await (
      fileHandle as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
    ).createSyncAccessHandle();
  } catch {
    const file = fileMeta ?? (await fileHandle.getFile());
    const bytes = new Uint8Array(await file.arrayBuffer());
    return mountKdictBytesInMemory(fileName, bytes, isFallback);
  }

  const size = syncHandle.getSize();
  const sig = fileSignature(fileName, size, lastModified);
  const readSlice = (offset: number, length: number) => readSyncSlice(syncHandle, offset, length);
  const readBlock = (bundleId: string, offset: number, length: number) => {
    const target = opfsDictByBundleId.get(bundleId);
    const h = target ? opfsDictHandles.get(target.fileName) ?? syncHandle : syncHandle;
    return readSyncSlice(h, offset, length);
  };

  try {
    // 优先尝试从 OPFS 二进制索引快照（.kidx.bin）秒级恢复，跳过 Zlib 解压与全部哈希/CSR 构建
    let infoJson: string | null = null;
    let loadedFromCache = false;
    if (size >= 64 * 1024) {
      const kidxBytes = await readOpfsFileBytes(dictsDir, kidxFileName(fileName));
      if (kidxBytes && kidxBytes.byteLength > 16) {
        try {
          infoJson = wasm.mount_kdict_opfs_cached(kidxBytes, sig, readBlock, null, deferRebuild);
          loadedFromCache = true;
        } catch {
          infoJson = null;
        }
      }
    }

    if (!infoJson) {
      infoJson = wasm.mount_kdict_opfs(size, readSlice, readBlock, null, deferRebuild);
    }

    const info = JSON.parse(infoJson) as Omit<MountedDictMeta, "fileName" | "fileSize" | "lastModified" | "isFallback">;
    const meta: MountedDictMeta = {
      ...info,
      fileName,
      fileSize: size,
      lastModified,
      isFallback,
    };
    opfsDictHandles.set(fileName, syncHandle);
    opfsDictByBundleId.set(info.bundle_id, meta);

    // 首次完整解析大型 .kdict 后，持久化 .kidx.bin 供下次冷启动秒载
    if (!loadedFromCache && size >= 64 * 1024) {
      try {
        const cacheBytes = wasm.export_kdict_index_cache(info.bundle_id, sig);
        await writeOpfsFile(dictsDir, kidxFileName(fileName), cacheBytes);
      } catch {
        /* 缓存写盘失败不影响正常查词 */
      }
    }

    return meta;
  } catch (err) {
    syncHandle.close();
    throw err;
  }
}

async function finalizeMountsAndLoadSidecars(dictsDir: FileSystemDirectoryHandle) {
  if (!wasm) return;
  const sig = computeJointSignature();
  currentJointSignature = sig;

  const existingExact = await readOpfsFileBytes(dictsDir, "exact-index.v1.bin");
  const hitExact = wasm.finalize_dict_mounts_with_exact_index(existingExact, sig);
  if (hitExact && existingExact) {
    cachedExactIndexBytes = existingExact;
  } else {
    const exported = wasm.export_exact_index(sig);
    cachedExactIndexBytes = exported ?? null;
    if (exported && exported.byteLength > 0) {
      await writeOpfsFile(dictsDir, "exact-index.v1.bin", exported);
    }
  }

  // 加载高频词 TargetMeta 热身快照
  cachedWarmMetaBytes = null;
  const warmBytes = await readOpfsFileBytes(dictsDir, "target-meta-warm.v1.gz");
  if (warmBytes && warmBytes.byteLength > 10) {
    try {
      wasm.load_target_meta_warm(warmBytes, sig);
      cachedWarmMetaBytes = warmBytes;
    } catch {
      cachedWarmMetaBytes = null;
    }
  }
}

async function fetchAndMountDictFromUrl(
  url: string,
  fileName: string,
  isFallback: boolean,
): Promise<MountedDictMeta | null> {
  if (!wasm) return null;
  try {
    const res = await fetch(url);
    if (!res.ok) return null;
    const contentType = res.headers.get("content-type") || "";
    if (contentType.includes("text/html")) return null;
    const bytes = new Uint8Array(await res.arrayBuffer());
    if (bytes.byteLength < 16) return null;
    const root = await getReaduxOpfsRoot();
    const dictsDir = await ensureDir(root, "dicts");
    const fileHandle = await writeOpfsFile(dictsDir, fileName, bytes);
    const meta = fileHandle
      ? await mountOpfsDictHandle(dictsDir, fileName, fileHandle, true, isFallback)
      : await mountKdictBytesInMemory(fileName, bytes, isFallback);
    await finalizeMountsAndLoadSidecars(dictsDir);
    return meta;
  } catch {
    return null;
  }
}

async function removeFallbackDictIfPresent() {
  if (!wasm) return;
  const fallbacks = [...opfsDictByBundleId.entries()].filter(([, meta]) => Boolean(meta.isFallback));
  if (fallbacks.length === 0) return;
  const root = await getReaduxOpfsRoot();
  const dictsDir = await ensureDir(root, "dicts");
  for (const [bundleId, meta] of fallbacks) {
    wasm.unmount_dict(bundleId);
    opfsDictByBundleId.delete(bundleId);
    const h = opfsDictHandles.get(meta.fileName);
    if (h) {
      h.close();
      opfsDictHandles.delete(meta.fileName);
    }
    await dictsDir.removeEntry(meta.fileName).catch(() => undefined);
    await dictsDir.removeEntry(kidxFileName(meta.fileName)).catch(() => undefined);
  }
  await finalizeMountsAndLoadSidecars(dictsDir);
}

async function ensureDefaultDictMounted(params: Record<string, unknown>) {
  if (!wasm || opfsDictByBundleId.size > 0) return;
  const devDictUrl = typeof params.devDictUrl === "string" ? params.devDictUrl : lastInitDictUrls.devDictUrl;
  if (devDictUrl) {
    const mounted = await fetchAndMountDictFromUrl(devDictUrl, "shogakukan.kdict", false);
    if (mounted) return;
  }
  const fallbackUrl =
    typeof params.fallbackDictUrl === "string" ? params.fallbackDictUrl : lastInitDictUrls.fallbackDictUrl;
  await fetchAndMountDictFromUrl(fallbackUrl, "fallback-starter.kdict", true);
}

function attachMetaPort(port: MessagePort) {
  port.onmessage = (event: MessageEvent<MetaPortRequest>) => {
    const { reqId, words } = event.data;
    try {
      if (!wasm) throw new Error("Dict WASM 尚未初始化");
      const batch = wasm.resolve_target_meta_batch(JSON.stringify(words || []));
      scheduleWarmFlushAndIdleTrim();
      port.postMessage({ reqId, ok: true, bytes: batch }, [batch.buffer]);
    } catch (error) {
      port.postMessage({
        reqId,
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      });
    }
  };
  port.start();
}

async function initRuntime(params: Record<string, unknown>) {
  if (!wasm) {
    const wasmUrl = typeof params.wasmUrl === "string" ? params.wasmUrl : undefined;
    await initWasm(wasmUrl);
    wasm = new ReaduxWasm();
  }
  if (typeof params.devDictUrl === "string") lastInitDictUrls.devDictUrl = params.devDictUrl;
  if (typeof params.fallbackDictUrl === "string") lastInitDictUrls.fallbackDictUrl = params.fallbackDictUrl;

  const root = await getReaduxOpfsRoot();
  const dictsDir = await ensureDir(root, "dicts");
  const files: Array<{ name: string; handle: FileSystemFileHandle }> = [];
  const iter = (dictsDir as unknown as AsyncIterable<[string, FileSystemHandle]>)[Symbol.asyncIterator]();
  while (true) {
    const next = await iter.next();
    if (next.done) break;
    const [name, handle] = next.value;
    if (handle.kind === "file" && name.endsWith(".kdict")) {
      files.push({ name, handle: handle as FileSystemFileHandle });
    }
  }
  files.sort((a, b) => a.name.localeCompare(b.name));

  const formalFiles = files.filter((f) => f.name !== "fallback-starter.kdict");
  const fallbackFile = files.find((f) => f.name === "fallback-starter.kdict");

  if (formalFiles.length > 0) {
    for (const item of formalFiles) {
      await mountOpfsDictHandle(dictsDir, item.name, item.handle, true, false);
    }
    await finalizeMountsAndLoadSidecars(dictsDir);
    if (fallbackFile) {
      await dictsDir.removeEntry(fallbackFile.name).catch(() => undefined);
    }
  } else {
    const devDictUrl = lastInitDictUrls.devDictUrl;
    let upgraded = false;
    if (devDictUrl) {
      const mounted = await fetchAndMountDictFromUrl(devDictUrl, "shogakukan.kdict", false);
      if (mounted) {
        upgraded = true;
        if (fallbackFile) {
          await dictsDir.removeEntry(fallbackFile.name).catch(() => undefined);
        }
      }
    }
    if (!upgraded) {
      if (fallbackFile) {
        await mountOpfsDictHandle(dictsDir, fallbackFile.name, fallbackFile.handle, true, true);
        await finalizeMountsAndLoadSidecars(dictsDir);
      } else {
        await ensureDefaultDictMounted(params);
      }
    }
  }

  return {
    dicts: [...opfsDictByBundleId.values()],
    dictSignature: currentJointSignature,
  };
}

async function handleMethod(method: string, params: Record<string, unknown>): Promise<{ result: unknown; transfer?: Transferable[] }> {
  if (method === "init") return { result: await initRuntime(params) };
  if (!wasm) throw new Error("Dict WASM 尚未初始化");

  switch (method) {
    case "attach_meta_port": {
      const port = params.port as MessagePort | undefined;
      if (port) attachMetaPort(port);
      return { result: { attached: true } };
    }

    case "get_analysis_bootstrap": {
      const exactCopy = cachedExactIndexBytes ? new Uint8Array(cachedExactIndexBytes) : null;
      const warmCopy = cachedWarmMetaBytes ? new Uint8Array(cachedWarmMetaBytes) : null;
      const transfer: Transferable[] = [];
      if (exactCopy) transfer.push(exactCopy.buffer);
      if (warmCopy) transfer.push(warmCopy.buffer);
      return {
        result: {
          dictNames: [...opfsDictByBundleId.values()].map((d) => d.display_name),
          dictSignature: currentJointSignature,
          exactIndexBytes: exactCopy,
          warmMetaBytes: warmCopy,
        },
        transfer,
      };
    }

    case "upload_kdict": {
      const fileName = String(params.fileName || "custom.kdict").replace(/[^a-zA-Z0-9._\-\u4e00-\u9fff]/g, "_");
      const bytes = params.bytes as Uint8Array;
      const root = await getReaduxOpfsRoot();
      const dictsDir = await ensureDir(root, "dicts");
      const fh = await writeOpfsFile(dictsDir, fileName, bytes);
      const meta = fh
        ? await mountOpfsDictHandle(dictsDir, fileName, fh, true, false)
        : await mountKdictBytesInMemory(fileName, bytes, false);
      if (fileName !== "fallback-starter.kdict") {
        await removeFallbackDictIfPresent();
      } else {
        await finalizeMountsAndLoadSidecars(dictsDir);
      }
      return {
        result: {
          mounted: meta,
          dicts: [...opfsDictByBundleId.values()],
          dictSignature: currentJointSignature,
        },
      };
    }

    case "fetch_and_mount_kdict": {
      const url = String(params.url || "");
      const fileName = String(params.fileName || "dict.kdict").replace(/[^a-zA-Z0-9._\-\u4e00-\u9fff]/g, "_");
      const mounted = await fetchAndMountDictFromUrl(url, fileName, false);
      if (!mounted) throw new Error(`拉取并挂载词典失败：${fileName}`);
      if (fileName !== "fallback-starter.kdict") {
        await removeFallbackDictIfPresent();
      }
      return {
        result: {
          mounted,
          dicts: [...opfsDictByBundleId.values()],
          dictSignature: currentJointSignature,
        },
      };
    }

    case "unmount_kdict": {
      const bundleId = String(params.bundleId || "");
      const meta = opfsDictByBundleId.get(bundleId);
      const root = await getReaduxOpfsRoot();
      const dictsDir = await ensureDir(root, "dicts");
      if (meta) {
        wasm.unmount_dict(bundleId);
        opfsDictByBundleId.delete(bundleId);
        const h = opfsDictHandles.get(meta.fileName);
        if (h) {
          h.close();
          opfsDictHandles.delete(meta.fileName);
        }
        await dictsDir.removeEntry(meta.fileName).catch(() => undefined);
        await dictsDir.removeEntry(kidxFileName(meta.fileName)).catch(() => undefined);
      }
      if (opfsDictByBundleId.size === 0) {
        await ensureDefaultDictMounted({});
      } else {
        await finalizeMountsAndLoadSidecars(dictsDir);
      }
      return {
        result: {
          dicts: [...opfsDictByBundleId.values()],
          dictSignature: currentJointSignature,
        },
      };
    }

    case "query_target_lookup": {
      const targetJson = JSON.stringify(params.target);
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      return {
        result: JSON.parse(wasm.query_target_lookup(targetJson, selectedForm, priorityJson)),
      };
    }

    case "search": {
      const word = String(params.word || "");
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      return {
        result: JSON.parse(wasm.search(word, selectedForm, priorityJson)),
      };
    }

    case "load_dict_entry": {
      return { result: JSON.parse(wasm.load_dict_entry(String(params.entryKey))) };
    }

    case "flush_warm_cache": {
      await flushWarmMetaSnapshot();
      return { result: { flushed: true } };
    }

    case "read_opfs_knowledge_pack": {
      try {
        const root = await getReaduxOpfsRoot();
        const packsDir = await ensureDir(root, "packs");
        const bytes = await readOpfsFileBytes(packsDir, "active.rkpack");
        if (bytes && bytes.byteLength > 0) {
          return { result: { bytes }, transfer: [bytes.buffer] };
        }
      } catch {
        /* OPFS 不可用或未激活自定义包时静默回退 */
      }
      return { result: { bytes: null } };
    }

    case "save_opfs_knowledge_pack": {
      const bytes = params.bytes instanceof Uint8Array
        ? params.bytes
        : new Uint8Array(params.bytes as ArrayBuffer);
      const root = await getReaduxOpfsRoot();
      const packsDir = await ensureDir(root, "packs");
      await writeOpfsFile(packsDir, "active.rkpack", bytes);
      return { result: { saved: true } };
    }

    case "remove_opfs_knowledge_pack": {
      try {
        const root = await getReaduxOpfsRoot();
        const packsDir = await ensureDir(root, "packs");
        await packsDir.removeEntry("active.rkpack").catch(() => undefined);
      } catch {
        /* 忽略 OPFS 删除异常 */
      }
      return { result: { removed: true } };
    }

    case "reset_knowledge_pack_to_default": {
      const info = JSON.parse(wasm.reset_knowledge_pack_to_default()) as Record<string, unknown>;
      return {
        result: {
          ...info,
          frontendBundleJson: params.returnFrontendBundle ? info.frontendBundleJson : undefined,
        },
      };
    }

    case "load_knowledge_pack": {
      const bytes = params.bytes instanceof Uint8Array
        ? params.bytes
        : new Uint8Array(params.bytes as ArrayBuffer);
      const info = JSON.parse(wasm.load_knowledge_pack(bytes)) as Record<string, unknown>;
      const frontendBundleJson = params.returnFrontendBundle
        ? wasm.export_frontend_knowledge_bundle()
        : undefined;
      return {
        result: {
          ...info,
          frontendBundleJson,
        },
      };
    }

    default:
      throw new Error(`未知 Dict Worker 方法: ${method}`);
  }
}

self.onmessage = async (event: MessageEvent<RpcRequest>) => {
  const { id, method, params } = event.data;
  try {
    const { result, transfer } = await handleMethod(method, params || {});
    if (transfer && transfer.length > 0) {
      self.postMessage({ id, ok: true, result }, transfer);
    } else {
      self.postMessage({ id, ok: true, result });
    }
  } catch (error) {
    self.postMessage({
      id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    });
  }
};
