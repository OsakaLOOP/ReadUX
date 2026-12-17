import { getConstructionEntry } from "../../reader/construction/config";
import type { Layer, Status } from "./model";

export const layers: Record<Layer, string> = {
  relation: "句法关系",
  construction: "固定构式",
  group: "连续活用",
  voice: "语态",
  attachment: "依存挂靠",
};

export const splitNames: Record<string, string> = {
  train: "训练集",
  calibration: "校准集",
  blind_test: "盲测集",
  mixed: "书内切分",
};

export const splitDescriptions: Record<string, string> = {
  train: "训练集（整书，支持人工标注与模型生成）",
  calibration: "校准集（整书，仅限人工标注）",
  blind_test: "盲测集（整书，仅限人工标注）",
  mixed: "书内切分（按句子划分训练/校准/盲测）",
};

export const states: Record<Status, string> = {
  pending: "待标注",
  review: "待审校",
  doubt: "存疑",
  confirmed: "已确认",
  skipped: "已跳过",
};

export const originNames: Record<string, string> = {
  manual: "单书自选",
  random: "配额抽样",
  legacy: "旧版迁移",
  synthesis: "批量生成",
  chat_reserved: "对话批次已领取",
};

export const provenanceLabels: Record<string, string> = {
  human: "人工标注",
  assisted: "参考过模型",
  llm_assist: "模型辅助待审",
  llm_synth: "模型生成待审",
  llm_verified: "人工已采纳",
  llm_corrected: "人工已修正",
  legacy: "旧版保留",
};

const PATTERN_NAMES: Record<string, string> = {
  adnominal_no: "连体修饰",
  cross_clause: "跨分句论元",
  coordination: "并列中顿",
  quote: "引号内外",
  passive_potential: "れる・られる",
};

export function categoryName(id: string): string {
  return PATTERN_NAMES[id] || getConstructionEntry(id)?.canonical_form || id;
}

export const VOICE_SENSES = [
  { id: "passive", title: "被动" },
  { id: "potential", title: "可能" },
  { id: "honorific", title: "尊敬" },
  { id: "spontaneous", title: "自发" },
] as const;

function buildWeights(): Record<string, number> {
  const weights: Record<string, number> = { passive_potential: 700 };
  const addGroup = (prefix: string, values: Record<string, number>) => {
    for (const [name, weight] of Object.entries(values)) {
      weights[`${prefix}.${name}`] = weight;
    }
  };
  addGroup("relation.case", { ni: 1100, de: 800, kara: 600, ha: 800, to: 650, mo: 550, ga: 500, yori: 250 });
  addGroup("relation.stack", { de_mo: 350, ni_ha: 350, ni_mo: 350, to_ha: 300, toka: 250 });
  addGroup("relation.mod", {
    no_attributive: 550,
    te_clause: 550,
    kedo_ga_clause: 350,
    to_tara_clause: 350,
    continuative_mod: 350,
    adnominal_clause: 250,
    nagara_clause: 250,
    noni_clause: 250,
    shi_clause: 250,
    tte_quote: 250,
  });
  addGroup("mgroup", { explanatory_nda: 450, te_ita: 400, te_shimatta: 300, copula_past: 250 });
  addGroup("construction", { tame: 350, toiu_adnominal: 350, you_to_suru: 250, tsumori_da: 250 });
  return weights;
}

export const TRAINING_WEIGHTS: Record<string, number> = buildWeights();
