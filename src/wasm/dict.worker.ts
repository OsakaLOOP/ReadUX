/// <reference lib="webworker" />
/**
 * 专用词典与前台交互 Worker（Dict / Interactive Worker）。
 * - 独占持有 OPFS `/dicts/*.kdict` 的 `FileSystemSyncAccessHandle` 与单份单本 `<file>.kmeta.bin`。
 * - 不加载 UniDic，不与 Analysis Worker 池建立任何元数据直连通道。
 * - 提供 `resolve_skeletons_batch`（Stage 2 纯内存批量合并）与 `query_target_spec`（Stage 3 无状态查词）。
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

let wasm: ReaduxWasm | null = null;
const opfsDictHandles = new Map<string, FileSystemSyncAccessHandle>();
const opfsDictByBundleId = new Map<string, MountedDictMeta>();
let rootDirHandle: FileSystemDirectoryHandle | null = null;
let idleTrimTimer: ReturnType<typeof setTimeout> | null = null;
let lastInitDictUrls: { devDictUrl: string; fallbackDictUrl: string } = {
  devDictUrl: "",
  fallbackDictUrl: "/dicts/fallback-starter.kdict",
};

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

function kmetaFileName(kdictName: string): string {
  return `${kdictName}.kmeta.bin`;
}

function scheduleIdleTrim() {
  if (!wasm) return;
  if (idleTrimTimer !== null) clearTimeout(idleTrimTimer);
  idleTrimTimer = setTimeout(() => {
    idleTrimTimer = null;
    if (wasm) {
      wasm.trim_dict_caches(IDLE_BLOCK_CACHE_KEEP);
    }
  }, IDLE_TRIM_DELAY_MS);
}

async function ensureSingleDictMetaLoaded(
  dictsDir: FileSystemDirectoryHandle,
  meta: MountedDictMeta,
): Promise<void> {
  if (!wasm) return;
  const sidecarName = kmetaFileName(meta.fileName);
  const existing = await readOpfsFileBytes(dictsDir, sidecarName);
  if (existing && existing.byteLength > 28) {
    try {
      wasm.mount_kdict_meta(meta.bundle_id, existing);
      return;
    } catch {
      /* 侧车损坏或版本失配，走重建 */
    }
  }
  try {
    const built = wasm.extract_or_build_kdict_meta(meta.bundle_id);
    if (built && built.byteLength > 28 && meta.fileSize >= 64 * 1024) {
      await writeOpfsFile(dictsDir, sidecarName, built);
    }
  } catch {
    /* 兜底失败不阻塞阅读与点词 */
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
  try {
    wasm.extract_or_build_kdict_meta(info.bundle_id);
  } catch {
    /* ignore */
  }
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

async function finalizeMountsAndLoadMetas(dictsDir: FileSystemDirectoryHandle) {
  if (!wasm) return;
  wasm.finalize_dict_mounts();
  for (const meta of opfsDictByBundleId.values()) {
    await ensureSingleDictMetaLoaded(dictsDir, meta);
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
    await finalizeMountsAndLoadMetas(dictsDir);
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
    await dictsDir.removeEntry(kmetaFileName(meta.fileName)).catch(() => undefined);
  }
  await finalizeMountsAndLoadMetas(dictsDir);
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

  // 清理已退役的联合路由索引与热身快照残留文件
  await dictsDir.removeEntry("exact-index.v1.bin").catch(() => undefined);
  await dictsDir.removeEntry("target-meta-warm.v1.gz").catch(() => undefined);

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
    await finalizeMountsAndLoadMetas(dictsDir);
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
        await finalizeMountsAndLoadMetas(dictsDir);
      } else {
        await ensureDefaultDictMounted(params);
      }
    }
  }

  return {
    dicts: [...opfsDictByBundleId.values()],
    dictSignature: computeJointSignature(),
    readyMetaCount: wasm.ready_meta_count(),
  };
}

async function handleMethod(method: string, params: Record<string, unknown>): Promise<{ result: unknown; transfer?: Transferable[] }> {
  if (method === "init") return { result: await initRuntime(params) };
  if (!wasm) throw new Error("Dict WASM 尚未初始化");

  switch (method) {
    case "resolve_skeletons_batch": {
      const items = Array.isArray(params.items) ? params.items : [];
      const groupsJson = wasm.resolve_skeletons_batch(JSON.stringify(items));
      return { result: JSON.parse(groupsJson) };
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
        await finalizeMountsAndLoadMetas(dictsDir);
      }
      return {
        result: {
          mounted: meta,
          dicts: [...opfsDictByBundleId.values()],
          dictSignature: computeJointSignature(),
          readyMetaCount: wasm.ready_meta_count(),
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
          dictSignature: computeJointSignature(),
          readyMetaCount: wasm.ready_meta_count(),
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
        await dictsDir.removeEntry(kmetaFileName(meta.fileName)).catch(() => undefined);
      }
      if (opfsDictByBundleId.size === 0) {
        await ensureDefaultDictMounted({});
      } else {
        await finalizeMountsAndLoadMetas(dictsDir);
      }
      return {
        result: {
          dicts: [...opfsDictByBundleId.values()],
          dictSignature: computeJointSignature(),
          readyMetaCount: wasm.ready_meta_count(),
        },
      };
    }

    case "query_target_spec": {
      const specJson = JSON.stringify(params.spec);
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      scheduleIdleTrim();
      return {
        result: JSON.parse(wasm.query_target_spec(specJson, selectedForm, priorityJson)),
      };
    }

    case "query_target_lookup": {
      const targetJson = JSON.stringify(params.target);
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      scheduleIdleTrim();
      return {
        result: JSON.parse(wasm.query_target_lookup(targetJson, selectedForm, priorityJson)),
      };
    }

    case "search": {
      const word = String(params.word || "");
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      scheduleIdleTrim();
      return {
        result: JSON.parse(wasm.search(word, selectedForm, priorityJson)),
      };
    }

    case "load_dict_entry": {
      scheduleIdleTrim();
      return { result: JSON.parse(wasm.load_dict_entry(String(params.entryKey))) };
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
