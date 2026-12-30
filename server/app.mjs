import { createHash, randomBytes, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { appendAuditLog, maskEmail, mergeSyncState, openControlDb, toUserSessionDto } from "./db.mjs";
import { createGateways } from "./gateways.mjs";
import { checkAndMaybeDispatchColab, ingestColabBatchResult } from "./colab_dispatcher.mjs";

const TIER_QUOTAS = {
  free: { tokens: 200_000, storageBytes: 50 * 1024 * 1024 },
  plus: { tokens: 2_000_000, storageBytes: 256 * 1024 * 1024 },
  pro: { tokens: 10_000_000, storageBytes: 1024 * 1024 * 1024 },
};

function hashToken(raw) {
  return createHash("sha256").update(String(raw)).digest("hex");
}

function sendJson(res, status, data, origin = "*") {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Access-Control-Allow-Origin": origin,
    "Access-Control-Allow-Methods": "GET,POST,OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type,Authorization,X-Internal-Secret",
  });
  res.end(body);
}

function sendHtml(res, status, html) {
  res.writeHead(status, { "Content-Type": "text/html; charset=utf-8" });
  res.end(html);
}

async function readJsonBody(req) {
  const chunks = [];
  let total = 0;
  for await (const chunk of req) {
    total += chunk.length;
    if (total > 8 * 1024 * 1024) {
      throw new Error("请求体超过 8 MiB 限制");
    }
    chunks.push(chunk);
  }
  const raw = Buffer.concat(chunks).toString("utf-8").trim();
  return raw ? JSON.parse(raw) : {};
}

function renderAdminConsoleHtml() {
  return `<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <title>ReadUX 控制面管理台</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; margin: 24px; max-width: 960px; color: #1f2328; }
    h1 { font-size: 1.25rem; margin: 0 0 12px; }
    .bar { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 16px; }
    input, button { padding: 7px 10px; border: 1px solid #d0d7de; border-radius: 6px; font-size: 13px; }
    button { background: #1f6feb; color: #fff; border-color: #1f6feb; cursor: pointer; }
    button.sec { background: #f6f8fa; color: #24292f; border-color: #d0d7de; }
    pre { background: #f6f8fa; padding: 12px; border-radius: 8px; overflow: auto; font-size: 12px; }
  </style>
</head>
<body>
  <h1>ReadUX 控制面 · 队列与权益总览</h1>
  <div class="bar">
    <input id="tok" type="password" placeholder="管理员 Bearer Token 或先用 OAuth admin-demo 登录" style="min-width:300px" />
    <button onclick="loginDemo()">演示管理员登录</button>
    <button class="sec" onclick="loadOverview()">刷新总览</button>
    <button onclick="triggerColab()">立即切分 Colab 批次</button>
  </div>
  <pre id="out">等待加载…</pre>
  <script>
    const out = document.getElementById("out");
    const tokEl = document.getElementById("tok");
    tokEl.value = localStorage.getItem("readux.admin.token") || "";
    async function api(path, opt) {
      const h = { "Content-Type": "application/json" };
      if (tokEl.value) h.Authorization = "Bearer " + tokEl.value;
      const r = await fetch(path, { ...opt, headers: h });
      return r.json();
    }
    async function loginDemo() {
      const r = await api("/v1/auth/oauth/exchange", { method: "POST", body: JSON.stringify({ gatewayToken: "admin-demo" }) });
      if (r.token) { tokEl.value = r.token; localStorage.setItem("readux.admin.token", r.token); }
      await loadOverview();
    }
    async function loadOverview() {
      out.textContent = JSON.stringify(await api("/v1/admin/overview"), null, 2);
    }
    async function triggerColab() {
      out.textContent = JSON.stringify(await api("/v1/admin/colab/trigger", { method: "POST" }), null, 2);
    }
  </script>
</body>
</html>`;
}

function mapTicketRow(row) {
  return {
    ticketId: row.ticket_id,
    bookTitleHint: row.book_title_hint,
    tier: row.tier,
    status: row.status,
    totalParagraphs: row.total_paragraphs,
    dedupedNewParagraphs: row.deduped_new_paragraphs,
    tokenEstimate: row.token_estimate,
    createdAt: row.created_at,
    updatedAt: row.updated_at,
    rebuildCommitSha: row.rebuild_commit_sha ?? null,
    notifiedAt: row.notified_at ?? null,
  };
}

/**
 * 创建控制面 HTTP 服务实例，支持测试与独立进程复用。
 */
export function createBackendApp(config = {}) {
  const dbPath = config.dbPath ?? process.env.READUX_SERVER_DB ?? "data/server-control.sqlite";
  const db = config.db ?? openControlDb(dbPath);
  const gateways = createGateways(config);
  const allowedOrigin = config.allowedOrigin ?? process.env.READUX_ALLOWED_ORIGIN ?? "*";
  const internalSecret = config.internalSecret ?? process.env.INTERNAL_WORKER_SECRET ?? "";

  function authenticate(req) {
    const auth = req.headers.authorization || "";
    if (!auth.startsWith("Bearer ")) return null;
    const rawToken = auth.slice(7).trim();
    if (!rawToken) return null;
    const sess = db
      .prepare(`SELECT user_id, expires_at FROM sessions WHERE token_hash = ?`)
      .get(hashToken(rawToken));
    if (!sess || sess.expires_at < new Date().toISOString()) return null;
    return db.prepare(`SELECT * FROM users WHERE user_id = ?`).get(sess.user_id) || null;
  }

  function requireInternalAuth(req) {
    if (!internalSecret) return true;
    return req.headers["x-internal-secret"] === internalSecret;
  }

  const server = createServer(async (req, res) => {
    const reqUrl = new URL(req.url || "/", `http://${req.headers.host || "localhost"}`);
    const pathname = reqUrl.pathname;
    const method = req.method || "GET";

    if (method === "OPTIONS") {
      res.writeHead(204, {
        "Access-Control-Allow-Origin": allowedOrigin,
        "Access-Control-Allow-Methods": "GET,POST,OPTIONS",
        "Access-Control-Allow-Headers": "Content-Type,Authorization,X-Internal-Secret",
      });
      res.end();
      return;
    }

    try {
      if (method === "GET" && pathname === "/health") {
        return sendJson(res, 200, { ok: true, service: "readux-control-plane" }, allowedOrigin);
      }

      if (method === "GET" && pathname === "/admin") {
        return sendHtml(res, 200, renderAdminConsoleHtml());
      }

      if (method === "POST" && pathname === "/v1/auth/oauth/start") {
        const body = await readJsonBody(req);
        const state = randomBytes(16).toString("hex");
        const started = gateways.oauthGateway.startLogin(String(body.redirectUri || "http://localhost/"), state);
        return sendJson(res, 200, started, allowedOrigin);
      }

      if (method === "POST" && pathname === "/v1/auth/oauth/exchange") {
        const body = await readJsonBody(req);
        const identity = await gateways.oauthGateway.verifyGatewayToken(body.gatewayToken);
        const now = new Date().toISOString();
        const existing = db.prepare(`SELECT * FROM users WHERE external_uid = ?`).get(identity.externalUid);
        const defaults = TIER_QUOTAS[identity.tier] || TIER_QUOTAS.free;
        let userId = existing?.user_id;

        if (!existing) {
          userId = `usr_${randomUUID().replace(/-/g, "").slice(0, 16)}`;
          db.prepare(
            `INSERT INTO users (user_id, external_uid, email, email_masked, tier, buyout_snapshot, quota_tokens_remaining, storage_limit_bytes, storage_used_bytes, role, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)`,
          ).run(
            userId,
            identity.externalUid,
            identity.email,
            maskEmail(identity.email),
            identity.tier,
            identity.buyoutSnapshot,
            defaults.tokens,
            defaults.storageBytes,
            identity.role,
            now,
            now,
          );
        } else {
          db.prepare(
            `UPDATE users SET email = ?, email_masked = ?, tier = COALESCE(?, tier), buyout_snapshot = COALESCE(?, buyout_snapshot), role = ?, updated_at = ? WHERE user_id = ?`,
          ).run(
            identity.email,
            maskEmail(identity.email),
            identity.tier,
            identity.buyoutSnapshot,
            identity.role,
            now,
            userId,
          );
        }

        const rawSessionToken = `rdx_${randomBytes(24).toString("base64url")}`;
        const expiresAt = new Date(Date.now() + 30 * 24 * 3600 * 1000).toISOString();
        db.prepare(`INSERT INTO sessions (token_hash, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)`).run(
          hashToken(rawSessionToken),
          userId,
          expiresAt,
          now,
        );
        const freshUser = db.prepare(`SELECT * FROM users WHERE user_id = ?`).get(userId);
        appendAuditLog(db, "oauth_login", userId, { externalUid: identity.externalUid, tier: freshUser.tier });
        return sendJson(res, 200, { token: rawSessionToken, user: toUserSessionDto(freshUser) }, allowedOrigin);
      }

      if (method === "GET" && pathname === "/v1/auth/me") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "未登录或会话已过期" }, allowedOrigin);
        return sendJson(res, 200, toUserSessionDto(user), allowedOrigin);
      }

      if (method === "GET" && pathname === "/v1/packs/catalog") {
        const user = authenticate(req);
        const packs = gateways.packStorageGateway.listCatalog(user);
        return sendJson(
          res,
          200,
          {
            packs,
            userTier: user?.tier ?? "free",
            buyoutSnapshot: user?.buyout_snapshot ?? null,
          },
          allowedOrigin,
        );
      }

      if (method === "POST" && pathname === "/v1/packs/download-url") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "下载受权资产包需先登录账号" }, allowedOrigin);
        const body = await readJsonBody(req);
        const proto = req.headers["x-forwarded-proto"] || "http";
        const host = req.headers.host || "127.0.0.1";
        const baseUrl = `${proto}://${host}`;
        try {
          const issued = await gateways.packStorageGateway.issueDownloadUrl({
            baseUrl,
            user,
            packId: body.packId ? String(body.packId) : undefined,
            kind: body.kind ? String(body.kind) : undefined,
            version: body.version ? String(body.version) : undefined,
            snapshotVersion: body.snapshotVersion ? String(body.snapshotVersion) : undefined,
          });
          appendAuditLog(db, "pack_presigned_url_issued", user.user_id, {
            packId: issued.pack.packId,
            version: issued.pack.version,
            snapshotVersion: issued.pack.snapshotVersion ?? null,
            entitlementReason: issued.entitlementReason,
          });
          return sendJson(res, 200, issued, allowedOrigin);
        } catch (err) {
          const status = Number(err?.statusCode) || 500;
          if (status === 403) {
            appendAuditLog(db, "pack_presigned_url_denied", user.user_id, {
              packId: body.packId ? String(body.packId) : null,
              kind: body.kind ? String(body.kind) : null,
              version: body.version ? String(body.version) : null,
              snapshotVersion: body.snapshotVersion ? String(body.snapshotVersion) : null,
              reason: err instanceof Error ? err.message : String(err),
            });
          }
          return sendJson(res, status, { error: err instanceof Error ? err.message : String(err) }, allowedOrigin);
        }
      }

      if (method === "GET" && pathname === "/v1/packs/download") {
        const token = reqUrl.searchParams.get("token") || "";
        try {
          const payload = await gateways.packStorageGateway.resolveDownloadPayload(token);
          res.writeHead(200, {
            "Content-Type": "application/octet-stream",
            "Content-Length": String(payload.bytes.length),
            "Content-Disposition": `attachment; filename="${payload.fileName}"`,
            "Access-Control-Allow-Origin": allowedOrigin,
            "Cache-Control": "no-store",
          });
          res.end(payload.bytes);
          return;
        } catch (err) {
          const status = Number(err?.statusCode) || 500;
          return sendJson(res, status, { error: err instanceof Error ? err.message : String(err) }, allowedOrigin);
        }
      }

      if (method === "POST" && pathname === "/v1/sync/exchange") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "请先通过 OAuth 网关登录" }, allowedOrigin);
        const body = await readJsonBody(req);
        const merged = mergeSyncState(db, user.user_id, body);
        return sendJson(res, 200, merged, allowedOrigin);
      }

      if (method === "GET" && pathname === "/v1/tickets") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "未登录" }, allowedOrigin);
        const rows = db
          .prepare(`SELECT * FROM tickets WHERE user_id = ? ORDER BY created_at DESC LIMIT 100`)
          .all(user.user_id);
        return sendJson(res, 200, { tickets: rows.map(mapTicketRow) }, allowedOrigin);
      }

      if (method === "POST" && pathname === "/v1/tickets") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "提交工单需要先登录账号" }, allowedOrigin);
        const body = await readJsonBody(req);
        const paragraphs = Array.isArray(body.paragraphs) ? body.paragraphs : [];
        if (paragraphs.length === 0) {
          return sendJson(res, 400, { error: "工单段落列表不能为空" }, allowedOrigin);
        }

        const bookTitleHint = String(body.bookTitleHint || "未命名书籍").slice(0, 160);
        const notifyEmail = body.notifyEmail ? String(body.notifyEmail).trim() : user.email;
        const ticketId = `tkt_${randomUUID().replace(/-/g, "").slice(0, 14)}`;
        const now = new Date().toISOString();

        let dedupedNew = 0;
        let newTokens = 0;
        let alreadyFrozenCount = 0;

        const hasFrozen = db.prepare(`SELECT 1 FROM frozen_catalog WHERE para_sha256 = ?`);
        const hasQueued = db.prepare(`SELECT status, batch_id FROM inference_queue WHERE para_sha256 = ?`);
        const insertLink = db.prepare(
          `INSERT OR IGNORE INTO ticket_paragraphs (ticket_id, para_index, para_sha256) VALUES (?, ?, ?)`,
        );
        const insertQueue = db.prepare(
          `INSERT INTO inference_queue (para_sha256, para_simhash_hex, normalized_text, token_estimate, status, batch_id, first_ticket_id, book_title_hint, created_at, updated_at)
           VALUES (?, ?, ?, ?, 'queued', NULL, ?, ?, ?, ?)`,
        );

        const seenTicketHashes = new Set();
        const estimatedNew = paragraphs.reduce((sum, p) => sum + Math.max(1, Number(p.tokenEstimate) || 1), 0);
        if (user.tier === "free" && user.quota_tokens_remaining < estimatedNew && estimatedNew > 0) {
          // 免费档额度检查：先扣减实际去重后的新增消耗，此处仅拦截极端超额
          if (user.quota_tokens_remaining <= 0) {
            return sendJson(res, 429, { error: "本月按需推理额度已用尽" }, allowedOrigin);
          }
        }

        db.exec("BEGIN IMMEDIATE");
        try {
          db.prepare(
            `INSERT INTO tickets (ticket_id, user_id, book_title_hint, tier, status, notify_email, total_paragraphs, deduped_new_paragraphs, token_estimate, created_at, updated_at)
             VALUES (?, ?, ?, ?, 'queued', ?, ?, 0, 0, ?, ?)`,
          ).run(ticketId, user.user_id, bookTitleHint, user.tier, notifyEmail, paragraphs.length, now, now);

          for (const item of paragraphs) {
            const sha = String(item.paraSha256 || "").trim().toLowerCase();
            if (!sha) continue;
            const paraIdx = Number(item.paraIndex) || 0;
            insertLink.run(ticketId, paraIdx, sha);

            if (seenTicketHashes.has(sha)) continue;
            seenTicketHashes.add(sha);

            if (hasFrozen.get(sha)) {
              alreadyFrozenCount += 1;
              continue;
            }
            const qRow = hasQueued.get(sha);
            if (!qRow) {
              const est = Math.max(1, Number(item.tokenEstimate) || 1);
              insertQueue.run(
                sha,
                String(item.paraSimhashHex || "0000000000000000").slice(0, 16),
                String(item.normalizedText || ""),
                est,
                ticketId,
                bookTitleHint,
                now,
                now,
              );
              dedupedNew += 1;
              newTokens += est;
            }
          }

          const initialStatus = dedupedNew === 0 && alreadyFrozenCount === seenTicketHashes.size ? "published_notified" : "queued";
          db.prepare(
            `UPDATE tickets SET deduped_new_paragraphs = ?, token_estimate = ?, status = ?, updated_at = ? WHERE ticket_id = ?`,
          ).run(dedupedNew, newTokens, initialStatus, now, ticketId);

          if (newTokens > 0) {
            db.prepare(
              `UPDATE users SET quota_tokens_remaining = MAX(0, quota_tokens_remaining - ?), updated_at = ? WHERE user_id = ?`,
            ).run(newTokens, now, user.user_id);
          }
          db.exec("COMMIT");
        } catch (err) {
          db.exec("ROLLBACK");
          throw err;
        }

        // 检查是否达到满队列阈值并触发 Colab 批次切分
        if (dedupedNew > 0) {
          await checkAndMaybeDispatchColab(db, config, "queue_threshold");
        }

        const freshTicket = db.prepare(`SELECT * FROM tickets WHERE ticket_id = ?`).get(ticketId);
        appendAuditLog(db, "ticket_submitted", user.user_id, {
          ticketId,
          totalParagraphs: paragraphs.length,
          dedupedNewParagraphs: dedupedNew,
          tokenEstimate: newTokens,
        });
        return sendJson(res, 201, mapTicketRow(freshTicket), allowedOrigin);
      }

      if (method === "POST" && pathname === "/v1/internal/colab/pull") {
        if (!requireInternalAuth(req)) return sendJson(res, 403, { error: "内部凭证无效" }, allowedOrigin);
        const body = await readJsonBody(req);
        const dispatched = await checkAndMaybeDispatchColab(db, config, body.reason || "manual");
        return sendJson(res, 200, dispatched, allowedOrigin);
      }

      if (method === "POST" && pathname === "/v1/internal/colab/ingest") {
        if (!requireInternalAuth(req)) return sendJson(res, 403, { error: "内部凭证无效" }, allowedOrigin);
        const body = await readJsonBody(req);
        const result = await ingestColabBatchResult(db, config, gateways, {
          batchId: String(body.batchId || ""),
          outputPath: body.outputPath ?? null,
          artifacts: Array.isArray(body.artifacts) ? body.artifacts : [],
        });
        return sendJson(res, 200, result, allowedOrigin);
      }

      if (method === "GET" && pathname === "/v1/admin/overview") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "未登录" }, allowedOrigin);
        if (user.role !== "admin") return sendJson(res, 403, { error: "需要管理员权限" }, allowedOrigin);

        const queue = db
          .prepare(`SELECT COUNT(*) AS cnt, COALESCE(SUM(token_estimate), 0) AS tokens FROM inference_queue WHERE status = 'queued'`)
          .get();
        const activeBatch = db
          .prepare(`SELECT batch_id FROM colab_batches WHERE status = 'dispatched' ORDER BY created_at DESC LIMIT 1`)
          .get();
        const tickets = db.prepare(`SELECT * FROM tickets ORDER BY created_at DESC LIMIT 50`).all().map(mapTicketRow);
        const usersCount = db.prepare(`SELECT COUNT(*) AS cnt FROM users`).get().cnt;
        const frozenCount = db.prepare(`SELECT COUNT(*) AS cnt FROM frozen_catalog`).get().cnt;
        return sendJson(
          res,
          200,
          {
            queueStats: {
              queuedParagraphs: queue.cnt,
              queuedTokens: queue.tokens,
              activeBatchId: activeBatch?.batch_id ?? null,
              frozenParagraphs: frozenCount,
            },
            tickets,
            usersCount,
          },
          allowedOrigin,
        );
      }

      if (method === "POST" && pathname === "/v1/admin/colab/trigger") {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "未登录" }, allowedOrigin);
        if (user.role !== "admin") return sendJson(res, 403, { error: "需要管理员权限" }, allowedOrigin);
        const resDispatch = await checkAndMaybeDispatchColab(db, config, "manual");
        return sendJson(
          res,
          200,
          {
            batchId: resDispatch.batchId || "",
            unitCount: resDispatch.unitCount || 0,
            message: resDispatch.dispatched
              ? `已生成 Colab 批次 ${resDispatch.batchId}（${resDispatch.unitCount} 段）`
              : "当前队列为空，无需触发",
          },
          allowedOrigin,
        );
      }

      const entitlementMatch = pathname.match(/^\/v1\/admin\/users\/([^/]+)\/entitlement$/);
      if (method === "POST" && entitlementMatch) {
        const user = authenticate(req);
        if (!user) return sendJson(res, 401, { error: "未登录" }, allowedOrigin);
        if (user.role !== "admin") return sendJson(res, 403, { error: "需要管理员权限" }, allowedOrigin);
        const targetId = decodeURIComponent(entitlementMatch[1]);
        const body = await readJsonBody(req);
        const tier = ["free", "plus", "pro"].includes(body.tier) ? body.tier : undefined;
        const defaults = tier ? TIER_QUOTAS[tier] : undefined;
        const target = db.prepare(`SELECT * FROM users WHERE user_id = ?`).get(targetId);
        if (!target) return sendJson(res, 404, { error: "用户不存在" }, allowedOrigin);
        const now = new Date().toISOString();
        db.prepare(
          `UPDATE users SET tier = ?, buyout_snapshot = ?, quota_tokens_remaining = ?, storage_limit_bytes = ?, updated_at = ? WHERE user_id = ?`,
        ).run(
          tier ?? target.tier,
          body.buyoutSnapshot !== undefined ? body.buyoutSnapshot : target.buyout_snapshot,
          body.quotaTokensRemaining ?? defaults?.tokens ?? target.quota_tokens_remaining,
          body.storageLimitBytes ?? defaults?.storageBytes ?? target.storage_limit_bytes,
          now,
          targetId,
        );
        const updated = db.prepare(`SELECT * FROM users WHERE user_id = ?`).get(targetId);
        appendAuditLog(db, "admin_entitlement_updated", user.user_id, { targetId, tier: updated.tier });
        return sendJson(res, 200, toUserSessionDto(updated), allowedOrigin);
      }

      return sendJson(res, 404, { error: `未找到路由 ${method} ${pathname}` }, allowedOrigin);
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      return sendJson(res, 500, { error: msg }, allowedOrigin);
    }
  });

  return { server, db, gateways };
}
