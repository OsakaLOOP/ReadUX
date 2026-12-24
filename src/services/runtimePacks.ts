/**
 * 跨端运行期资产包管理服务（`.rkpack` 语言规则包与 `.rmpack` System 1 消歧模型包）。
 * 统一封装桌面端（Tauri IPC）与 Web WASM 端的状态查询、本地导入、恢复默认与在线预签名更新。
 */
import {
  ensureFrontendKnowledgePackLoaded,
  getActiveKnowledgePackOrigin,
  getActiveKnowledgePackSummary,
  getKnowledgePackSectionDigests,
  hydrateFrontendKnowledgePack,
  type FrontendKnowledgePackBundle,
  type KnowledgePackSectionDigests,
  type KnowledgePackSummary,
} from "../reader/knowledgePack";
import { isTauriRuntime, isWebWasmMode } from "./runtime";
import {
  exchangeExternalOAuthToken,
  fetchCurrentUser,
  fetchPackCatalog,
  getAuthToken,
  requestPackDownloadUrl,
  setAuthToken,
  type AuthUserSession,
  type PackCatalogEntry,
} from "./webBackend";
import {
  ensureWasmReady,
  installWebKnowledgePackBytes,
  resetWebKnowledgePack,
} from "./webWasmDriver";

export interface System1ModelStatus {
  active: boolean;
  resolver: string;
  model_sha256: string;
  repair: boolean;
  source_path?: string | null;
  pack_summary?: KnowledgePackSummary | null;
  error?: string | null;
}

export interface RuntimePacksStatus {
  knowledge: {
    active_pack: KnowledgePackSummary | null;
    section_digests: KnowledgePackSectionDigests;
    origin: string;
    source_path: string | null;
  };
  system1: System1ModelStatus | null;
}

export interface RemoteCatalogSnapshot {
  packs: PackCatalogEntry[];
  userTier: "free" | "plus" | "pro";
  buyoutSnapshot: string | null;
}

const DEFAULT_API_BASE =
  (import.meta.env.VITE_READUX_API_BASE as string | undefined)?.replace(/\/+$/, "") ||
  "http://127.0.0.1:8787";
const DESKTOP_API_BASE_KEY = "readux.desktop.api_base.v1";

export function getBackendApiBase(): string {
  try {
    return (localStorage.getItem(DESKTOP_API_BASE_KEY) || DEFAULT_API_BASE).replace(/\/+$/, "");
  } catch {
    return DEFAULT_API_BASE;
  }
}

export function setBackendApiBase(url: string): void {
  try {
    const trimmed = url.trim().replace(/\/+$/, "");
    if (trimmed) localStorage.setItem(DESKTOP_API_BASE_KEY, trimmed);
    else localStorage.removeItem(DESKTOP_API_BASE_KEY);
  } catch {
    /* ignore */
  }
}

export async function getRuntimePacksStatus(): Promise<RuntimePacksStatus> {
  if (isTauriRuntime) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<RuntimePacksStatus>("get_runtime_packs_status");
  }
  if (isWebWasmMode) {
    await ensureWasmReady();
  }
  await ensureFrontendKnowledgePackLoaded().catch(() => undefined);
  return {
    knowledge: {
      active_pack: getActiveKnowledgePackSummary(),
      section_digests: getKnowledgePackSectionDigests(),
      origin: getActiveKnowledgePackOrigin() || "embedded_baseline",
      source_path: null,
    },
    system1: null,
  };
}

export async function importKnowledgePackDesktopPath(path: string): Promise<RuntimePacksStatus> {
  const { invoke } = await import("@tauri-apps/api/core");
  const res = await invoke<{ frontend_bundle_json?: string }>("import_knowledge_pack_file", { path });
  if (res.frontend_bundle_json) {
    hydrateFrontendKnowledgePack(
      JSON.parse(res.frontend_bundle_json) as FrontendKnowledgePackBundle,
    );
  }
  return getRuntimePacksStatus();
}

export async function importKnowledgePackWebFile(file: File): Promise<RuntimePacksStatus> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  await installWebKnowledgePackBytes(bytes, true);
  return getRuntimePacksStatus();
}

export async function resetKnowledgePackRuntime(): Promise<RuntimePacksStatus> {
  if (isTauriRuntime) {
    const { invoke } = await import("@tauri-apps/api/core");
    const res = await invoke<{ frontend_bundle_json?: string }>("reset_runtime_pack", {
      kind: "knowledge",
    });
    if (res.frontend_bundle_json) {
      hydrateFrontendKnowledgePack(
        JSON.parse(res.frontend_bundle_json) as FrontendKnowledgePackBundle,
      );
    }
    return getRuntimePacksStatus();
  }
  await resetWebKnowledgePack();
  return getRuntimePacksStatus();
}

export async function importModelPackDesktopPath(path: string): Promise<RuntimePacksStatus> {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("import_model_pack_file", { path });
  return getRuntimePacksStatus();
}

export async function resetModelPackDesktop(): Promise<RuntimePacksStatus> {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("reset_runtime_pack", { kind: "model" });
  return getRuntimePacksStatus();
}

export async function loginBackendWithGatewayToken(
  gatewayToken: string,
  apiBase = getBackendApiBase(),
): Promise<{ token: string; user: AuthUserSession }> {
  if (isTauriRuntime) {
    const { invoke } = await import("@tauri-apps/api/core");
    const res = await invoke<{ token: string; user: AuthUserSession }>(
      "desktop_backend_oauth_exchange",
      { apiBase, gatewayToken },
    );
    setAuthToken(res.token);
    return res;
  }
  return exchangeExternalOAuthToken(gatewayToken);
}

export async function fetchRemotePackCatalog(
  apiBase = getBackendApiBase(),
): Promise<RemoteCatalogSnapshot> {
  if (isTauriRuntime) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<RemoteCatalogSnapshot>("desktop_backend_pack_catalog", {
      apiBase,
      authToken: getAuthToken(),
    });
  }
  return fetchPackCatalog();
}

export async function getActiveAccountSession(): Promise<AuthUserSession | null> {
  if (isTauriRuntime) {
    // 桌面端通过目录接口或显式登录态确认；无网时保持静默
    return null;
  }
  return fetchCurrentUser();
}

export async function installRemotePackEntry(
  entry: PackCatalogEntry,
  apiBase = getBackendApiBase(),
): Promise<RuntimePacksStatus> {
  const token = getAuthToken();
  if (!token) {
    throw new Error("请先登录账号后再从在线渠道下载资产包");
  }
  if (isTauriRuntime) {
    const { invoke } = await import("@tauri-apps/api/core");
    const res = await invoke<{ kind: string; frontend_bundle_json?: string }>(
      "download_and_install_pack",
      {
        apiBase,
        authToken: token,
        packId: entry.packId,
        kind: entry.kind,
        version: entry.version,
        snapshotVersion: entry.snapshotVersion ?? null,
      },
    );
    if (res.kind === "knowledge" && res.frontend_bundle_json) {
      hydrateFrontendKnowledgePack(
        JSON.parse(res.frontend_bundle_json) as FrontendKnowledgePackBundle,
      );
    }
    return getRuntimePacksStatus();
  }

  if (entry.kind !== "knowledge") {
    throw new Error("当前浏览器端仅支持在线更新语言规则包 (.rkpack)");
  }
  const issued = await requestPackDownloadUrl({
    packId: entry.packId,
    kind: entry.kind,
    version: entry.version,
    snapshotVersion: entry.snapshotVersion ?? undefined,
  });
  const resp = await fetch(issued.downloadUrl);
  if (!resp.ok) {
    throw new Error(`下载资产包失败 (${resp.status})`);
  }
  const bytes = new Uint8Array(await resp.arrayBuffer());
  await installWebKnowledgePackBytes(bytes, true);
  return getRuntimePacksStatus();
}
