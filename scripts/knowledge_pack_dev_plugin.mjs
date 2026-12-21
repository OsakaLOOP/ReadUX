/**
 * Vite 知识包开发与静态构建插件：
 * - 开发态直接从 `READUX_KNOWLEDGE_PACK` 或公开基线包 `packs/free.rkpack` 提供
 *   `/packs/default.rkpack` 与 `/packs/frontend-knowledge-pack.json`（及 dev-resources 别名）；
 * - 生产构建态将当前 `.rkpack` 与抽取出的 `frontend-knowledge-pack.json` 写入 `dist/packs/`，
 *   保持主 JS bundle 零大体积语言规则 JSON 静态打包，且构建过程零私有源码目录依赖。
 */
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { extractFrontendBundleFromRkpack, resolveDefaultRkpackPath } from "./read_rkpack.mjs";

const ROOT = resolve(import.meta.dirname, "..");

export function knowledgePackAssets() {
  let outDir = resolve(ROOT, "dist");

  return {
    name: "readux-knowledge-pack-assets",
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const pathname = (req.url || "").split("?")[0];
        if (
          pathname === "/api/dev-resources/frontend-knowledge-pack.json" ||
          pathname === "/packs/frontend-knowledge-pack.json"
        ) {
          try {
            const { path, origin } = resolveDefaultRkpackPath(ROOT);
            const payload = JSON.stringify(extractFrontendBundleFromRkpack(path, origin));
            res.statusCode = 200;
            res.setHeader("Content-Type", "application/json; charset=utf-8");
            res.setHeader("Cache-Control", "no-store");
            res.end(payload);
          } catch (err) {
            res.statusCode = 500;
            res.end(String(err));
          }
          return;
        }
        if (
          pathname === "/packs/default.rkpack" ||
          pathname === "/api/dev-resources/pack/default.rkpack"
        ) {
          try {
            const { path } = resolveDefaultRkpackPath(ROOT);
            const bytes = readFileSync(path);
            res.statusCode = 200;
            res.setHeader("Content-Type", "application/zip");
            res.setHeader("Cache-Control", "no-store");
            res.end(bytes);
          } catch (err) {
            res.statusCode = 500;
            res.end(String(err));
          }
          return;
        }
        next();
      });
    },
    writeBundle() {
      const packsDir = join(outDir, "packs");
      mkdirSync(packsDir, { recursive: true });
      const { path, origin } = resolveDefaultRkpackPath(ROOT);
      copyFileSync(path, join(packsDir, "default.rkpack"));
      const bundle = extractFrontendBundleFromRkpack(path, origin);
      writeFileSync(
        join(packsDir, "frontend-knowledge-pack.json"),
        JSON.stringify(bundle),
        "utf8",
      );
    },
  };
}
