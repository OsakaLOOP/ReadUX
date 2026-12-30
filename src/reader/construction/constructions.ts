import type {
  AnalysisStatus,
  BoundSlot,
  ClauseRelationKind,
  ClauseRelationRef,
  ConstructionCategory,
  ConstructionHitRole,
  ConstructionInflectionProfile,
  ConstructionOccurrence,
  ExtractionPass,
  SenseCandidateScore,
  SenseResolutionKind,
  TailInflectionSummary,
} from "../../types/nlp.ts";
import {
  getCategoryUserLabel,
  getConstructionEntry,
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
  inflection: ConstructionInflectionProfile | null;
  matchedConnectionId: string | null;
  resolvedSenseId: string | null;
  candidateSenseIds: string[];
  resolutionKind?: SenseResolutionKind;
  confidence?: number | null;
  senseScores?: SenseCandidateScore[];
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

export function parallelPresentation(entry: ConstructionStaticEntry, resolved: string | null) {
  const parallelSenses = entry.sense_display_mode === "parallel"
    ? entry.senses.filter(s => s.id !== "literal_split")
      .map(s => ({ id: s.id, title: s.title, summary: s.generic }))
    : [];
  const index = parallelSenses.findIndex(s => s.id === resolved);
  if (index > 0) parallelSenses.unshift(...parallelSenses.splice(index, 1));
  return { parallelSenses, highlightedSenseId: index >= 0 ? resolved : null };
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

export interface GrammarInflectionDisplay {
  posLabel: string;
  formKey: string;
  formLabel: string;
  baseForm: string;
  inflectedSurface: string;
  isInflected: boolean;
  formTitle: string;
  syntaxRole: string;
  contextualUsage: string;
  matchedConnectionId: string | null;
}

/** 正式阅读器「构式」分区与悬浮气泡的纯净渲染视图（不含任何内部术语与字段重复）。 */
export interface ConstructionPresentationView extends ReturnType<typeof parallelPresentation> {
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
  inflectionDetail: GrammarInflectionDisplay | null;
  contextualUsage: string;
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

export function shiftRange(range: CharRange, offset: number): CharRange {
  return [range[0] + offset, range[1] + offset];
}

export function rangesOverlap(a: CharRange, b: CharRange): boolean {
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
    if (occ.superseded_by_occurrence_id === "split:literal" || occ.resolved_sense_id === "literal_split") {
      continue;
    }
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
      inflection: occ.inflection ?? null,
      matchedConnectionId: occ.matched_connection_id ?? null,
      resolvedSenseId: occ.resolved_sense_id ?? null,
      candidateSenseIds: [...(occ.candidate_sense_ids ?? [])],
      resolutionKind: occ.resolution_kind,
      confidence: occ.confidence ?? null,
      senseScores: [...(occ.sense_scores ?? [])],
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

export function interpolateTemplate(template: string, vars: Record<string, string>): string {
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (_, key: string) => vars[key] ?? "");
}

function normalizeCanonicalCompare(canonicalForm: string): string {
  return canonicalForm
    .split("／")[0]
    .replace(/[〜～（）()]/g, "")
    .trim();
}

export function resolveInflectionDispatch(
  entry: ConstructionStaticEntry,
  inflection: ConstructionInflectionProfile | null | undefined,
  explicitConnectionId: string | null,
): GrammarInflectionDisplay | null {
  if (!inflection) return null;
  const variant = entry.inflection_variants?.find((v) => v.id === inflection.form_key);
  return {
    posLabel: inflection.pos_label,
    formKey: inflection.form_key,
    formLabel: inflection.form_label,
    baseForm: inflection.base_form,
    inflectedSurface: inflection.inflected_surface,
    isInflected: inflection.is_inflected,
    formTitle: variant?.form_title || inflection.form_label,
    syntaxRole: variant?.syntax_role || "",
    contextualUsage: variant?.contextual_usage || "",
    matchedConnectionId: explicitConnectionId || variant?.connection_id || null,
  };
}

export function formatInflectionMorphologyLine(
  detail: GrammarInflectionDisplay,
  variantIds: string[] = [],
): string {
  const tags: string[] = [];
  for (const vid of variantIds) {
    const lbl = getVariantLabel(vid);
    if (lbl && !tags.includes(lbl)) tags.push(lbl);
  }
  const head = [detail.posLabel, detail.formLabel].filter(Boolean).join(" · ");
  if (head) tags.push(head);
  const cleanBase = detail.baseForm.replace(/^[〜～]/, "").trim();
  const cleanActual = detail.inflectedSurface.replace(/\s+/g, "");
  if (
    detail.isInflected
    && cleanBase
    && cleanActual
    && !cleanBase.includes("／")
    && !cleanActual.includes("…")
    && cleanBase !== cleanActual
  ) {
    tags.push(`${cleanBase} → ${cleanActual}`);
  }
  return tags.join(" · ");
}

function buildMorphologyLine(
  occ: GlobalConstructionOccurrence,
  entry: ConstructionStaticEntry,
  inflectionDetail: GrammarInflectionDisplay | null,
): string {
  if (inflectionDetail) {
    return formatInflectionMorphologyLine(inflectionDetail, occ.variantIds);
  }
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
  const filteredCandidateIds = occ.candidateSenseIds.filter((cid) => cid !== "literal_split");
  const isAmbiguous = occ.status === "candidate" && filteredCandidateIds.length > 0;

  if (entry.senses.length > 0 && occ.resolvedSenseId) {
    const resolved = entry.senses.find((s) => s.id === occ.resolvedSenseId);
    if (resolved) {
      summaryText = interpolateTemplate(resolved.contextual_template, vars).trim()
        || resolved.generic;
    }
    if (isAmbiguous) {
      for (const cid of filteredCandidateIds) {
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
  const inflectionDetail = resolveInflectionDispatch(entry, occ.inflection, occ.matchedConnectionId);
  const morphologyLine = buildMorphologyLine(occ, entry, inflectionDetail);
  const resolvedConnectionId = inflectionDetail?.matchedConnectionId ?? occ.matchedConnectionId;

  const connections: ConstructionConnectionItem[] = entry.connections.map((c) => ({
    id: c.id,
    text: c.text,
    matched: resolvedConnectionId ? c.id === resolvedConnectionId : false,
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
    inflectionDetail,
    contextualUsage: inflectionDetail?.contextualUsage ?? "",
    compositionTokens: buildCompositionTokens(occ, entry),
    ...parallelPresentation(entry, occ.resolvedSenseId),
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

