import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const MODEL_PRIORITY = new Map([
  ["ja_ginza_bert_large", 4],
  ["ja_ginza_electra", 3],
  ["ja_ginza", 2],
  ["syntax_import", 1],
]);

function modelScore(model, createdAt) {
  return { rank: MODEL_PRIORITY.get(model) ?? 0, createdAt: String(createdAt || "") };
}

function pickBestExternal(rows) {
  if (!rows.length) return null;
  let best = rows[0];
  let bestScore = modelScore(best.model, best.created_at);
  for (let i = 1; i < rows.length; i++) {
    const cur = rows[i];
    const curScore = modelScore(cur.model, cur.created_at);
    if (
      curScore.rank > bestScore.rank
      || (curScore.rank === bestScore.rank && curScore.createdAt > bestScore.createdAt)
    ) {
      best = cur;
      bestScore = curScore;
    }
  }
  return best;
}

function readJsonBody(request, maxBytes = 2 * 1024 * 1024) {
  return new Promise((resolveBody, rejectBody) => {
    let total = 0;
    const chunks = [];
    request.on("data", (chunk) => {
      total += chunk.length;
      if (total > maxBytes) {
        rejectBody(Object.assign(new Error("请求体过大"), { statusCode: 413 }));
        request.destroy();
        return;
      }
      chunks.push(chunk);
    });
    request.on("end", () => {
      try {
        const raw = Buffer.concat(chunks).toString("utf8");
        resolveBody(raw ? JSON.parse(raw) : {});
      } catch {
        rejectBody(Object.assign(new Error("请求 JSON 格式错误"), { statusCode: 400 }));
      }
    });
    request.on("error", rejectBody);
  });
}

function sendJson(response, statusCode, data) {
  response.statusCode = statusCode;
  response.setHeader("Content-Type", "application/json; charset=utf-8");
  response.end(JSON.stringify(data));
}

function checkSameHostOrigin(request, response) {
  const origin = request.headers.origin;
  if (!origin) return true;
  try {
    if (new URL(origin).host === request.headers.host) return true;
  } catch {
    /* ignore */
  }
  sendJson(response, 403, { error: "禁止跨源访问本地开发资源桥接" });
  return false;
}

/**
 * Vite Web/WASM 开发模式专用中间件：
 * - 从本机 `data/frozen-sources.sqlite` 只读提供冻结 GiNZA（SourceArtifact）与冻结 UniDic 原始来源；
 * - 提供本机 `.kdict`、原书 `.epub` 与 UniDic `.dic` 原始文件流，供 WASM Worker 在浏览器端实时解析与分析；
 * - 不提供任何预分析快照（`analysis/*.json.gz` 等），确保全部结构统一、词典目标与查词都在浏览器 WASM 实时执行。
 */
export function webDevFrozenBridge(options = {}) {
  const frozenDbPath = resolve(options.frozenDbPath ?? "data/frozen-sources.sqlite");
  const dictDir = resolve(options.dictDir ?? "data/dict-sources");
  const unidicDir = resolve(options.unidicDir ?? "release-resources/nlp");
  const libraryDir = resolve(options.libraryDir ?? join(homedir(), "Documents/ReadUX Library"));

  return {
    name: "readux-web-dev-frozen-bridge",
    configureServer(server) {
      let frozenDb = null;
      let frozenStmts = null;

      function getFrozenStore() {
        if (!existsSync(frozenDbPath)) return null;
        if (!frozenDb) {
          frozenDb = new DatabaseSync(frozenDbPath, { readOnly: true });
          frozenStmts = {
            extBySha: frozenDb.prepare(
              `SELECT model, payload, created_at
               FROM frozen_external_sources
               WHERE text_sha256 = ? AND provider_id = 'ginza'`,
            ),
            extMetaBySha: frozenDb.prepare(
              `SELECT model, created_at
               FROM frozen_external_sources
               WHERE text_sha256 = ? AND provider_id = 'ginza'`,
            ),
            uniByShaAndRouting: frozenDb.prepare(
              `SELECT payload, created_at
               FROM frozen_unidic_sources
               WHERE text_sha256 = ? AND routing_digest = ?
               ORDER BY created_at DESC LIMIT 1`,
            ),
            uniByShaAny: frozenDb.prepare(
              `SELECT payload, created_at
               FROM frozen_unidic_sources
               WHERE text_sha256 = ?
               ORDER BY created_at DESC LIMIT 1`,
            ),
            uniExistsBySha: frozenDb.prepare(
              `SELECT 1 AS ok FROM frozen_unidic_sources WHERE text_sha256 = ? LIMIT 1`,
            ),
            bookUnitCount: frozenDb.prepare(
              `SELECT COUNT(*) AS cnt FROM frozen_book_units WHERE book_id = ?`,
            ),
          };
        }
        return { db: frozenDb, stmts: frozenStmts };
      }

      function lookupFrozenUnit(sha256, routingDigest) {
        const store = getFrozenStore();
        if (!store || !sha256) {
          return { found: false, externalBase64: null, externalModel: null, unidicBase64: null };
        }
        const extRows = store.stmts.extBySha.all(sha256);
        const bestExt = pickBestExternal(extRows);
        let uniRow = null;
        if (routingDigest) {
          uniRow = store.stmts.uniByShaAndRouting.get(sha256, routingDigest) ?? null;
        }
        if (!uniRow) {
          uniRow = store.stmts.uniByShaAny.get(sha256) ?? null;
        }
        const externalBase64 = bestExt?.payload ? Buffer.from(bestExt.payload).toString("base64") : null;
        const unidicBase64 = uniRow?.payload ? Buffer.from(uniRow.payload).toString("base64") : null;
        return {
          found: Boolean(externalBase64 || unidicBase64),
          externalBase64,
          externalModel: bestExt?.model ?? null,
          unidicBase64,
        };
      }

      server.httpServer?.on("close", () => {
        try {
          frozenDb?.close();
        } catch {
          /* ignore */
        }
        frozenDb = null;
        frozenStmts = null;
      });

      server.middlewares.use("/api/frozen", async (request, response) => {
        if (!checkSameHostOrigin(request, response)) return;
        const url = new URL(request.url || "/", "http://127.0.0.1");

        try {
          if (request.method === "GET" && url.pathname === "/unit") {
            const sha256 = (url.searchParams.get("sha256") || "").trim().toLowerCase();
            const routingDigest = (url.searchParams.get("routing_digest") || "").trim().toLowerCase();
            if (!/^[0-9a-f]{64}$/.test(sha256)) {
              sendJson(response, 400, { error: "sha256 参数无效" });
              return;
            }
            const unit = lookupFrozenUnit(sha256, routingDigest);
            sendJson(response, 200, { sha256, ...unit });
            return;
          }

          if (request.method === "POST" && url.pathname === "/units") {
            const body = await readJsonBody(request);
            const items = Array.isArray(body?.items) ? body.items.slice(0, 32) : [];
            const units = {};
            for (const item of items) {
              const sha256 = String(item?.sha256 || "").trim().toLowerCase();
              const routingDigest = String(item?.routing_digest || "").trim().toLowerCase();
              if (!/^[0-9a-f]{64}$/.test(sha256)) continue;
              units[sha256] = lookupFrozenUnit(sha256, routingDigest);
            }
            sendJson(response, 200, { units });
            return;
          }

          if (request.method === "POST" && url.pathname === "/check") {
            const body = await readJsonBody(request);
            const items = Array.isArray(body?.items) ? body.items.slice(0, 512) : [];
            const store = getFrozenStore();
            const hits = {};
            if (store) {
              for (const item of items) {
                const sha256 = String(item?.sha256 || "").trim().toLowerCase();
                if (!/^[0-9a-f]{64}$/.test(sha256)) continue;
                const extRows = store.stmts.extMetaBySha.all(sha256);
                const bestExt = pickBestExternal(extRows);
                const uniRow = store.stmts.uniExistsBySha.get(sha256);
                hits[sha256] = {
                  hasExternal: Boolean(bestExt),
                  externalModel: bestExt?.model ?? null,
                  hasUnidic: Boolean(uniRow),
                };
              }
            }
            sendJson(response, 200, { hits, storeReady: Boolean(store) });
            return;
          }

          sendJson(response, 404, { error: "未知冻结资源接口" });
        } catch (err) {
          const status = err?.statusCode || 500;
          sendJson(response, status, { error: err instanceof Error ? err.message : String(err) });
        }
      });

      server.middlewares.use("/api/dev-resources", (request, response) => {
        if (!checkSameHostOrigin(request, response)) return;
        const url = new URL(request.url || "/", "http://127.0.0.1");

        try {
          if (request.method === "GET" && url.pathname === "/summary") {
            const dicts = existsSync(dictDir)
              ? readdirSync(dictDir)
                  .filter((f) => f.endsWith(".kdict"))
                  .map((name) => ({ name, size: statSync(join(dictDir, name)).size }))
                  .sort((a, b) => a.size - b.size)
              : [];

            const unidic = [];
            for (const reg of ["cwj", "csj"]) {
              const p = join(unidicDir, `${reg}.dic`);
              if (existsSync(p)) {
                unidic.push({ register: reg, name: `${reg}.dic`, size: statSync(p).size });
              }
            }

            const epubs = [];
            const libDbPath = join(libraryDir, "library.sqlite");
            if (existsSync(libDbPath)) {
              const libDb = new DatabaseSync(libDbPath, { readOnly: true });
              const store = getFrozenStore();
              try {
                const rows = libDb
                  .prepare("SELECT id, title, author, total_characters FROM books ORDER BY title")
                  .all();
                for (const row of rows) {
                  const epubPath = join(libraryDir, "books", row.id, "source.epub");
                  if (!existsSync(epubPath)) continue;
                  const frozenUnits = store ? Number(store.stmts.bookUnitCount.get(row.id)?.cnt || 0) : 0;
                  epubs.push({
                    id: row.id,
                    title: row.title,
                    author: row.author || "",
                    totalCharacters: row.total_characters,
                    size: statSync(epubPath).size,
                    frozenUnits,
                  });
                }
                epubs.sort((a, b) => {
                  if (a.id === "101d1110d216fe5d5b1b75488ef137b7") return -1;
                  if (b.id === "101d1110d216fe5d5b1b75488ef137b7") return 1;
                  return b.frozenUnits - a.frozenUnits || a.title.localeCompare(b.title, "ja");
                });
              } finally {
                libDb.close();
              }
            }

            sendJson(response, 200, {
              frozenStoreAvailable: existsSync(frozenDbPath),
              dicts,
              unidic,
              epubs: epubs.slice(0, 30),
            });
            return;
          }

          if (request.method === "GET" && url.pathname.startsWith("/dict/")) {
            const name = decodeURIComponent(url.pathname.slice("/dict/".length));
            if (!/^[a-zA-Z0-9._-]+\.kdict$/.test(name)) {
              sendJson(response, 400, { error: "词典文件名无效" });
              return;
            }
            const target = join(dictDir, name);
            if (!existsSync(target)) {
              sendJson(response, 404, { error: "词典文件不存在" });
              return;
            }
            response.statusCode = 200;
            response.setHeader("Content-Type", "application/octet-stream");
            response.setHeader("Content-Length", String(statSync(target).size));
            createReadStream(target).pipe(response);
            return;
          }

          if (request.method === "GET" && url.pathname.startsWith("/epub/")) {
            const bookId = decodeURIComponent(url.pathname.slice("/epub/".length));
            if (!/^[0-9a-f]{32}$/i.test(bookId)) {
              sendJson(response, 400, { error: "书籍 ID 无效" });
              return;
            }
            const target = join(libraryDir, "books", bookId, "source.epub");
            if (!existsSync(target)) {
              sendJson(response, 404, { error: "未找到对应 EPUB 原文件" });
              return;
            }
            response.statusCode = 200;
            response.setHeader("Content-Type", "application/epub+zip");
            response.setHeader("Content-Length", String(statSync(target).size));
            createReadStream(target).pipe(response);
            return;
          }

          if (request.method === "GET" && url.pathname.startsWith("/unidic/")) {
            const raw = decodeURIComponent(url.pathname.slice("/unidic/".length));
            const reg = raw.replace(/\.dic$/, "");
            if (reg !== "cwj" && reg !== "csj") {
              sendJson(response, 400, { error: "仅支持 cwj 或 csj 语域词典" });
              return;
            }
            const target = join(unidicDir, `${reg}.dic`);
            if (!existsSync(target)) {
              sendJson(response, 404, { error: "未找到对应 UniDic 词典文件" });
              return;
            }
            response.statusCode = 200;
            response.setHeader("Content-Type", "application/octet-stream");
            response.setHeader("Content-Length", String(statSync(target).size));
            createReadStream(target).pipe(response);
            return;
          }

          sendJson(response, 404, { error: "未知开发资源接口" });
        } catch (err) {
          sendJson(response, 500, { error: err instanceof Error ? err.message : String(err) });
        }
      });
    },
  };
}
