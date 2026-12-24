import type {
  AnalysisStatus,
  ClauseRelationKind,
  ConstructionHitRole,
  ConstructionInflectionProfile,
  MorphologyGroupExplanation,
  ParticleStackLayer,
  RelationExplanation,
  RelationTargetKind,
  SenseCandidateScore,
  SenseResolutionKind,
  SuppressedRelationDiagnostic,
} from "../../types/nlp.ts";
import {
  getConstructionEntry,
  getMorphologyGroupKindLabel,
  type ConstructionExampleEntry,
  type ConstructionStaticEntry,
} from "./config.ts";
import {
  buildConstructionPresentationView,
  parallelPresentation,
  formatInflectionMorphologyLine,
  interpolateTemplate,
  rangesOverlap,
  resolveConstructionFocus,
  resolveInflectionDispatch,
  shiftRange,
  type CharRange,
  type ConstructionCandidateSense,
  type ConstructionCompositionToken,
  type ConstructionConnectionItem,
  type ConstructionRelatedLink,
  type GlobalConstructionOccurrence,
  type GrammarInflectionDisplay,
} from "./constructions.ts";

// ============================================================================
// L9 v2.0 统一句级语法解释投影、焦点仲裁（代表 > 活用 > 组成）与简化正文装饰
// ============================================================================

export interface GlobalParticleStackLayer extends ParticleStackLayer {
  globalRange: CharRange;
}

/** 投影到全文全局坐标的 L9 子域 B/D 句法关系与格助词/叠加栈解释。 */
export interface GlobalRelationExplanation {
  globalKey: string;
  unitId: string;
  id: string;
  targetKind: RelationTargetKind;
  l7RefId: string;
  l7RefGlobalKey: string;
  entryId: string;
  shortLabel: string;
  refinedRoleTitle: string;
  preservesL7Label: boolean;
  status: AnalysisStatus;
  resolvedSenseId: string | null;
  candidateSenseIds: string[];
  resolutionKind?: SenseResolutionKind;
  confidence?: number | null;
  senseScores?: SenseCandidateScore[];
  representativeSurface: string;
  representativeRange: CharRange;
  sourceSurface: string;
  sourceRange: CharRange;
  targetSurface: string;
  targetRange: CharRange;
  fullSpanRange: CharRange;
  particleStack: GlobalParticleStackLayer[];
  relatedL4OperatorIds: string[];
  relatedOccurrenceGlobalKey: string | null;
  clauseRelationKind: ClauseRelationKind | null;
}

/** 投影到全文全局坐标的 L9 Stage 1 抑制/分流诊断记录。 */
export interface GlobalSuppressedRelation extends SuppressedRelationDiagnostic {
  globalKey: string;
  unitId: string;
  l7RefGlobalKey: string;
  globalRepresentativeRange: CharRange;
}

/** 投影到全文全局坐标的 L9 子域 C 连续活用整行分组。 */
export interface GlobalMorphologyGroup {
  globalKey: string;
  unitId: string;
  id: string;
  ruleId: string;
  chainId: string;
  enclosesOperatorIds: string[];
  charRange: CharRange;
  surface: string;
  entryId: string;
  groupKind: string;
  rowLabel: string;
  status: AnalysisStatus;
  resolvedSenseId: string | null;
  candidateSenseIds: string[];
  resolutionKind?: SenseResolutionKind;
  confidence?: number | null;
  senseScores?: SenseCandidateScore[];
  inflection: ConstructionInflectionProfile | null;
}

export type GrammarEntityKind = "construction" | "relation" | "morphology_group";

export interface GrammarBriefHint {
  globalKey: string;
  kind: GrammarEntityKind;
  roleLabel: string;
  headline: string;
  targetSummary: string;
  highlightRanges: CharRange[];
  anchorRange: CharRange;
  priorityRank: number;
}

export interface GrammarFullPresentation {
  globalKey: string;
  kind: GrammarEntityKind;
  entryId: string;
  functionTitle: string;
  canonicalForm: string;
  categoryLabel: string;
  registerLabel: string;
  metaLine: string;
  morphologyLine: string;
  inflectionDetail: GrammarInflectionDisplay | null;
  contextualUsage: string;
  compositionTokens: ConstructionCompositionToken[];
  particleStack: GlobalParticleStackLayer[];
  summaryText: string;
  isAmbiguous: boolean;
  candidateSenses: ConstructionCandidateSense[];
  parallelSenses: ConstructionCandidateSense[];
  highlightedSenseId: string | null;
  resolvedSenseId?: string | null;
  resolutionKind?: SenseResolutionKind;
  confidence?: number | null;
  senseScores?: SenseCandidateScore[];
  connections: ConstructionConnectionItem[];
  usageNotes: string[];
  contrastNotes: string[];
  examples: ConstructionExampleEntry[];
  relatedLinks: ConstructionRelatedLink[];
  skeletonRanges: CharRange[];
  argumentRanges: CharRange[];
  anchorRange: CharRange;
  fullSpanRange: CharRange;
}

export interface GrammarPanelResolution {
  mode: "full" | "brief" | "empty";
  full: GrammarFullPresentation | null;
  briefHints: GrammarBriefHint[];
  allBriefHints: GrammarBriefHint[];
  overflowCount: number;
  pinned: boolean;
}

export interface SimplifiedGrammarDecoration {
  key: string;
  grammarKey: string;
  kind: GrammarEntityKind;
  category: "construction" | "correlative" | "stack" | "discourse" | "morphology_group";
  ranges: CharRange[];
  anchorRange: CharRange;
  label: string;
  tooltip: string;
}

export function projectUnitRelationExplanations(
  unitId: string,
  anchorRange: CharRange,
  contextOffset: number,
  relations: RelationExplanation[] | undefined,
): {
  active: GlobalRelationExplanation[];
  all: GlobalRelationExplanation[];
} {
  if (!relations?.length) return { active: [], all: [] };
  const gKey = (localId: string) => `${unitId}:${localId}`;
  const active: GlobalRelationExplanation[] = [];
  const all: GlobalRelationExplanation[] = [];

  for (const rel of relations) {
    const repRange = shiftRange(rel.representative_range, contextOffset);
    const srcRange = shiftRange(rel.source_range, contextOffset);
    const tgtRange = shiftRange(rel.target_range, contextOffset);
    const minStart = Math.min(repRange[0], srcRange[0], tgtRange[0]);
    const maxEnd = Math.max(repRange[1], srcRange[1], tgtRange[1]);

    const item: GlobalRelationExplanation = {
      globalKey: gKey(rel.id),
      unitId,
      id: rel.id,
      targetKind: rel.target_kind,
      l7RefId: rel.l7_ref_id,
      l7RefGlobalKey: gKey(rel.l7_ref_id),
      entryId: rel.entry_id,
      shortLabel: rel.short_label,
      refinedRoleTitle: rel.refined_role_title,
      preservesL7Label: Boolean(rel.preserves_l7_label),
      status: rel.status,
      resolvedSenseId: rel.resolved_sense_id ?? null,
      candidateSenseIds: [...(rel.candidate_sense_ids ?? [])],
      resolutionKind: rel.resolution_kind,
      confidence: rel.confidence ?? null,
      senseScores: [...(rel.sense_scores ?? [])],
      representativeSurface: rel.representative_surface,
      representativeRange: repRange,
      sourceSurface: rel.source_surface,
      sourceRange: srcRange,
      targetSurface: rel.target_surface,
      targetRange: tgtRange,
      fullSpanRange: [minStart, maxEnd],
      particleStack: (rel.particle_stack ?? []).map((layer) => ({
        ...layer,
        globalRange: shiftRange(layer.char_range, contextOffset),
      })),
      relatedL4OperatorIds: [...(rel.related_l4_operator_ids ?? [])],
      relatedOccurrenceGlobalKey: rel.related_occurrence_id ? gKey(rel.related_occurrence_id) : null,
      clauseRelationKind: rel.clause_relation_kind ?? null,
    };

    all.push(item);
    const anchorStart = repRange[0] < repRange[1] ? repRange[0] : srcRange[0];
    if (anchorStart >= anchorRange[0] && anchorStart < anchorRange[1]) {
      active.push(item);
    }
  }
  return { active, all };
}

export function projectUnitSuppressedRelations(
  unitId: string,
  anchorRange: CharRange,
  contextOffset: number,
  suppressed: SuppressedRelationDiagnostic[] | undefined,
): {
  active: GlobalSuppressedRelation[];
  all: GlobalSuppressedRelation[];
} {
  if (!suppressed?.length) return { active: [], all: [] };
  const gKey = (localId: string) => `${unitId}:${localId}`;
  const active: GlobalSuppressedRelation[] = [];
  const all: GlobalSuppressedRelation[] = [];

  for (const sup of suppressed) {
    const repRange = shiftRange(sup.representative_range, contextOffset);
    const item: GlobalSuppressedRelation = {
      ...sup,
      globalKey: gKey(`sup:${sup.l7_ref_id}`),
      unitId,
      l7RefGlobalKey: gKey(sup.l7_ref_id),
      globalRepresentativeRange: repRange,
    };
    all.push(item);
    if (repRange[0] >= anchorRange[0] && repRange[0] < anchorRange[1]) {
      active.push(item);
    }
  }
  return { active, all };
}

export function projectUnitMorphologyGroups(
  unitId: string,
  anchorRange: CharRange,
  contextOffset: number,
  groups: MorphologyGroupExplanation[] | undefined,
): {
  active: GlobalMorphologyGroup[];
  all: GlobalMorphologyGroup[];
} {
  if (!groups?.length) return { active: [], all: [] };
  const gKey = (localId: string) => `${unitId}:${localId}`;
  const active: GlobalMorphologyGroup[] = [];
  const all: GlobalMorphologyGroup[] = [];

  for (const group of groups) {
    const charRange = shiftRange(group.char_range, contextOffset);
    const item: GlobalMorphologyGroup = {
      globalKey: gKey(group.id),
      unitId,
      id: group.id,
      ruleId: group.rule_id,
      chainId: group.chain_id,
      enclosesOperatorIds: [...(group.encloses_operator_ids ?? [])],
      charRange,
      surface: group.surface,
      entryId: group.entry_id,
      groupKind: group.group_kind,
      rowLabel: group.row_label,
      status: group.status,
      resolvedSenseId: group.resolved_sense_id ?? null,
      candidateSenseIds: [...(group.candidate_sense_ids ?? [])],
      resolutionKind: group.resolution_kind,
      confidence: group.confidence ?? null,
      senseScores: [...(group.sense_scores ?? [])],
      inflection: group.inflection ?? null,
    };
    all.push(item);
    if (charRange[0] >= anchorRange[0] && charRange[0] < anchorRange[1]) {
      active.push(item);
    }
  }
  return { active, all };
}

function renderSummaryTemplate(tpl: string, generic: string, vars: Record<string, string>): string {
  const missingRequiredVar = Array.from(tpl.matchAll(/\{([a-zA-Z0-9_]+)\}/g))
    .some((m) => !(vars[m[1]] ?? "").trim());
  if (missingRequiredVar) return generic;
  return interpolateTemplate(tpl, vars).trim() || generic;
}

function resolveSenseAndSummary(
  entry: ConstructionStaticEntry,
  vars: Record<string, string>,
  status: AnalysisStatus,
  resolvedSenseId: string | null,
  candidateSenseIds: string[],
): {
  summaryText: string;
  isAmbiguous: boolean;
  candidateSenses: ConstructionCandidateSense[];
} {
  let summaryText = renderSummaryTemplate(entry.summary.contextual_template, entry.summary.generic, vars);
  const candidateSenses: ConstructionCandidateSense[] = [];
  const filteredCandidateIds = candidateSenseIds.filter((cid) => cid !== "literal_split");
  const isAmbiguous = status === "candidate" && filteredCandidateIds.length > 0;

  if (entry.senses.length > 0 && resolvedSenseId) {
    const resolved = entry.senses.find((s) => s.id === resolvedSenseId);
    if (resolved) {
      summaryText = renderSummaryTemplate(resolved.contextual_template, resolved.generic, vars);
    }
    if (isAmbiguous) {
      for (const cid of filteredCandidateIds) {
        const cand = entry.senses.find((s) => s.id === cid);
        if (cand) {
          candidateSenses.push({
            id: cand.id,
            title: cand.title,
            summary: renderSummaryTemplate(cand.contextual_template, cand.generic, vars),
          });
        }
      }
    }
  }
  return { summaryText, isAmbiguous, candidateSenses };
}

export function buildConstructionFullPresentation(
  occ: GlobalConstructionOccurrence,
  hitRole: ConstructionHitRole,
  byKey?: Map<string, GlobalConstructionOccurrence>,
): GrammarFullPresentation | null {
  const base = buildConstructionPresentationView(occ, hitRole, byKey);
  if (!base) return null;
  return {
    globalKey: base.globalKey,
    kind: "construction",
    entryId: base.entryId,
    functionTitle: base.functionTitle,
    canonicalForm: base.canonicalForm,
    categoryLabel: base.categoryLabel,
    registerLabel: base.registerLabel,
    metaLine: base.metaLine,
    morphologyLine: base.morphologyLine,
    inflectionDetail: base.inflectionDetail,
    contextualUsage: base.contextualUsage,
    compositionTokens: base.compositionTokens,
    particleStack: [],
    summaryText: base.summaryText,
    parallelSenses: base.parallelSenses,
    highlightedSenseId: base.highlightedSenseId,
    resolvedSenseId: occ.resolvedSenseId,
    resolutionKind: occ.resolutionKind,
    confidence: occ.confidence ?? null,
    senseScores: occ.senseScores ?? [],
    isAmbiguous: base.isAmbiguous,
    candidateSenses: base.candidateSenses,
    connections: base.connections,
    usageNotes: base.usageNotes,
    contrastNotes: base.contrastNotes,
    examples: base.examples,
    relatedLinks: base.relatedLinks,
    skeletonRanges: base.skeletonRanges,
    argumentRanges: base.argumentRanges,
    anchorRange: base.anchorRange,
    fullSpanRange: base.fullSpanRange,
  };
}

export function buildRelationPresentationView(
  rel: GlobalRelationExplanation,
): GrammarFullPresentation | null {
  const entry = getConstructionEntry(rel.entryId);
  if (!entry) return null;

  const vars: Record<string, string> = {
    source: rel.sourceSurface,
    marker: rel.representativeSurface,
    target: rel.targetSurface,
    stack: rel.particleStack.map((l) => l.surface).join(" ＋ "),
  };
  const { summaryText, isAmbiguous, candidateSenses } = resolveSenseAndSummary(
    entry,
    vars,
    rel.status,
    rel.resolvedSenseId,
    rel.candidateSenseIds,
  );

  const tokens: ConstructionCompositionToken[] = [];
  if (rel.sourceSurface) {
    tokens.push({ kind: "slot", slotName: "source", role: "argument", text: rel.sourceSurface, range: rel.sourceRange });
  }
  const repContainedInSource =
    rel.representativeRange[0] >= rel.sourceRange[0]
    && rel.representativeRange[1] <= rel.sourceRange[1];
  if (
    rel.representativeSurface
    && !repContainedInSource
  ) {
    if (tokens.length) tokens.push({ kind: "separator", text: "＋" });
    tokens.push({
      kind: "slot",
      slotName: "marker",
      role: "skeleton",
      text: rel.representativeSurface,
      range: rel.representativeRange,
    });
  }
  if (rel.targetSurface) {
    if (tokens.length) tokens.push({ kind: "separator", text: "→" });
    tokens.push({ kind: "slot", slotName: "target", role: "argument", text: rel.targetSurface, range: rel.targetRange });
  }

  const categoryLabel = entry.category_label_override
    || (rel.particleStack.length >= 2 ? "助词叠加" : "句法关系");
  const registerLabel = entry.register && entry.register !== "通用" ? entry.register : "";
  const metaLine = [categoryLabel, registerLabel].filter(Boolean).join(" · ");
  const morphologyLine = rel.refinedRoleTitle && rel.refinedRoleTitle !== entry.function_title
    ? rel.refinedRoleTitle
    : "";

  const argRanges: CharRange[] = [];
  if (rel.sourceRange[1] > rel.sourceRange[0]) argRanges.push(rel.sourceRange);
  if (rel.targetRange[1] > rel.targetRange[0]) argRanges.push(rel.targetRange);

  return {
    globalKey: rel.globalKey,
    kind: "relation",
    entryId: rel.entryId,
    functionTitle: entry.function_title,
    canonicalForm: entry.canonical_form,
    categoryLabel,
    registerLabel,
    metaLine,
    morphologyLine,
    inflectionDetail: null,
    contextualUsage: "",
    compositionTokens: tokens,
    particleStack: rel.particleStack,
    ...parallelPresentation(entry, rel.resolvedSenseId),
    resolvedSenseId: rel.resolvedSenseId,
    resolutionKind: rel.resolutionKind,
    confidence: rel.confidence ?? null,
    senseScores: rel.senseScores ?? [],
    summaryText,
    isAmbiguous,
    candidateSenses,
    connections: entry.connections.map((c, idx) => ({ id: c.id, text: c.text, matched: idx === 0 })),
    usageNotes: entry.usage_notes,
    contrastNotes: entry.contrast_notes,
    examples: entry.examples,
    relatedLinks: [],
    skeletonRanges: rel.representativeRange[1] > rel.representativeRange[0]
      ? [rel.representativeRange]
      : [rel.sourceRange],
    argumentRanges: argRanges,
    anchorRange: rel.representativeRange[1] > rel.representativeRange[0]
      ? rel.representativeRange
      : rel.sourceRange,
    fullSpanRange: rel.fullSpanRange,
  };
}

export function buildMorphologyGroupPresentationView(
  group: GlobalMorphologyGroup,
  stemSurface = "",
): GrammarFullPresentation | null {
  const entry = getConstructionEntry(group.entryId);
  if (!entry) return null;

  const vars: Record<string, string> = {
    stem: stemSurface || "前项用言",
    group: group.surface,
  };
  const { summaryText, isAmbiguous, candidateSenses } = resolveSenseAndSummary(
    entry,
    vars,
    group.status,
    group.resolvedSenseId,
    group.candidateSenseIds,
  );

  const tokens: ConstructionCompositionToken[] = [];
  if (stemSurface) {
    tokens.push({ kind: "slot", slotName: "stem", role: "argument", text: stemSurface, range: null });
    tokens.push({ kind: "separator", text: "＋" });
  }
  tokens.push({
    kind: "slot",
    slotName: "group",
    role: "skeleton",
    text: group.surface,
    range: group.charRange,
  });

  const categoryLabel = entry.category_label_override || getMorphologyGroupKindLabel(group.groupKind);
  const registerLabel = entry.register && entry.register !== "通用" ? entry.register : "";
  const metaLine = [categoryLabel, registerLabel].filter(Boolean).join(" · ");
  const inflectionDetail = resolveInflectionDispatch(entry, group.inflection, null);
  const morphologyLine = inflectionDetail
    ? formatInflectionMorphologyLine(inflectionDetail)
    : (group.surface !== entry.canonical_form ? group.surface : "");
  const matchedConnId = inflectionDetail?.matchedConnectionId ?? null;

  return {
    globalKey: group.globalKey,
    kind: "morphology_group",
    entryId: group.entryId,
    functionTitle: entry.function_title,
    canonicalForm: entry.canonical_form,
    categoryLabel,
    registerLabel,
    metaLine,
    morphologyLine,
    inflectionDetail,
    contextualUsage: inflectionDetail?.contextualUsage ?? "",
    compositionTokens: tokens,
    particleStack: [],
    ...parallelPresentation(entry, group.resolvedSenseId),
    resolvedSenseId: group.resolvedSenseId,
    resolutionKind: group.resolutionKind,
    confidence: group.confidence ?? null,
    senseScores: group.senseScores ?? [],
    summaryText,
    isAmbiguous,
    candidateSenses,
    connections: entry.connections.map((c, idx) => ({
      id: c.id,
      text: c.text,
      matched: matchedConnId ? c.id === matchedConnId : idx === 0,
    })),
    usageNotes: entry.usage_notes,
    contrastNotes: entry.contrast_notes,
    examples: entry.examples,
    relatedLinks: [],
    skeletonRanges: [group.charRange],
    argumentRanges: [],
    anchorRange: group.charRange,
    fullSpanRange: group.charRange,
  };
}

function resolveEffectiveConstructionOccurrence(
  occ: GlobalConstructionOccurrence,
  byKey?: Map<string, GlobalConstructionOccurrence>,
): GlobalConstructionOccurrence {
  let cur = occ;
  const visited = new Set<string>([cur.globalKey]);
  while (cur.supersededByGlobalKey && byKey?.has(cur.supersededByGlobalKey)) {
    const next = byKey.get(cur.supersededByGlobalKey)!;
    if (visited.has(next.globalKey)) break;
    visited.add(next.globalKey);
    cur = next;
  }
  return cur;
}

/**
 * 统一解析右侧「语法」组件的双态展示（简要提示态 / 完整解释态）：
 * - 默认焦点仲裁优先级：代表实体（构式骨架 / 关系标记 / 话语连接） > 连续活用 > 组成（引数 / 前后项实词）。
 * - 若传入显式 `pinnedKey`（来自点击弧线、标签、托盘、简化装饰或提示条），直接以完整解释态锁定该语法对象。
 */
export function resolveUnifiedGrammarFocus(params: {
  constructions?: GlobalConstructionOccurrence[];
  constructionByKey?: Map<string, GlobalConstructionOccurrence>;
  relationExplanations?: GlobalRelationExplanation[];
  relationByKey?: Map<string, GlobalRelationExplanation>;
  morphologyGroups?: GlobalMorphologyGroup[];
  morphologyGroupByKey?: Map<string, GlobalMorphologyGroup>;
  focusRange: CharRange | null | undefined;
  pinnedKey?: string | null;
  maxBriefHints?: number;
}): GrammarPanelResolution {
  const maxBrief = params.maxBriefHints ?? 3;

  // 0. 显式点选锁定（弧线 / 标签 / 托盘 / 简化装饰 / 提示条）
  if (params.pinnedKey) {
    const occ = params.constructionByKey?.get(params.pinnedKey)
      ?? params.constructions?.find((item) => item.globalKey === params.pinnedKey);
    if (occ) {
      const full = buildConstructionFullPresentation(occ, "skeleton", params.constructionByKey);
      if (full) {
        return { mode: "full", full, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: true };
      }
    }
    const rel = params.relationByKey?.get(params.pinnedKey)
      ?? params.relationExplanations?.find((item) => item.globalKey === params.pinnedKey);
    if (rel) {
      if (rel.relatedOccurrenceGlobalKey && params.constructionByKey?.has(rel.relatedOccurrenceGlobalKey)) {
        const govOcc = resolveEffectiveConstructionOccurrence(
          params.constructionByKey.get(rel.relatedOccurrenceGlobalKey)!,
          params.constructionByKey,
        );
        const full = buildConstructionFullPresentation(govOcc, "skeleton", params.constructionByKey);
        if (full) {
          return { mode: "full", full, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: true };
        }
      }
      const full = buildRelationPresentationView(rel);
      if (full) {
        return { mode: "full", full, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: true };
      }
    }
    const mg = params.morphologyGroupByKey?.get(params.pinnedKey)
      ?? params.morphologyGroups?.find((item) => item.globalKey === params.pinnedKey);
    if (mg) {
      const full = buildMorphologyGroupPresentationView(mg);
      if (full) {
        return { mode: "full", full, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: true };
      }
    }
  }

  const focusRange = params.focusRange;
  if (!focusRange) {
    return { mode: "empty", full: null, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: false };
  }

  // 1. 第一梯队（代表实体）：构式骨架 / 尾活用
  const constFocus = resolveConstructionFocus(params.constructions, params.constructionByKey, focusRange);
  if (constFocus.primary && constFocus.activeOccurrence) {
    const full = buildConstructionFullPresentation(
      constFocus.activeOccurrence,
      constFocus.primaryHitRole ?? "skeleton",
      params.constructionByKey,
    );
    if (full) {
      const hints = collectBriefHints(params, focusRange, full.globalKey);
      return {
        mode: "full",
        full,
        briefHints: hints.slice(0, maxBrief),
        allBriefHints: hints,
        overflowCount: Math.max(0, hints.length - maxBrief),
        pinned: false,
      };
    }
  }

  // 2. 第一梯队（代表实体）：关系标记词（格助词 / 助词叠加栈 / 接续助词）直接命中
  const directRelations = (params.relationExplanations ?? []).filter(
    (rel) =>
      rel.representativeRange[1] > rel.representativeRange[0]
      && rangesOverlap(rel.representativeRange, focusRange)
      // 仅当焦点落在独立标记词本身而非整段源词干上时算代表命中
      && (rel.representativeRange[0] !== rel.sourceRange[0] || rel.representativeRange[1] !== rel.sourceRange[1]),
  );
  if (directRelations.length > 0) {
    directRelations.sort((a, b) => {
      const stackDiff = (b.particleStack.length >= 2 ? 1 : 0) - (a.particleStack.length >= 2 ? 1 : 0);
      if (stackDiff !== 0) return stackDiff;
      const lenA = a.representativeRange[1] - a.representativeRange[0];
      const lenB = b.representativeRange[1] - b.representativeRange[0];
      return lenB - lenA;
    });
    const winner = directRelations[0];
    if (winner.relatedOccurrenceGlobalKey && params.constructionByKey?.has(winner.relatedOccurrenceGlobalKey)) {
      const govOcc = resolveEffectiveConstructionOccurrence(
        params.constructionByKey.get(winner.relatedOccurrenceGlobalKey)!,
        params.constructionByKey,
      );
      const full = buildConstructionFullPresentation(govOcc, "skeleton", params.constructionByKey);
      if (full) {
        const hints = collectBriefHints(params, focusRange, full.globalKey);
        return {
          mode: "full",
          full,
          briefHints: hints.slice(0, maxBrief),
          allBriefHints: hints,
          overflowCount: Math.max(0, hints.length - maxBrief),
          pinned: false,
        };
      }
    }
    const full = buildRelationPresentationView(winner);
    if (full) {
      const hints = collectBriefHints(params, focusRange, full.globalKey);
      return {
        mode: "full",
        full,
        briefHints: hints.slice(0, maxBrief),
        allBriefHints: hints,
        overflowCount: Math.max(0, hints.length - maxBrief),
        pinned: false,
      };
    }
  }

  // 3. 第二梯队（连续活用）：命中连续活用整行分组
  const directGroups = (params.morphologyGroups ?? []).filter((mg) => rangesOverlap(mg.charRange, focusRange));
  if (directGroups.length > 0) {
    directGroups.sort((a, b) => (b.enclosesOperatorIds.length - a.enclosesOperatorIds.length)
      || ((b.charRange[1] - b.charRange[0]) - (a.charRange[1] - a.charRange[0])));
    const winner = directGroups[0];
    const full = buildMorphologyGroupPresentationView(winner);
    if (full) {
      const hints = collectBriefHints(params, focusRange, full.globalKey);
      return {
        mode: "full",
        full,
        briefHints: hints.slice(0, maxBrief),
        allBriefHints: hints,
        overflowCount: Math.max(0, hints.length - maxBrief),
        pinned: false,
      };
    }
  }

  // 4. 第三梯队（组成范围）：生成紧凑单行「简要提示态」
  const briefHints = collectBriefHints(params, focusRange, null);
  if (briefHints.length > 0) {
    return {
      mode: "brief",
      full: null,
      briefHints: briefHints.slice(0, maxBrief),
      allBriefHints: briefHints,
      overflowCount: Math.max(0, briefHints.length - maxBrief),
      pinned: false,
    };
  }

  return { mode: "empty", full: null, briefHints: [], allBriefHints: [], overflowCount: 0, pinned: false };
}

function collectBriefHints(
  params: {
    constructions?: GlobalConstructionOccurrence[];
    constructionByKey?: Map<string, GlobalConstructionOccurrence>;
    relationExplanations?: GlobalRelationExplanation[];
    morphologyGroups?: GlobalMorphologyGroup[];
  },
  focusRange: CharRange,
  excludeKey: string | null,
): GrammarBriefHint[] {
  const hints: GrammarBriefHint[] = [];
  const seen = new Set<string>(excludeKey ? [excludeKey] : []);

  // A. 参与构式（引数或相关联范围）
  const constFocus = resolveConstructionFocus(params.constructions, params.constructionByKey, focusRange);
  for (const argView of constFocus.argumentEntries) {
    if (seen.has(argView.globalKey)) continue;
    seen.add(argView.globalKey);
    hints.push({
      globalKey: argView.globalKey,
      kind: "construction",
      roleLabel: "参与构式",
      headline: argView.canonicalForm,
      targetSummary: argView.functionTitle,
      highlightRanges: [...argView.skeletonRanges, ...argView.argumentRanges],
      anchorRange: argView.anchorRange,
      priorityRank: 30,
    });
  }

  // B. 连续活用提示（若当前主解释不是该连续活用但同词重叠）
  for (const mg of params.morphologyGroups ?? []) {
    if (seen.has(mg.globalKey) || !rangesOverlap(mg.charRange, focusRange)) continue;
    seen.add(mg.globalKey);
    hints.push({
      globalKey: mg.globalKey,
      kind: "morphology_group",
      roleLabel: "连续活用",
      headline: `${mg.rowLabel}（${mg.surface}）`,
      targetSummary: "",
      highlightRanges: [mg.charRange],
      anchorRange: mg.charRange,
      priorityRank: 25,
    });
  }

  // C. 句法关系组成（前项源成分优先于被修饰目标；排除已被主构式/呼应框架替代或同源关联的关系）
  const isRelationSuperseded = (rel: GlobalRelationExplanation): boolean => {
    if (rel.relatedOccurrenceGlobalKey) {
      const rawOcc = params.constructionByKey?.get(rel.relatedOccurrenceGlobalKey);
      const effKey = rawOcc
        ? resolveEffectiveConstructionOccurrence(rawOcc, params.constructionByKey).globalKey
        : rel.relatedOccurrenceGlobalKey;
      if (seen.has(effKey)) return true;
    }
    for (const occ of params.constructions ?? []) {
      if (occ.supersededByGlobalKey) continue;
      if (occ.category !== "idiomatic_collocation" && rel.targetRange[1] > rel.targetRange[0]) {
        const insideSameSkel = occ.skeletonRanges.some((r, idx) => {
          const end = idx === occ.skeletonRanges.length - 1 && occ.tailRange
            ? Math.max(r[1], occ.tailRange[1])
            : r[1];
          return rel.sourceRange[0] >= r[0]
            && rel.sourceRange[1] <= end
            && rel.targetRange[0] >= r[0]
            && rel.targetRange[1] <= end;
        });
        if (insideSameSkel) return true;
      }
      if (
        occ.category === "correlative_frame"
        && occ.skeletonRanges.length >= 2
        && rel.targetKind !== "case_relation"
      ) {
        const headSpan = occ.skeletonRanges[0];
        const tailRaw = occ.skeletonRanges[occ.skeletonRanges.length - 1];
        const tailSpan: CharRange = occ.tailRange
          ? [tailRaw[0], Math.max(tailRaw[1], occ.tailRange[1])]
          : tailRaw;
        if (rangesOverlap(rel.sourceRange, headSpan)) {
          if (rel.targetRange[1] > rel.targetRange[0] && rangesOverlap(rel.targetRange, tailSpan)) {
            return true;
          }
          if (
            rel.entryId === "relation.mod.adverbial_direct"
            || rel.entryId === "relation.mod.determiner"
            || rel.shortLabel === "副修"
          ) {
            return true;
          }
        }
      }
    }
    return false;
  };

  for (const rel of params.relationExplanations ?? []) {
    if (seen.has(rel.globalKey) || isRelationSuperseded(rel)) continue;
    const hitSource = rangesOverlap(rel.sourceRange, focusRange);
    const hitRep = rangesOverlap(rel.representativeRange, focusRange);
    if (!hitSource && !hitRep) continue;
    seen.add(rel.globalKey);
    const markerPart = rel.representativeSurface && rel.representativeSurface !== rel.sourceSurface
      ? `(${rel.representativeSurface})`
      : "";
    const rolePrefix = rel.targetKind === "case_relation"
      ? `作「${rel.shortLabel}${markerPart}」`
      : `构成「${rel.shortLabel}${markerPart}」`;
    hints.push({
      globalKey: rel.globalKey,
      kind: "relation",
      roleLabel: rolePrefix,
      headline: rel.targetSurface ? `→ ${rel.targetSurface}` : rel.refinedRoleTitle,
      targetSummary: rel.targetSurface ? rel.refinedRoleTitle : "",
      highlightRanges: [rel.sourceRange, rel.representativeRange, rel.targetRange].filter((r) => r[1] > r[0]),
      anchorRange: rel.representativeRange[1] > rel.representativeRange[0] ? rel.representativeRange : rel.sourceRange,
      priorityRank: rel.particleStack.length >= 2 ? 22 : rel.targetKind === "case_relation" ? 20 : 16,
    });
  }

  hints.sort((a, b) => b.priorityRank - a.priorityRank || a.anchorRange[0] - b.anchorRange[0]);
  return hints;
}

/**
 * 收集关闭弧线与托盘时的「无行距扩张简化正文装饰」列表：
 * 仅标记高信息量复合对象（构式骨架、呼应框架、助词叠加栈、话语连接词、多步连续活用），
 * 排除普通单格助词以防止正文视觉过载。
 */
export function collectSimplifiedGrammarDecorations(params: {
  constructions?: GlobalConstructionOccurrence[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
}): SimplifiedGrammarDecoration[] {
  const out: SimplifiedGrammarDecoration[] = [];
  const coveredRanges: CharRange[] = [];

  const overlapsAny = (range: CharRange) =>
    coveredRanges.some((r) => rangesOverlap(r, range));

  // 1. 呼应框架与构式骨架（含话语接续）
  for (const occ of params.constructions ?? []) {
    if (occ.supersededByGlobalKey) continue;
    const entry = getConstructionEntry(occ.entryId);
    const cat: SimplifiedGrammarDecoration["category"] =
      occ.category === "correlative_frame"
        ? "correlative"
        : occ.category === "discourse_connective"
          ? "discourse"
          : "construction";
    const ranges = occ.skeletonRanges.filter((r) => r[1] > r[0]);
    if (!ranges.length) continue;
    out.push({
      key: `sdec:${occ.globalKey}`,
      grammarKey: occ.globalKey,
      kind: "construction",
      category: cat,
      ranges,
      anchorRange: ranges[0],
      label: occ.refinedRole || entry?.function_title || "构式",
      tooltip: `${entry?.canonical_form ?? occ.actualSurface} · ${entry?.function_title ?? "构式"}`,
    });
    for (const r of ranges) coveredRanges.push(r);
  }

  // 2. 助词叠加栈（2 层及以上功能助词）
  for (const rel of params.relationExplanations ?? []) {
    if (rel.particleStack.length < 2) continue;
    if (rel.representativeRange[1] <= rel.representativeRange[0]) continue;
    if (overlapsAny(rel.representativeRange)) continue;
    out.push({
      key: `sdec:${rel.globalKey}`,
      grammarKey: rel.globalKey,
      kind: "relation",
      category: "stack",
      ranges: [rel.representativeRange],
      anchorRange: rel.representativeRange,
      label: rel.shortLabel,
      tooltip: `${rel.representativeSurface} · ${rel.refinedRoleTitle}`,
    });
    coveredRanges.push(rel.representativeRange);
  }

  // 3. 多步连续活用组合（覆盖 2 个及以上 L4 算子）
  for (const mg of params.morphologyGroups ?? []) {
    if (mg.enclosesOperatorIds.length < 2) continue;
    if (mg.charRange[1] <= mg.charRange[0]) continue;
    if (overlapsAny(mg.charRange)) continue;
    out.push({
      key: `sdec:${mg.globalKey}`,
      grammarKey: mg.globalKey,
      kind: "morphology_group",
      category: "morphology_group",
      ranges: [mg.charRange],
      anchorRange: mg.charRange,
      label: mg.rowLabel,
      tooltip: `${mg.surface} · ${mg.rowLabel}`,
    });
    coveredRanges.push(mg.charRange);
  }

  return out;
}
