/**
 * Node 单测专用预加载模块（通过 `node --import ./scripts/preload_knowledge_pack.mjs` 注入）。
 *
 * 在所有 UI 单测导入 `src/` 业务模块前，从仓库当前编译产物同步水合前端知识包，
 * 避免业务代码中出现任何大体积 JSON 静态 `import` 或 `node:fs` 依赖。
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { hydrateFrontendKnowledgePack } from "../src/reader/knowledgePack.ts";

const ROOT = resolve(import.meta.dirname, "..");

function readJson(relPath) {
  return JSON.parse(readFileSync(resolve(ROOT, relPath), "utf8"));
}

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

hydrateFrontendKnowledgePack({
  schema: "readux.frontend-knowledge-pack.v1",
  origin: "node_test_preload",
  pack_summary: null,
  section_digests: {
    l4_morphology: "node-test-l4",
    l7_lexicon: "node-test-l7",
    l9_matcher: constructionEntries.catalog_revision ?? "node-test-l9",
    l9_entries: constructionEntries.catalog_revision ?? "node-test-l9-entries",
    grammar_catalog: "node-test-grammar",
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
    explanations: grammarExplanations.explanations ?? [],
  },
});
