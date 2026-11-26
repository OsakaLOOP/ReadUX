import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

/**
 * Vite 开发服务中间件：支持将审批状态与附注反馈实时写回 data/validation/morphology_review_queue.json，
 * 并在界面加载时读取最新持久化状态。
 */
export function morphologyReviewApi() {
  const queuePath = resolve(process.cwd(), "data/validation/morphology_review_queue.json");
  return {
    name: "morphology-review-api",
    configureServer(server) {
      server.middlewares.use("/__morphology-review/queue", async (req, res, next) => {
        if (req.method === "GET") {
          try {
            const raw = await readFile(queuePath, "utf-8");
            res.setHeader("Content-Type", "application/json; charset=utf-8");
            res.end(raw);
          } catch (error) {
            res.statusCode = 500;
            res.end(JSON.stringify({ error: String(error) }));
          }
          return;
        }
        if (req.method === "POST") {
          try {
            const chunks = [];
            for await (const chunk of req) chunks.push(chunk);
            const body = JSON.parse(Buffer.concat(chunks).toString("utf-8"));
            const current = JSON.parse(await readFile(queuePath, "utf-8"));
            const updates = new Map((body.updates ?? []).map((u) => [u.id, u]));
            for (const item of current.items) {
              const patch = updates.get(item.id);
              if (!patch) continue;
              if (patch.status !== undefined) item.status = patch.status;
              if (patch.comment !== undefined) item.comment = patch.comment;
              if (patch.reviewed_at !== undefined) item.reviewed_at = patch.reviewed_at;
            }
            await writeFile(queuePath, `${JSON.stringify(current, null, 2)}\n`, "utf-8");
            res.setHeader("Content-Type", "application/json; charset=utf-8");
            res.end(JSON.stringify({ ok: true, updated: updates.size }));
          } catch (error) {
            res.statusCode = 500;
            res.end(JSON.stringify({ error: String(error) }));
          }
          return;
        }
        next();
      });
    },
  };
}
