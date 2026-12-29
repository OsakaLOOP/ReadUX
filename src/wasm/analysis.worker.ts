/// <reference lib="webworker" />
/**
 * 轻量化并行分析 Worker（Analysis Worker）。
 * - 100% 脱离词典与 `.kmeta` 索引，单阶段纯闭包产出 `{ document, skeleton }`。
 * - 仅主分析实例（`index === 0`）负责后台按需加载 UniDic，避免多实例重复加载 `.dic`。
 */
import initWasm, { ReaduxWasm } from "./pkg/readux_wasm.js";

interface RpcRequest {
  id: number;
  method: string;
  params: Record<string, unknown>;
}

let wasm: ReaduxWasm | null = null;
let rootDirHandle: FileSystemDirectoryHandle | null = null;
let cachedUnidicState: { cwj: boolean; csj: boolean } = { cwj: false, csj: false };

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

async function writeOpfsFile(dir: FileSystemDirectoryHandle, fileName: string, bytes: Uint8Array): Promise<void> {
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
}

async function detectCachedUnidicRegisters() {
  const next = { cwj: false, csj: false };
  try {
    const root = await getReaduxOpfsRoot();
    const unidicDir = await ensureDir(root, "unidic");
    for (const [reg, fname] of [
      ["cwj", "cwj.dic"],
      ["csj", "csj.dic"],
    ] as const) {
      try {
        await unidicDir.getFileHandle(fname);
        next[reg] = true;
      } catch {
        next[reg] = false;
      }
    }
  } catch {
    /* ignore */
  }
  cachedUnidicState = next;
  return next;
}

async function ensureCachedUnidicLoaded(register: "cwj" | "csj"): Promise<boolean> {
  if (!wasm) return false;
  const status = JSON.parse(wasm.status_json()) as { unidic_cwj_loaded: boolean; unidic_csj_loaded: boolean };
  if ((register === "cwj" && status.unidic_cwj_loaded) || (register === "csj" && status.unidic_csj_loaded)) {
    return true;
  }
  try {
    const root = await getReaduxOpfsRoot();
    const unidicDir = await ensureDir(root, "unidic");
    const fh = await unidicDir.getFileHandle(`${register}.dic`);
    const file = await fh.getFile();
    const bytes = new Uint8Array(await file.arrayBuffer());
    wasm.load_unidic(register, bytes, false);
    cachedUnidicState[register] = true;
    return true;
  } catch {
    cachedUnidicState[register] = false;
    return false;
  }
}

async function handleMethod(method: string, params: Record<string, unknown>): Promise<{ result: unknown; transfer?: Transferable[] }> {
  if (method === "init") {
    if (!wasm) {
      const wasmUrl = typeof params.wasmUrl === "string" ? params.wasmUrl : undefined;
      await initWasm(wasmUrl);
      wasm = new ReaduxWasm();
    }
    if (params.detectUnidic) {
      await detectCachedUnidicRegisters();
    }
    return {
      result: {
        status: JSON.parse(wasm.status_json()),
        cachedUnidic: { ...cachedUnidicState },
      },
    };
  }

  if (!wasm) throw new Error("Analysis WASM 尚未初始化");

  switch (method) {
    case "ensure_cached_unidic": {
      const register = params.register === "csj" ? "csj" : "cwj";
      const loaded = await ensureCachedUnidicLoaded(register);
      return {
        result: {
          loaded,
          status: JSON.parse(wasm.status_json()),
          cachedUnidic: { ...cachedUnidicState },
        },
      };
    }

    case "load_unidic": {
      const register = params.register === "csj" ? "csj" : "cwj";
      const bytes = params.bytes as Uint8Array;
      const verifyDigest = Boolean(params.verifyDigest);
      const metaJson = wasm.load_unidic(register, bytes, verifyDigest);
      try {
        const root = await getReaduxOpfsRoot();
        const unidicDir = await ensureDir(root, "unidic");
        await writeOpfsFile(unidicDir, `${register}.dic`, bytes);
        cachedUnidicState[register] = true;
      } catch {
        /* OPFS 缓存失败不影响内存运行 */
      }
      return {
        result: {
          meta: JSON.parse(metaJson),
          status: JSON.parse(wasm.status_json()),
          cachedUnidic: { ...cachedUnidicState },
        },
      };
    }

    case "fetch_and_load_unidic": {
      const register = params.register === "csj" ? "csj" : "cwj";
      const url = String(params.url || "");
      const res = await fetch(url);
      if (!res.ok) throw new Error(`下载 UniDic 失败 (${res.status})`);
      const bytes = new Uint8Array(await res.arrayBuffer());
      const metaJson = wasm.load_unidic(register, bytes, false);
      try {
        const root = await getReaduxOpfsRoot();
        const unidicDir = await ensureDir(root, "unidic");
        await writeOpfsFile(unidicDir, `${register}.dic`, bytes);
        cachedUnidicState[register] = true;
      } catch {
        /* ignore */
      }
      return {
        result: {
          meta: JSON.parse(metaJson),
          status: JSON.parse(wasm.status_json()),
          cachedUnidic: { ...cachedUnidicState },
        },
      };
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
      const fingerprints = JSON.parse(wasm.compute_paragraph_fingerprints(analysisText));
      const transfer: Transferable[] = out.resources.map((r) => r.bytes.buffer);
      return {
        result: {
          epub,
          analysisText,
          fingerprints,
          resources: out.resources,
        },
        transfer,
      };
    }

    case "prepare_text_plan": {
      const markdown = String(params.markdown || "");
      const analysisText = wasm.compile_analysis_text(markdown);
      const fingerprints = JSON.parse(wasm.compute_paragraph_fingerprints(analysisText));
      return { result: { analysisText, fingerprints } };
    }

    case "open_plan": {
      const markdown = String(params.markdown || "");
      const documentId = typeof params.documentId === "string" ? params.documentId : null;
      const policyJson = params.policy ? JSON.stringify(params.policy) : null;
      const analysisText = typeof params.analysisText === "string"
        ? params.analysisText
        : wasm.compile_analysis_text(markdown);
      const bundle = JSON.parse(wasm.open_plan(documentId, analysisText, policyJson));
      const includePlan = params.includePlan !== false;
      return {
        result: {
          analysisText: includePlan ? analysisText : undefined,
          planHandle: bundle.plan_handle,
          plan: includePlan ? bundle.plan : undefined,
          totalPreparedChars: bundle.total_prepared_chars,
          unitIdentities: includePlan ? bundle.unit_identities : undefined,
        },
      };
    }

    case "close_plan": {
      const planHandle = typeof params.planHandle === "string" ? params.planHandle : "";
      if (planHandle) wasm.close_plan(planHandle);
      return { result: { closed: true } };
    }

    case "analyze_plan_unit": {
      const planHandle = String(params.planHandle || "");
      const unitIndex = Number(params.unitIndex);
      const frozenUnidicBytes =
        params.frozenUnidicBytes instanceof Uint8Array ? params.frozenUnidicBytes : null;
      const frozenExternalBytes =
        params.frozenExternalBytes instanceof Uint8Array ? params.frozenExternalBytes : null;
      const raw = wasm.analyze_plan_unit_skeleton(
        planHandle,
        unitIndex,
        frozenUnidicBytes,
        frozenExternalBytes,
        null,
      );
      return { result: JSON.parse(raw) };
    }

    case "analyze_selection": {
      const text = String(params.text || "");
      const policyJson = params.policy ? JSON.stringify(params.policy) : null;
      return { result: JSON.parse(wasm.analyze_selection(text, policyJson)) };
    }

    default:
      throw new Error(`未知 Analysis Worker 方法: ${method}`);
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
