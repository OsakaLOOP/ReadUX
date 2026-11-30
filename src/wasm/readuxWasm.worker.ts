/// <reference lib="webworker" />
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
  isFallback?: boolean;
}

let wasm: ReaduxWasm | null = null;
const opfsDictHandles = new Map<string, FileSystemSyncAccessHandle>();
const opfsDictByBundleId = new Map<string, MountedDictMeta>();
let rootDirHandle: FileSystemDirectoryHandle | null = null;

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

async function mountOpfsDictHandle(
  fileName: string,
  fileHandle: FileSystemFileHandle,
  deferRebuild: boolean,
  isFallback = false,
): Promise<MountedDictMeta> {
  if (!wasm) throw new Error("WASM 运行时尚未初始化");
  const existingHandle = opfsDictHandles.get(fileName);
  if (existingHandle) {
    existingHandle.close();
    opfsDictHandles.delete(fileName);
  }
  const syncHandle = await (
    fileHandle as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
  ).createSyncAccessHandle();
  const size = syncHandle.getSize();

  const readSlice = (offset: number, length: number) => readSyncSlice(syncHandle, offset, length);
  let resolvedBundleId = "";
  const readBlock = (bundleId: string, offset: number, length: number) => {
    const target = opfsDictByBundleId.get(bundleId);
    const h = target ? opfsDictHandles.get(target.fileName) ?? syncHandle : syncHandle;
    return readSyncSlice(h, offset, length);
  };

  try {
    const infoJson = wasm.mount_kdict_opfs(size, readSlice, readBlock, null, deferRebuild);
    const info = JSON.parse(infoJson) as Omit<MountedDictMeta, "fileName" | "isFallback">;
    resolvedBundleId = info.bundle_id;
    const meta: MountedDictMeta = { ...info, fileName, isFallback };
    opfsDictHandles.set(fileName, syncHandle);
    opfsDictByBundleId.set(resolvedBundleId, meta);
    return meta;
  } catch (err) {
    syncHandle.close();
    throw err;
  }
}

async function ensureFallbackDictMounted(fallbackUrl?: string) {
  if (!wasm) return;
  const hasAny = opfsDictByBundleId.size > 0;
  if (hasAny) return;
  const url = fallbackUrl || "/dicts/fallback-starter.kdict";
  try {
    const res = await fetch(url);
    if (!res.ok) return;
    const bytes = new Uint8Array(await res.arrayBuffer());
    const root = await getReaduxOpfsRoot();
    const dictsDir = await ensureDir(root, "dicts");
    const fileHandle = await dictsDir.getFileHandle("fallback-starter.kdict", { create: true });
    const syncHandle = await (
      fileHandle as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
    ).createSyncAccessHandle();
    syncHandle.truncate(0);
    syncHandle.write(bytes, { at: 0 });
    syncHandle.flush();
    syncHandle.close();
    await mountOpfsDictHandle("fallback-starter.kdict", fileHandle, false, true);
  } catch {
    /* 无静态回退包时保持静默，用户可自行上传 .kdict */
  }
}

async function initRuntime(params: Record<string, unknown>) {
  if (!wasm) {
    const wasmUrl = typeof params.wasmUrl === "string" ? params.wasmUrl : undefined;
    await initWasm(wasmUrl);
    wasm = new ReaduxWasm();
  }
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
  for (let i = 0; i < files.length; i++) {
    const item = files[i];
    await mountOpfsDictHandle(item.name, item.handle, i < files.length - 1, item.name === "fallback-starter.kdict");
  }
  if (files.length > 0) {
    wasm.finalize_dict_mounts();
  } else {
    await ensureFallbackDictMounted(typeof params.fallbackDictUrl === "string" ? params.fallbackDictUrl : undefined);
  }

  // 若 OPFS 已缓存 UniDic 词法包则自动挂载
  try {
    const unidicDir = await ensureDir(root, "unidic");
    for (const [reg, fname] of [
      ["cwj", "cwj.dic"],
      ["csj", "csj.dic"],
    ] as const) {
      try {
        const fh = await unidicDir.getFileHandle(fname);
        const file = await fh.getFile();
        const bytes = new Uint8Array(await file.arrayBuffer());
        wasm.load_unidic(reg, bytes, false);
      } catch {
        /* 尚未缓存 */
      }
    }
  } catch {
    /* ignore */
  }

  return {
    status: JSON.parse(wasm.status_json()),
    dicts: [...opfsDictByBundleId.values()],
  };
}

async function handleMethod(method: string, params: Record<string, unknown>): Promise<unknown> {
  if (method === "init") return initRuntime(params);
  if (!wasm) throw new Error("WASM 尚未初始化");

  switch (method) {
    case "status":
      return {
        status: JSON.parse(wasm.status_json()),
        dicts: [...opfsDictByBundleId.values()],
      };

    case "upload_kdict": {
      const fileName = String(params.fileName || "custom.kdict").replace(/[^a-zA-Z0-9._\-\u4e00-\u9fff]/g, "_");
      const bytes = params.bytes as Uint8Array;
      const root = await getReaduxOpfsRoot();
      const dictsDir = await ensureDir(root, "dicts");
      const fh = await dictsDir.getFileHandle(fileName, { create: true });
      const syncHandle = await (
        fh as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
      ).createSyncAccessHandle();
      syncHandle.truncate(0);
      syncHandle.write(bytes, { at: 0 });
      syncHandle.flush();
      syncHandle.close();
      const meta = await mountOpfsDictHandle(fileName, fh, false, false);
      return { mounted: meta, dicts: [...opfsDictByBundleId.values()] };
    }

    case "unmount_kdict": {
      const bundleId = String(params.bundleId || "");
      const meta = opfsDictByBundleId.get(bundleId);
      if (meta) {
        wasm.unmount_dict(bundleId);
        opfsDictByBundleId.delete(bundleId);
        const h = opfsDictHandles.get(meta.fileName);
        if (h) {
          h.close();
          opfsDictHandles.delete(meta.fileName);
        }
        const root = await getReaduxOpfsRoot();
        const dictsDir = await ensureDir(root, "dicts");
        await dictsDir.removeEntry(meta.fileName).catch(() => undefined);
      }
      if (opfsDictByBundleId.size === 0) {
        await ensureFallbackDictMounted();
      }
      return { dicts: [...opfsDictByBundleId.values()] };
    }

    case "load_unidic": {
      const register = String(params.register || "cwj");
      const bytes = params.bytes as Uint8Array;
      const verifyDigest = Boolean(params.verifyDigest);
      const metaJson = wasm.load_unidic(register, bytes, verifyDigest);
      const root = await getReaduxOpfsRoot();
      const unidicDir = await ensureDir(root, "unidic");
      const fh = await unidicDir.getFileHandle(`${register}.dic`, { create: true });
      const syncHandle = await (
        fh as FileSystemFileHandle & { createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> }
      ).createSyncAccessHandle();
      syncHandle.truncate(0);
      syncHandle.write(bytes, { at: 0 });
      syncHandle.flush();
      syncHandle.close();
      return JSON.parse(metaJson);
    }

    case "import_epub": {
      const fileName = String(params.fileName || "book.epub");
      const bytes = params.bytes as Uint8Array;
      const out = wasm.import_epub(fileName, bytes) as {
        metadataJson: string;
        resources: Array<{
          href: string;
          mediaType: string;
          width: number | null;
          height: number | null;
          bytes: Uint8Array;
        }>;
      };
      const epub = JSON.parse(out.metadataJson);
      const analysisText = wasm.compile_analysis_text(epub.markdown);
      const plan = JSON.parse(wasm.plan_document(null, analysisText, null));
      const fingerprints = JSON.parse(wasm.compute_paragraph_fingerprints(analysisText));
      return {
        epub,
        analysisText,
        plan,
        fingerprints,
        resources: out.resources,
      };
    }

    case "prepare_text_plan": {
      const markdown = String(params.markdown || "");
      const documentId = typeof params.documentId === "string" ? params.documentId : null;
      const analysisText = wasm.compile_analysis_text(markdown);
      const plan = JSON.parse(wasm.plan_document(documentId, analysisText, null));
      const fingerprints = JSON.parse(wasm.compute_paragraph_fingerprints(analysisText));
      return { analysisText, plan, fingerprints };
    }

    case "analyze_unit": {
      const text = String(params.text || "");
      const policyJson = params.policy ? JSON.stringify(params.policy) : null;
      const frozenUnidicJson = typeof params.frozenUnidicJson === "string" ? params.frozenUnidicJson : null;
      const frozenExternalBytes =
        params.frozenExternalBytes instanceof Uint8Array ? params.frozenExternalBytes : null;
      const raw = wasm.analyze_unit(
        text,
        policyJson,
        frozenUnidicJson,
        frozenExternalBytes,
        typeof params.anchorStart === "number" ? params.anchorStart : null,
        typeof params.anchorEnd === "number" ? params.anchorEnd : null,
      );
      return JSON.parse(raw);
    }

    case "analyze_selection": {
      const text = String(params.text || "");
      const policyJson = params.policy ? JSON.stringify(params.policy) : null;
      return JSON.parse(wasm.analyze_selection(text, policyJson));
    }

    case "query_lookup_group": {
      const groupJson = JSON.stringify(params.group);
      const targetId = String(params.targetId);
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      return JSON.parse(wasm.query_lookup_group(groupJson, targetId, selectedForm));
    }

    case "search": {
      const word = String(params.word || "");
      const selectedForm = typeof params.selectedForm === "string" ? params.selectedForm : null;
      const priorityJson = Array.isArray(params.priority) ? JSON.stringify(params.priority) : null;
      return JSON.parse(wasm.search(word, selectedForm, priorityJson));
    }

    case "load_dict_entry": {
      return JSON.parse(wasm.load_dict_entry(String(params.entryKey)));
    }

    default:
      throw new Error(`未知 Worker 方法: ${method}`);
  }
}

self.onmessage = async (event: MessageEvent<RpcRequest>) => {
  const { id, method, params } = event.data;
  try {
    const result = await handleMethod(method, params || {});
    self.postMessage({ id, ok: true, result });
  } catch (error) {
    self.postMessage({
      id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    });
  }
};
