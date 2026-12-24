import type { DictionaryLookup, DictionaryLookupRequest } from "../types";
import type {
  MorphologyOperator,
  SenseCandidateScore,
  SenseResolutionKind,
  UnifiedDocument,
} from "../types/nlp.ts";
import {
  getConstructionEntry,
  type ConstructionExampleEntry,
  type ConstructionStaticEntry,
} from "./construction/config.ts";
import {
  rangesOverlap,
  type CharRange,
} from "./construction/constructions.ts";
import type { GrammarFullPresentation, GrammarPanelResolution } from "./construction/unifiedGrammar.ts";
import { particleLookup } from "../grammar/particleEntries.ts";

export type GrammarSenseOrder = "confidence" | "default";

const SENSE_ORDER_STORAGE_KEY = "readux.reader.grammarSenseOrder";

export interface GrammarBlockSenseItem {
  senseId: string;
  /** 1-based 固有词典义项序号（按词条默认编撰顺序固定编号 1..K） */
  senseNumber: number;
  title: string;
  gloss: string;
  connection?: string;
  examples: ConstructionExampleEntry[];
  /** 模型温度校准后的概率 [0, 1]；无模型评分时为 null */
  score: number | null;
  /** 是否为当前主选/倾向义项 */
  isPrimary: boolean;
  /** 是否为规则默认分支 */
  isRuleDefault: boolean;
}

export interface DictionaryGrammarBlockModel {
  key: string;
  source:
    | "l9_construction"
    | "l9_relation"
    | "l9_morphology_group"
    | "l4_voice"
    | "builtin_particle";
  entryId: string;
  canonicalForm: string;
  reading: string | null;
  /** 动态主标题：高置信/硬判折叠态取主选义项 title；全展开或单义态取词条总括标题 */
  headline: string;
  categoryLabel: string;
  /** 语体标签（"通用" 不显示） */
  registerLabel: string;
  /** 多层助词叠加微注（仅 2 层以上叠加时非空） */
  stackSummary: string;
  /** 构式当前活用形态作用（仅存在特异活用说明时非空） */
  inflectionNote: string;
  resolutionKind: SenseResolutionKind;
  displayMode: "monosemous" | "collapsed_others" | "expanded_all";
  /** 是否存在有效模型校准分布（控制是否显示 [置信度序 | 默认序] 与百分比） */
  hasModelScores: boolean;
  primarySenseId: string | null;
  primaryScore: number | null;
  monosemousSummary: string;
  connections: string[];
  /** 按词典固有顺序（1..K）排列的全部可见义项 */
  senses: GrammarBlockSenseItem[];
  usageNotes: string[];
  contrastNotes: string[];
  examples: ConstructionExampleEntry[];
  /** 对应的 L9 全局 key（用于底部 ReaderGrammarPanel 自动去重） */
  grammarGlobalKey: string | null;
}

export function loadGrammarSenseOrder(): GrammarSenseOrder {
  try {
    if (typeof localStorage === "undefined") return "confidence";
    const saved = localStorage.getItem(SENSE_ORDER_STORAGE_KEY);
    return saved === "default" ? "default" : "confidence";
  } catch {
    return "confidence";
  }
}

export function saveGrammarSenseOrder(order: GrammarSenseOrder): void {
  try {
    if (typeof localStorage === "undefined") return;
    localStorage.setItem(SENSE_ORDER_STORAGE_KEY, order);
  } catch {
    // 忽略隐私模式或无存储环境错误
  }
}

/** 按指定排序方式重排义项，同时保持每个义项的固有 `senseNumber` 不变。 */
export function orderGrammarBlockSenses(
  senses: readonly GrammarBlockSenseItem[],
  order: GrammarSenseOrder,
  hasModelScores: boolean,
): GrammarBlockSenseItem[] {
  const list = [...senses];
  if (order === "confidence" && hasModelScores) {
    list.sort((a, b) => {
      const sa = a.score ?? -1;
      const sb = b.score ?? -1;
      if (sb !== sa) return sb - sa;
      return a.senseNumber - b.senseNumber;
    });
  } else {
    list.sort((a, b) => a.senseNumber - b.senseNumber);
  }
  return list;
}

export function formatConfidencePercent(score: number | null | undefined): string {
  if (score === null || score === undefined || !Number.isFinite(score)) return "";
  return `${Math.round(Math.max(0, Math.min(1, score)) * 100)}%`;
}

/** 兜底四义项语态静态词条（当旧版知识包尚未包含 `voice.passive_potential` 时生效）。 */
const FALLBACK_VOICE_ENTRY: ConstructionStaticEntry = {
  id: "voice.passive_potential",
  canonical_form: "〜れる／〜られる",
  function_title: "被动・可能・尊敬与自发",
  category_label_override: "助动词",
  register: "通用",
  jlpt: "N4",
  composition_pattern: "{stem} ＋ {group}",
  summary: {
    generic: "接在动词未然形后，依句法结构与语境分别表示被动、可能、尊敬或自发四种含义。",
    contextual_template: "接在动词未然形后，表示被动、可能、尊敬或自发。",
  },
  senses: [
    {
      id: "passive",
      title: "被动",
      generic: "表示主语承受他人的动作，或因他人行为、客观事件而受到影响。",
      contextual_template: "",
      examples: [{ ja: "先生に作文を褒められた。", zh: "作文受到了老师的表扬。" }],
    },
    {
      id: "potential",
      title: "可能",
      generic: "表示主语具备做某事的能力，或客观条件允许该动作实现。",
      contextual_template: "",
      examples: [{ ja: "この展望台からは富士山が見られる。", zh: "从这个展望台可以看到富士山。" }],
    },
    {
      id: "honorific",
      title: "尊敬",
      generic: "对动作主体表达敬意，不改变原句的主语与宾语格关系。",
      contextual_template: "",
      examples: [{ ja: "社長はもう帰られました。", zh: "社长已经回去了。" }],
    },
    {
      id: "spontaneous",
      title: "自发",
      generic: "多接心理、感知类动词，表示某种情绪、回忆或想法不由自主地自然浮现。",
      contextual_template: "",
      examples: [{ ja: "この曲を聴くと、故郷のことが思い出される。", zh: "一听这首曲子，就不由得想起故乡。" }],
    },
  ],
  connections: [
    { id: "v_godan_reru", text: "五段动词未然形 ＋ れる" },
    { id: "v_ichidan_rareru", text: "一段・カ变动词未然形 ＋ られる（サ变动词为「される」）" },
  ],
  usage_notes: [],
  contrast_notes: [],
  examples: [],
};

function stripHtml(html: string): string {
  return html.replace(/<[^>]+>/g, "").trim();
}

function buildModelFromEntry(params: {
  key: string;
  source: DictionaryGrammarBlockModel["source"];
  entry: ConstructionStaticEntry;
  categoryLabel: string;
  resolutionKind?: SenseResolutionKind | null;
  resolvedSenseId?: string | null;
  confidence?: number | null;
  senseScores?: SenseCandidateScore[];
  stackSummary?: string;
  inflectionNote?: string;
  grammarGlobalKey?: string | null;
}): DictionaryGrammarBlockModel {
  const { entry } = params;
  const visibleSenses = (entry.senses ?? []).filter((s) => s.id !== "literal_split");
  const scoreMap = new Map<string, SenseCandidateScore>();
  for (const item of params.senseScores ?? []) {
    if (item.sense_id !== "literal_split") {
      scoreMap.set(item.sense_id, item);
    }
  }

  const hasModelScores = Array.from(scoreMap.values()).some(
    (s) => typeof s.score === "number" && Number.isFinite(s.score),
  );

  // 归一化五态裁决（兼容未升级冻结分片或旧协议：按可见义项数与是否带分自动推导）
  let resolutionKind: SenseResolutionKind;
  if (visibleSenses.length <= 1) {
    resolutionKind = "monosemous";
  } else if (params.resolutionKind) {
    resolutionKind = params.resolutionKind;
    // 防御：若标记为模型态但实际无有效分数（例如旧缓存），安全退回无分多义
    if (
      (resolutionKind === "model_high_confidence" || resolutionKind === "model_ambiguous")
      && !hasModelScores
    ) {
      resolutionKind = params.resolvedSenseId ? "rule_deterministic" : "unscored_ambiguous";
    }
  } else if (hasModelScores) {
    resolutionKind = "model_ambiguous";
  } else if (entry.sense_display_mode === "parallel") {
    resolutionKind = params.resolvedSenseId ? "rule_deterministic" : "unscored_ambiguous";
  } else {
    resolutionKind = "unscored_ambiguous";
  }

  const displayMode: DictionaryGrammarBlockModel["displayMode"] =
    resolutionKind === "monosemous"
      ? "monosemous"
      : resolutionKind === "model_high_confidence" || resolutionKind === "rule_deterministic"
        ? "collapsed_others"
        : "expanded_all";

  // 确定主选/倾向义项 ID
  let primarySenseId: string | null = null;
  if (visibleSenses.length > 0) {
    if (
      (resolutionKind === "model_high_confidence" || resolutionKind === "rule_deterministic")
      && params.resolvedSenseId
      && visibleSenses.some((s) => s.id === params.resolvedSenseId)
    ) {
      primarySenseId = params.resolvedSenseId;
    } else if (hasModelScores) {
      let bestId: string | null = null;
      let bestScore = -1;
      for (const s of visibleSenses) {
        const sc = scoreMap.get(s.id)?.score;
        if (typeof sc === "number" && sc > bestScore) {
          bestScore = sc;
          bestId = s.id;
        }
      }
      primarySenseId = bestId;
    } else if (
      params.resolvedSenseId
      && visibleSenses.some((s) => s.id === params.resolvedSenseId)
      && entry.sense_display_mode === "parallel"
    ) {
      primarySenseId = params.resolvedSenseId;
    } else {
      const ruleDef = visibleSenses.find((s) => scoreMap.get(s.id)?.is_rule_default);
      primarySenseId = ruleDef?.id ?? null;
    }
  }

  const senses: GrammarBlockSenseItem[] = visibleSenses.map((s, idx) => {
    const sc = scoreMap.get(s.id);
    const score = typeof sc?.score === "number" && Number.isFinite(sc.score) ? sc.score : null;
    return {
      senseId: s.id,
      senseNumber: idx + 1,
      title: s.title,
      gloss: s.generic,
      connection: s.connection || undefined,
      examples: s.examples ?? [],
      score,
      isPrimary: primarySenseId === s.id,
      isRuleDefault: Boolean(sc?.is_rule_default),
    };
  });

  const primarySense = senses.find((s) => s.senseId === primarySenseId) ?? null;
  const primaryScore =
    primarySense?.score
    ?? (typeof params.confidence === "number" && Number.isFinite(params.confidence)
      ? params.confidence
      : null);

  const headline =
    displayMode === "collapsed_others" && primarySense
      ? primarySense.title
      : entry.function_title;

  const monosemousSummary =
    visibleSenses.length === 1 ? visibleSenses[0].generic : entry.summary.generic;
  const monosemousExamples =
    visibleSenses.length === 1 && visibleSenses[0].examples?.length
      ? visibleSenses[0].examples
      : entry.examples ?? [];

  return {
    key: params.key,
    source: params.source,
    entryId: entry.id,
    canonicalForm: entry.canonical_form,
    reading: entry.reading ?? null,
    headline,
    categoryLabel: entry.category_label_override || params.categoryLabel,
    registerLabel: entry.register && entry.register !== "通用" ? entry.register : "",
    stackSummary: params.stackSummary ?? "",
    inflectionNote: params.inflectionNote ?? "",
    resolutionKind,
    displayMode,
    hasModelScores,
    primarySenseId,
    primaryScore,
    monosemousSummary,
    connections: (entry.connections ?? []).map((c) => c.text).filter(Boolean),
    senses,
    usageNotes: entry.usage_notes ?? [],
    contrastNotes: entry.contrast_notes ?? [],
    examples: monosemousExamples,
    grammarGlobalKey: params.grammarGlobalKey ?? null,
  };
}

/** 从 L9 `GrammarFullPresentation` 构建词典语法内容块。 */
export function buildGrammarBlockFromL9Full(
  full: GrammarFullPresentation,
): DictionaryGrammarBlockModel | null {
  const entry = getConstructionEntry(full.entryId);
  if (!entry) return null;

  const source: DictionaryGrammarBlockModel["source"] =
    full.kind === "construction"
      ? "l9_construction"
      : full.kind === "morphology_group"
        ? "l9_morphology_group"
        : "l9_relation";

  const stackSummary =
    full.particleStack.length >= 2
      ? full.particleStack.map((l) => `${l.surface}（${l.role_label}）`).join(" ＋ ")
      : "";

  const inflectionNote = full.inflectionDetail?.syntaxRole
    ? `${full.inflectionDetail.formLabel}：${full.inflectionDetail.syntaxRole}`
    : "";

  return buildModelFromEntry({
    key: `l9:${full.globalKey}`,
    source,
    entry,
    categoryLabel: full.categoryLabel,
    resolutionKind: full.resolutionKind,
    resolvedSenseId: full.resolvedSenseId,
    confidence: full.confidence,
    senseScores: full.senseScores,
    stackSummary,
    inflectionNote,
    grammarGlobalKey: full.globalKey,
  });
}

/** 从 L4 `passive_potential` 算子构建四义项语态消歧词典块。 */
export function buildGrammarBlockFromVoiceOperator(
  op: MorphologyOperator,
  chainId: string,
): DictionaryGrammarBlockModel {
  const entry = getConstructionEntry("voice.passive_potential") ?? FALLBACK_VOICE_ENTRY;
  const resolutionKind: SenseResolutionKind =
    op.resolution_kind
    ?? (op.resolved_sense_id
      ? "model_high_confidence"
      : (op.sense_scores?.some((s) => typeof s.score === "number")
          ? "model_ambiguous"
          : "unscored_ambiguous"));
  return buildModelFromEntry({
    key: `l4:${chainId}:${op.operator_id}`,
    source: "l4_voice",
    entry,
    categoryLabel: "助动词",
    resolutionKind,
    resolvedSenseId: op.resolved_sense_id ?? null,
    confidence: op.resolution_kind === "model_high_confidence" || op.resolution_kind === "model_ambiguous"
      ? op.confidence
      : null,
    senseScores: op.sense_scores ?? [],
    grammarGlobalKey: null,
  });
}

/** 将兜底 `DictionaryLookup`（来自 `particles.json` / `auxiliaries.json`）同构转为词典语法块。 */
export function buildGrammarBlockFromBuiltinLookup(
  lookup: DictionaryLookup,
): DictionaryGrammarBlockModel | null {
  const entry = lookup.entries[0];
  if (!entry || !entry.senses.length) return null;
  const senses: GrammarBlockSenseItem[] = entry.senses.map((s, idx) => {
    const gloss = s.glosses.map((g) => stripHtml(g.html)).filter(Boolean).join("；");
    const connNote = s.notes
      .map((n) => stripHtml(n.html))
      .find((t) => t.startsWith("接续："));
    return {
      senseId: s.sense_id,
      senseNumber: idx + 1,
      title: s.heading || `义项 ${idx + 1}`,
      gloss,
      connection: connNote ? connNote.replace(/^接续：/, "").trim() : undefined,
      examples: s.examples.map((ex) => ({
        ja: stripHtml(ex.source.html),
        zh: ex.translation ? stripHtml(ex.translation.html) : "",
      })),
      score: null,
      isPrimary: false,
      isRuleDefault: false,
    };
  });
  const isMono = senses.length <= 1;
  const categoryLabel =
    entry.entry_kind === "grammar_auxiliary"
      ? "助动词"
      : lookup.pos?.sub1 && lookup.pos.sub1 !== "*"
        ? lookup.pos.sub1
        : "助词";

  return {
    key: `builtin:${entry.entry_key}`,
    source: "builtin_particle",
    entryId: entry.entry_key,
    canonicalForm: entry.headword,
    reading: entry.reading && entry.reading !== entry.headword ? entry.reading : null,
    headline: isMono ? senses[0].title : `${categoryLabel}用法`,
    categoryLabel,
    registerLabel: "",
    stackSummary: "",
    inflectionNote: "",
    resolutionKind: isMono ? "monosemous" : "unscored_ambiguous",
    displayMode: isMono ? "monosemous" : "expanded_all",
    hasModelScores: false,
    primarySenseId: null,
    primaryScore: null,
    monosemousSummary: isMono ? senses[0].gloss : "",
    connections: isMono && senses[0].connection ? [senses[0].connection] : [],
    senses,
    usageNotes: [],
    contrastNotes: [],
    examples: isMono ? senses[0].examples : [],
    grammarGlobalKey: null,
  };
}

/** 在分析文档中按字符范围查找命中的 L4 `passive_potential` 算子。 */
export function findVoiceOperatorAtRange(
  document: UnifiedDocument | null | undefined,
  localRange: CharRange | null | undefined,
): { chainId: string; operator: MorphologyOperator } | null {
  if (!document || !localRange) return null;
  for (const chain of document.morphology.chains) {
    for (const op of chain.operators) {
      if (op.kind === "passive_potential" && rangesOverlap(op.char_range, localRange)) {
        return { chainId: chain.chain_id, operator: op };
      }
    }
  }
  return null;
}

/**
 * 词典面板语法内容块统一仲裁入口：
 * 1. L9 构式骨架 / 助词叠加 / 关系标记 / 连续活用（直接消费 `activeGrammarResolution.full`）
 * 2. L4 `passive_potential` 四义项语态助动词
 * 3. 无 L9/L4 命中时的内置兜底助词/助动词词条
 * 仅命中构式引数（实词）时返回 null，不干扰普通实词查词。
 */
export function resolveDictionaryGrammarBlock(params: {
  grammarResolution?: GrammarPanelResolution | null;
  document?: UnifiedDocument | null;
  localRange?: CharRange | null;
  fallbackParticleLookup?: DictionaryLookup | null;
  fallbackRequest?: { request: DictionaryLookupRequest; lemma?: string } | null;
  suppressed?: boolean;
}): DictionaryGrammarBlockModel | null {
  if (params.suppressed) return null;

  // 1. L9 完整命中（构式骨架/尾活用 > 助词叠加/关系标记 > 连续活用分组）
  if (params.grammarResolution?.mode === "full" && params.grammarResolution.full) {
    const model = buildGrammarBlockFromL9Full(params.grammarResolution.full);
    if (model) return model;
  }

  // 2. L4 passive_potential 语态助动词
  const voiceHit = findVoiceOperatorAtRange(params.document, params.localRange);
  if (voiceHit) {
    return buildGrammarBlockFromVoiceOperator(voiceHit.operator, voiceHit.chainId);
  }

  // 3. 内置兜底助词 / 助动词
  const builtin =
    params.fallbackParticleLookup
    ?? (params.fallbackRequest
      ? particleLookup(params.fallbackRequest.request, params.fallbackRequest.lemma)
      : null);
  if (builtin) {
    return buildGrammarBlockFromBuiltinLookup(builtin);
  }

  return null;
}
