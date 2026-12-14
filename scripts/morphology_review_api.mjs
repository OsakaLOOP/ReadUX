import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const BATCH_FILES = {
  "1": "data/validation/morphology_review_queue.json",
  "2": "data/validation/morphology_review_batch_02.json",
  "3": "data/validation/morphology_review_batch_03.json",
  "4": "data/validation/morphology_review_batch_04.json",
};

/**
 * Vite 开发服务中间件：支持按批次 (?batch=1..4) 读取和写回审阅队列文件，
 * 并在界面加载与切换批次时提供最新持久化状态。
 */
export function morphologyReviewApi() {
  const resolveQueuePath = (reqUrl = "") => {
    const url = new URL(reqUrl, "http://localhost");
    const batchKey = url.searchParams.get("batch") ?? "1";
    const rel = BATCH_FILES[batchKey] ?? BATCH_FILES["1"];
    return resolve(process.cwd(), rel);
  };
  return {
    name: "morphology-review-api",
    configureServer(server) {
      server.middlewares.use("/__morphology-review/queue", async (req, res, next) => {
        const queuePath = resolveQueuePath(req.url);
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
