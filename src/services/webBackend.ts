/**
 * 极简后端控制面客户端（对接外部 OAuth/邮件网关边界、跨端状态同步与 Colab 推理工单队列）。
 */

export interface AuthUserSession {
  userId: string;
  externalUid: string;
  emailMasked: string;
  tier: "free" | "plus" | "pro";
  buyoutSnapshot: string | null;
  quotaTokensRemaining: number;
  storageLimitBytes: number;
  storageUsedBytes: number;
  role: "user" | "admin";
}

export interface SyncPayload {
  cursor: string;
  vocab: Record<string, { known: boolean; exposuresDelta: number; updatedAt: string }>;
  progress: Record<string, { offset: number; percent: number; chapter: string | null; secondsDelta: number; updatedAt: string }>;
  selections: Array<{
    id: string;
    book_id: string;
    text_version: string;
    start: number;
    end: number;
    surface: string;
    base_form: string;
    reading: string;
    note: string;
    deleted?: boolean;
    updatedAt: string;
  }>;
  preferences?: {
    appearance?: unknown;
    dictionaryOrder?: string[];
    updatedAt?: string;
  };
}

export interface TicketParagraphInput {
  paraIndex: number;
  paraSha256: string;
  paraSimhashHex: string;
  normalizedText: string;
  tokenEstimate: number;
}

export interface InferenceTicketRecord {
  ticketId: string;
  bookTitleHint: string;
  tier: "free" | "plus" | "pro";
  status: "queued" | "dispatched_to_colab" | "ingested" | "rebuilding" | "published_notified" | "failed";
  totalParagraphs: number;
  dedupedNewParagraphs: number;
  tokenEstimate: number;
  createdAt: string;
  updatedAt: string;
  rebuildCommitSha?: string | null;
  notifiedAt?: string | null;
}

const API_BASE = (import.meta.env.VITE_READUX_API_BASE as string | undefined)?.replace(/\/+$/, "") || "http://127.0.0.1:8787";
const TOKEN_STORAGE_KEY = "readux.web.auth_token.v1";

export function getAuthToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_STORAGE_KEY);
  } catch {
    return null;
  }
}

export function setAuthToken(token: string | null) {
  try {
    if (token) localStorage.setItem(TOKEN_STORAGE_KEY, token);
    else localStorage.removeItem(TOKEN_STORAGE_KEY);
  } catch {
    /* ignore */
  }
}

async function apiFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
  const token = getAuthToken();
  const headers = new Headers(init.headers);
  if (!headers.has("Content-Type") && init.body) {
    headers.set("Content-Type", "application/json");
  }
  if (token) {
    headers.set("Authorization", `Bearer ${token}`);
  }
  const response = await fetch(`${API_BASE}${path}`, { ...init, headers });
  const text = await response.text();
  let data: unknown = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = { error: text };
  }
  if (!response.ok) {
    const errObj = data as { error?: string } | null;
    throw new Error(errObj?.error || `后端请求失败 (${response.status})`);
  }
  return data as T;
}

/** 外部 OAuth 网关登录地址（具体协议待网关说明接入后替换查询参数）。 */
export async function startExternalOAuthLogin(redirectUri: string): Promise<{ authorizeUrl: string; state: string }> {
  return apiFetch("/v1/auth/oauth/start", {
    method: "POST",
    body: JSON.stringify({ redirectUri }),
  });
}

/** 用外部 OAuth 网关回调的断言/授权码换取 ReadUX 会话令牌。 */
export async function exchangeExternalOAuthToken(gatewayToken: string): Promise<{ token: string; user: AuthUserSession }> {
  const res = await apiFetch<{ token: string; user: AuthUserSession }>("/v1/auth/oauth/exchange", {
    method: "POST",
    body: JSON.stringify({ gatewayToken }),
  });
  setAuthToken(res.token);
  return res;
}

export async function fetchCurrentUser(): Promise<AuthUserSession | null> {
  if (!getAuthToken()) return null;
  try {
    return await apiFetch<AuthUserSession>("/v1/auth/me");
  } catch {
    return null;
  }
}

export async function syncPushAndPull(payload: SyncPayload): Promise<SyncPayload> {
  return apiFetch<SyncPayload>("/v1/sync/exchange", {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export async function submitInferenceTicket(params: {
  bookTitleHint: string;
  paragraphs: TicketParagraphInput[];
  notifyEmail?: string;
}): Promise<InferenceTicketRecord> {
  return apiFetch<InferenceTicketRecord>("/v1/tickets", {
    method: "POST",
    body: JSON.stringify(params),
  });
}

export async function listMyInferenceTickets(): Promise<{ tickets: InferenceTicketRecord[] }> {
  return apiFetch("/v1/tickets");
}

export async function fetchAdminOverview(): Promise<{
  queueStats: { queuedParagraphs: number; queuedTokens: number; activeBatchId: string | null };
  tickets: InferenceTicketRecord[];
  usersCount: number;
}> {
  return apiFetch("/v1/admin/overview");
}

export interface PackCatalogEntry {
  packId: string;
  kind: "knowledge" | "model" | "guide";
  tier: "free" | "full" | "custom";
  version: string;
  snapshotVersion?: string | null;
  fileName: string;
  notes?: string;
  entitled: boolean;
  entitlementReason: string;
}

export interface PackCatalogResponse {
  packs: PackCatalogEntry[];
  userTier: "free" | "plus" | "pro";
  buyoutSnapshot: string | null;
}

export interface PresignedPackDownload {
  downloadUrl: string;
  expiresAt: string;
  entitlementReason: string;
  pack: PackCatalogEntry;
}

export async function fetchPackCatalog(): Promise<PackCatalogResponse> {
  return apiFetch<PackCatalogResponse>("/v1/packs/catalog");
}

export async function requestPackDownloadUrl(params: {
  packId?: string;
  kind?: "knowledge" | "model" | "guide";
  version?: string;
  snapshotVersion?: string;
}): Promise<PresignedPackDownload> {
  return apiFetch<PresignedPackDownload>("/v1/packs/download-url", {
    method: "POST",
    body: JSON.stringify(params),
  });
}

export async function triggerColabBatchNow(): Promise<{ batchId: string; unitCount: number; message: string }> {
  return apiFetch("/v1/admin/colab/trigger", { method: "POST" });
}
