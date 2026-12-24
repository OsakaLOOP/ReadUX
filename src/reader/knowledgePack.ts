/**
 * 前端运行期知识包统一水合中心。
 *
 * 彻底移除前端 JS bundle 对 `morphology.json`、`construction_entries.json`、
 * `grammar_explanations.json`、`particles.json`、`auxiliaries.json` 的静态打包依赖；
 * 运行期按宿主环境（Tauri IPC / Web WASM Worker / 静态预览回退）统一水合至各展示模块。
 */
import {
  hydrateConstructionEntries,
  isConstructionEntriesHydrated,
  type CompiledEntriesBundle,
} from "./construction/config.ts";
import {
  hydrateMorphologyConfig,
  type MorphologyFrontendConfig,
} from "./morphologyConfig.ts";
import {
  hydrateParticleEntries,
  type ParticleResource,
  type TeMigration,
} from "../grammar/particleEntries.ts";
import {
  hydrateMorphologyBubble,
  type MorphologyExplanationItem,
} from "./morphologyBubble.ts";

export interface KnowledgePackSectionDigests {
  l4_morphology: string;
  l7_lexicon: string;
  l9_matcher: string;
  l9_entries: string;
  grammar_catalog: string;
  expression_patterns?: string;
  morphology_frontend?: string;
  grammar_frontend?: string;
}

export interface KnowledgePackSummary {
  kind: "knowledge" | "model" | "guide";
  pack_id: string;
  tier: "free" | "full" | "custom";
  pack_version: string;
  generated_at: string;
  signature_status: string;
  section_digests: Record<string, string>;
}

export interface GrammarFrontendBundle {
  schema?: string;
  particles?: ParticleResource;
  auxiliaries?: ParticleResource;
  te_migrations?: TeMigration;
  explanations?: MorphologyExplanationItem[];
}

export interface FrontendKnowledgePackBundle {
  schema: string;
  origin?: string;
  pack_summary?: KnowledgePackSummary | null;
  section_digests?: Partial<KnowledgePackSectionDigests>;
  construction_entries?: CompiledEntriesBundle;
  morphology_frontend?: MorphologyFrontendConfig;
  grammar_frontend?: GrammarFrontendBundle;
}

let activeOrigin = "";
let activeSummary: KnowledgePackSummary | null = null;
let activeDigests: KnowledgePackSectionDigests = {
  l4_morphology: "",
  l7_lexicon: "",
  l9_matcher: "",
  l9_entries: "",
  grammar_catalog: "",
};
let loadPromise: Promise<void> | null = null;

/** 同步将前端展示段水合至 L4 活用配置、L9 构式词条、助词与气泡模块。 */
export function hydrateFrontendKnowledgePack(bundle: FrontendKnowledgePackBundle): void {
  if (!bundle || typeof bundle !== "object") {
    throw new Error("无效的前端知识包载荷");
  }
  if (bundle.construction_entries) {
    hydrateConstructionEntries(bundle.construction_entries);
  }
  if (bundle.morphology_frontend) {
    hydrateMorphologyConfig(bundle.morphology_frontend);
  }
  if (bundle.grammar_frontend) {
    hydrateParticleEntries(
      bundle.grammar_frontend.particles,
      bundle.grammar_frontend.auxiliaries,
      bundle.grammar_frontend.te_migrations,
      bundle.grammar_frontend.explanations,
    );
    hydrateMorphologyBubble(
      bundle.grammar_frontend.explanations,
      bundle.grammar_frontend.auxiliaries,
      bundle.grammar_frontend.particles,
    );
  }
  activeOrigin = bundle.origin ?? "";
  activeSummary = bundle.pack_summary ?? null;
  activeDigests = {
    l4_morphology: bundle.section_digests?.l4_morphology ?? "",
    l7_lexicon: bundle.section_digests?.l7_lexicon ?? "",
    l9_matcher: bundle.section_digests?.l9_matcher ?? "",
    l9_entries: bundle.section_digests?.l9_entries ?? "",
    grammar_catalog: bundle.section_digests?.grammar_catalog ?? "",
    expression_patterns: bundle.section_digests?.expression_patterns,
    morphology_frontend: bundle.section_digests?.morphology_frontend,
    grammar_frontend: bundle.section_digests?.grammar_frontend,
  };
}

export function getActiveKnowledgePackSummary(): KnowledgePackSummary | null {
  return activeSummary;
}

export function getActiveKnowledgePackOrigin(): string {
  return activeOrigin;
}

export function isFullTierKnowledgePack(): boolean {
  return activeSummary?.tier === "full";
}

export function getKnowledgePackSectionDigests(): KnowledgePackSectionDigests {
  return activeDigests;
}

/** 仅由分析相关段（L4/L7/L9_matcher）组成的正交缓存签名，修改展示词条不使分析缓存失效。 */
export function getKnowledgeAnalysisCacheSignature(): string {
  const parts = [
    activeDigests.l4_morphology.slice(0, 12),
    activeDigests.l7_lexicon.slice(0, 12),
    activeDigests.l9_matcher.slice(0, 12),
  ].filter(Boolean);
  return parts.join(":") || "default";
}

export function isFrontendKnowledgePackReady(): boolean {
  return isConstructionEntriesHydrated();
}

/** 按当前浏览器/桌面运行环境自动加载并水合前端知识包（幂等）。 */
export async function ensureFrontendKnowledgePackLoaded(): Promise<void> {
  if (isConstructionEntriesHydrated()) return;
  if (loadPromise) return loadPromise;

  loadPromise = (async () => {
    const { isTauriRuntime, isWebWasmMode } = await import("../services/runtime");
    if (isTauriRuntime) {
      const { invoke } = await import("@tauri-apps/api/core");
      const rawJson = await invoke<string>("get_frontend_knowledge_pack");
      hydrateFrontendKnowledgePack(JSON.parse(rawJson) as FrontendKnowledgePackBundle);
      return;
    }

    if (isWebWasmMode) {
      const { ensureWasmReady } = await import("../services/webWasm/workerPool");
      await ensureWasmReady();
      if (isConstructionEntriesHydrated()) return;
    }

    // 静态预览 / frontend dev / L7 Inspector 模式下经 HTTP 拉取前端展示段投影
    const baseUrl = import.meta.env.BASE_URL || "/";
    const candidates = [
      new URL("api/dev-resources/frontend-knowledge-pack.json", new URL(baseUrl, location.href)).href,
      new URL("packs/frontend-knowledge-pack.json", new URL(baseUrl, location.href)).href,
    ];
    let lastErr: unknown = null;
    for (const url of candidates) {
      try {
        const res = await fetch(url);
        if (!res.ok) continue;
        const ct = res.headers.get("content-type") || "";
        if (!ct.includes("application/json")) continue;
        const bundle = (await res.json()) as FrontendKnowledgePackBundle;
        hydrateFrontendKnowledgePack(bundle);
        return;
      } catch (err) {
        lastErr = err;
      }
    }
    if (!isConstructionEntriesHydrated()) {
      throw new Error(
        `未能加载前端语言知识包：${lastErr instanceof Error ? lastErr.message : "未找到可用知识包端点"}`,
      );
    }
  })().catch((err) => {
    loadPromise = null;
    throw err;
  });

  return loadPromise;
}
