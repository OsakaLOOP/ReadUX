import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { appendAuditLog } from "./db.mjs";

const execFileAsync = promisify(execFile);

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

  return { oauthGateway, mailGateway, edgeoneAdapter };
}
