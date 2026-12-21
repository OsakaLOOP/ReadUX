/**
 * Vite 知识包开发与静态构建插件：
 * - 开发态提供 `/packs/default.rkpack`、`/api/dev-resources/pack/default.rkpack` 与
 *   `/api/dev-resources/frontend-knowledge-pack.json`，按需触发 `build_knowledge_pack.py` 编译缓存；
 * - 生产构建态在输出目录生成 `packs/default.rkpack` 与 `packs/frontend-knowledge-pack.json`，
 *   保持主 JS bundle 零大体积语言规则 JSON 静态打包。
 */
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");

function readJson(relPath) {
  return JSON.parse(readFileSync(resolve(ROOT, relPath), "utf8"));
}

function buildFrontendBundleJsonString() {
  const morphFull = readJson("configs/unidic-nlp/morphology.json");
  const constructionEntries = readJson(
    "configs/unidic-nlp/constructions/compiled/construction_entries.json",
  );
  const grammarExplanations = readJson(
    "crates/readux-core/resources/grammar/compiled/grammar_explanations.json",
  );
  const particles = readJson("configs/grammar/particles.json");
  const auxiliaries = readJson("configs/grammar/auxiliaries.json");
  const teMigrations = readJson("configs/grammar/migrations/te_construction_ids.json");

  const slimOperators = {};
  for (const [kind, op] of Object.entries(morphFull.operators ?? {})) {
    slimOperators[kind] = {
      label: op.label ?? "",
      title: op.title ?? "",
      prototype: op.prototype ?? "",
      ...(op.normalized !== undefined ? { normalized: op.normalized } : {}),
      ...(op.support !== undefined ? { support: op.support } : {}),
      ...(op.connector !== undefined ? { connector: op.connector } : {}),
      ...(op.connector_alternatives ? { connector_alternatives: op.connector_alternatives } : {}),
    };
  }

  return JSON.stringify({
    schema: "readux.frontend-knowledge-pack.v1",
    origin: "vite_assets",
    pack_summary: null,
    section_digests: {
      l4_morphology: "",
      l7_lexicon: "",
      l9_matcher: constructionEntries.catalog_revision ?? "",
      l9_entries: constructionEntries.catalog_revision ?? "",
      grammar_catalog: "",
    },
    construction_entries: constructionEntries,
    morphology_frontend: {
      schema: morphFull.schema,
      intrinsic_features: morphFull.intrinsic_features,
      presentation: morphFull.presentation,
      operators: slimOperators,
      entity_classes: morphFull.entity_classes,
      rule_tree: morphFull.rule_tree,
      connection_rules: morphFull.connection_rules,
      connection_types: morphFull.connection_types,
    },
    grammar_frontend: {
      schema: "readux.grammar-frontend.v1",
      particles,
      auxiliaries,
      te_migrations: teMigrations,
      explanations: (grammarExplanations.explanations ?? []).map((item) => ({
        explanation_id: item.explanation_id ?? "",
        concept_id: item.concept_id ?? "",
        title: item.title ?? "",
        compact_summary: item.compact_summary ?? "",
        function_summary: item.function_summary ?? "",
        connection: item.connection ?? "",
        formation: item.formation ?? "",
        usage_notes: item.usage_notes ?? [],
        examples: item.examples ?? [],
        body_blocks: item.body_blocks ?? [],
      })),
    },
  });
}

function compileDefaultRkpackTo(outPath) {
  mkdirSync(resolve(outPath, ".."), { recursive: true });
  const res = spawnSync(
    "python",
    [
      "-X",
      "utf8",
      resolve(ROOT, "scripts/build_knowledge_pack.py"),
      "--tier",
      "full",
      "--out",
      outPath,
    ],
    { cwd: ROOT, encoding: "utf8" },
  );
  if (res.status !== 0) {
    throw new Error(`生成默认知识包失败：${res.stderr || res.stdout}`);
  }
}

export function knowledgePackAssets() {
  let outDir = resolve(ROOT, "dist");
  const devCachePack = resolve(ROOT, "node_modules/.vite/default.rkpack");

  return {
    name: "readux-knowledge-pack-assets",
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const pathname = (req.url || "").split("?")[0];
        if (pathname === "/api/dev-resources/frontend-knowledge-pack.json" || pathname === "/packs/frontend-knowledge-pack.json") {
          try {
            const payload = buildFrontendBundleJsonString();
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
        if (pathname === "/packs/default.rkpack" || pathname === "/api/dev-resources/pack/default.rkpack") {
          try {
            if (!existsSync(devCachePack)) {
              compileDefaultRkpackTo(devCachePack);
            }
            const bytes = readFileSync(devCachePack);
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
      compileDefaultRkpackTo(join(packsDir, "default.rkpack"));
      writeFileSync(
        join(packsDir, "frontend-knowledge-pack.json"),
        buildFrontendBundleJsonString(),
        "utf8",
      );
    },
  };
}
