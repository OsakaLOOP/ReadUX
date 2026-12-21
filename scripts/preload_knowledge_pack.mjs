/**
 * Node 单测专用预加载模块（通过 `node --import ./scripts/preload_knowledge_pack.mjs` 注入）。
 *
 * 在所有 UI 单测导入 `src/` 业务模块前，从 `READUX_KNOWLEDGE_PACK` 或内嵌基线包 `packs/free.rkpack`
 * 同步水合前端知识包，确保公开仓零私有规则 JSON 依赖。
 */
import { hydrateFrontendKnowledgePack } from "../src/reader/knowledgePack.ts";
import { extractFrontendBundleFromRkpack, resolveDefaultRkpackPath } from "./read_rkpack.mjs";

const { path, origin } = resolveDefaultRkpackPath();
const bundle = extractFrontendBundleFromRkpack(path, origin);
hydrateFrontendKnowledgePack(bundle);
