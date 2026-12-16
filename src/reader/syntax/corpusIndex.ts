import type { AnalysisUnit, UnitUpdate } from "../session.ts";
import {
  projectUnitClauseRelations,
  projectUnitConstructions,
  projectUnitMorphologyGroups,
  projectUnitRelationExplanations,
  projectUnitSuppressedRelations,
  type GlobalClauseRelationRef,
  type GlobalConstructionOccurrence,
  type GlobalMorphologyGroup,
  type GlobalRelationExplanation,
  type GlobalSuppressedRelation,
} from "../construction/model.ts";
import type {
  NormalizedBunsetsu,
  PhraseArtifact,
  TokenIdentity,
  UnifiedDocument,
} from "../../types/nlp.ts";
import {
  ADJUSTMENT_LABELS,
  CASE_MARKER_KIND_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  DIAGNOSTIC_LABELS,
  FIXED_GROUP_LABELS,
  QUOTE_SCOPE_META,
  WORD_FORMATION_META,
  formatPosChinese,
  resolveDepLabelMeta,
} from "./taxonomy.ts";
import type {
  CharRange,
  GlobalBunsetsu,
  GlobalCaseRelation,
  GlobalClause,
  GlobalCoordination,
  GlobalFixedGroup,
  GlobalLogicalSentence,
  GlobalModification,
  GlobalPhrase,
  GlobalQuoteScope,
  GlobalTokenIdentity,
  GlobalWordFormation,
  L7CorpusIndex,
  L7UnitProjection,
  ParagraphL7Slice,
  PhenomenonCategory,
  PhenomenonItem,
  UnitSummary,
} from "./types.ts";

function sliceText(chars: string[], range: CharRange): string {
  const start = Math.max(0, Math.min(chars.length, range[0]));
  const end = Math.max(start, Math.min(chars.length, range[1]));
  return chars.slice(start, end).join("");
}

export function overlaps(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

function ownedByAnchor(range: CharRange, anchor: CharRange): boolean {
  if (range[1] <= range[0]) return range[0] >= anchor[0] && range[0] < anchor[1];
  const midpoint = Math.floor((range[0] + range[1]) / 2);
  return (range[0] >= anchor[0] && range[0] < anchor[1])
    || (midpoint >= anchor[0] && midpoint < anchor[1]);
}

function shiftRange(range: CharRange, offset: number): CharRange {
  return [range[0] + offset, range[1] + offset];
}

function rangeBounds(ranges: CharRange[]): CharRange {
  if (!ranges.length) return [0, 0];
  return [
    Math.min(...ranges.map((r) => r[0])),
    Math.max(...ranges.map((r) => r[1])),
  ];
}

function cFieldsForToken(doc: UnifiedDocument, sourceIndex: number): { cType: string; cForm: string } {
  const token = doc.source?.tokens?.find((item) => item.index === sourceIndex);
  if (!token) return { cType: "", cForm: "" };
  const cType = token.fields.find((field) => field.name === "cType")?.value ?? "";
  const cForm = token.fields.find((field) => field.name === "cForm")?.value ?? "";
  return { cType, cForm };
}

/**
 * 解析文节主辞的原型形式：
 * 仅对活用实词（动词、イ形容词且末位语素确为動詞/形容詞）还原原型，
 * 优先取活用链 dictionary_form 或语素 base 形式，保留假名表记且避免误改复合名词。
 */
function resolveHeadBaseSurface(
  b: NormalizedBunsetsu,
  doc: UnifiedDocument,
  headSurface: string,
): string {
  const isInflectableHead =
    b.head_identity.ud_pos === "VERB"
    || (b.head_identity.ud_pos === "ADJ" && b.head_identity.subkind !== "na_adjective");
  if (!isInflectableHead || !b.head_morpheme_indices.length) {
    return headSurface;
  }

  const lastHeadIdx = b.head_morpheme_indices[b.head_morpheme_indices.length - 1];
  const lastMorph = doc.morphemes[lastHeadIdx];
  if (!lastMorph) return headSurface;
  const lastPosMajor = lastMorph.pos?.[0] ?? "";
  if (lastPosMajor !== "動詞" && lastPosMajor !== "形容詞") {
    return headSurface;
  }

  const chain = b.head_chain_id
    ? doc.morphology?.chains?.find((c) => c.chain_id === b.head_chain_id)
    : undefined;
  const baseFromMorph =
    lastMorph.query_forms?.find((q) => q.kind === "base")?.form
    || lastMorph.lemma
    || lastMorph.surface;
  const baseTail =
    chain && chain.anchor_morpheme === lastHeadIdx
      ? chain.dictionary_form || chain.display_form || baseFromMorph
      : baseFromMorph;

  if (b.head_morpheme_indices.length === 1) {
    return baseTail;
  }
  const prefix = b.head_morpheme_indices
    .slice(0, -1)
    .map((idx) => doc.morphemes[idx]?.surface ?? "")
    .join("");
  return `${prefix}${baseTail}`;
}

const NOMINAL_MOD_DEPS = new Set(["acl", "nmod", "amod", "det", "nummod", "compound", "appos", "conj", "cc", "advmod"]);
const SKIP_SUBTREE_DEPS = new Set(["discourse", "dep", "punct", "dislocated"]);
export const NOMINAL_POS = new Set(["NOUN", "PROPN", "PRON", "NUM"]);
const UTTERANCE_BREAK_RE = /[。！？…\.]{2,}|[。！？]/;

export function isCommaSeparatedCoordinatingAdvcl(b: GlobalBunsetsu): boolean {
  if (!b.is_predicate || b.dep_label !== "advcl") return false;
  const trimmed = b.surface.trimEnd();
  if (!trimmed.endsWith("、") && !b.attachmentSurface.includes("、")) return false;
  if (b.attachments.connective_morpheme_indices.length === 0) return true;
  const attClean = b.attachmentSurface.replace(/[、。．，！？\s]+$/u, "");
  return /^[てで](?:たり)?$|^たり$/u.test(attClean);
}

/** 非活用链型的纯功能复合接续词表（此类保留为独立固定功能表达）。 */
const NON_CONJUGATION_COMPOUND_CONNECTIVES = new Set([
  "につれて",
  "に連れて",
  "にしたがい",
  "に従って",
  "にかかわらず",
  "に関わらず",
  "だけでなく",
  "うえに",
  "上に",
  "ものの",
  "わりに",
  "割に",
  "にせよ",
  "にしろ",
  "どころか",
  "ために",
  "ため",
]);

/**
 * 判断 fixed_group 是否属于 L4 活用链内部已经承载的语法串连（如「ている」「んです」「てみる」「たところで」「じゃない」）：
 * - 句末复合活用（compound_ending）均属语法活用；
 * - compound_connective 若成员含动词/助动词或完全落入 L4 活用链区间且非纯功能复合接续词，同样归为语法活用，不再用固定词组强调。
 */
export function isGrammarConjugationFixedGroup(
  fg: { group_kind: string; member_morpheme_indices: number[]; surface: string },
  tokenByMorphIdx: Map<number, TokenIdentity>,
  doc: UnifiedDocument,
): boolean {
  if (fg.group_kind === "compound_ending") {
    return true;
  }
  if (fg.group_kind !== "compound_connective") {
    return false;
  }
  if (NON_CONJUGATION_COMPOUND_CONNECTIVES.has(fg.surface)) {
    return false;
  }
  const hasVerbOrAuxMember = fg.member_morpheme_indices.some((idx) => {
    const ti = tokenByMorphIdx.get(idx);
    if (ti && (ti.identity.ud_pos === "VERB" || ti.identity.ud_pos === "AUX")) {
      return true;
    }
    const pos0 = doc.morphemes[idx]?.pos?.[0];
    return pos0 === "動詞" || pos0 === "助動詞";
  });
  if (hasVerbOrAuxMember) {
    return true;
  }
  const memberRanges = fg.member_morpheme_indices
    .map((idx) => doc.morphemes[idx]?.char_range)
    .filter((r): r is CharRange => Boolean(r));
  if (!memberRanges.length) return false;
  const fgSpan = rangeBounds(memberRanges);
  return Boolean(
    doc.morphology?.chains?.some(
      (chain) => chain.char_range[0] <= fgSpan[0] && fgSpan[1] <= chain.char_range[1],
    ),
  );
}

function isMorphPunctOrSym(
  mIdx: number,
  doc: UnifiedDocument,
  tokenByMorphIdx: Map<number, TokenIdentity>,
): boolean {
  const ti = tokenByMorphIdx.get(mIdx);
  if (ti) {
    return ti.identity.ud_pos === "PUNCT" || ti.identity.ud_pos === "SYM";
  }
  const pos0 = doc.morphemes[mIdx]?.pos?.[0];
  return pos0 === "補助記号" || pos0 === "記号" || pos0 === "空白";
}

function isMorphFinalParticle(
  mIdx: number,
  b: GlobalBunsetsu,
  doc: UnifiedDocument,
  tokenByMorphIdx: Map<number, TokenIdentity>,
): boolean {
  if (b.attachments.case_morpheme_indices.includes(mIdx)) {
    return false;
  }
  if (b.attachments.final_particle_indices.includes(mIdx)) {
    return true;
  }
  const ti = tokenByMorphIdx.get(mIdx);
  if (ti) {
    return ti.identity.ud_pos === "PART" && ti.identity.subkind === "final";
  }
  const pos = doc.morphemes[mIdx]?.pos;
  return pos?.[0] === "助詞" && pos?.[1] === "終助詞";
}

function mergeContiguousRanges(ranges: CharRange[]): CharRange[] {
  const sorted = ranges
    .filter((r) => r[1] > r[0])
    .sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const out: CharRange[] = [];
  for (const [s, e] of sorted) {
    const prev = out[out.length - 1];
    if (prev && s <= prev[1]) {
      prev[1] = Math.max(prev[1], e);
    } else {
      out.push([s, e]);
    }
  }
  return out;
}

/**
 * 将关系起始文节切分为：
 * - contentRange：主辞及完整活用结束范围（不含助词/连接标记、不含首尾标点及句末终助词）；
 * - markerRanges：独立于起始与目标之外的中间标记区间（格助词/提示助词/复合助词/准体+助词/形动な・に・で/末端接续助词）。
 */
function splitSourceBunsetsuForArc(
  doc: UnifiedDocument,
  offset: number,
  b: GlobalBunsetsu,
  tokenByMorphIdx: Map<number, TokenIdentity>,
  relationKind: "case" | "mod" | "dep",
  keepLeadingPunct = false,
): { contentRange: CharRange | null; markerRanges: CharRange[]; trimmedLeftRange: CharRange | null } {
  const mIndices = b.morpheme_indices;
  if (!mIndices.length) {
    return {
      contentRange: b.globalHeadRange,
      markerRanges: [],
      trimmedLeftRange: b.globalRange,
    };
  }

  let leftPos = 0;
  let rightPos = mIndices.length - 1;
  while (
    rightPos >= leftPos
    && (isMorphPunctOrSym(mIndices[rightPos], doc, tokenByMorphIdx)
      || isMorphFinalParticle(mIndices[rightPos], b, doc, tokenByMorphIdx))
  ) {
    rightPos -= 1;
  }
  if (!keepLeadingPunct) {
    while (leftPos <= rightPos && isMorphPunctOrSym(mIndices[leftPos], doc, tokenByMorphIdx)) {
      leftPos += 1;
    }
  }
  if (leftPos > rightPos) {
    return { contentRange: null, markerRanges: [], trimmedLeftRange: null };
  }

  const trimmedStartMorph = doc.morphemes[mIndices[leftPos]];
  const trimmedEndMorph = doc.morphemes[mIndices[rightPos]];
  const trimmedLeftRange: CharRange | null =
    trimmedStartMorph && trimmedEndMorph
      ? shiftRange([trimmedStartMorph.char_range[0], trimmedEndMorph.char_range[1]], offset)
      : null;

  const activeIndices = mIndices.slice(leftPos, rightPos + 1);
  const activeSet = new Set(activeIndices);
  const headSet = new Set(b.head_morpheme_indices);
  const allAreNonHead = activeIndices.every((idx) => !headSet.has(idx));
  const markerSet = new Set<number>();

  // 1. 格助词/提示助词/复合助词（case_morpheme_indices）
  for (const idx of b.attachments.case_morpheme_indices) {
    if (activeSet.has(idx) && (!headSet.has(idx) || allAreNonHead)) {
      markerSet.add(idx);
    }
  }

  // 2. 若存在 case 标记，紧邻其左侧的准体助词（の/ん，如「行くのが」「めくれるのも」）与铺垫「に/な」合并为中间标记
  if (markerSet.size > 0) {
    const firstCasePos = activeIndices.findIndex((idx) => markerSet.has(idx));
    for (let pos = firstCasePos - 1; pos >= 0; pos -= 1) {
      const idx = activeIndices[pos];
      if (headSet.has(idx)) break;
      const ti = tokenByMorphIdx.get(idx);
      const subkind = ti?.identity.subkind;
      const isNom = subkind === "nominalizer" && b.attachments.connective_morpheme_indices.includes(idx);
      const isBridgeNaNi =
        subkind === "na_inflection"
        && b.attachments.auxiliary_morpheme_indices.includes(idx)
        && (doc.morphemes[idx]?.surface === "に" || doc.morphemes[idx]?.surface === "な");
      if (isNom || isBridgeNaNi) {
        markerSet.add(idx);
      } else {
        break;
      }
    }
  } else {
    // 3. 修饰/依存弧线：提取末端的形动/断定桥接标记「な/に/で」，或位于补助动词/活用词之后的关系接续助词
    const tailIdx = activeIndices[activeIndices.length - 1];
    const tailTi = tokenByMorphIdx.get(tailIdx);
    const tailSurf = doc.morphemes[tailIdx]?.surface ?? "";
    const isBridgeNaNiDe =
      !headSet.has(tailIdx)
      && b.attachments.auxiliary_morpheme_indices.includes(tailIdx)
      && tailTi?.identity.subkind === "na_inflection"
      && (tailSurf === "な" || tailSurf === "に" || tailSurf === "で");

    if (isBridgeNaNiDe) {
      markerSet.add(tailIdx);
    } else if (relationKind !== "case") {
      // 从有效末端向左回溯连续的 connective_morpheme_indices；一旦遇到 VERB/AUX（如「てみる」的「みる」、「ている」的「いる」）立即停止
      for (let pos = activeIndices.length - 1; pos >= 0; pos -= 1) {
        const idx = activeIndices[pos];
        if (headSet.has(idx)) break;
        if (!b.attachments.connective_morpheme_indices.includes(idx)) break;
        const ti = tokenByMorphIdx.get(idx);
        const pos0 = doc.morphemes[idx]?.pos?.[0];
        if (
          ti?.identity.ud_pos === "VERB"
          || ti?.identity.ud_pos === "AUX"
          || pos0 === "動詞"
          || pos0 === "助動詞"
        ) {
          break;
        }
        markerSet.add(idx);
      }
    }
  }

  const firstMarkerPos = activeIndices.findIndex((idx) => markerSet.has(idx));
  let contentEndPos = firstMarkerPos >= 0 ? firstMarkerPos - 1 : activeIndices.length - 1;
  // 剔除内容区间与中间标记之间可能夹杂的标点（例如「いるんですけど？』といった」中的「？』」）
  while (contentEndPos >= 0 && isMorphPunctOrSym(activeIndices[contentEndPos], doc, tokenByMorphIdx)) {
    contentEndPos -= 1;
  }

  let contentRange: CharRange | null = null;
  if (contentEndPos >= 0) {
    const startMorph = doc.morphemes[activeIndices[0]];
    const endMorph = doc.morphemes[activeIndices[contentEndPos]];
    if (startMorph && endMorph) {
      contentRange = shiftRange([startMorph.char_range[0], endMorph.char_range[1]], offset);
    }
  }

  const rawMarkerRanges = activeIndices
    .filter((idx) => markerSet.has(idx))
    .map((idx) => doc.morphemes[idx]?.char_range)
    .filter((r): r is CharRange => Boolean(r))
    .map((r) => shiftRange(r, offset));
  const markerRanges = mergeContiguousRanges(rawMarkerRanges);

  return { contentRange, markerRanges, trimmedLeftRange };
}

/**
 * 沿同一逻辑句内的文节依存子树递归收集前项完整句法成分范围：
 * - 体言节点仅吸收连体修饰/构词/并列成分，且不跨越句末标点或省略号；
 * - 谓语/从句节点吸收其所属论元与状语修饰子树，同时严格排除目标主辞及其右侧成分；
 * - 起始文节末端扩展到活用结束并剥离中间助词与首尾标点，保持全部弧线口径一致。
 */
function expandConstituentRanges(
  chars: string[],
  localBunsetsuMap: Map<string, GlobalBunsetsu>,
  childrenById: Map<string, string[]>,
  logicalSentenceOfBunsetsu: Map<string, string>,
  srcId: string,
  tgtId: string | null,
  srcContentRange: CharRange | null,
  leftTrimmedById?: Map<string, CharRange | null>,
): CharRange[] {
  const src = localBunsetsuMap.get(srcId);
  if (!src) return [];
  const tgt = tgtId ? localBunsetsuMap.get(tgtId) : null;
  const srcLs = logicalSentenceOfBunsetsu.get(srcId);
  const leftOfTgt = Boolean(tgt && src.globalRange[1] <= tgt.globalRange[0]);

  const visited = new Set<string>([srcId]);
  const stack: string[] = [srcId];
  while (stack.length) {
    const curId = stack.pop()!;
    const cur = localBunsetsuMap.get(curId);
    if (!cur) continue;
    const curIsNominal = NOMINAL_POS.has(cur.head_identity.ud_pos) && !cur.is_predicate;
    for (const childId of childrenById.get(curId) ?? []) {
      if (visited.has(childId) || childId === tgtId) continue;
      const child = localBunsetsuMap.get(childId);
      if (!child) continue;
      if (srcLs && logicalSentenceOfBunsetsu.get(childId) !== srcLs) continue;
      if (leftOfTgt && child.globalRange[1] > src.globalRange[1]) continue;
      const dep = child.dep_label ?? "";
      if (SKIP_SUBTREE_DEPS.has(dep) || child.head_identity.ud_pos === "INTJ") continue;
      if (curIsNominal) {
        if (!NOMINAL_MOD_DEPS.has(dep)) continue;
        if (dep === "advmod" && child.is_predicate) continue;
        // 体言前项若与中心体言之间存在句号或省略号断隔，视为独立话语，不纳入连体成分
        const between = sliceText(chars, [child.globalHeadRange[1], cur.globalRange[0]]);
        if (UTTERANCE_BREAK_RE.test(between)) continue;
      } else {
        if (isCommaSeparatedCoordinatingAdvcl(child)) continue;
        const between = sliceText(chars, [child.globalHeadRange[1], cur.globalRange[0]]);
        if (UTTERANCE_BREAK_RE.test(between)) continue;
      }
      visited.add(childId);
      stack.push(childId);
    }
  }

  const members = [...visited]
    .map((id) => localBunsetsuMap.get(id))
    .filter((b): b is GlobalBunsetsu => Boolean(b))
    .sort((a, b) => a.globalRange[0] - b.globalRange[0]);

  const ranges: CharRange[] = [];
  members.forEach((m, memberPos) => {
    let seg: CharRange | null = m.globalRange;
    if (m.id === srcId) {
      seg = srcContentRange;
    } else if (memberPos === 0 && leftTrimmedById?.has(m.id)) {
      const trimmed = leftTrimmedById.get(m.id) ?? null;
      if (trimmed) {
        seg = [trimmed[0], m.globalRange[1]];
      }
    }
    if (!seg) return;
    let [start, end] = seg;
    while (start < end && /\s/u.test(chars[start] ?? "")) start += 1;
    while (end > start && /\s/u.test(chars[end - 1] ?? "")) end -= 1;
    if (start >= end) return;
    const prev = ranges[ranges.length - 1];
    if (prev && start <= prev[1]) {
      prev[1] = Math.max(prev[1], end);
    } else {
      ranges.push([start, end]);
    }
  });
  if (ranges.length) return ranges;
  return srcContentRange ? [srcContentRange] : [];
}

/** 将单个已分析单元的 L7 PhraseArtifact 投影为全局坐标结构，供整书增量缓存与全量构建共享。 */
export function projectUnitL7(
  chars: string[],
  plan: AnalysisUnit,
  update: UnitUpdate,
  unitIndex: number,
): L7UnitProjection {
  const doc = update.document;
  const phrase: PhraseArtifact | undefined = doc?.phrase;
  const anchor = plan.anchor.char_range;
  const offset = plan.context_range[0];
  const uid = plan.id;
  const gKey = (localId: string) => `${uid}:${localId}`;

  const summary: UnitSummary = {
    index: unitIndex,
    unitId: uid,
    anchorRange: anchor,
    contextOffset: offset,
    preview: sliceText(chars, [anchor[0], Math.min(anchor[1], anchor[0] + 44)]).replace(/\s+/g, " ").trim(),
    counts: {
      tokens: 0,
      bunsetsu: 0,
      clauses: 0,
      phrases: 0,
      modifications: 0,
      caseRelations: 0,
      wordFormations: 0,
      quoteScopes: 0,
      reconstructedSentences: 0,
    },
  };

  const tokenIdentities: GlobalTokenIdentity[] = [];
  const wordFormations: GlobalWordFormation[] = [];
  const fixedGroups: GlobalFixedGroup[] = [];
  const bunsetsu: GlobalBunsetsu[] = [];
  const allBunsetsu: GlobalBunsetsu[] = [];
  const quoteScopes: GlobalQuoteScope[] = [];
  const allQuoteScopes: GlobalQuoteScope[] = [];
  const logicalSentences: GlobalLogicalSentence[] = [];
  const allLogicalSentences: GlobalLogicalSentence[] = [];
  const clauses: GlobalClause[] = [];
  const allClauses: GlobalClause[] = [];
  const phrases: GlobalPhrase[] = [];
  const allPhrases: GlobalPhrase[] = [];
  const modifications: GlobalModification[] = [];
  const caseRelations: GlobalCaseRelation[] = [];
  const coordinations: GlobalCoordination[] = [];
  const projectedConstructions = projectUnitConstructions(
    uid,
    anchor,
    offset,
    doc?.construction?.occurrences,
  );
  const constructions = projectedConstructions.active;
  const allConstructions = projectedConstructions.all;
  const clauseRelations = projectUnitClauseRelations(
    uid,
    anchor,
    offset,
    doc?.construction?.clause_relations,
  );
  const projectedRelations = projectUnitRelationExplanations(
    uid,
    anchor,
    offset,
    doc?.construction?.relation_explanations,
  );
  const relationExplanations = projectedRelations.active;
  const allRelationExplanations = projectedRelations.all;
  const projectedSuppressed = projectUnitSuppressedRelations(
    uid,
    anchor,
    offset,
    doc?.construction?.suppressed_relations,
  );
  const suppressedRelations = projectedSuppressed.active;
  const allSuppressedRelations = projectedSuppressed.all;
  const projectedMorphGroups = projectUnitMorphologyGroups(
    uid,
    anchor,
    offset,
    doc?.construction?.morphology_groups,
  );
  const morphologyGroups = projectedMorphGroups.active;
  const allMorphologyGroups = projectedMorphGroups.all;

  if (!doc || !phrase) {
    return {
      unitId: uid,
      unitIndex,
      anchorEnd: anchor[1],
      summary,
      tokenIdentities,
      wordFormations,
      fixedGroups,
      bunsetsu,
      allBunsetsu,
      quoteScopes,
      allQuoteScopes,
      logicalSentences,
      allLogicalSentences,
      clauses,
      allClauses,
      phrases,
      allPhrases,
      modifications,
      caseRelations,
      coordinations,
      constructions,
      allConstructions,
      clauseRelations,
      relationExplanations,
      allRelationExplanations,
      suppressedRelations,
      allSuppressedRelations,
      morphologyGroups,
      allMorphologyGroups,
    };
  }

  const seenFixedKeys = new Set<string>();

  // 1. TokenIdentity（构建全单元索引供构词与分界裁剪使用，并将归属 anchor 写入全局列表）
  const unitTokenRanges = new Map<number, CharRange>();
  const unitTokenByMorphIdx = new Map<number, TokenIdentity>();
  for (const ti of phrase.token_identities) {
    unitTokenByMorphIdx.set(ti.morpheme_index, ti);
    const globalRange = shiftRange(ti.char_range, offset);
    unitTokenRanges.set(ti.morpheme_index, globalRange);
    if (!ownedByAnchor(globalRange, anchor)) continue;
    const morpheme = doc.morphemes[ti.morpheme_index] ?? null;
    const { cType, cForm } = morpheme ? cFieldsForToken(doc, morpheme.source_index) : { cType: "", cForm: "" };
    tokenIdentities.push({
      ...ti,
      unitId: uid,
      unitIndex,
      globalRange,
      surface: sliceText(chars, globalRange),
      morpheme,
      cType,
      cForm,
    });
    summary.counts.tokens += 1;
  }

  // 收集聚合后的固定功能表达（排除 L4 活用链内部已经承载的语法串连）
  for (const ti of phrase.token_identities) {
    const fg = ti.identity.fixed_group;
    if (!fg) continue;
    if (isGrammarConjugationFixedGroup(fg, unitTokenByMorphIdx, doc)) continue;
    const memberRanges = fg.member_morpheme_indices
      .map((idx) => unitTokenRanges.get(idx))
      .filter((r): r is CharRange => Boolean(r));
    if (!memberRanges.length) continue;
    const globalRange = rangeBounds(memberRanges);
    if (!ownedByAnchor(globalRange, anchor)) continue;
    const fgKey = `${globalRange[0]}:${globalRange[1]}:${fg.group_kind}`;
    if (seenFixedKeys.has(fgKey)) continue;
    seenFixedKeys.add(fgKey);
    fixedGroups.push({
      globalKey: `fg:${uid}:${fg.head_morpheme_index}`,
      unitId: uid,
      unitIndex,
      headMorphemeIndex: fg.head_morpheme_index,
      groupKind: fg.group_kind,
      surface: fg.surface || sliceText(chars, globalRange),
      globalRange,
    });
  }

  // 2. WordFormationUnit
  for (const wf of phrase.word_formations) {
    const globalRange = shiftRange(wf.char_range, offset);
    if (!ownedByAnchor(globalRange, anchor)) continue;
    wordFormations.push({
      ...wf,
      unitId: uid,
      unitIndex,
      globalKey: gKey(wf.id),
      globalRange,
      globalSubTokenLevels: (wf.sub_token_levels ?? []).map((level) =>
        level.map((r) => shiftRange(r, offset)),
      ),
      surface: sliceText(chars, globalRange),
    });
    summary.counts.wordFormations += 1;
  }

  // 3. NormalizedBunsetsu（先建本单元完整映射以供关系引用，再按 anchor 归属写入全局列表）
  const localBunsetsuMap = new Map<string, GlobalBunsetsu>();
  const ownedBunsetsuKeys = new Set<string>();
  for (const b of phrase.bunsetsu) {
    const globalRange = shiftRange(b.char_range, offset);
    const globalHeadRange = shiftRange(b.head_morpheme_range, offset);
    const fullSurface = sliceText(chars, globalRange);
    const headSurface = sliceText(chars, globalHeadRange);
    const headBaseSurface = resolveHeadBaseSurface(b, doc, headSurface);
    let attEnd = globalRange[1];
    if (attEnd > globalHeadRange[1]) {
      const trailingIndices = b.morpheme_indices.filter((idx) => {
        const mr = doc.morphemes[idx]?.char_range;
        return mr && mr[0] + offset >= globalHeadRange[1];
      });
      let lastNonPunctPos = trailingIndices.length - 1;
      while (
        lastNonPunctPos >= 0
        && isMorphPunctOrSym(trailingIndices[lastNonPunctPos], doc, unitTokenByMorphIdx)
      ) {
        lastNonPunctPos -= 1;
      }
      if (lastNonPunctPos >= 0) {
        const lastMorph = doc.morphemes[trailingIndices[lastNonPunctPos]];
        attEnd = lastMorph ? lastMorph.char_range[1] + offset : globalHeadRange[1];
      } else {
        attEnd = globalHeadRange[1];
      }
    }
    const globalAttachmentRange: CharRange | null =
      attEnd > globalHeadRange[1] ? [globalHeadRange[1], attEnd] : null;
    const attachmentSurface = sliceText(chars, [globalHeadRange[1], globalRange[1]]);
    const gb: GlobalBunsetsu = {
      ...b,
      unitId: uid,
      unitIndex,
      globalKey: gKey(b.id),
      globalRange,
      globalHeadRange,
      globalAttachmentRange,
      surface: fullSurface,
      headSurface,
      headBaseSurface,
      attachmentSurface,
      targetGlobalKey: b.dep_target_bunsetsu_id ? gKey(b.dep_target_bunsetsu_id) : null,
      constituentRanges: [globalRange],
      constituentMarkerRanges: [],
      constituentSurface: fullSurface,
    };
    localBunsetsuMap.set(b.id, gb);
    allBunsetsu.push(gb);
    if (ownedByAnchor(globalRange, anchor)) {
      bunsetsu.push(gb);
      ownedBunsetsuKeys.add(gb.globalKey);
      summary.counts.bunsetsu += 1;
    }
  }

  // 4. QuoteScope
  for (const qs of phrase.quote_scopes) {
    const globalRange = shiftRange(qs.char_range, offset);
    const globalInnerRange = shiftRange(qs.inner_range, offset);
    const gqs: GlobalQuoteScope = {
      ...qs,
      unitId: uid,
      unitIndex,
      globalKey: gKey(qs.id),
      globalRange,
      globalInnerRange,
      parentGlobalKey: qs.parent_scope_id ? gKey(qs.parent_scope_id) : null,
      surface: sliceText(chars, globalRange),
    };
    allQuoteScopes.push(gqs);
    if (ownedByAnchor(globalRange, anchor)) {
      quoteScopes.push(gqs);
      summary.counts.quoteScopes += 1;
    }
  }

  // 5. LogicalSentence
  for (const ls of phrase.logical_sentences) {
    const globalRange = shiftRange(ls.char_range, offset);
    const globalTextRanges = ls.text_ranges.map((r) => shiftRange(r, offset));
    const gls: GlobalLogicalSentence = {
      ...ls,
      unitId: uid,
      unitIndex,
      globalKey: gKey(ls.id),
      globalRange,
      globalTextRanges,
      bunsetsuGlobalKeys: ls.bunsetsu_ids.map(gKey),
      rootGlobalKey: ls.root_bunsetsu_id ? gKey(ls.root_bunsetsu_id) : null,
      surface: globalTextRanges.map((r) => sliceText(chars, r)).join(" … "),
    };
    allLogicalSentences.push(gls);
    if (ownedByAnchor(globalRange, anchor)) {
      logicalSentences.push(gls);
      if (gls.reconstructed) summary.counts.reconstructedSentences += 1;
    }
  }

  // 6. SyntacticClause
  for (const c of phrase.clauses) {
    const globalTextRanges = c.text_ranges.map((r) => shiftRange(r, offset));
    const globalRange = rangeBounds(globalTextRanges);
    const gc: GlobalClause = {
      ...c,
      unitId: uid,
      unitIndex,
      globalKey: gKey(c.id),
      logicalSentenceGlobalKey: c.logical_sentence_id ? gKey(c.logical_sentence_id) : null,
      quoteScopeGlobalKey: c.quote_scope_id ? gKey(c.quote_scope_id) : null,
      parentGlobalKey: c.parent_clause_id ? gKey(c.parent_clause_id) : null,
      headGlobalKey: gKey(c.head_bunsetsu_id),
      memberGlobalKeys: c.member_bunsetsu_ids.map(gKey),
      globalTextRanges,
      globalRange,
      segments: globalTextRanges.map((r) => sliceText(chars, r)),
    };
    allClauses.push(gc);
    if (ownedBunsetsuKeys.has(gc.headGlobalKey)) {
      clauses.push(gc);
      summary.counts.clauses += 1;
    }
  }

  // 7. PhraseUnit
  for (const ph of phrase.phrases) {
    const globalRange = shiftRange(ph.char_range, offset);
    const gph: GlobalPhrase = {
      ...ph,
      unitId: uid,
      unitIndex,
      globalKey: gKey(ph.id),
      headGlobalKey: gKey(ph.head_bunsetsu_id),
      memberGlobalKeys: ph.member_bunsetsu_ids.map(gKey),
      childGlobalKeys: ph.child_phrase_ids.map(gKey),
      globalRange,
      surface: sliceText(chars, globalRange),
    };
    allPhrases.push(gph);
    if (ownedBunsetsuKeys.has(gph.headGlobalKey)) {
      phrases.push(gph);
      summary.counts.phrases += 1;
    }
  }

  // 建立本单元文节子节点表与逻辑句归属表，用于展开所有关系的完整前项成分范围
  const childrenById = new Map<string, string[]>();
  for (const b of phrase.bunsetsu) {
    if (!b.dep_target_bunsetsu_id) continue;
    const list = childrenById.get(b.dep_target_bunsetsu_id) ?? [];
    list.push(b.id);
    childrenById.set(b.dep_target_bunsetsu_id, list);
  }
  const logicalSentenceOfBunsetsu = new Map<string, string>();
  for (const ls of phrase.logical_sentences) {
    for (const bid of ls.bunsetsu_ids) {
      logicalSentenceOfBunsetsu.set(bid, ls.id);
    }
  }
  const leftTrimmedById = new Map<string, CharRange | null>();
  for (const gb of localBunsetsuMap.values()) {
    const depSplit = splitSourceBunsetsuForArc(doc, offset, gb, unitTokenByMorphIdx, "dep", false);
    leftTrimmedById.set(gb.id, depSplit.trimmedLeftRange);
  }

  for (const gb of localBunsetsuMap.values()) {
    const depSplit = splitSourceBunsetsuForArc(doc, offset, gb, unitTokenByMorphIdx, "dep", false);
    const expanded = expandConstituentRanges(
      chars,
      localBunsetsuMap,
      childrenById,
      logicalSentenceOfBunsetsu,
      gb.id,
      gb.dep_target_bunsetsu_id,
      depSplit.contentRange,
      leftTrimmedById,
    );
    gb.constituentRanges = expanded;
    gb.constituentMarkerRanges = depSplit.markerRanges;
    gb.constituentSurface = expanded.map((r) => sliceText(chars, r)).join(" … ");
  }

  // 8. ModificationRelation
  for (const m of phrase.modifications) {
    const globalModifierRange = shiftRange(m.modifier_range, offset);
    const globalHeadRange = shiftRange(m.head_range, offset);
    const modKey = gKey(m.modifier_id);
    const headKey = gKey(m.head_id);
    if (!ownedBunsetsuKeys.has(modKey) && !ownedBunsetsuKeys.has(headKey)) continue;
    if (!ownedByAnchor(globalModifierRange, anchor)) continue;
    const modBunsetsu = localBunsetsuMap.get(m.modifier_id);
    const headBunsetsu = localBunsetsuMap.get(m.head_id);
    const modSplit = modBunsetsu
      ? splitSourceBunsetsuForArc(doc, offset, modBunsetsu, unitTokenByMorphIdx, "mod", false)
      : { contentRange: globalModifierRange, markerRanges: [] as CharRange[], trimmedLeftRange: globalModifierRange };

    let fullModifierRanges: CharRange[];
    if (m.modifier_constituent_ranges?.length && modBunsetsu) {
      const shifted = m.modifier_constituent_ranges.map((r) => shiftRange(r, offset));
      const trimmedOut: CharRange[] = [];
      shifted.forEach(([rawS, rawE], idx) => {
        let s = rawS;
        let e = rawE;
        if (idx === 0) {
          for (const gb of localBunsetsuMap.values()) {
            if (s >= gb.globalRange[0] && s < gb.globalRange[1]) {
              const lt = leftTrimmedById.get(gb.id);
              if (lt) s = Math.max(s, lt[0]);
              break;
            }
          }
        }
        if (idx === shifted.length - 1 && e >= modBunsetsu.globalRange[0] && e <= modBunsetsu.globalRange[1]) {
          if (!modSplit.contentRange) {
            e = Math.min(e, modBunsetsu.globalRange[0]);
          } else if (e > modSplit.contentRange[1]) {
            e = modSplit.contentRange[1];
          }
        }
        while (s < e && /\s/u.test(chars[s] ?? "")) s += 1;
        while (e > s && /\s/u.test(chars[e - 1] ?? "")) e -= 1;
        if (s < e) trimmedOut.push([s, e]);
      });
      fullModifierRanges = trimmedOut.length
        ? trimmedOut
        : expandConstituentRanges(
            chars,
            localBunsetsuMap,
            childrenById,
            logicalSentenceOfBunsetsu,
            m.modifier_id,
            m.head_id,
            modSplit.contentRange,
            leftTrimmedById,
          );
    } else {
      fullModifierRanges = expandConstituentRanges(
        chars,
        localBunsetsuMap,
        childrenById,
        logicalSentenceOfBunsetsu,
        m.modifier_id,
        m.head_id,
        modSplit.contentRange,
        leftTrimmedById,
      );
    }
    const modifierSurface = sliceText(chars, globalModifierRange);
    const fullModifierSurface = fullModifierRanges.map((r) => sliceText(chars, r)).join(" … ") || modifierSurface;
    modifications.push({
      ...m,
      unitId: uid,
      unitIndex,
      globalKey: gKey(m.id),
      modifierGlobalKey: modKey,
      headGlobalKey: headKey,
      globalModifierRange,
      globalHeadRange,
      globalModifierAnchorRange: modBunsetsu ? modBunsetsu.globalHeadRange : globalModifierRange,
      globalHeadAnchorRange: headBunsetsu ? headBunsetsu.globalHeadRange : globalHeadRange,
      fullModifierRanges,
      markerRanges: modSplit.markerRanges,
      modifierSurface,
      fullModifierSurface,
      headSurface: sliceText(chars, globalHeadRange),
    });
    summary.counts.modifications += 1;
  }

  // 9. BasicCaseRelation
  for (const cr of phrase.case_relations) {
    const argKey = gKey(cr.argument_bunsetsu_id);
    const predKey = cr.predicate_bunsetsu_id ? gKey(cr.predicate_bunsetsu_id) : null;
    const globalArgumentRange = shiftRange(cr.argument_char_range, offset);
    const argBunsetsu = localBunsetsuMap.get(cr.argument_bunsetsu_id);
    const predBunsetsu = cr.predicate_bunsetsu_id ? localBunsetsuMap.get(cr.predicate_bunsetsu_id) : null;
    if (!ownedBunsetsuKeys.has(argKey)) continue;
    const isQuoteComp = cr.role === "quote_complement";
    const caseSplit = argBunsetsu
      ? splitSourceBunsetsuForArc(doc, offset, argBunsetsu, unitTokenByMorphIdx, "case", isQuoteComp)
      : { contentRange: globalArgumentRange, markerRanges: [] as CharRange[], trimmedLeftRange: globalArgumentRange };
    let fullArgumentRanges = expandConstituentRanges(
      chars,
      localBunsetsuMap,
      childrenById,
      logicalSentenceOfBunsetsu,
      cr.argument_bunsetsu_id,
      cr.predicate_bunsetsu_id,
      caseSplit.contentRange,
      isQuoteComp ? undefined : leftTrimmedById,
    );
    if (
      isQuoteComp
      && globalArgumentRange[1] > globalArgumentRange[0]
      && (!fullArgumentRanges.length
        || globalArgumentRange[0] < fullArgumentRanges[0][0]
        || globalArgumentRange[1] > fullArgumentRanges[fullArgumentRanges.length - 1][1])
    ) {
      fullArgumentRanges = [globalArgumentRange];
    }
    let caseMarkerRanges = caseSplit.markerRanges;
    if (!caseMarkerRanges.length && cr.marker_morpheme_indices?.length) {
      caseMarkerRanges = mergeContiguousRanges(
        cr.marker_morpheme_indices
          .map((idx) => doc.morphemes[idx]?.char_range)
          .filter((r): r is CharRange => Boolean(r))
          .map((r) => shiftRange(r, offset)),
      );
    }
    const argumentSurface = sliceText(chars, globalArgumentRange);
    const fullArgumentSurface = fullArgumentRanges.map((r) => sliceText(chars, r)).join(" … ") || argumentSurface;
    caseRelations.push({
      ...cr,
      unitId: uid,
      unitIndex,
      globalKey: gKey(cr.id),
      argumentBunsetsuGlobalKey: argKey,
      argumentPhraseGlobalKey: cr.argument_phrase_id ? gKey(cr.argument_phrase_id) : null,
      predicateBunsetsuGlobalKey: predKey,
      clauseGlobalKey: cr.clause_id ? gKey(cr.clause_id) : null,
      globalArgumentRange,
      globalArgumentAnchorRange: argBunsetsu ? argBunsetsu.globalHeadRange : globalArgumentRange,
      fullArgumentRanges,
      markerRanges: caseMarkerRanges,
      globalPredicateRange: predBunsetsu ? predBunsetsu.globalHeadRange : null,
      argumentSurface,
      fullArgumentSurface,
      predicateSurface: predBunsetsu ? predBunsetsu.headSurface || predBunsetsu.surface : "",
    });
    summary.counts.caseRelations += 1;
  }

  // 10. CoordinationLink（相邻体言并列箭头链）
  for (const coord of phrase.coordinations ?? []) {
    const leftKey = gKey(coord.left_bunsetsu_id);
    const rightKey = gKey(coord.right_bunsetsu_id);
    if (!ownedBunsetsuKeys.has(leftKey) && !ownedBunsetsuKeys.has(rightKey)) continue;
    const leftB = localBunsetsuMap.get(coord.left_bunsetsu_id);
    if (leftB && !ownedByAnchor(leftB.globalRange, anchor)) continue;
    coordinations.push({
      ...coord,
      unitId: uid,
      unitIndex,
      globalKey: gKey(coord.id),
      leftGlobalKey: leftKey,
      rightGlobalKey: rightKey,
      phraseGlobalKey: coord.phrase_id ? gKey(coord.phrase_id) : null,
    });
  }

  return {
    unitId: uid,
    unitIndex,
    anchorEnd: anchor[1],
    summary,
    tokenIdentities,
    wordFormations,
    fixedGroups,
    bunsetsu,
    allBunsetsu,
    quoteScopes,
    allQuoteScopes,
    logicalSentences,
    allLogicalSentences,
    clauses,
    allClauses,
    phrases,
    allPhrases,
    modifications,
    caseRelations,
    coordinations,
    constructions,
    allConstructions,
    clauseRelations,
    relationExplanations,
    allRelationExplanations,
    suppressedRelations,
    allSuppressedRelations,
    morphologyGroups,
    allMorphologyGroups,
  };
}

/** 将多个单单元 L7 投影结果聚合为全局坐标索引；阅读器模式可跳过观测现象表构建以节省整书开销。 */
export function assembleL7CorpusIndex(
  unitProjections: L7UnitProjection[],
  options: { includePhenomena?: boolean } = {},
): L7CorpusIndex {
  const includePhenomena = options.includePhenomena ?? true;
  const endOffset = unitProjections.length
    ? Math.max(...unitProjections.map((u) => u.anchorEnd))
    : 0;

  const units: UnitSummary[] = [];
  const tokenIdentities: GlobalTokenIdentity[] = [];
  const wordFormations: GlobalWordFormation[] = [];
  const fixedGroups: GlobalFixedGroup[] = [];
  const bunsetsu: GlobalBunsetsu[] = [];
  const quoteScopes: GlobalQuoteScope[] = [];
  const logicalSentences: GlobalLogicalSentence[] = [];
  const clauses: GlobalClause[] = [];
  const phrases: GlobalPhrase[] = [];
  const modifications: GlobalModification[] = [];
  const caseRelations: GlobalCaseRelation[] = [];
  const coordinations: GlobalCoordination[] = [];
  const constructions: GlobalConstructionOccurrence[] = [];
  const clauseRelations: GlobalClauseRelationRef[] = [];
  const relationExplanations: GlobalRelationExplanation[] = [];
  const suppressedRelations: GlobalSuppressedRelation[] = [];
  const morphologyGroups: GlobalMorphologyGroup[] = [];

  const bunsetsuByKey = new Map<string, GlobalBunsetsu>();
  const clauseByKey = new Map<string, GlobalClause>();
  const phraseByKey = new Map<string, GlobalPhrase>();
  const scopeByKey = new Map<string, GlobalQuoteScope>();
  const sentenceByKey = new Map<string, GlobalLogicalSentence>();
  const constructionByKey = new Map<string, GlobalConstructionOccurrence>();
  const relationByKey = new Map<string, GlobalRelationExplanation>();
  const morphologyGroupByKey = new Map<string, GlobalMorphologyGroup>();
  const seenFixedKeys = new Set<string>();

  for (const unit of unitProjections) {
    units.push(unit.summary);
    tokenIdentities.push(...unit.tokenIdentities);
    wordFormations.push(...unit.wordFormations);
    for (const fg of unit.fixedGroups) {
      const key = `${fg.globalRange[0]}:${fg.globalRange[1]}:${fg.groupKind}`;
      if (seenFixedKeys.has(key)) continue;
      seenFixedKeys.add(key);
      fixedGroups.push(fg);
    }
    bunsetsu.push(...unit.bunsetsu);
    for (const gb of unit.allBunsetsu) bunsetsuByKey.set(gb.globalKey, gb);
    quoteScopes.push(...unit.quoteScopes);
    for (const qs of unit.allQuoteScopes) scopeByKey.set(qs.globalKey, qs);
    logicalSentences.push(...unit.logicalSentences);
    for (const ls of unit.allLogicalSentences) sentenceByKey.set(ls.globalKey, ls);
    clauses.push(...unit.clauses);
    for (const cl of unit.allClauses) clauseByKey.set(cl.globalKey, cl);
    phrases.push(...unit.phrases);
    for (const ph of unit.allPhrases) phraseByKey.set(ph.globalKey, ph);
    modifications.push(...unit.modifications);
    caseRelations.push(...unit.caseRelations);
    if (unit.coordinations?.length) coordinations.push(...unit.coordinations);
    if (unit.constructions?.length) constructions.push(...unit.constructions);
    if (unit.clauseRelations?.length) clauseRelations.push(...unit.clauseRelations);
    if (unit.relationExplanations?.length) relationExplanations.push(...unit.relationExplanations);
    if (unit.suppressedRelations?.length) suppressedRelations.push(...unit.suppressedRelations);
    if (unit.morphologyGroups?.length) morphologyGroups.push(...unit.morphologyGroups);
    for (const co of unit.allConstructions ?? []) constructionByKey.set(co.globalKey, co);
    for (const re of unit.allRelationExplanations ?? []) relationByKey.set(re.globalKey, re);
    for (const mg of unit.allMorphologyGroups ?? []) morphologyGroupByKey.set(mg.globalKey, mg);
  }

  tokenIdentities.sort((a, b) => a.globalRange[0] - b.globalRange[0] || a.globalRange[1] - b.globalRange[1]);
  wordFormations.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  fixedGroups.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  bunsetsu.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  quoteScopes.sort((a, b) => a.globalRange[0] - b.globalRange[0] || a.depth - b.depth);
  logicalSentences.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  clauses.sort((a, b) => a.globalRange[0] - b.globalRange[0] || (b.globalRange[1] - b.globalRange[0]) - (a.globalRange[1] - a.globalRange[0]));
  phrases.sort((a, b) => a.globalRange[0] - b.globalRange[0] || (a.globalRange[1] - a.globalRange[0]) - (b.globalRange[1] - b.globalRange[0]));
  constructions.sort((a, b) => a.fullSpanRange[0] - b.fullSpanRange[0] || (a.skeletonRanges[0]?.[0] ?? 0) - (b.skeletonRanges[0]?.[0] ?? 0));

  const phenomena: Record<PhenomenonCategory, PhenomenonItem[]> = includePhenomena
    ? buildPhenomenonCatalog({
        tokenIdentities,
        wordFormations,
        fixedGroups,
        bunsetsu,
        quoteScopes,
        logicalSentences,
        clauses,
        caseRelations,
      })
    : {
        multi_range_clause: [],
        reconstructed_sentence: [],
        fixed_group: [],
        word_formation: [],
        compound_case: [],
        candidate_identity: [],
        bunsetsu_adjustment: [],
        quote_scope: [],
      };

  return {
    endOffset,
    units,
    tokenIdentities,
    wordFormations,
    fixedGroups,
    bunsetsu,
    quoteScopes,
    logicalSentences,
    clauses,
    phrases,
    modifications,
    caseRelations,
    coordinations,
    constructions,
    clauseRelations,
    relationExplanations,
    suppressedRelations,
    morphologyGroups,
    bunsetsuByKey,
    clauseByKey,
    phraseByKey,
    scopeByKey,
    sentenceByKey,
    constructionByKey,
    relationByKey,
    morphologyGroupByKey,
    phenomena,
  };
}

/** 将前 N 个静态单元的 L7 PhraseArtifact 投影为统一全局字符坐标索引，消除相邻单元上下文重叠重复。 */
export function buildL7CorpusIndex(
  preparedText: string,
  unitEntries: { plan: AnalysisUnit; update: UnitUpdate }[],
): L7CorpusIndex {
  const chars = Array.from(preparedText);
  const unitProjections = unitEntries.map(({ plan, update }, unitIndex) =>
    projectUnitL7(chars, plan, update, unitIndex),
  );
  return assembleL7CorpusIndex(unitProjections, { includePhenomena: true });
}

function buildPhenomenonCatalog(data: {
  tokenIdentities: GlobalTokenIdentity[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  bunsetsu: GlobalBunsetsu[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  clauses: GlobalClause[];
  caseRelations: GlobalCaseRelation[];
}): Record<PhenomenonCategory, PhenomenonItem[]> {
  const multi_range_clause: PhenomenonItem[] = data.clauses
    .filter((c) => c.globalTextRanges.length > 1)
    .map((c) => ({
      id: c.globalKey,
      category: "multi_range_clause",
      unitIndex: c.unitIndex,
      globalRange: c.globalTextRanges[0],
      title: c.segments.join(" … "),
      subtitle: `${c.globalTextRanges.length} 段非连续区间`,
      badge: CLAUSE_KIND_META[c.kind]?.short ?? "小句",
    }));

  const reconstructed_sentence: PhenomenonItem[] = data.logicalSentences
    .filter((ls) => ls.reconstructed)
    .map((ls) => ({
      id: ls.globalKey,
      category: "reconstructed_sentence",
      unitIndex: ls.unitIndex,
      globalRange: ls.globalTextRanges[0] ?? ls.globalRange,
      title: ls.surface.slice(0, 42),
      subtitle: ls.diagnostics.map((d) => DIAGNOSTIC_LABELS[d] ?? d).join("；") || "跨界重整",
      badge: `${ls.bunsetsuGlobalKeys.length} 文节`,
    }));

  const fixed_group: PhenomenonItem[] = data.fixedGroups.map((fg) => ({
    id: fg.globalKey,
    category: "fixed_group",
    unitIndex: fg.unitIndex,
    globalRange: fg.globalRange,
    title: fg.surface,
    subtitle: FIXED_GROUP_LABELS[fg.groupKind]?.label ?? "固定表达",
    badge: FIXED_GROUP_LABELS[fg.groupKind]?.label ?? "固定表达",
  }));

  const word_formation: PhenomenonItem[] = data.wordFormations.map((wf) => ({
    id: wf.globalKey,
    category: "word_formation",
    unitIndex: wf.unitIndex,
    globalRange: wf.globalRange,
    title: wf.surface,
    subtitle: `→ ${formatPosChinese(wf.overall_identity.ud_pos, wf.overall_identity.subkind)}`,
    badge: WORD_FORMATION_META[wf.kind]?.short ?? "构词",
  }));

  const compound_case: PhenomenonItem[] = data.caseRelations
    .filter((cr) => cr.marker_kind === "compound_case" || cr.role === "quote_complement")
    .map((cr) => ({
      id: cr.globalKey,
      category: "compound_case",
      unitIndex: cr.unitIndex,
      globalRange: cr.globalArgumentRange,
      title: `${cr.argumentSurface}【${cr.marker_surface}】→ ${cr.predicateSurface}`,
      subtitle: `${CASE_MARKER_KIND_LABELS[cr.marker_kind]} · ${CASE_ROLE_META[cr.role].label}`,
      badge: CASE_ROLE_META[cr.role].short,
    }));

  const candidate_identity: PhenomenonItem[] = data.tokenIdentities
    .filter((ti) => ti.identity.status === "candidate")
    .map((ti) => ({
      id: `cand:${ti.unitId}:${ti.morpheme_index}`,
      category: "candidate_identity",
      unitIndex: ti.unitIndex,
      globalRange: ti.globalRange,
      title: ti.surface,
      subtitle: `主选 ${formatPosChinese(ti.identity.ud_pos, ti.identity.subkind)} / 备选 ${ti.identity.candidate_identities.map(([p, s]) => formatPosChinese(p, s)).join("、")}`,
      badge: formatPosChinese(ti.identity.ud_pos, ti.identity.subkind),
    }));

  const bunsetsu_adjustment: PhenomenonItem[] = data.bunsetsu
    .filter((b) => b.adjustments.length > 0)
    .map((b) => ({
      id: b.globalKey,
      category: "bunsetsu_adjustment",
      unitIndex: b.unitIndex,
      globalRange: b.globalRange,
      title: b.surface,
      subtitle: b.adjustments.map((a) => ADJUSTMENT_LABELS[a] ?? a).join("；"),
      badge: b.dep_label ? resolveDepLabelMeta(b.dep_label).name : "调整",
    }));

  const quote_scope: PhenomenonItem[] = data.quoteScopes.map((qs) => ({
    id: qs.globalKey,
    category: "quote_scope",
    unitIndex: qs.unitIndex,
    globalRange: qs.globalRange,
    title: qs.surface.slice(0, 38),
    subtitle: `嵌套深度 ${qs.depth}`,
    badge: QUOTE_SCOPE_META[qs.kind]?.short ?? "引号域",
  }));

  return {
    multi_range_clause,
    reconstructed_sentence,
    fixed_group,
    word_formation,
    compound_case,
    candidate_identity,
    bunsetsu_adjustment,
    quote_scope,
  };
}

/** 提取指定段落字符区间内的全部 L7 结构对象。 */
export function sliceParagraphL7(index: L7CorpusIndex, paraRange: CharRange): ParagraphL7Slice {
  const bunsetsu = index.bunsetsu.filter((b) => overlaps(b.globalRange, paraRange));
  const bunsetsuKeySet = new Set(bunsetsu.map((b) => b.globalKey));
  return {
    bunsetsu,
    clauses: index.clauses.filter((c) => c.globalTextRanges.some((r) => overlaps(r, paraRange))),
    phrases: index.phrases.filter((p) => overlaps(p.globalRange, paraRange)),
    quoteScopes: index.quoteScopes.filter((q) => overlaps(q.globalRange, paraRange)),
    wordFormations: index.wordFormations.filter((w) => overlaps(w.globalRange, paraRange)),
    fixedGroups: index.fixedGroups.filter((f) => overlaps(f.globalRange, paraRange)),
    modifications: index.modifications.filter(
      (m) => overlaps(m.globalModifierRange, paraRange) || overlaps(m.globalHeadRange, paraRange),
    ),
    caseRelations: index.caseRelations.filter(
      (cr) =>
        overlaps(cr.globalArgumentRange, paraRange)
        || (cr.globalPredicateRange ? overlaps(cr.globalPredicateRange, paraRange) : false),
    ),
    coordinations: (index.coordinations ?? []).filter(
      (c) => bunsetsuKeySet.has(c.leftGlobalKey) || bunsetsuKeySet.has(c.rightGlobalKey),
    ),
    logicalSentences: index.logicalSentences.filter((ls) =>
      ls.globalTextRanges.some((r) => overlaps(r, paraRange)),
    ),
    constructions: (index.constructions ?? []).filter((co) =>
      overlaps(co.fullSpanRange, paraRange),
    ),
    clauseRelations: (index.clauseRelations ?? []).filter((cr) =>
      overlaps(cr.markerRange, paraRange),
    ),
    relationExplanations: (index.relationExplanations ?? []).filter((re) =>
      overlaps(re.fullSpanRange, paraRange),
    ),
    suppressedRelations: (index.suppressedRelations ?? []).filter((sr) =>
      overlaps(sr.globalRepresentativeRange, paraRange),
    ),
    morphologyGroups: (index.morphologyGroups ?? []).filter((mg) =>
      overlaps(mg.charRange, paraRange),
    ),
  };
}
