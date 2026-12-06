import type {
  AnalysisStatus,
  BoundSlot,
  ClauseRelationKind,
  ClauseRelationRef,
  ConstructionCategory,
  ConstructionHitRole,
  ConstructionOccurrence,
  ExtractionPass,
  MorphologyGroupExplanation,
  ParticleStackLayer,
  RelationExplanation,
  RelationTargetKind,
  TailInflectionSummary,
} from "../../types/nlp.ts";
import {
  getCategoryUserLabel,
  getConstructionEntry,
  getMorphologyGroupKindLabel,
  getVariantLabel,
  type ConstructionExampleEntry,
  type ConstructionStaticEntry,
} from "./config.ts";

export type CharRange = [number, number];

export interface GlobalBoundSlot extends BoundSlot {
  globalRange: CharRange;
}

export interface GlobalTailInflection extends TailInflectionSummary {
  globalRange: CharRange;
}

export interface GlobalClauseFoldingHint {
  outerClauseGlobalKey: string | null;
  innerClauseGlobalKey: string | null;
  globalFoldedRange: CharRange;
  label: string;
}

/** 投影到全文全局坐标的构式实例。 */
export interface GlobalConstructionOccurrence {
  globalKey: string;
  unitId: string;
  id: string;
  ruleId: string;
  entryId: string;
  pass: ExtractionPass;
  category: ConstructionCategory;
  status: AnalysisStatus;
  actualSurface: string;
  skeletonRanges: CharRange[];
  fullSpanRange: CharRange;
  tailRange: CharRange | null;
  slots: GlobalBoundSlot[];
  variantIds: string[];
  tailInflection: GlobalTailInflection | null;
  matchedConnectionId: string | null;
  resolvedSenseId: string | null;
  candidateSenseIds: string[];
  relatedGlobalKeys: string[];
  supersedesGlobalKeys: string[];
  supersededByGlobalKey: string | null;
  shadowedL4OperatorIds: string[];
  clauseFoldingHint: GlobalClauseFoldingHint | null;
  refinedRole: string | null;
  clauseRelationKind: ClauseRelationKind | null;
}

/** 投影到全文全局坐标的统一复句逻辑关系。 */
export interface GlobalClauseRelationRef {
  globalKey: string;
  unitId: string;
  id: string;
  source: string;
  kind: ClauseRelationKind;
  roleLabel: string;
  status: AnalysisStatus;
  candidateKinds: ClauseRelationKind[];
  subClauseGlobalKey: string | null;
  hostClauseGlobalKey: string | null;
  markerSurface: string;
  markerRange: CharRange;
  subRange: CharRange | null;
  hostRange: CharRange | null;
  occurrenceGlobalKey: string | null;
}

export interface ConstructionCompositionToken {
  kind: "slot" | "separator";
  text: string;
  slotName?: string;
  role?: "skeleton" | "argument";
  range?: CharRange | null;
}

export interface ConstructionConnectionItem {
  id: string;
  text: string;
  matched: boolean;
}

export interface ConstructionCandidateSense {
  id: string;
  title: string;
  summary: string;
}

export interface ConstructionRelatedLink {
  globalKey: string;
  relationLabel: string;
  canonicalForm: string;
  functionTitle: string;
  anchorRange: CharRange;
}

/** 正式阅读器「构式」分区与悬浮气泡的纯净渲染视图（不含任何内部术语与字段重复）。 */
export interface ConstructionPresentationView {
  globalKey: string;
  ruleId: string;
  entryId: string;
  hitRole: ConstructionHitRole;
  functionTitle: string;
  canonicalForm: string;
  categoryLabel: string;
  registerLabel: string;
  metaLine: string;
  morphologyLine: string;
  compositionTokens: ConstructionCompositionToken[];
  summaryText: string;
  isAmbiguous: boolean;
  candidateSenses: ConstructionCandidateSense[];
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

export interface ConstructionFocusResolution {
  /** 情形 A：直接命中构式本体或构式尾活用时返回主构式视图（若被外层呼应框架覆盖则自动升级展示完整框架）。 */
  primary: ConstructionPresentationView | null;
  primaryHitRole: ConstructionHitRole | null;
  /** 情形 B：命中构式引数区间时返回紧凑入口列表（置于语法面板底部槽位）。 */
  argumentEntries: ConstructionPresentationView[];
  /** 当前激活构式的原始投影对象（供正文范围高亮使用）。 */
  activeOccurrence: GlobalConstructionOccurrence | null;
}

function shiftRange(range: CharRange, offset: number): CharRange {
  return [range[0] + offset, range[1] + offset];
}

function rangesOverlap(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

function spanLength(ranges: CharRange[]): number {
  return ranges.reduce((sum, r) => sum + Math.max(0, r[1] - r[0]), 0);
}

/** 将单个分析单元内的 L9 构式实例投影至全文全局坐标，并按 anchor 归属裁剪重叠上下文。 */
export function projectUnitConstructions(
  unitId: string,
  anchorRange: CharRange,
  contextOffset: number,
  occurrences: ConstructionOccurrence[] | undefined,
): {
  active: GlobalConstructionOccurrence[];
  all: GlobalConstructionOccurrence[];
} {
  if (!occurrences?.length) return { active: [], all: [] };
  const gKey = (localId: string) => `${unitId}:${localId}`;
  const active: GlobalConstructionOccurrence[] = [];
  const all: GlobalConstructionOccurrence[] = [];

  for (const occ of occurrences) {
    const skeletonRanges = occ.skeleton_ranges.map((r) => shiftRange(r, contextOffset));
    const fullSpanRange = shiftRange(occ.full_span_range, contextOffset);
    const tailRange = occ.tail_inflection
      ? shiftRange(occ.tail_inflection.char_range, contextOffset)
      : null;

    const globalOcc: GlobalConstructionOccurrence = {
      globalKey: gKey(occ.id),
      unitId,
      id: occ.id,
      ruleId: occ.rule_id,
      entryId: occ.entry_id,
      pass: occ.pass,
      category: occ.category,
      status: occ.status,
      actualSurface: occ.actual_surface,
      skeletonRanges,
      fullSpanRange,
      tailRange,
      slots: occ.slots.map((s) => ({
        ...s,
        globalRange: shiftRange(s.char_range, contextOffset),
      })),
      variantIds: [...(occ.variant_ids ?? [])],
      tailInflection: occ.tail_inflection
        ? {
            ...occ.tail_inflection,
            globalRange: shiftRange(occ.tail_inflection.char_range, contextOffset),
          }
        : null,
      matchedConnectionId: occ.matched_connection_id ?? null,
      resolvedSenseId: occ.resolved_sense_id ?? null,
      candidateSenseIds: [...(occ.candidate_sense_ids ?? [])],
      relatedGlobalKeys: (occ.related_occurrence_ids ?? []).map(gKey),
      supersedesGlobalKeys: (occ.supersedes_occurrence_ids ?? []).map(gKey),
      supersededByGlobalKey: occ.superseded_by_occurrence_id
        ? gKey(occ.superseded_by_occurrence_id)
        : null,
      shadowedL4OperatorIds: [...(occ.shadowed_l4_operator_ids ?? [])],
      clauseFoldingHint: occ.clause_folding_hint
        ? {
            outerClauseGlobalKey: occ.clause_folding_hint.outer_clause_id
              ? gKey(occ.clause_folding_hint.outer_clause_id)
              : null,
            innerClauseGlobalKey: occ.clause_folding_hint.inner_clause_id
              ? gKey(occ.clause_folding_hint.inner_clause_id)
              : null,
            globalFoldedRange: shiftRange(occ.clause_folding_hint.folded_range, contextOffset),
            label: occ.clause_folding_hint.label,
          }
        : null,
      refinedRole: occ.refined_role ?? null,
      clauseRelationKind: occ.clause_relation_kind ?? null,
    };

    all.push(globalOcc);
    // 归属判定：骨架首段起点落入当前单元 anchor 区间内即纳入全局主表
    const anchorStart = skeletonRanges[0]?.[0] ?? fullSpanRange[0];
    if (anchorStart >= anchorRange[0] && anchorStart < anchorRange[1]) {
      active.push(globalOcc);
    }
  }

  return { active, all };
}

/** 将单个分析单元内的统一复句关系投影至全文全局坐标，并按 anchor 归属裁剪重叠上下文。 */
export function projectUnitClauseRelations(
  unitId: string,
  anchorRange: CharRange,
  contextOffset: number,
  relations: ClauseRelationRef[] | undefined,
): GlobalClauseRelationRef[] {
  if (!relations?.length) return [];
  const gKey = (localId: string) => `${unitId}:${localId}`;
  const out: GlobalClauseRelationRef[] = [];
  for (const rel of relations) {
    const markerRange = shiftRange(rel.marker_range, contextOffset);
    if (markerRange[0] < anchorRange[0] || markerRange[0] >= anchorRange[1]) {
      continue;
    }
    out.push({
      globalKey: gKey(rel.id),
      unitId,
      id: rel.id,
      source: rel.source,
      kind: rel.kind,
      roleLabel: rel.role_label,
      status: rel.status,
      candidateKinds: [...(rel.candidate_kinds ?? [])],
      subClauseGlobalKey: rel.sub_clause_id ? gKey(rel.sub_clause_id) : null,
      hostClauseGlobalKey: rel.host_clause_id ? gKey(rel.host_clause_id) : null,
      markerSurface: rel.marker_surface,
      markerRange,
      subRange: rel.sub_range ? shiftRange(rel.sub_range, contextOffset) : null,
      hostRange: rel.host_range ? shiftRange(rel.host_range, contextOffset) : null,
      occurrenceGlobalKey: rel.occurrence_id ? gKey(rel.occurrence_id) : null,
    });
  }
  return out;
}

function interpolateTemplate(template: string, vars: Record<string, string>): string {
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (_, key: string) => vars[key] ?? "");
}

function normalizeCanonicalCompare(canonicalForm: string): string {
  return canonicalForm
    .split("／")[0]
    .replace(/[〜～（）()]/g, "")
    .trim();
}

function buildMorphologyLine(
  occ: GlobalConstructionOccurrence,
  entry: ConstructionStaticEntry,
): string {
  const variantNames = occ.variantIds
    .map(getVariantLabel)
    .filter((v): v is string => Boolean(v));
  const tailLabel = occ.tailInflection?.summary_label?.trim() ?? "";

  const tags: string[] = [];
  for (const v of variantNames) {
    if (!tags.includes(v)) tags.push(v);
  }
  if (tailLabel && !tags.includes(tailLabel)) {
    tags.push(tailLabel);
  }

  const baseCanonical = normalizeCanonicalCompare(entry.canonical_form);
  const actualClean = occ.actualSurface.replace(/\s+/g, "");
  const isFormChanged =
    Boolean(occ.tailInflection)
    || variantNames.length > 0
    || (occ.skeletonRanges.length === 1 && baseCanonical.length > 0 && actualClean !== baseCanonical);

  if (!isFormChanged && tags.length === 0) {
    return "";
  }

  if (occ.skeletonRanges.length > 1) {
    return tags.join(" · ");
  }

  if (tags.length > 0) {
    return `${occ.actualSurface} · ${tags.join(" · ")}`;
  }
  return occ.actualSurface;
}

function buildCompositionTokens(
  occ: GlobalConstructionOccurrence,
  entry: ConstructionStaticEntry,
): ConstructionCompositionToken[] {
  const slotByName = new Map<string, GlobalBoundSlot>();
  for (const s of occ.slots) {
    slotByName.set(s.name, s);
  }

  const tokens: ConstructionCompositionToken[] = [];
  const pattern = entry.composition_pattern || "{skeleton}";
  const re = /\{([a-zA-Z0-9_]+)\}/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = re.exec(pattern)) !== null) {
    const literal = pattern.slice(lastIndex, match.index).trim();
    if (literal) {
      tokens.push({ kind: "separator", text: literal });
    }
    const name = match[1];
    if (name === "skeleton") {
      const skelRange: CharRange = occ.tailRange
        ? [occ.skeletonRanges[0][0], occ.tailRange[1]]
        : (occ.skeletonRanges[0] ?? occ.fullSpanRange);
      tokens.push({
        kind: "slot",
        slotName: "skeleton",
        role: "skeleton",
        text: occ.actualSurface,
        range: skelRange,
      });
    } else {
      const bound = slotByName.get(name);
      if (bound && bound.surface.trim()) {
        tokens.push({
          kind: "slot",
          slotName: name,
          role: bound.role === "argument" ? "argument" : "skeleton",
          text: bound.surface.trim(),
          range: bound.globalRange,
        });
      }
    }
    lastIndex = match.index + match[0].length;
  }

  const tailLiteral = pattern.slice(lastIndex).trim();
  if (tailLiteral) {
    tokens.push({ kind: "separator", text: tailLiteral });
  }

  // 清理首尾悬空分隔符（如可选槽位未绑定时）
  while (tokens.length && tokens[0].kind === "separator") tokens.shift();
  while (tokens.length && tokens[tokens.length - 1].kind === "separator") tokens.pop();
  const collapsed: ConstructionCompositionToken[] = [];
  for (const tok of tokens) {
    if (
      tok.kind === "separator"
      && collapsed.length > 0
      && collapsed[collapsed.length - 1].kind === "separator"
    ) {
      continue;
    }
    collapsed.push(tok);
  }
  return collapsed;
}

/** 合成面向正式阅读器的纯净构式视图（按 entry_id 关联编译词条包）。 */
export function buildConstructionPresentationView(
  occ: GlobalConstructionOccurrence,
  hitRole: ConstructionHitRole,
  byKey?: Map<string, GlobalConstructionOccurrence>,
): ConstructionPresentationView | null {
  const entry = getConstructionEntry(occ.entryId);
  if (!entry) return null;

  const vars: Record<string, string> = { skeleton: occ.actualSurface };
  for (const s of occ.slots) {
    vars[s.name] = s.surface;
  }

  // 多义判定静默落位：单义或已判定唯一分支直接输出释义正文；仅 Candidate 附候选备选
  let summaryText = interpolateTemplate(entry.summary.contextual_template, vars).trim()
    || entry.summary.generic;
  const candidateSenses: ConstructionCandidateSense[] = [];
  const isAmbiguous = occ.status === "candidate" && occ.candidateSenseIds.length > 0;

  if (entry.senses.length > 0 && occ.resolvedSenseId) {
    const resolved = entry.senses.find((s) => s.id === occ.resolvedSenseId);
    if (resolved) {
      summaryText = interpolateTemplate(resolved.contextual_template, vars).trim()
        || resolved.generic;
    }
    if (isAmbiguous) {
      for (const cid of occ.candidateSenseIds) {
        const cand = entry.senses.find((s) => s.id === cid);
        if (cand) {
          candidateSenses.push({
            id: cand.id,
            title: cand.title,
            summary: interpolateTemplate(cand.contextual_template, vars).trim() || cand.generic,
          });
        }
      }
    }
  }

  const categoryLabel = getCategoryUserLabel(occ.category, entry.category_label_override);
  const registerLabel = entry.register && entry.register !== "通用" ? entry.register : "";
  const metaLine = [categoryLabel, registerLabel].filter(Boolean).join(" · ");
  const morphologyLine = buildMorphologyLine(occ, entry);

  const connections: ConstructionConnectionItem[] = entry.connections.map((c) => ({
    id: c.id,
    text: c.text,
    matched: occ.matchedConnectionId ? c.id === occ.matchedConnectionId : false,
  }));

  // 关联构式（呼应框架或平级关联，排除已被当前构式覆盖的内部子构式）
  const relatedLinks: ConstructionRelatedLink[] = [];
  if (byKey) {
    const seenRelated = new Set<string>([occ.globalKey, ...occ.supersedesGlobalKeys]);
    for (const rKey of occ.relatedGlobalKeys) {
      if (seenRelated.has(rKey)) continue;
      seenRelated.add(rKey);
      const rel = byKey.get(rKey);
      if (!rel || rel.supersededByGlobalKey) continue;
      const relEntry = getConstructionEntry(rel.entryId);
      if (!relEntry) continue;
      const relLabel = rel.category === "correlative_frame" ? "呼应框架" : "关联构式";
      relatedLinks.push({
        globalKey: rel.globalKey,
        relationLabel: relLabel,
        canonicalForm: relEntry.canonical_form,
        functionTitle: relEntry.function_title,
        anchorRange: rel.skeletonRanges[0] ?? rel.fullSpanRange,
      });
    }
  }

  const skeletonRanges: CharRange[] = occ.skeletonRanges.map((r, idx) => {
    if (idx === occ.skeletonRanges.length - 1 && occ.tailRange) {
      return [r[0], Math.max(r[1], occ.tailRange[1])];
    }
    return r;
  });

  const argumentRanges: CharRange[] = occ.slots
    .filter((s) => s.role === "argument")
    .map((s) => s.globalRange);

  return {
    globalKey: occ.globalKey,
    ruleId: occ.ruleId,
    entryId: occ.entryId,
    hitRole,
    functionTitle: entry.function_title,
    canonicalForm: entry.canonical_form,
    categoryLabel,
    registerLabel,
    metaLine,
    morphologyLine,
    compositionTokens: buildCompositionTokens(occ, entry),
    summaryText,
    isAmbiguous,
    candidateSenses,
    connections,
    usageNotes: entry.usage_notes,
    contrastNotes: entry.contrast_notes,
    examples: entry.examples,
    relatedLinks,
    skeletonRanges,
    argumentRanges,
    anchorRange: skeletonRanges[0] ?? occ.fullSpanRange,
    fullSpanRange: occ.fullSpanRange,
  };
}

/**
 * 解析当前焦点字符区间命中的 L9 构式（区分情形 A 本体/尾活用命中 与 情形 B 引数命中）：
 * - 若命中的单端构式已被外层呼应框架覆盖（supersededByGlobalKey），自动升级呈现完整呼应框架。
 */
export function resolveConstructionFocus(
  constructions: GlobalConstructionOccurrence[] | undefined,
  byKey: Map<string, GlobalConstructionOccurrence> | undefined,
  focusRange: CharRange | null | undefined,
): ConstructionFocusResolution {
  if (!constructions?.length || !focusRange) {
    return { primary: null, primaryHitRole: null, argumentEntries: [], activeOccurrence: null };
  }

  const resolveEffective = (occ: GlobalConstructionOccurrence): GlobalConstructionOccurrence => {
    let cur = occ;
    const visited = new Set<string>([cur.globalKey]);
    while (cur.supersededByGlobalKey && byKey?.has(cur.supersededByGlobalKey)) {
      const next = byKey.get(cur.supersededByGlobalKey)!;
      if (visited.has(next.globalKey)) break;
      visited.add(next.globalKey);
      cur = next;
    }
    return cur;
  };

  interface HitCandidate {
    occ: GlobalConstructionOccurrence;
    role: ConstructionHitRole;
    priorityRank: number;
    spanLen: number;
  }

  const directHits: HitCandidate[] = [];
  const argHits: HitCandidate[] = [];
  const seenDirect = new Set<string>();
  const seenArg = new Set<string>();

  for (const raw of constructions) {
    if (!rangesOverlap(raw.fullSpanRange, focusRange)) continue;
    const hitSkeleton = raw.skeletonRanges.some((r) => rangesOverlap(r, focusRange));
    const hitTail = raw.tailRange ? rangesOverlap(raw.tailRange, focusRange) : false;

    if (hitSkeleton || hitTail) {
      const eff = resolveEffective(raw);
      if (seenDirect.has(eff.globalKey)) continue;
      seenDirect.add(eff.globalKey);
      const role: ConstructionHitRole = hitSkeleton ? "skeleton" : "tail_inflection";
      const priorityRank = eff.category === "correlative_frame" ? 3 : hitSkeleton ? 2 : 1;
      directHits.push({
        occ: eff,
        role,
        priorityRank,
        spanLen: spanLength(eff.skeletonRanges),
      });
      continue;
    }

    const hitArg = raw.slots.some(
      (s) => s.role === "argument" && rangesOverlap(s.globalRange, focusRange),
    );
    if (hitArg) {
      const eff = resolveEffective(raw);
      if (seenArg.has(eff.globalKey)) continue;
      seenArg.add(eff.globalKey);
      argHits.push({
        occ: eff,
        role: "argument",
        priorityRank: eff.category === "correlative_frame" ? 2 : 1,
        spanLen: eff.fullSpanRange[1] - eff.fullSpanRange[0],
      });
    }
  }

  if (directHits.length > 0) {
    directHits.sort((a, b) =>
      b.priorityRank - a.priorityRank || b.spanLen - a.spanLen,
    );
    const winner = directHits[0];
    const view = buildConstructionPresentationView(winner.occ, winner.role, byKey);
    return {
      primary: view,
      primaryHitRole: view ? winner.role : null,
      argumentEntries: [],
      activeOccurrence: view ? winner.occ : null,
    };
  }

  if (argHits.length > 0) {
    // 情形 B：按覆盖范围由近及远（更紧凑的所属构式在前）排列
    argHits.sort((a, b) => a.spanLen - b.spanLen || b.priorityRank - a.priorityRank);
    const views = argHits
      .map((h) => buildConstructionPresentationView(h.occ, "argument", byKey))
      .filter((v): v is ConstructionPresentationView => Boolean(v));
    return {
      primary: null,
      primaryHitRole: null,
      argumentEntries: views,
      activeOccurrence: null,
    };
  }

  return { primary: null, primaryHitRole: null, argumentEntries: [], activeOccurrence: null };
}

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
  compositionTokens: ConstructionCompositionToken[];
  particleStack: GlobalParticleStackLayer[];
  summaryText: string;
  isAmbiguous: boolean;
  candidateSenses: ConstructionCandidateSense[];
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
    };
    all.push(item);
    if (charRange[0] >= anchorRange[0] && charRange[0] < anchorRange[1]) {
      active.push(item);
    }
  }
  return { active, all };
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
  let summaryText = interpolateTemplate(entry.summary.contextual_template, vars).trim()
    || entry.summary.generic;
  const candidateSenses: ConstructionCandidateSense[] = [];
  const isAmbiguous = status === "candidate" && candidateSenseIds.length > 0;

  if (entry.senses.length > 0 && resolvedSenseId) {
    const resolved = entry.senses.find((s) => s.id === resolvedSenseId);
    if (resolved) {
      summaryText = interpolateTemplate(resolved.contextual_template, vars).trim() || resolved.generic;
    }
    if (isAmbiguous) {
      for (const cid of candidateSenseIds) {
        const cand = entry.senses.find((s) => s.id === cid);
        if (cand) {
          candidateSenses.push({
            id: cand.id,
            title: cand.title,
            summary: interpolateTemplate(cand.contextual_template, vars).trim() || cand.generic,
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
    compositionTokens: base.compositionTokens,
    particleStack: [],
    summaryText: base.summaryText,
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
  if (
    rel.representativeSurface
    && (rel.representativeRange[0] !== rel.sourceRange[0] || rel.representativeRange[1] !== rel.sourceRange[1])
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
    compositionTokens: tokens,
    particleStack: rel.particleStack,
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

  return {
    globalKey: group.globalKey,
    kind: "morphology_group",
    entryId: group.entryId,
    functionTitle: entry.function_title,
    canonicalForm: entry.canonical_form,
    categoryLabel,
    registerLabel,
    metaLine,
    morphologyLine: group.surface !== entry.canonical_form ? group.surface : "",
    compositionTokens: tokens,
    particleStack: [],
    summaryText,
    isAmbiguous,
    candidateSenses,
    connections: entry.connections.map((c, idx) => ({ id: c.id, text: c.text, matched: idx === 0 })),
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
        const govOcc = params.constructionByKey.get(rel.relatedOccurrenceGlobalKey)!;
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

  // C. 句法关系组成（前项源成分优先于被修饰目标）
  for (const rel of params.relationExplanations ?? []) {
    if (seen.has(rel.globalKey)) continue;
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
