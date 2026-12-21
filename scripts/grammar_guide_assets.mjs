/**
 * 语法指南外部资产按需挂载插件：
 * - 若环境变量 `READUX_GUIDE_DIR` 指向外部课节目录（例如私有仓 `knowledge/grammar-guide/`），
 *   开发态按 `/guides/<file>` 提供文件，生产构建态按需压缩拷贝至 `dist/guides/`；
 * - 未配置时公开仓构建零指南原稿依赖。
 */
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { gzipSync } from "node:zlib";

function resolveGuideDirs() {
  const dirs = [];
  if (process.env.READUX_GUIDE_DIR?.trim()) {
    dirs.push(resolve(process.env.READUX_GUIDE_DIR.trim()));
  }
  return dirs.filter((d) => existsSync(d));
}

export function grammarGuideAssets() {
  let outDir = resolve(process.cwd(), "dist");

  return {
    name: "readux-grammar-guide-assets",
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const pathname = (req.url || "").split("?")[0];
        const match = pathname.match(/^\/guides\/(lesson-[a-zA-Z0-9._-]+\.json)$/);
        if (!match) return next();
        for (const dir of resolveGuideDirs()) {
          const target = join(dir, match[1]);
          if (existsSync(target)) {
            res.statusCode = 200;
            res.setHeader("Content-Type", "application/json; charset=utf-8");
            res.setHeader("Cache-Control", "no-store");
            res.end(readFileSync(target));
            return;
          }
        }
        res.statusCode = 404;
        res.end("Guide lesson not installed");
      });
    },
    writeBundle() {
      const dirs = resolveGuideDirs();
      if (!dirs.length) return;
      const destDir = join(outDir, "guides");
      mkdirSync(destDir, { recursive: true });
      for (const dir of dirs) {
        for (const name of readdirSync(dir)) {
          if (!/^lesson-[a-zA-Z0-9._-]+\.json$/.test(name)) continue;
          const raw = readFileSync(join(dir, name));
          if (name.endsWith("-analysis.json") || name.endsWith("-dictionary.json")) {
            writeFileSync(join(destDir, `${name}.gz`), gzipSync(raw, { level: 9 }));
          } else {
            writeFileSync(join(destDir, name), raw);
          }
        }
      }
    },
  };
}
