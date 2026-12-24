import { execFile } from "node:child_process";
import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { promisify } from "node:util";
import { inflateRawSync } from "node:zlib";
import { appendAuditLog } from "./db.mjs";

const execFileAsync = promisify(execFile);

function parseSnapshotSegments(ver) {
  return String(ver || "")
    .trim()
    .replace(/^v/i, "")
    .split(/[.-]+/)
    .filter(Boolean)
    .map((part) => (/^\d+$/.test(part) ? Number(part) : part.toLowerCase()));
}

/**
 * 比较快照版本号（如 `2026.10` vs `2026.12`）。
 * 若同一位置出现纯数字与非数字不可比分段，返回 `null` 防止字典序误判买断权限。
 */
function compareSnapshotVersion(a, b) {
  const pa = parseSnapshotSegments(a);
  const pb = parseSnapshotSegments(b);
  if (pa.length === 0 || pb.length === 0) return null;
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i += 1) {
    const va = pa[i] ?? 0;
    const vb = pb[i] ?? 0;
    if (typeof va === "number" && typeof vb === "number") {
      if (va !== vb) return va - vb;
    } else if (typeof va === "string" && typeof vb === "string") {
      if (va !== vb) return va < vb ? -1 : 1;
    } else {
      return null;
    }
  }
  return 0;
}

function readZipManifestJson(filePath) {
  const buf = readFileSync(filePath);
  const minOffset = Math.max(0, buf.length - 65557);
  let eocdOffset = -1;
  for (let i = buf.length - 22; i >= minOffset; i -= 1) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) return null;

  const totalEntries = buf.readUInt16LE(eocdOffset + 10);
  let cursor = buf.readUInt32LE(eocdOffset + 16);
  for (let i = 0; i < totalEntries; i += 1) {
    if (buf.readUInt32LE(cursor) !== 0x02014b50) return null;
    const method = buf.readUInt16LE(cursor + 10);
    const compSize = buf.readUInt32LE(cursor + 20);
    const nameLen = buf.readUInt16LE(cursor + 28);
    const extraLen = buf.readUInt16LE(cursor + 30);
    const commentLen = buf.readUInt16LE(cursor + 32);
    const localHeaderOffset = buf.readUInt32LE(cursor + 42);
    const name = buf.subarray(cursor + 46, cursor + 46 + nameLen).toString("utf8");
    cursor += 46 + nameLen + extraLen + commentLen;
    if (name !== "manifest.json") continue;

    if (buf.readUInt32LE(localHeaderOffset) !== 0x04034b50) return null;
    const localNameLen = buf.readUInt16LE(localHeaderOffset + 26);
    const localExtraLen = buf.readUInt16LE(localHeaderOffset + 28);
    const dataStart = localHeaderOffset + 30 + localNameLen + localExtraLen;
    const rawSlice = buf.subarray(dataStart, dataStart + compSize);
    const payload = method === 0 ? rawSlice : method === 8 ? inflateRawSync(rawSlice) : null;
    if (!payload) return null;
    return JSON.parse(payload.toString("utf8"));
  }
  return null;
}

function isEntitledToPack(user, item) {
  if (!item) return { entitled: false, reason: "pack_not_found" };
  if (item.tier === "free") {
    return { entitled: true, reason: "free_baseline" };
  }
  if (!user) {
    return { entitled: false, reason: "login_required" };
  }
  if (user.tier === "plus" || user.tier === "pro") {
    return { entitled: true, reason: "subscription" };
  }
  if (user.buyout_snapshot && item.snapshotVersion) {
    if (item.snapshotVersion === user.buyout_snapshot) {
      return { entitled: true, reason: "buyout_snapshot" };
    }
    const cmp = compareSnapshotVersion(item.snapshotVersion, user.buyout_snapshot);
    if (cmp !== null && cmp <= 0) {
      return { entitled: true, reason: "buyout_snapshot" };
    }
  }
  return { entitled: false, reason: "entitlement_insufficient" };
}

/**
 * 创建外部网关与重建适配器。
 * 所有外部 OAuth、邮件通知及 EdgeOne 重建均通过显式配置或注入钩子运行，不硬编码私有网关凭据。
 */
export function createGateways(config = {}) {
  const oauthAuthorizeUrl = config.oauthAuthorizeUrl ?? process.env.EXTERNAL_OAUTH_AUTHORIZE_URL ?? "";
  const oauthVerifyUrl = config.oauthVerifyUrl ?? process.env.EXTERNAL_OAUTH_VERIFY_URL ?? "";
  const oauthClientSecret = config.oauthClientSecret ?? process.env.EXTERNAL_OAUTH_CLIENT_SECRET ?? "";
  const allowDevOAuthStub = (config.allowDevOAuthStub ?? process.env.EXTERNAL_OAUTH_ALLOW_STUB ?? "true") !== "false";

  const mailWebhookUrl = config.mailWebhookUrl ?? process.env.EXTERNAL_MAIL_WEBHOOK_URL ?? "";
  const mailGatewayToken = config.mailGatewayToken ?? process.env.EXTERNAL_MAIL_GATEWAY_TOKEN ?? "";
  const customMailSender = config.mailSender ?? null;

  const edgeoneDeployHookUrl = config.edgeoneDeployHookUrl ?? process.env.EDGEONE_DEPLOY_HOOK_URL ?? "";
  const autoGitCommit = (config.autoGitCommit ?? process.env.EDGEONE_AUTO_GIT_COMMIT ?? "false") === "true";
  const staticFrozenDir = config.staticFrozenDir ?? "public/frozen-v1";
  const customRebuildTrigger = config.rebuildTrigger ?? null;

  const packStorageDir = config.packStorageDir ?? process.env.READUX_PACK_STORAGE_DIR ?? "packs";
  const packSigningSecret =
    config.packSigningSecret ?? process.env.READUX_PACK_SIGNING_SECRET ?? randomBytes(32).toString("hex");
  const packPresignTtlSec = Number(config.packPresignTtlSec ?? process.env.READUX_PACK_URL_TTL_SEC ?? 600);
  const customPackPresigner = config.packPresigner ?? null;
  const customPackBytesResolver = config.packBytesResolver ?? null;

  function loadPackCatalog() {
    if (Array.isArray(config.packCatalog)) {
      return config.packCatalog;
    }
    const envRaw = process.env.READUX_PACK_RELEASES_JSON?.trim();
    if (envRaw) {
      const jsonText = envRaw.startsWith("[") || envRaw.startsWith("{")
        ? envRaw
        : existsSync(envRaw)
          ? readFileSync(envRaw, "utf-8")
          : "";
      if (jsonText) {
        const parsed = JSON.parse(jsonText);
        if (Array.isArray(parsed)) return parsed;
        if (Array.isArray(parsed?.packs)) return parsed.packs;
      }
    }
    const manifestJsonCandidates = ["releases.json", "catalog.json"];
    for (const name of manifestJsonCandidates) {
      const file = resolve(packStorageDir, name);
      if (existsSync(file)) {
        const parsed = JSON.parse(readFileSync(file, "utf-8"));
        if (Array.isArray(parsed)) return parsed;
        if (Array.isArray(parsed?.packs)) return parsed.packs;
      }
    }
    if (existsSync(packStorageDir)) {
      const discovered = [];
      for (const entry of readdirSync(packStorageDir, { withFileTypes: true })) {
        if (!entry.isFile()) continue;
        if (!/\.(rkpack|rmpack|rgpack)$/i.test(entry.name)) continue;
        try {
          const manifest = readZipManifestJson(resolve(packStorageDir, entry.name));
          if (!manifest || !manifest.pack_id) continue;
          const fallbackKind = entry.name.endsWith(".rmpack")
            ? "model"
            : entry.name.endsWith(".rgpack")
              ? "guide"
              : "knowledge";
          const snapshotFromMeta =
            manifest.metadata?.snapshot_version
            || manifest.metadata?.snapshotVersion
            || (typeof manifest.generated_at === "string" && /^\d{4}-\d{2}/.test(manifest.generated_at)
              ? manifest.generated_at.slice(0, 7).replace("-", ".")
              : null);
          discovered.push({
            packId: String(manifest.pack_id),
            kind: String(manifest.kind || fallbackKind),
            tier: String(manifest.tier || "full"),
            version: String(manifest.pack_version || "0.1.0"),
            snapshotVersion: snapshotFromMeta ? String(snapshotFromMeta) : null,
            fileName: entry.name,
            notes: typeof manifest.content_license_notice === "string" ? manifest.content_license_notice : "",
          });
        } catch {
          /* 忽略损坏或非标准包文件 */
        }
      }
      if (discovered.length > 0) {
        return discovered;
      }
    }
    return [
      {
        packId: "readux.core.free",
        kind: "knowledge",
        tier: "free",
        version: "0.2.0",
        snapshotVersion: "2026.12",
        fileName: "free.rkpack",
        notes: "开源基线语言规则包",
      },
    ];
  }

  function signTokenPayload(payloadObj) {
    const encoded = Buffer.from(JSON.stringify(payloadObj), "utf-8").toString("base64url");
    const sig = createHmac("sha256", packSigningSecret).update(encoded).digest("base64url");
    return `${encoded}.${sig}`;
  }

  function verifyDownloadToken(token) {
    const parts = String(token || "").split(".");
    if (parts.length !== 2) return null;
    const [encoded, sig] = parts;
    const expected = createHmac("sha256", packSigningSecret).update(encoded).digest("base64url");
    const a = Buffer.from(sig, "utf-8");
    const b = Buffer.from(expected, "utf-8");
    if (a.length !== b.length || !timingSafeEqual(a, b)) {
      return null;
    }
    try {
      const payload = JSON.parse(Buffer.from(encoded, "base64url").toString("utf-8"));
      if (!payload || typeof payload.exp !== "number" || Date.now() > payload.exp) {
        return null;
      }
      return payload;
    } catch {
      return null;
    }
  }

  const oauthGateway = {
    startLogin(redirectUri, state) {
      if (oauthAuthorizeUrl) {
        const url = new URL(oauthAuthorizeUrl);
        url.searchParams.set("redirect_uri", redirectUri);
        url.searchParams.set("state", state);
        return { authorizeUrl: url.toString(), state, mode: "external_gateway" };
      }
      // 外部 OAuth 网关占位路由：接入网关说明后由 EXTERNAL_OAUTH_AUTHORIZE_URL 接管
      const placeholder = new URL("http://localhost/oauth-gateway-placeholder");
      placeholder.searchParams.set("state", state);
      placeholder.searchParams.set("redirect_uri", redirectUri);
      return { authorizeUrl: placeholder.toString(), state, mode: "placeholder" };
    },

    async verifyGatewayToken(gatewayToken) {
      const token = String(gatewayToken || "").trim();
      if (!token) {
        throw new Error("缺少外部 OAuth 网关回调凭据");
      }

      if (oauthVerifyUrl) {
        const headers = { "Content-Type": "application/json" };
        if (oauthClientSecret) {
          headers.Authorization = `Bearer ${oauthClientSecret}`;
        }
        const res = await fetch(oauthVerifyUrl, {
          method: "POST",
          headers,
          body: JSON.stringify({ gatewayToken: token }),
        });
        if (!res.ok) {
          throw new Error(`外部 OAuth 网关校验失败 (${res.status})`);
        }
        const data = await res.json();
        if (!data.externalUid || !data.email) {
          throw new Error("外部 OAuth 网关返回字段不完整");
        }
        return {
          externalUid: String(data.externalUid),
          email: String(data.email),
          tier: ["free", "plus", "pro"].includes(data.tier) ? data.tier : "free",
          buyoutSnapshot: data.buyoutSnapshot ? String(data.buyoutSnapshot) : null,
          role: data.role === "admin" ? "admin" : "user",
        };
      }

      if (!allowDevOAuthStub) {
        throw new Error("未配置 EXTERNAL_OAUTH_VERIFY_URL 且已禁用本地凭据桩");
      }

      // 本地开发与集成测试桩格式：
      // 1) "dev:<email>[:<tier>[:<role>]]"
      // 2) "admin-demo" -> 管理员演示账号
      // 3) 任意非空字符串 -> 映射为固定测试外部账号
      if (token === "admin-demo") {
        return {
          externalUid: "ext_admin_demo",
          email: "admin@readux.local",
          tier: "pro",
          buyoutSnapshot: "v1-buyout",
          role: "admin",
        };
      }
      if (token.startsWith("dev:")) {
        const [, rawEmail = "reader@readux.local", rawTier = "plus", rawRole = "user"] = token.split(":");
        const email = rawEmail.includes("@") ? rawEmail : `${rawEmail}@readux.local`;
        return {
          externalUid: `ext_${email.replace(/[^a-zA-Z0-9_]/g, "_")}`,
          email,
          tier: ["free", "plus", "pro"].includes(rawTier) ? rawTier : "free",
          buyoutSnapshot: rawTier === "pro" ? "buyout-pro-v1" : null,
          role: rawRole === "admin" ? "admin" : "user",
        };
      }
      return {
        externalUid: `ext_demo_${Buffer.from(token).toString("hex").slice(0, 12)}`,
        email: "demo-user@readux.local",
        tier: "free",
        buyoutSnapshot: null,
        role: "user",
      };
    },
  };

  const mailGateway = {
    async dispatchNotification(db, payload) {
      if (customMailSender) {
        const result = await customMailSender(payload);
        appendAuditLog(db, "mail_dispatched", payload.userId, { ...payload, provider: "injected", result });
        return { delivered: true, provider: "injected" };
      }

      if (mailWebhookUrl) {
        const headers = { "Content-Type": "application/json" };
        if (mailGatewayToken) {
          headers.Authorization = `Bearer ${mailGatewayToken}`;
        }
        const res = await fetch(mailWebhookUrl, {
          method: "POST",
          headers,
          body: JSON.stringify({
            channel: "readux-external-mail-gateway",
            toEmail: payload.toEmail,
            subject: `[ReadUX] 《${payload.bookTitleHint}》预推理资源已发布`,
            body: `您的推理工单 ${payload.ticketId} 已完成并触发静态站点重建（提交标识 ${payload.rebuildCommitSha}），重新打开站点即可匹配并下载。`,
            meta: payload,
          }),
        });
        if (!res.ok) {
          throw new Error(`外部邮件网关发送失败 (${res.status})`);
        }
        appendAuditLog(db, "mail_dispatched", payload.userId, { ...payload, provider: "external_webhook" });
        return { delivered: true, provider: "external_webhook" };
      }

      // 未接入外部邮件网关地址时写入审计出站占位，保持流程可观测不崩溃
      appendAuditLog(db, "mail_placeholder_queued", payload.userId, { ...payload, provider: "placeholder" });
      return { delivered: true, provider: "placeholder" };
    },
  };

  const edgeoneAdapter = {
    async triggerRebuild(db, { batchId, ticketIds, shardPaths }) {
      if (customRebuildTrigger) {
        const res = await customRebuildTrigger({ batchId, ticketIds, shardPaths });
        appendAuditLog(db, "edgeone_rebuild_triggered", "system", { batchId, ticketIds, shardPaths, ...res });
        return res;
      }

      let commitSha = `local-${batchId.slice(0, 8)}`;
      if (autoGitCommit) {
        await execFileAsync("git", ["add", staticFrozenDir]);
        const msg = `chore(frozen): ingest colab batch ${batchId}`;
        await execFileAsync("git", ["commit", "-m", msg, "--allow-empty"]);
        const { stdout } = await execFileAsync("git", ["rev-parse", "--short", "HEAD"]);
        commitSha = stdout.trim() || commitSha;
      }

      if (edgeoneDeployHookUrl) {
        const res = await fetch(edgeoneDeployHookUrl, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            event: "readux.frozen_batch_ingested",
            batchId,
            commitSha,
            ticketIds,
            shardPaths,
          }),
        });
        if (!res.ok) {
          throw new Error(`EdgeOne 重建钩子调用失败 (${res.status})`);
        }
      }

      appendAuditLog(db, "edgeone_rebuild_triggered", "system", {
        batchId,
        commitSha,
        ticketIds,
        shardPaths,
        hookConfigured: Boolean(edgeoneDeployHookUrl),
        autoGitCommit,
      });
      return { rebuildCommitSha: commitSha, triggeredAt: new Date().toISOString() };
    },
  };

  const packStorageGateway = {
    listCatalog(user) {
      return loadPackCatalog().map((item) => {
        const check = isEntitledToPack(user, item);
        return {
          ...item,
          entitled: check.entitled,
          entitlementReason: check.reason,
        };
      });
    },

    async issueDownloadUrl({ baseUrl, user, packId, kind, version, snapshotVersion }) {
      const catalog = loadPackCatalog();
      const matches = catalog.filter((item) => {
        if (packId && item.packId !== packId) return false;
        if (kind && item.kind !== kind) return false;
        if (version && item.version !== version) return false;
        if (snapshotVersion && item.snapshotVersion !== snapshotVersion) return false;
        return true;
      });
      if (matches.length === 0) {
        const err = new Error("未找到匹配的资产包版本");
        err.statusCode = 404;
        throw err;
      }
      matches.sort((a, b) => {
        const snapCmp = compareSnapshotVersion(b.snapshotVersion || "", a.snapshotVersion || "");
        if (snapCmp !== null && snapCmp !== 0) return snapCmp;
        const verCmp = compareSnapshotVersion(b.version || "", a.version || "");
        if (verCmp !== null && verCmp !== 0) return verCmp;
        return 0;
      });
      const pinExact = Boolean(version || snapshotVersion);
      const target = pinExact
        ? matches[0]
        : matches.find((item) => isEntitledToPack(user, item).entitled) ?? matches[0];
      const check = isEntitledToPack(user, target);
      if (!check.entitled) {
        const err = new Error("当前账号订阅档位或买断快照版本无权下载该资产包");
        err.statusCode = 403;
        throw err;
      }

      const expiresAt = new Date(Date.now() + packPresignTtlSec * 1000).toISOString();
      if (customPackPresigner) {
        const signed = await customPackPresigner({ user, pack: target, expiresAt });
        return {
          downloadUrl: signed.downloadUrl,
          expiresAt: signed.expiresAt || expiresAt,
          entitlementReason: check.reason,
          pack: target,
        };
      }

      const token = signTokenPayload({
        uid: user?.user_id || "anonymous",
        packId: target.packId,
        kind: target.kind,
        version: target.version,
        snapshotVersion: target.snapshotVersion || null,
        fileName: basename(String(target.fileName || `${target.packId}.rkpack`)),
        exp: Date.now() + packPresignTtlSec * 1000,
      });
      const cleanBase = String(baseUrl || "").replace(/\/+$/, "");
      return {
        downloadUrl: `${cleanBase}/v1/packs/download?token=${encodeURIComponent(token)}`,
        expiresAt,
        entitlementReason: check.reason,
        pack: target,
      };
    },

    async resolveDownloadPayload(token) {
      const payload = verifyDownloadToken(token);
      if (!payload) {
        const err = new Error("预签名下载链接无效或已过期");
        err.statusCode = 403;
        throw err;
      }
      const catalog = loadPackCatalog();
      const target = catalog.find(
        (item) =>
          item.packId === payload.packId
          && item.version === payload.version
          && (!payload.snapshotVersion || item.snapshotVersion === payload.snapshotVersion),
      );
      if (!target) {
        const err = new Error("下载目标已下线或不存在");
        err.statusCode = 404;
        throw err;
      }
      if (customPackBytesResolver) {
        const bytes = await customPackBytesResolver(target, payload);
        if (bytes) {
          return { bytes: Buffer.from(bytes), fileName: basename(String(target.fileName || payload.fileName)), pack: target };
        }
      }
      const safeName = basename(String(target.fileName || payload.fileName));
      const fullPath = resolve(packStorageDir, safeName);
      if (!existsSync(fullPath)) {
        const err = new Error(`资产包文件不存在：${safeName}`);
        err.statusCode = 404;
        throw err;
      }
      return {
        bytes: readFileSync(fullPath),
        fileName: safeName,
        pack: target,
      };
    },
  };

  return { oauthGateway, mailGateway, edgeoneAdapter, packStorageGateway };
}
