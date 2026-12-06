import type { AnalysisUnit, UnitUpdate } from "../session";
import {
  projectUnitClauseRelations,
  projectUnitConstructions,
  projectUnitMorphologyGroups,
  projectUnitRelationExplanations,
  type GlobalClauseRelationRef,
  type GlobalConstructionOccurrence,
  type GlobalMorphologyGroup,
  type GlobalRelationExplanation,
} from "../construction/model.ts";
import type {
  BasicCaseRelation,
  CoordinationLink,
  LogicalSentence,
  ModificationRelation,
  MorphemeToken,
  NormalizedBunsetsu,
  PhraseArtifact,
  PhraseUnit,
  QuoteScope,
  SyntacticClause,
  TokenIdentity,
  UnifiedDocument,
  WordFormationUnit,
} from "../../types/nlp";
import {
  ADJUSTMENT_LABELS,
  CASE_MARKER_KIND_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  COORDINATION_EDGE_META,
  DIAGNOSTIC_LABELS,
  FIXED_GROUP_LABELS,
  INDEPENDENT_ROLE_META,
  MODIFICATION_META,
  PHRASE_KIND_META,
  QUOTE_SCOPE_META,
  ROOT_ROLE_META,
  WORD_FORMATION_META,
  formatPosChinese,
  resolveDepLabelMeta,
  type ClauseKind,
  type IndependentMarkerKind,
  type ModificationMethod,
  type PhraseKind,
} from "./taxonomy.ts";

export type CharRange = [number, number];

export interface GlobalTokenIdentity extends TokenIdentity {
  unitId: string;
  unitIndex: number;
  globalRange: CharRange;
  surface: string;
  morpheme: MorphemeToken | null;
  cType: string;
  cForm: string;
}

export interface GlobalWordFormation extends WordFormationUnit {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalSubTokenLevels: CharRange[][];
  surface: string;
}

export interface GlobalBunsetsu extends NormalizedBunsetsu {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalHeadRange: CharRange;
  /** 剔除末尾标点后的功能附属区间（与主辞区间严格互斥）。 */
  globalAttachmentRange: CharRange | null;
  surface: string;
  headSurface: string;
  headBaseSurface: string;
  attachmentSurface: string;
  targetGlobalKey: string | null;
  constituentRanges: CharRange[];
  constituentMarkerRanges: CharRange[];
  constituentSurface: string;
}

export interface GlobalQuoteScope extends QuoteScope {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalInnerRange: CharRange;
  parentGlobalKey: string | null;
  surface: string;
}

export interface GlobalLogicalSentence extends LogicalSentence {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  globalRange: CharRange;
  globalTextRanges: CharRange[];
  bunsetsuGlobalKeys: string[];
  rootGlobalKey: string | null;
  surface: string;
}

export interface GlobalClause extends SyntacticClause {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  logicalSentenceGlobalKey: string | null;
  quoteScopeGlobalKey: string | null;
  parentGlobalKey: string | null;
  headGlobalKey: string;
  memberGlobalKeys: string[];
  globalTextRanges: CharRange[];
  globalRange: CharRange;
  segments: string[];
}

export interface GlobalPhrase extends PhraseUnit {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  headGlobalKey: string;
  memberGlobalKeys: string[];
  childGlobalKeys: string[];
  globalRange: CharRange;
  surface: string;
}

export interface GlobalModification extends ModificationRelation {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  modifierGlobalKey: string;
  headGlobalKey: string;
  globalModifierRange: CharRange;
  globalHeadRange: CharRange;
  globalModifierAnchorRange: CharRange;
  globalHeadAnchorRange: CharRange;
  fullModifierRanges: CharRange[];
  markerRanges: CharRange[];
  modifierSurface: string;
  fullModifierSurface: string;
  headSurface: string;
}

export interface GlobalCaseRelation extends BasicCaseRelation {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  argumentBunsetsuGlobalKey: string;
  argumentPhraseGlobalKey: string | null;
  predicateBunsetsuGlobalKey: string | null;
  clauseGlobalKey: string | null;
  globalArgumentRange: CharRange;
  globalArgumentAnchorRange: CharRange;
  fullArgumentRanges: CharRange[];
  markerRanges: CharRange[];
  globalPredicateRange: CharRange | null;
  argumentSurface: string;
  fullArgumentSurface: string;
  predicateSurface: string;
}

export interface GlobalCoordination extends CoordinationLink {
  unitId: string;
  unitIndex: number;
  globalKey: string;
  leftGlobalKey: string;
  rightGlobalKey: string;
  phraseGlobalKey: string | null;
}

export interface GlobalFixedGroup {
  globalKey: string;
  unitId: string;
  unitIndex: number;
  headMorphemeIndex: number;
  groupKind: string;
  surface: string;
  globalRange: CharRange;
}

export interface UnitSummary {
  index: number;
  unitId: string;
  anchorRange: CharRange;
  contextOffset: number;
  preview: string;
  counts: {
    tokens: number;
    bunsetsu: number;
    clauses: number;
    phrases: number;
    modifications: number;
    caseRelations: number;
    wordFormations: number;
    quoteScopes: number;
    reconstructedSentences: number;
  };
}

export type PhenomenonCategory =
  | "multi_range_clause"
  | "reconstructed_sentence"
  | "fixed_group"
  | "word_formation"
  | "compound_case"
  | "candidate_identity"
  | "bunsetsu_adjustment"
  | "quote_scope";

export interface PhenomenonItem {
  id: string;
  category: PhenomenonCategory;
  unitIndex: number;
  globalRange: CharRange;
  title: string;
  subtitle: string;
  badge: string;
}

export interface L7CorpusIndex {
  endOffset: number;
  units: UnitSummary[];
  tokenIdentities: GlobalTokenIdentity[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  bunsetsu: GlobalBunsetsu[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  clauses: GlobalClause[];
  phrases: GlobalPhrase[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  constructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
  bunsetsuByKey: Map<string, GlobalBunsetsu>;
  clauseByKey: Map<string, GlobalClause>;
  phraseByKey: Map<string, GlobalPhrase>;
  scopeByKey: Map<string, GlobalQuoteScope>;
  sentenceByKey: Map<string, GlobalLogicalSentence>;
  constructionByKey?: Map<string, GlobalConstructionOccurrence>;
  relationByKey?: Map<string, GlobalRelationExplanation>;
  morphologyGroupByKey?: Map<string, GlobalMorphologyGroup>;
  phenomena: Record<PhenomenonCategory, PhenomenonItem[]>;
}

export interface L7FocusContext {
  range: CharRange;
  unitIndex: number;
  tokens: GlobalTokenIdentity[];
  primaryToken: GlobalTokenIdentity | null;
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  bunsetsu: GlobalBunsetsu | null;
  bunsetsuAncestors: GlobalBunsetsu[];
  bunsetsuChildren: GlobalBunsetsu[];
  phrases: GlobalPhrase[];
  clauses: GlobalClause[];
  quoteScopes: GlobalQuoteScope[];
  logicalSentence: GlobalLogicalSentence | null;
  outgoingCase: GlobalCaseRelation[];
  incomingCase: GlobalCaseRelation[];
  outgoingMods: GlobalModification[];
  incomingMods: GlobalModification[];
  outgoingCoords?: GlobalCoordination[];
}

export interface ParagraphL7Slice {
  bunsetsu: GlobalBunsetsu[];
  clauses: GlobalClause[];
  phrases: GlobalPhrase[];
  quoteScopes: GlobalQuoteScope[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  logicalSentences: GlobalLogicalSentence[];
  constructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
}

function sliceText(chars: string[], range: CharRange): string {
  const start = Math.max(0, Math.min(chars.length, range[0]));
  const end = Math.max(start, Math.min(chars.length, range[1]));
  return chars.slice(start, end).join("");
}

function overlaps(a: CharRange, b: CharRange): boolean {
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
const NOMINAL_POS = new Set(["NOUN", "PROPN", "PRON", "NUM"]);
const UTTERANCE_BREAK_RE = /[。！？…\.]{2,}|[。！？]/;

function isCommaSeparatedCoordinatingAdvcl(b: GlobalBunsetsu): boolean {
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

/** 单单元局部坐标到全局坐标的 L7 投影缓存单元，供增量会话索引按单元复用。 */
export interface L7UnitProjection {
  unitId: string;
  unitIndex: number;
  anchorEnd: number;
  summary: UnitSummary;
  tokenIdentities: GlobalTokenIdentity[];
  wordFormations: GlobalWordFormation[];
  fixedGroups: GlobalFixedGroup[];
  /** 仅归属本单元 anchor 的文节列表（去重后）。 */
  bunsetsu: GlobalBunsetsu[];
  /** 包含上下文窗口在内的本单元全部文节，用于跨界引用查表。 */
  allBunsetsu: GlobalBunsetsu[];
  quoteScopes: GlobalQuoteScope[];
  allQuoteScopes: GlobalQuoteScope[];
  logicalSentences: GlobalLogicalSentence[];
  allLogicalSentences: GlobalLogicalSentence[];
  clauses: GlobalClause[];
  allClauses: GlobalClause[];
  phrases: GlobalPhrase[];
  allPhrases: GlobalPhrase[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  constructions?: GlobalConstructionOccurrence[];
  allConstructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
  allRelationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
  allMorphologyGroups?: GlobalMorphologyGroup[];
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
    morphologyGroups: (index.morphologyGroups ?? []).filter((mg) =>
      overlaps(mg.charRange, paraRange),
    ),
  };
}

/** 根据当前激活的全局字符范围解析完整 L7 焦点上下文。 */
export function resolveL7Focus(index: L7CorpusIndex, range: CharRange): L7FocusContext | null {
  const tokens = index.tokenIdentities.filter((ti) => overlaps(ti.globalRange, range));
  const bunsetsu = index.bunsetsu.find((b) => overlaps(b.globalRange, range)) ?? null;
  if (!tokens.length && !bunsetsu) return null;

  const unitIndex = bunsetsu?.unitIndex ?? tokens[0]?.unitIndex ?? 0;

  // 主选词元优先取实词或 SEM_HEAD
  const primaryToken =
    tokens.find((t) => t.bunsetu_position === "SEM_HEAD")
    ?? tokens.find((t) => !["PUNCT", "SYM"].includes(t.identity.ud_pos))
    ?? tokens[0]
    ?? null;

  const wordFormations = index.wordFormations.filter((wf) => overlaps(wf.globalRange, range));
  const fixedGroups = index.fixedGroups.filter((fg) => overlaps(fg.globalRange, range));

  // 文节祖先链（到 ROOT）与直接子文节
  const bunsetsuAncestors: GlobalBunsetsu[] = [];
  if (bunsetsu) {
    const seen = new Set<string>([bunsetsu.globalKey]);
    let cur = bunsetsu.targetGlobalKey;
    while (cur && !seen.has(cur)) {
      seen.add(cur);
      const next = index.bunsetsuByKey.get(cur);
      if (!next) break;
      bunsetsuAncestors.push(next);
      cur = next.targetGlobalKey;
    }
  }
  const bunsetsuChildren = bunsetsu
    ? index.bunsetsu.filter((b) => b.targetGlobalKey === bunsetsu.globalKey)
    : [];

  // 包含当前范围的闭合词组（由内到外）
  const phrases = index.phrases
    .filter((ph) => overlaps(ph.globalRange, range))
    .sort((a, b) => (a.globalRange[1] - a.globalRange[0]) - (b.globalRange[1] - b.globalRange[0]));

  // 包含当前文节或范围的小句（由内到外）
  const clauses = index.clauses
    .filter((c) =>
      (bunsetsu && c.memberGlobalKeys.includes(bunsetsu.globalKey))
      || c.globalTextRanges.some((r) => overlaps(r, range)),
    )
    .sort((a, b) => (a.globalRange[1] - a.globalRange[0]) - (b.globalRange[1] - b.globalRange[0]));

  // 嵌套引号/括号域（由内到外）
  const quoteScopes = index.quoteScopes
    .filter((q) => overlaps(q.globalRange, range))
    .sort((a, b) => b.depth - a.depth);

  // 所属逻辑句
  const logicalSentence =
    (clauses[0]?.logicalSentenceGlobalKey ? index.sentenceByKey.get(clauses[0].logicalSentenceGlobalKey) : null)
    ?? (bunsetsu ? index.logicalSentences.find((ls) => ls.bunsetsuGlobalKeys.includes(bunsetsu.globalKey)) : null)
    ?? index.logicalSentences.find((ls) => ls.globalTextRanges.some((r) => overlaps(r, range)))
    ?? null;

  // 格依存：出边（作为论元）与入边（作为谓语）
  const outgoingCase = bunsetsu
    ? index.caseRelations.filter(
        (cr) =>
          cr.argumentBunsetsuGlobalKey === bunsetsu.globalKey
          || phrases.some((ph) => ph.globalKey === cr.argumentPhraseGlobalKey && ph.headGlobalKey === bunsetsu.globalKey),
      )
    : [];
  const incomingCase = bunsetsu
    ? index.caseRelations.filter((cr) => cr.predicateBunsetsuGlobalKey === bunsetsu.globalKey)
    : [];

  // 修饰关系：出边（作为修饰语）与入边（作为被修饰中心）
  const outgoingMods = bunsetsu
    ? index.modifications.filter((m) => m.modifierGlobalKey === bunsetsu.globalKey)
    : [];
  const incomingMods = bunsetsu
    ? index.modifications.filter((m) => m.headGlobalKey === bunsetsu.globalKey)
    : [];
  const outgoingCoords = bunsetsu
    ? (index.coordinations ?? []).filter((c) => c.leftGlobalKey === bunsetsu.globalKey)
    : [];

  return {
    range,
    unitIndex,
    tokens,
    primaryToken,
    wordFormations,
    fixedGroups,
    bunsetsu,
    bunsetsuAncestors,
    bunsetsuChildren,
    phrases,
    clauses,
    quoteScopes,
    logicalSentence,
    outgoingCase,
    incomingCase,
    outgoingMods,
    incomingMods,
    outgoingCoords,
  };
}

/**
 * 解析正文片段在当前激活逻辑句（本句）内可悬浮预览的文节字符范围。
 * 未激活任何逻辑句或悬停片段不属于当前逻辑句时返回 null，限制预览仅限本句。
 */
export function resolveSentenceHoverPreviewRange(params: {
  activeSentence: GlobalLogicalSentence | null | undefined;
  slice: ParagraphL7Slice | null | undefined;
  partRange: CharRange;
}): CharRange | null {
  const { activeSentence, slice, partRange } = params;
  if (!activeSentence || !slice) return null;
  const bunsetsu = slice.bunsetsu.find(
    (b) => b.globalRange[0] < partRange[1] && partRange[0] < b.globalRange[1],
  );
  if (!bunsetsu) return null;
  return activeSentence.bunsetsuGlobalKeys.includes(bunsetsu.globalKey)
    ? bunsetsu.globalRange
    : null;
}

/**
 * 为指向同一目标的多条入边计算水平落点坐标：
 * 严格围绕目标中心对称紧凑分布，既保持可区分度，又避免偏移至语素首尾或超出边界。
 */
export function distributeCenteredOffsets(
  centerX: number,
  targetWidth: number,
  count: number,
  options: { stepPx: number; maxSpanPx: number; maxWidthRatio: number },
): number[] {
  if (count <= 0) return [];
  if (count === 1) return [centerX];
  const safeWidth = Math.max(0, targetWidth);
  const maxAllowedSpan = Math.min(options.maxSpanPx, safeWidth * options.maxWidthRatio);
  const span = Math.min(maxAllowedSpan, (count - 1) * options.stepPx);
  if (span <= 0.1) return Array.from({ length: count }, () => centerX);
  const startX = centerX - span / 2;
  const step = span / (count - 1);
  return Array.from({ length: count }, (_, idx) => startX + idx * step);
}

export interface ArcPillSpec {
  label: string;
  fontSize: number;
  pillW: number;
  pillH: number;
}

const COMPACT_ROLE_CHAR: Record<string, string> = {
  主语: "主",
  主从: "主",
  主题: "题",
  直宾: "宾",
  补从: "补",
  对象: "对",
  斜格: "斜",
  复格: "复",
  领格: "领",
  修饰: "修",
  副修: "副",
  形修: "形",
  名修: "名",
  连体: "定",
  连体句: "定",
  状语: "状",
  状修: "状",
  引用: "引",
  并列: "并",
  限定: "限",
  复合: "合",
  未知关联: "未",
  关联: "关",
  感叹: "叹",
  填充: "填",
  插入: "插",
  呼语: "呼",
  话语: "话",
  句根: "根",
};

export function estimateArcTextWidth(text: string, fontSize = 9.2): number {
  let width = 0;
  for (const ch of text) {
    width += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.56;
  }
  return Math.ceil(width);
}

/**
 * 依据弧线水平净跨度（|x2 - x1|）自适应调整标签文案与字号，防止短跨度胶囊向两侧溢出竖线。
 */
export function fitArcPillLabel(params: {
  fullLabel: string;
  roleShort: string;
  spanPx: number;
  baseFontSize?: number;
}): ArcPillSpec {
  const baseFont = params.baseFontSize ?? 9.2;
  const maxAllowed = Math.max(0, params.spanPx - 2);
  const candidates: ArcPillSpec[] = [
    {
      label: params.fullLabel,
      fontSize: baseFont,
      pillW: Math.max(22, estimateArcTextWidth(params.fullLabel, baseFont) + 10),
      pillH: 15,
    },
    {
      label: params.fullLabel,
      fontSize: 8.2,
      pillW: Math.max(18, estimateArcTextWidth(params.fullLabel, 8.2) + 6),
      pillH: 14,
    },
  ];
  if (params.roleShort && params.roleShort !== params.fullLabel) {
    const midFont = Math.min(8.8, baseFont);
    candidates.push(
      {
        label: params.roleShort,
        fontSize: midFont,
        pillW: Math.max(18, estimateArcTextWidth(params.roleShort, midFont) + 6),
        pillH: 14.5,
      },
      {
        label: params.roleShort,
        fontSize: 8.0,
        pillW: Math.max(15, estimateArcTextWidth(params.roleShort, 8.0) + 4),
        pillH: 13.5,
      },
    );
  }
  const singleChar = COMPACT_ROLE_CHAR[params.roleShort] ?? Array.from(params.roleShort || params.fullLabel)[0] ?? "・";
  candidates.push(
    {
      label: singleChar,
      fontSize: 8.2,
      pillW: Math.max(13, estimateArcTextWidth(singleChar, 8.2) + 4),
      pillH: 13.5,
    },
    {
      label: singleChar,
      fontSize: 7.4,
      pillW: Math.max(11, estimateArcTextWidth(singleChar, 7.4) + 3),
      pillH: 12.5,
    },
  );

  for (const cand of candidates) {
    if (cand.pillW <= maxAllowed) return cand;
  }
  return candidates[candidates.length - 1];
}

export interface CrossLineProxyLayoutInput {
  x2: number;
  containerWidth: number;
  srcHeadSurface: string;
  fullLabel: string;
  roleShort: string;
  baseFontSize?: number;
  marginPx?: number;
}

export interface CrossLineProxyLayoutResult {
  side: "left" | "right";
  chipLabel: string;
  chipX: number;
  chipW: number;
  chipH: number;
  chipFontSize: number;
  chipConnX: number;
  pillSpec: ArcPillSpec;
  pillX: number;
  occMinX: number;
  occMaxX: number;
}

/** 截断过长的跨行代理出发词文本，保留完整原文用于悬停提示。 */
export function truncateProxySourceLabel(surface: string, maxChars = 7): string {
  const clean = surface.trim();
  if (!clean) return "前项";
  const chars = Array.from(clean);
  if (chars.length <= maxChars) return clean;
  return `${chars.slice(0, Math.max(1, maxChars - 1)).join("")}…`;
}

/**
 * 计算跨行关系在目标主辞上方的本地代理布局（出发词胶囊 + 关系标签 + 实线转角连线）：
 * - 优先放在目标主辞左侧（符合日语左向修饰/论元顺序）；
 * - 若目标靠近行首导致左侧空间不足，则自动翻转至目标主辞右侧；
 * - 极窄宽度下优先压缩关系标签并限制在容器安全边距内。
 */
export function layoutCrossLineProxyArc(
  params: CrossLineProxyLayoutInput,
): CrossLineProxyLayoutResult {
  const baseFont = params.baseFontSize ?? 9.2;
  const margin = params.marginPx ?? 4;
  const chipLabel = truncateProxySourceLabel(params.srcHeadSurface, 7);
  const chipFontSize = baseFont;
  const chipH = 16;
  const chipW = Math.max(24, estimateArcTextWidth(chipLabel, chipFontSize) + 10);
  const gapChipPill = 7;
  const gapPillDrop = 6;

  let pillSpec = fitArcPillLabel({
    fullLabel: params.fullLabel,
    roleShort: params.roleShort,
    spanPx: Number.POSITIVE_INFINITY,
    baseFontSize: baseFont,
  });

  const safeWidth = Math.max(params.containerWidth, params.x2 + margin);
  const availLeft = Math.max(0, params.x2 - margin);
  const availRight = Math.max(0, safeWidth - margin - params.x2);
  const fullArmSpan = chipW + gapChipPill + pillSpec.pillW + gapPillDrop;

  let side: "left" | "right";
  if (availLeft >= fullArmSpan) {
    side = "left";
  } else if (availRight >= fullArmSpan) {
    side = "right";
  } else {
    side = availLeft >= availRight ? "left" : "right";
    const maxSideAvail = side === "left" ? availLeft : availRight;
    const pillBudget = Math.max(12, maxSideAvail - chipW - gapChipPill - gapPillDrop);
    pillSpec = fitArcPillLabel({
      fullLabel: params.fullLabel,
      roleShort: params.roleShort,
      spanPx: pillBudget + 2,
      baseFontSize: baseFont,
    });
  }

  let chipX: number;
  let chipConnX: number;
  let pillX: number;

  if (side === "left") {
    const rawChipX = params.x2 - gapPillDrop - pillSpec.pillW - gapChipPill - chipW;
    chipX = Math.max(margin, rawChipX);
    chipConnX = chipX + chipW;
    const idealPillX = params.x2 - gapPillDrop - pillSpec.pillW / 2;
    const minPillX = chipConnX + 3 + pillSpec.pillW / 2;
    pillX = rawChipX >= margin ? idealPillX : Math.max(minPillX, (chipConnX + params.x2) / 2);
  } else {
    const maxRightEdge = safeWidth - margin;
    const idealChipX = params.x2 + gapPillDrop + pillSpec.pillW + gapChipPill;
    chipX = Math.min(Math.max(margin, maxRightEdge - chipW), idealChipX);
    chipConnX = chipX;
    const idealPillX = params.x2 + gapPillDrop + pillSpec.pillW / 2;
    const maxPillX = chipConnX - 3 - pillSpec.pillW / 2;
    pillX = idealChipX + chipW <= maxRightEdge ? idealPillX : Math.min(maxPillX, (params.x2 + chipConnX) / 2);
  }

  const occMinX = Math.min(params.x2, chipX, pillX - pillSpec.pillW / 2);
  const occMaxX = Math.max(params.x2, chipX + chipW, pillX + pillSpec.pillW / 2);

  return {
    side,
    chipLabel,
    chipX,
    chipW,
    chipH,
    chipFontSize,
    chipConnX,
    pillSpec,
    pillX,
    occMinX,
    occMaxX,
  };
}

export interface ArcEndpointInput {
  key: string;
  srcNodeKey: string;
  tgtNodeKey: string;
  srcCenterX: number;
  srcWidth: number;
  tgtCenterX: number;
  tgtWidth: number;
}

/**
 * 为同一节点上的入边与出边分配起止横坐标：
 * - 当节点同时存在左侧连边与右侧连边时，左右侧端口分居节点中心两侧，使首尾相邻弧线互不重叠；
 * - 同一侧多条连边按外长内短顺序排列，避免竖线相互交叉。
 */
export function assignArcEndpointAnchors(
  edges: ArcEndpointInput[],
  options: { stepPx: number; maxSpanPx: number; maxWidthRatio: number } = {
    stepPx: 3.8,
    maxSpanPx: 11,
    maxWidthRatio: 0.38,
  },
): Map<string, { x1: number; x2: number }> {
  interface Port {
    edgeKey: string;
    role: "src" | "tgt";
    otherX: number;
  }
  const nodeMeta = new Map<string, { centerX: number; width: number; ports: Port[] }>();
  const ensureNode = (key: string, centerX: number, width: number) => {
    let entry = nodeMeta.get(key);
    if (!entry) {
      entry = { centerX, width, ports: [] };
      nodeMeta.set(key, entry);
    }
    return entry;
  };

  for (const e of edges) {
    ensureNode(e.srcNodeKey, e.srcCenterX, e.srcWidth).ports.push({
      edgeKey: e.key,
      role: "src",
      otherX: e.tgtCenterX,
    });
    ensureNode(e.tgtNodeKey, e.tgtCenterX, e.tgtWidth).ports.push({
      edgeKey: e.key,
      role: "tgt",
      otherX: e.srcCenterX,
    });
  }

  const out = new Map<string, { x1: number; x2: number }>();
  for (const e of edges) {
    out.set(e.key, { x1: e.srcCenterX, x2: e.tgtCenterX });
  }

  const assignPort = (port: Port, x: number) => {
    const pair = out.get(port.edgeKey);
    if (!pair) return;
    if (port.role === "src") pair.x1 = x;
    else pair.x2 = x;
  };

  const distributeInterval = (startX: number, endX: number, count: number): number[] => {
    if (count <= 0) return [];
    if (count === 1) return [(startX + endX) / 2];
    const step = (endX - startX) / (count - 1);
    return Array.from({ length: count }, (_, idx) => startX + idx * step);
  };

  for (const node of nodeMeta.values()) {
    const leftPorts = node.ports
      .filter((p) => p.otherX < node.centerX - 0.5)
      .sort((a, b) => b.otherX - a.otherX);
    const rightPorts = node.ports
      .filter((p) => p.otherX > node.centerX + 0.5)
      .sort((a, b) => b.otherX - a.otherX);
    const centerPorts = node.ports.filter(
      (p) => p.otherX >= node.centerX - 0.5 && p.otherX <= node.centerX + 0.5,
    );

    if (leftPorts.length > 0 && rightPorts.length > 0 && centerPorts.length === 0) {
      const halfBand = Math.max(
        1.8,
        Math.min(options.maxSpanPx / 2, Math.max(0, node.width) * options.maxWidthRatio * 0.5),
      );
      const gapHalf = Math.min(2.2, Math.max(1.4, halfBand * 0.42));
      const leftSpan = Math.min(Math.max(0, halfBand - gapHalf), Math.max(0, leftPorts.length - 1) * options.stepPx);
      const leftXs =
        leftPorts.length === 1
          ? [node.centerX - gapHalf]
          : distributeInterval(node.centerX - gapHalf - leftSpan, node.centerX - gapHalf, leftPorts.length);
      leftPorts.forEach((p, idx) => assignPort(p, leftXs[idx] ?? node.centerX - gapHalf));

      const rightSpan = Math.min(Math.max(0, halfBand - gapHalf), Math.max(0, rightPorts.length - 1) * options.stepPx);
      const rightXs =
        rightPorts.length === 1
          ? [node.centerX + gapHalf]
          : distributeInterval(node.centerX + gapHalf, node.centerX + gapHalf + rightSpan, rightPorts.length);
      rightPorts.forEach((p, idx) => assignPort(p, rightXs[idx] ?? node.centerX + gapHalf));
    } else {
      const ordered = [...leftPorts, ...centerPorts, ...rightPorts];
      const xs = distributeCenteredOffsets(node.centerX, node.width, ordered.length, options);
      ordered.forEach((p, idx) => assignPort(p, xs[idx] ?? node.centerX));
    }
  }

  return out;
}

export interface TopArcLayoutInput {
  key: string;
  lineIndex: number;
  x1: number;
  x2: number;
  pillW: number;
  crossLine?: boolean;
}

/**
 * 为文字上方正交弧线分配高度层级（lane）：
 * - 同一视觉行内，先排同线弧线（短跨度优先，长跨度在外），再排跨行弧线；
 * - 仅当横梁或标签胶囊在水平投影上真实重叠（超过 0.5px 舍入误差）时才升层，
 *   首尾相接的相邻弧线共享同一层高度，确保间距均匀美观。
 */
export function layoutTopArcLanes(items: TopArcLayoutInput[]): Map<string, number> {
  const lanesByKey = new Map<string, number>();
  const byLine = new Map<number, TopArcLayoutInput[]>();
  for (const item of items) {
    const list = byLine.get(item.lineIndex) ?? [];
    list.push(item);
    byLine.set(item.lineIndex, list);
  }

  const OVERLAP_EPSILON = 0.5;

  for (const lineItems of byLine.values()) {
    const prepared = lineItems.map((item) => {
      const leftX = Math.min(item.x1, item.x2);
      const rightX = Math.max(item.x1, item.x2);
      const midX = (item.x1 + item.x2) / 2;
      const occMinX = Math.min(leftX, midX - item.pillW / 2);
      const occMaxX = Math.max(rightX, midX + item.pillW / 2);
      return {
        ...item,
        leftX,
        rightX,
        span: rightX - leftX,
        occMinX,
        occMaxX,
      };
    });

    prepared.sort(
      (a, b) =>
        Number(Boolean(a.crossLine)) - Number(Boolean(b.crossLine))
        || a.span - b.span
        || a.leftX - b.leftX,
    );

    const placed: { occMinX: number; occMaxX: number; lane: number }[] = [];
    for (const item of prepared) {
      let lane = 0;
      while (
        placed.some(
          (p) =>
            p.lane === lane
            && p.occMinX + OVERLAP_EPSILON < item.occMaxX
            && item.occMinX + OVERLAP_EPSILON < p.occMaxX,
        )
      ) {
        lane += 1;
      }
      placed.push({ occMinX: item.occMinX, occMaxX: item.occMaxX, lane });
      lanesByKey.set(item.key, lane);
    }
  }

  return lanesByKey;
}

export type TrayLayerKind = "bunsetsu" | "phrases" | "clauses";

export interface TrayLayoutInput {
  id: string;
  layer: TrayLayerKind;
  lineIndex: number;
  left: number;
  right: number;
}

export interface TrayLayerSpec {
  kind: TrayLayerKind;
  /** 同层内部是否需要防横向冲突；文节层天然互斥，固定单行排布。 */
  collideWithinLayer: boolean;
}

export const DEFAULT_TRAY_LAYER_ORDER: TrayLayerSpec[] = [
  { kind: "bunsetsu", collideWithinLayer: false },
  { kind: "phrases", collideWithinLayer: true },
  { kind: "clauses", collideWithinLayer: true },
];

/**
 * 按明确层级顺序为文字下方托盘分配轨道：
 * 各层按视觉行独立顺延，仅在启用且该行存在可见元素时占用轨道，层间互不穿插。
 */
export function layoutBottomTrayLanes(
  items: TrayLayoutInput[],
  layerOrder: TrayLayerSpec[] = DEFAULT_TRAY_LAYER_ORDER,
): { lanesById: Map<string, number>; rowCountByLine: Map<number, number> } {
  const lanesById = new Map<string, number>();
  const rowCountByLine = new Map<number, number>();

  const byLine = new Map<number, TrayLayoutInput[]>();
  for (const item of items) {
    const list = byLine.get(item.lineIndex) ?? [];
    list.push(item);
    byLine.set(item.lineIndex, list);
  }

  for (const [lineIndex, lineItems] of byLine.entries()) {
    let rowOffset = 0;
    for (const spec of layerOrder) {
      const layerItems = lineItems.filter((item) => item.layer === spec.kind);
      if (!layerItems.length) continue;

      if (!spec.collideWithinLayer) {
        for (const item of layerItems) {
          lanesById.set(item.id, rowOffset);
        }
        rowOffset += 1;
        continue;
      }

      const placed: { minX: number; maxX: number; lane: number }[] = [];
      let maxLocalLane = 0;
      const OVERLAP_EPSILON = 1;
      for (const item of layerItems) {
        let localLane = 0;
        // 仅在横向存在实质重叠（超过 1px 测量误差）时才防冲突错行，首尾相邻项正常同行显示
        while (
          placed.some(
            (p) =>
              p.lane === localLane
              && p.minX + OVERLAP_EPSILON < item.right
              && item.left + OVERLAP_EPSILON < p.maxX,
          )
        ) {
          localLane += 1;
        }
        placed.push({ minX: item.left, maxX: item.right, lane: localLane });
        lanesById.set(item.id, rowOffset + localLane);
        if (localLane > maxLocalLane) maxLocalLane = localLane;
      }
      rowOffset += maxLocalLane + 1;
    }
    if (rowOffset > 0) {
      rowCountByLine.set(lineIndex, rowOffset);
    }
  }

  return { lanesById, rowCountByLine };
}

/** 统一后的句法关系边（合并格关系、修饰关系与中文文节依存，供句中弧线与结构图共用）。 */
export interface UnifiedSyntaxEdge {
  key: string;
  kind: "case" | "mod" | "coord" | "dep";
  modMethod?: ModificationMethod;
  srcKey: string;
  tgtKey: string;
  srcAnchorRange: CharRange;
  fullSourceRanges: CharRange[];
  markerRanges: CharRange[];
  targetRange: CharRange;
  /** 出发文节主辞表层（供跨行目标端代理胶囊展示）。 */
  srcHeadSurface: string;
  roleShort: string;
  roleFull: string;
  label: string;
  color: string;
  softBg: string;
  border: string;
  /** 出发文节实际视觉角色配色（用于跨行代理出发词胶囊）。 */
  sourceColor: string;
  sourceSoftBg: string;
  sourceBorder: string;
  /** 目标主辞实际视觉角色配色（悬停弧线时保持目标主辞应有颜色）。 */
  targetColor: string;
  targetSoftBg: string;
  dashed: boolean;
  tooltip: string;
  /** 对应的 L9 语法解释对象全局键（供点击弧线/短标签定位右侧完整解释）。 */
  grammarKey?: string;
}

/** 文节统一视觉角色（主辞着色、文节托盘、结构图卡片色条与角色标唯一数据源）。 */
export interface BunsetsuVisualRole {
  roleLabel: string;
  color: string;
  softBg: string;
  border: string;
  isRoot: boolean;
  dashedBottom: boolean;
  hasRole: boolean;
  tooltip: string;
}

/** 感叹、填充词与插入语等独立成分标注（不向其他语素连线，仅展示标签与指向自身的插入箭头）。 */
export interface IndependentSyntaxMarker {
  key: string;
  bunsetsuKey: string;
  anchorRange: CharRange;
  kind: IndependentMarkerKind;
  label: string;
  fullLabel: string;
  color: string;
  softBg: string;
  border: string;
  tooltip: string;
}

const FILLER_HEAD_SURFACES = new Set([
  "えと",
  "えーと",
  "ええと",
  "あの",
  "あのー",
  "あのう",
  "その",
  "そのー",
  "うーん",
  "んー",
]);

/**
 * 判定不属于常规格论元、修饰语或谓语的独立成分（感叹、填充、插入语、独立呼语等）：
 * 这类成分在图中仅展示自身上方标签与指向自身的向下插入箭头，不向其他语素连线。
 */
export function classifyIndependentBunsetsu(
  b: GlobalBunsetsu,
  options: {
    hasOutgoingEdge?: boolean;
    hasIncomingEdge?: boolean;
    quoteScopes?: GlobalQuoteScope[];
  } = {},
): IndependentSyntaxMarker | null {
  if (options.hasOutgoingEdge) return null;
  const pos = b.head_identity.ud_pos;
  if (pos === "PUNCT" || pos === "SYM") return null;
  if (b.is_predicate) return null;

  const hasCaseOrConn =
    b.attachments.case_morpheme_indices.length > 0
    || b.attachments.connective_morpheme_indices.length > 0;
  const hasAux = b.attachments.auxiliary_morpheme_indices.length > 0;

  let kind: IndependentMarkerKind | null = null;

  // 1. 感叹词与填充词（INTJ，不含带引用助词「と」等格关系的成分）
  if (pos === "INTJ" && !hasCaseOrConn) {
    kind =
      b.head_identity.subkind === "filler" || FILLER_HEAD_SURFACES.has(b.headSurface)
        ? "filler"
        : "interjection";
  }

  // 2. 脱离被修饰体言、起犹豫停顿作用的填充化连体词（如「あの、」「その、」「あの......」）
  if (
    !kind
    && (pos === "DET" || (pos === "ADJ" && b.head_identity.subkind === "adnominal"))
    && !hasCaseOrConn
    && !hasAux
    && (!b.dep_label || b.dep_label === "dep" || b.dep_label === "discourse" || !b.targetGlobalKey)
  ) {
    kind = "filler";
  }

  // 3. 话语独立语（非 CCONJ 的 discourse 标注，且无格/接续关系）
  if (!kind && b.dep_label === "discourse" && pos !== "CCONJ" && !hasCaseOrConn) {
    kind = "discourse_standalone";
  }

  // 4. 括号（）或成对破折号――…――内的无外挂插入成分
  if (!kind && options.quoteScopes?.length && b.dep_label !== "ROOT") {
    const innerScope = options.quoteScopes
      .filter(
        (qs) =>
          (qs.kind === "parenthesis" || qs.kind === "dash_insertion")
          && qs.globalRange[0] <= b.globalHeadRange[0]
          && b.globalHeadRange[1] <= qs.globalRange[1],
      )
      .sort((a, bScope) => bScope.depth - a.depth)[0];
    if (
      innerScope
      && !hasCaseOrConn
      && (!b.dep_label || b.dep_label === "dep" || b.dep_label === "parataxis" || b.dep_label === "discourse")
    ) {
      kind = "parenthetical";
    }
  }

  // 5. 显式呼语，或无谓语、无出边且无入边的独立名词呼语/寒暄片段（如「れなちゃん？」「ごめん！」）
  const isBareNominalRootOrOrphan =
    (pos === "NOUN" || pos === "PROPN" || pos === "PRON")
    && !hasCaseOrConn
    && !hasAux
    && b.attachments.final_particle_indices.length === 0
    && !options.hasIncomingEdge
    && (b.dep_label === "vocative"
      || (!b.targetGlobalKey && (!b.dep_label || b.dep_label === "ROOT")));
  if (!kind && (b.dep_label === "vocative" || isBareNominalRootOrOrphan)) {
    kind = "vocative";
  }

  if (!kind) return null;
  const meta = INDEPENDENT_ROLE_META[kind];
  return {
    key: `ind:${b.globalKey}`,
    bunsetsuKey: b.globalKey,
    anchorRange: b.globalHeadRange,
    kind,
    label: meta.short,
    fullLabel: meta.label,
    color: meta.color,
    softBg: meta.softBg,
    border: meta.border,
    tooltip: `${b.surface}：${meta.label}（独立成分，不连接其他语素）`,
  };
}

/**
 * 构建统一句法关系边集合：
 * 1. 优先采用语义更精确的格关系与修饰关系（按 src->tgt 去重）；
 * 2. 区分感叹/填充/插入语/独立呼语为仅带自指插入箭头的独立标记，不向其他语素连线；
 * 3. 对仍未覆盖、非跨句且非标点/符号的文节依存，使用「未知关联」等中文名称兜底；
 * 4. 同时返回每个源文节的主出向边映射 primaryEdgeBySrc 与独立成分映射 independentByKey。
 */
export function buildUnifiedSyntaxEdges(params: {
  bunsetsu: GlobalBunsetsu[];
  caseRelations: GlobalCaseRelation[];
  modifications: GlobalModification[];
  coordinations?: GlobalCoordination[];
  bunsetsuByKey?: Map<string, GlobalBunsetsu>;
  quoteScopes?: GlobalQuoteScope[];
  logicalSentences?: GlobalLogicalSentence[];
  constructions?: GlobalConstructionOccurrence[];
  clauseRelations?: GlobalClauseRelationRef[];
  relationExplanations?: GlobalRelationExplanation[];
}): {
  edges: UnifiedSyntaxEdge[];
  primaryEdgeBySrc: Map<string, UnifiedSyntaxEdge>;
  independentMarkers: IndependentSyntaxMarker[];
  independentByKey: Map<string, IndependentSyntaxMarker>;
} {
  const localMap = new Map<string, GlobalBunsetsu>();
  for (const b of params.bunsetsu) {
    localMap.set(b.globalKey, b);
  }
  const lookupBunsetsu = (key: string): GlobalBunsetsu | undefined =>
    localMap.get(key) ?? params.bunsetsuByKey?.get(key);

  const sentenceByBunsetsuKey = new Map<string, string>();
  if (params.logicalSentences?.length) {
    for (const ls of params.logicalSentences) {
      for (const bk of ls.bunsetsuGlobalKeys) {
        sentenceByBunsetsuKey.set(bk, ls.globalKey);
      }
    }
  }

  const edges: UnifiedSyntaxEdge[] = [];
  const primaryEdgeBySrc = new Map<string, UnifiedSyntaxEdge>();
  const seenPairs = new Set<string>();

  for (const cr of params.caseRelations) {
    if (!cr.globalPredicateRange || !cr.predicateBunsetsuGlobalKey) continue;
    const srcKey = cr.argumentBunsetsuGlobalKey;
    const tgtKey = cr.predicateBunsetsuGlobalKey;
    if (srcKey === tgtKey) continue;
    const pairKey = `${srcKey}->${tgtKey}`;
    if (seenPairs.has(pairKey)) continue;
    const srcBunsetsu = lookupBunsetsu(srcKey);
    const meta = CASE_ROLE_META[cr.role];
    const marker = cr.marker_surface ? ` ${cr.marker_surface}` : "";
    const markerNote = cr.marker_surface
      ? `［${cr.marker_surface}］`
      : cr.marker_kind === "zero_marked"
        ? "［零标记］"
        : "";
    const statusNote = cr.status === "candidate" ? " · 候选" : "";
    const edge: UnifiedSyntaxEdge = {
      key: `edge-case:${cr.globalKey}`,
      kind: "case",
      srcKey,
      tgtKey,
      srcAnchorRange: cr.globalArgumentAnchorRange,
      fullSourceRanges: cr.fullArgumentRanges,
      markerRanges: cr.markerRanges,
      targetRange: cr.globalPredicateRange,
      srcHeadSurface: srcBunsetsu?.headSurface || srcBunsetsu?.surface || cr.argumentSurface,
      roleShort: meta.short,
      roleFull: meta.label,
      label: `${meta.short}${marker}`,
      color: meta.color,
      softBg: meta.softBg,
      border: meta.border,
      sourceColor: meta.color,
      sourceSoftBg: meta.softBg,
      sourceBorder: meta.border,
      targetColor: meta.color,
      targetSoftBg: meta.softBg,
      dashed: cr.marker_kind === "compound_case" || cr.marker_kind === "zero_marked" || cr.status === "candidate",
      tooltip: `${cr.fullArgumentSurface}${markerNote} → ${cr.predicateSurface}（${meta.label}${statusNote}）`,
    };
    edges.push(edge);
    seenPairs.add(pairKey);
    if (!primaryEdgeBySrc.has(srcKey)) primaryEdgeBySrc.set(srcKey, edge);
  }

  for (const m of params.modifications) {
    const srcKey = m.modifierGlobalKey;
    const tgtKey = m.headGlobalKey;
    if (srcKey === tgtKey) continue;
    const pairKey = `${srcKey}->${tgtKey}`;
    if (seenPairs.has(pairKey)) continue;
    const srcBunsetsu = lookupBunsetsu(srcKey);
    const meta = MODIFICATION_META[m.method];
    const marker = m.marker_surface ? ` ${m.marker_surface}` : "";
    const edge: UnifiedSyntaxEdge = {
      key: `edge-mod:${m.globalKey}`,
      kind: "mod",
      modMethod: m.method,
      srcKey,
      tgtKey,
      srcAnchorRange: m.globalModifierAnchorRange,
      fullSourceRanges: m.fullModifierRanges,
      markerRanges: m.markerRanges,
      targetRange: m.globalHeadAnchorRange,
      srcHeadSurface: srcBunsetsu?.headSurface || srcBunsetsu?.surface || m.modifierSurface,
      roleShort: meta.short,
      roleFull: meta.label,
      label: `${meta.short}${marker}`,
      color: meta.color,
      softBg: meta.softBg,
      border: meta.border,
      sourceColor: meta.color,
      sourceSoftBg: meta.softBg,
      sourceBorder: meta.border,
      targetColor: meta.color,
      targetSoftBg: meta.softBg,
      dashed: true,
      tooltip: `${m.fullModifierSurface} → ${m.headSurface}（${meta.label}）`,
    };
    edges.push(edge);
    seenPairs.add(pairKey);
    if (!primaryEdgeBySrc.has(srcKey)) primaryEdgeBySrc.set(srcKey, edge);
  }

  for (const coord of params.coordinations ?? []) {
    const srcKey = coord.leftGlobalKey;
    const tgtKey = coord.rightGlobalKey;
    if (srcKey === tgtKey) continue;
    const pairKey = `${srcKey}->${tgtKey}`;
    if (seenPairs.has(pairKey)) continue;
    const srcBunsetsu = lookupBunsetsu(srcKey);
    const tgtBunsetsu = lookupBunsetsu(tgtKey);
    if (!srcBunsetsu || !tgtBunsetsu) continue;
    const marker = coord.marker_surface ? ` ${coord.marker_surface}` : "";
    const markerNote = coord.marker_surface ? `［${coord.marker_surface}］` : "";
    const edge: UnifiedSyntaxEdge = {
      key: `edge-coord:${coord.globalKey}`,
      kind: "coord",
      srcKey,
      tgtKey,
      srcAnchorRange: srcBunsetsu.globalHeadRange,
      fullSourceRanges: srcBunsetsu.constituentRanges,
      markerRanges: coord.marker_surface ? srcBunsetsu.constituentMarkerRanges : [],
      targetRange: tgtBunsetsu.globalHeadRange,
      srcHeadSurface: srcBunsetsu.headSurface || srcBunsetsu.surface,
      roleShort: COORDINATION_EDGE_META.short,
      roleFull: COORDINATION_EDGE_META.label,
      label: `${COORDINATION_EDGE_META.short}${marker}`,
      color: COORDINATION_EDGE_META.color,
      softBg: COORDINATION_EDGE_META.softBg,
      border: COORDINATION_EDGE_META.border,
      sourceColor: COORDINATION_EDGE_META.color,
      sourceSoftBg: COORDINATION_EDGE_META.softBg,
      sourceBorder: COORDINATION_EDGE_META.border,
      targetColor: COORDINATION_EDGE_META.color,
      targetSoftBg: COORDINATION_EDGE_META.softBg,
      dashed: true,
      tooltip: `${srcBunsetsu.constituentSurface}${markerNote} → ${tgtBunsetsu.headSurface || tgtBunsetsu.surface}（${COORDINATION_EDGE_META.label}）`,
    };
    edges.push(edge);
    seenPairs.add(pairKey);
    if (!primaryEdgeBySrc.has(srcKey)) primaryEdgeBySrc.set(srcKey, edge);
  }

  // 兼容未携带 coordinations 字段的快照或测试夹具：对带并列助词的体言 nmod 回退投射为「并列」箭头
  if (!params.coordinations?.length) {
    for (const b of params.bunsetsu) {
      if (primaryEdgeBySrc.has(b.globalKey)) continue;
      if (!b.targetGlobalKey || (b.dep_label !== "nmod" && b.dep_label !== "conj")) continue;
      if (!NOMINAL_POS.has(b.head_identity.ud_pos) || b.is_predicate) continue;
      const attClean = b.attachmentSurface.replace(/[、。．，！？\s]+$/u, "");
      if (!/^(と|や|やら|なり|だの|とか)$/u.test(attClean)) continue;
      const target = lookupBunsetsu(b.targetGlobalKey);
      if (!target || !NOMINAL_POS.has(target.head_identity.ud_pos)) continue;
      const pairKey = `${b.globalKey}->${target.globalKey}`;
      if (seenPairs.has(pairKey)) continue;
      const edge: UnifiedSyntaxEdge = {
        key: `edge-coord-fallback:${b.globalKey}`,
        kind: "coord",
        srcKey: b.globalKey,
        tgtKey: target.globalKey,
        srcAnchorRange: b.globalHeadRange,
        fullSourceRanges: b.constituentRanges,
        markerRanges: b.constituentMarkerRanges,
        targetRange: target.globalHeadRange,
        srcHeadSurface: b.headSurface || b.surface,
        roleShort: COORDINATION_EDGE_META.short,
        roleFull: COORDINATION_EDGE_META.label,
        label: `${COORDINATION_EDGE_META.short} ${attClean}`,
        color: COORDINATION_EDGE_META.color,
        softBg: COORDINATION_EDGE_META.softBg,
        border: COORDINATION_EDGE_META.border,
        sourceColor: COORDINATION_EDGE_META.color,
        sourceSoftBg: COORDINATION_EDGE_META.softBg,
        sourceBorder: COORDINATION_EDGE_META.border,
        targetColor: COORDINATION_EDGE_META.color,
        targetSoftBg: COORDINATION_EDGE_META.softBg,
        dashed: true,
        tooltip: `${b.constituentSurface}［${attClean}］ → ${target.headSurface || target.surface}（${COORDINATION_EDGE_META.label}）`,
      };
      edges.push(edge);
      seenPairs.add(pairKey);
      primaryEdgeBySrc.set(b.globalKey, edge);
    }
  }

  const incomingTargetKeys = new Set<string>();
  for (const edge of edges) {
    incomingTargetKeys.add(edge.tgtKey);
  }
  for (const b of params.bunsetsu) {
    if (b.targetGlobalKey && b.dep_label && b.dep_label !== "ROOT" && b.dep_label !== "punct") {
      const sSrc = sentenceByBunsetsuKey.get(b.globalKey);
      const sTgt = sentenceByBunsetsuKey.get(b.targetGlobalKey);
      if (!sSrc || !sTgt || sSrc === sTgt) {
        incomingTargetKeys.add(b.targetGlobalKey);
      }
    }
  }

  const independentMarkers: IndependentSyntaxMarker[] = [];
  const independentByKey = new Map<string, IndependentSyntaxMarker>();
  for (const b of params.bunsetsu) {
    if (primaryEdgeBySrc.has(b.globalKey)) continue;
    const marker = classifyIndependentBunsetsu(b, {
      hasOutgoingEdge: false,
      hasIncomingEdge: incomingTargetKeys.has(b.globalKey),
      quoteScopes: params.quoteScopes,
    });
    if (marker) {
      independentMarkers.push(marker);
      independentByKey.set(b.globalKey, marker);
    }
  }

  for (const b of params.bunsetsu) {
    if (independentByKey.has(b.globalKey)) continue;
    if (!b.targetGlobalKey || !b.dep_label || b.dep_label === "ROOT" || b.dep_label === "punct") continue;
    if (b.head_identity.ud_pos === "PUNCT" || b.head_identity.ud_pos === "SYM") continue;
    if (b.globalKey === b.targetGlobalKey) continue;
    if (primaryEdgeBySrc.has(b.globalKey)) continue;
    if (sentenceByBunsetsuKey.size > 0) {
      const srcSent = sentenceByBunsetsuKey.get(b.globalKey);
      const tgtSent = sentenceByBunsetsuKey.get(b.targetGlobalKey);
      if (srcSent && tgtSent && srcSent !== tgtSent) continue;
    }
    const pairKey = `${b.globalKey}->${b.targetGlobalKey}`;
    if (seenPairs.has(pairKey)) continue;
    const target = lookupBunsetsu(b.targetGlobalKey);
    if (!target) continue;
    if (target.head_identity.ud_pos === "PUNCT" || target.head_identity.ud_pos === "SYM") continue;
    const depMeta = resolveDepLabelMeta(b.dep_label);
    const edge: UnifiedSyntaxEdge = {
      key: `edge-dep:${b.globalKey}`,
      kind: "dep",
      srcKey: b.globalKey,
      tgtKey: b.targetGlobalKey,
      srcAnchorRange: b.globalHeadRange,
      fullSourceRanges: b.constituentRanges,
      markerRanges: b.constituentMarkerRanges,
      targetRange: target.globalHeadRange,
      srcHeadSurface: b.headSurface || b.surface,
      roleShort: depMeta.name,
      roleFull: depMeta.name,
      label: depMeta.name,
      color: depMeta.color,
      softBg: depMeta.softBg,
      border: depMeta.border,
      sourceColor: depMeta.color,
      sourceSoftBg: depMeta.softBg,
      sourceBorder: depMeta.border,
      targetColor: depMeta.color,
      targetSoftBg: depMeta.softBg,
      dashed: true,
      tooltip: `${b.constituentSurface} → ${target.headSurface || target.surface}（${depMeta.name}）`,
    };
    edges.push(edge);
    seenPairs.add(pairKey);
    primaryEdgeBySrc.set(b.globalKey, edge);
  }

  // L9 构式协同：
  // 1) 直接移除被同一构式骨架覆盖的内部碎片 UD 关系箭头（源、目标文节主辞均落入同一连续骨架区间）；
  // 2) 保留骨架与前接内容、外层主辞之间的连接箭头，并优先采用纯净中文 refinedRole 精化标签；
  // 3) 若同一构式骨架内存在多条指向同一外层目标的冗余出边，仅保留最末主干一条；
  // 4) 惯用搭配（G7）论元指向搭配谓语的边保留并精化为 refinedRole。
  let finalEdges = edges;
  if (params.constructions?.length) {
    interface SkeletonSpanInfo {
      occ: GlobalConstructionOccurrence;
      span: CharRange;
    }
    const contiguousSkeletonSpans: SkeletonSpanInfo[] = [];
    for (const occ of params.constructions) {
      if (occ.category === "idiomatic_collocation") continue;
      for (let i = 0; i < occ.skeletonRanges.length; i++) {
        const r = occ.skeletonRanges[i];
        const end = i === occ.skeletonRanges.length - 1 && occ.tailRange
          ? Math.max(r[1], occ.tailRange[1])
          : r[1];
        contiguousSkeletonSpans.push({ occ, span: [r[0], end] });
      }
    }

    const headInside = (b: GlobalBunsetsu, span: CharRange): boolean =>
      b.globalHeadRange[0] >= span[0] && b.globalHeadRange[1] <= span[1];

    const kept: UnifiedSyntaxEdge[] = [];
    const seenExternalBySkelTarget = new Map<string, number>();

    for (const edge of edges) {
      const srcB = lookupBunsetsu(edge.srcKey);
      const tgtB = lookupBunsetsu(edge.tgtKey);
      if (srcB && tgtB) {
        // 规则 1：屏蔽构式骨架内部无意义的 UD 关系箭头
        const insideSameSkeleton = contiguousSkeletonSpans.some(
          ({ span }) => headInside(srcB, span) && headInside(tgtB, span),
        );
        if (insideSameSkeleton) {
          continue;
        }

        // 规则 4：G7 惯用搭配的论元 -> 谓语边精化为纯中文 refinedRole
        const matchedColloc = params.constructions.find((occ) => {
          if (occ.category !== "idiomatic_collocation" || occ.supersededByGlobalKey) return false;
          const argSlot = occ.slots.find((s) => s.name === "arg");
          const predSlot = occ.slots.find((s) => s.name === "pred");
          if (!argSlot || !predSlot) return false;
          return overlaps(srcB.globalHeadRange, argSlot.globalRange)
            && overlaps(tgtB.globalHeadRange, predSlot.globalRange);
        });
        if (matchedColloc?.refinedRole) {
          edge.roleShort = matchedColloc.refinedRole;
          edge.roleFull = matchedColloc.refinedRole;
          edge.label = matchedColloc.refinedRole;
          edge.grammarKey = matchedColloc.globalKey;
          edge.tooltip = `${srcB.constituentSurface} → ${tgtB.headSurface || tgtB.surface}（${matchedColloc.refinedRole}）`;
        } else {
          // 规则 2 & 3：构式骨架指向外层主辞/谓语的边保留，去重并精化标签
          const outgoingConst = params.constructions.find((occ) => {
            if (occ.supersededByGlobalKey || occ.category === "correlative_frame" || occ.category === "idiomatic_collocation") {
              return false;
            }
            const skelEnd = occ.tailRange
              ? Math.max(occ.skeletonRanges[occ.skeletonRanges.length - 1]?.[1] ?? occ.fullSpanRange[1], occ.tailRange[1])
              : (occ.skeletonRanges[occ.skeletonRanges.length - 1]?.[1] ?? occ.fullSpanRange[1]);
            const skelStart = occ.skeletonRanges[0]?.[0] ?? occ.fullSpanRange[0];
            const srcOverlapsSkel = overlaps(srcB.globalRange, [skelStart, skelEnd]);
            const tgtOutsideFull = !overlaps(tgtB.globalHeadRange, [occ.fullSpanRange[0], Math.max(occ.fullSpanRange[1], skelEnd)]);
            return srcOverlapsSkel && tgtOutsideFull;
          });
          if (outgoingConst) {
            const dedupKey = `${outgoingConst.globalKey}->${edge.tgtKey}`;
            const prevIdx = seenExternalBySkelTarget.get(dedupKey);
            edge.grammarKey = outgoingConst.globalKey;
            if (outgoingConst.refinedRole) {
              edge.roleShort = outgoingConst.refinedRole;
              edge.roleFull = outgoingConst.refinedRole;
              edge.label = outgoingConst.refinedRole;
              edge.tooltip = `${srcB.constituentSurface} → ${tgtB.headSurface || tgtB.surface}（${outgoingConst.refinedRole}）`;
            }
            if (prevIdx !== undefined) {
              // 仅保留最末（更靠近右端主干）的骨架出边
              const prevEdge = kept[prevIdx];
              const prevB = lookupBunsetsu(prevEdge.srcKey);
              if (prevB && srcB.globalRange[1] >= prevB.globalRange[1]) {
                kept[prevIdx] = edge;
              }
              continue;
            }
            seenExternalBySkelTarget.set(dedupKey, kept.length);
          }
        }
      }
      kept.push(edge);
    }

    finalEdges = kept;
  }

  // L9 子域 B 关系短标签选择性精化与下钻键绑定：
  // 保留简洁自洽的 L7 短标签（preservesL7Label=true），仅精化高混杂粗标签（状修/斜格/对象/连用/复合格/dep 等）。
  if (params.relationExplanations?.length) {
    const relByRef = new Map<string, GlobalRelationExplanation>();
    for (const rel of params.relationExplanations) {
      relByRef.set(rel.l7RefGlobalKey, rel);
    }
    for (const edge of finalEdges) {
      const refKey = edge.key.startsWith("edge-case:")
        ? edge.key.slice("edge-case:".length)
        : edge.key.startsWith("edge-mod:")
          ? edge.key.slice("edge-mod:".length)
          : edge.key.startsWith("edge-coord:")
            ? edge.key.slice("edge-coord:".length)
            : edge.key.startsWith("edge-dep:")
              ? `bdep:${edge.srcKey}->${edge.tgtKey}`
              : "";
      const rel = relByRef.get(refKey);
      if (!rel) continue;
      if (!edge.grammarKey) {
        edge.grammarKey = rel.relatedOccurrenceGlobalKey ?? rel.globalKey;
      }
      if (!rel.preservesL7Label && rel.shortLabel) {
        const markerPart = rel.representativeSurface
          && rel.representativeSurface !== rel.sourceSurface
          && rel.representativeSurface.length <= 4
          ? ` ${rel.representativeSurface}`
          : "";
        edge.roleShort = rel.shortLabel;
        edge.roleFull = rel.refinedRoleTitle || rel.shortLabel;
        edge.label = `${rel.shortLabel}${markerPart}`;
        const srcB = lookupBunsetsu(edge.srcKey);
        const tgtB = lookupBunsetsu(edge.tgtKey);
        if (srcB && tgtB) {
          edge.tooltip = `${srcB.constituentSurface} → ${tgtB.headSurface || tgtB.surface}（${rel.refinedRoleTitle || rel.shortLabel}）`;
        }
      }
    }
  }

  // 复句逻辑关系精化（兜底兼容旧缓存）
  if (params.clauseRelations?.length) {
    for (const edge of finalEdges) {
      if (edge.kind !== "mod" || edge.grammarKey) continue;
      const srcB = lookupBunsetsu(edge.srcKey);
      const tgtB = lookupBunsetsu(edge.tgtKey);
      if (!srcB || !tgtB) continue;
      const matchedRel = params.clauseRelations.find(
        (cr) =>
          cr.source === "l4_connective"
          && overlaps(srcB.globalRange, cr.markerRange)
          && !overlaps(tgtB.globalHeadRange, cr.markerRange),
      );
      if (matchedRel?.roleLabel) {
        edge.roleShort = matchedRel.roleLabel;
        edge.roleFull = matchedRel.roleLabel;
        edge.label = matchedRel.roleLabel;
        edge.tooltip = `${srcB.constituentSurface} → ${tgtB.headSurface || tgtB.surface}（${matchedRel.roleLabel}）`;
      }
    }
  }

  if (
    params.constructions?.length
    || params.clauseRelations?.length
    || params.relationExplanations?.length
  ) {
    primaryEdgeBySrc.clear();
    for (const edge of finalEdges) {
      if (!primaryEdgeBySrc.has(edge.srcKey)) {
        primaryEdgeBySrc.set(edge.srcKey, edge);
      }
    }
  }

  for (const edge of finalEdges) {
    const srcBunsetsu = lookupBunsetsu(edge.srcKey);
    if (srcBunsetsu) {
      const srcRole = resolveBunsetsuVisualRole(
        srcBunsetsu,
        primaryEdgeBySrc.get(edge.srcKey),
        independentByKey.get(edge.srcKey),
      );
      if (srcRole.hasRole) {
        edge.sourceColor = srcRole.color;
        edge.sourceSoftBg = srcRole.softBg;
        edge.sourceBorder = srcRole.border;
      }
    }
    const tgtBunsetsu = lookupBunsetsu(edge.tgtKey);
    if (!tgtBunsetsu) continue;
    const tgtRole = resolveBunsetsuVisualRole(
      tgtBunsetsu,
      primaryEdgeBySrc.get(edge.tgtKey),
      independentByKey.get(edge.tgtKey),
    );
    if (tgtRole.hasRole) {
      edge.targetColor = tgtRole.color;
      edge.targetSoftBg = tgtRole.softBg;
    }
  }

  return { edges: finalEdges, primaryEdgeBySrc, independentMarkers, independentByKey };
}

/**
 * 解析文节的唯一视觉角色与配色：
 * - 感叹/填充/插入语等独立成分（非谓语且无出向边）使用独立语柔和紫褐配色；
 * - 句根（ROOT）采用柔和红色；
 * - 其余文节只要存在出向句法关系，其主辞与文节托盘颜色严格由该关系决定，不被 is_predicate 覆盖；
 * - 仅在无出向关系时才回退为独立谓语或无角色中性态。
 */
export function resolveBunsetsuVisualRole(
  b: GlobalBunsetsu,
  primaryEdge: UnifiedSyntaxEdge | null | undefined,
  independentMarker?: IndependentSyntaxMarker | null,
): BunsetsuVisualRole {
  if (independentMarker && !primaryEdge && !b.is_predicate) {
    return {
      roleLabel: independentMarker.label,
      color: independentMarker.color,
      softBg: independentMarker.softBg,
      border: independentMarker.border,
      isRoot: false,
      dashedBottom: true,
      hasRole: true,
      tooltip: independentMarker.tooltip,
    };
  }
  if (b.dep_label === "ROOT") {
    return {
      roleLabel: ROOT_ROLE_META.short,
      color: ROOT_ROLE_META.color,
      softBg: ROOT_ROLE_META.softBg,
      border: ROOT_ROLE_META.border,
      isRoot: true,
      dashedBottom: false,
      hasRole: true,
      tooltip: `句根谓语：${b.surface}`,
    };
  }
  if (primaryEdge) {
    return {
      roleLabel: primaryEdge.roleShort,
      color: primaryEdge.color,
      softBg: primaryEdge.softBg,
      border: primaryEdge.border,
      isRoot: false,
      dashedBottom: primaryEdge.kind !== "case",
      hasRole: true,
      tooltip: primaryEdge.tooltip,
    };
  }
  if (b.is_predicate) {
    return {
      roleLabel: "谓语",
      color: "#0f766e",
      softBg: "rgba(15, 118, 110, 0.09)",
      border: "rgba(15, 118, 110, 0.36)",
      isRoot: false,
      dashedBottom: false,
      hasRole: true,
      tooltip: `谓语核心：${b.surface}`,
    };
  }
  return {
    roleLabel: "",
    color: "#64748b",
    softBg: "rgba(100, 116, 139, 0.06)",
    border: "rgba(100, 116, 139, 0.24)",
    isRoot: false,
    dashedBottom: false,
    hasRole: false,
    tooltip: `${b.surface}（${formatPosChinese(b.head_identity.ud_pos, b.head_identity.subkind)}）`,
  };
}

/** 统一后的范围托盘项（合并词组、从句与主句，按真实嵌套关系分配层级）。 */
export interface SentenceScopeTray {
  key: string;
  sentenceKey: string;
  source: "clause" | "phrase";
  kind: ClauseKind | PhraseKind;
  isMain: boolean;
  headGlobalKey: string;
  grammarKey?: string;
  anchorRange?: CharRange;
  shortLabel: string;
  fullLabel: string;
  color: string;
  softBg: string;
  border: string;
  dashed: boolean;
  /** 本范围包含的有序文节索引（对应句内排好序的文节列表）。 */
  memberIndices: number[];
  /** 本范围包含的文节 globalKey 集合，便于按焦点过滤嵌套链。 */
  memberKeys: Set<string>;
  /** 合并后的连续文节索引段（结构图使用）。 */
  bunsetsuSpans: [number, number][];
  /** 与文节段一一对应的字符区间（正文叠加层使用）。 */
  charRanges: CharRange[];
  /** 逻辑嵌套层级：0 为最内层（贴近文节），越大越靠外。 */
  lane: number;
  /** 若当前名词词组直接包裹唯一连体修饰从句并同行展示，记录该从句 key。 */
  wrappedClauseKey?: string;
  /** 若当前连体修饰从句被外围名词词组直接包裹并同行展示，记录该词组 key。 */
  wrappedByPhraseKey?: string;
  /** 对多段范围，第 k 个空隙（span[k] 与 span[k+1] 之间）是否夹有嵌入从句。 */
  gapHasEmbeddedClause: boolean[];
  tooltip: string;
}

function spansFromSortedIndices(indices: number[]): [number, number][] {
  const spans: [number, number][] = [];
  for (const idx of indices) {
    const last = spans[spans.length - 1];
    if (last && idx === last[1] + 1) {
      last[1] = idx;
    } else if (!last || idx > last[1]) {
      spans.push([idx, idx]);
    }
  }
  return spans;
}

function bunsetsuSpansOverlap(a: [number, number][], b: [number, number][]): boolean {
  for (const [a0, a1] of a) {
    for (const [b0, b1] of b) {
      if (a0 <= b1 && b0 <= a1) return true;
    }
  }
  return false;
}

/**
 * 为单个逻辑句构建统一范围托盘（合并词组、从句、主句）：
 * 1. 连体/主语/补语等嵌入式非主句从句并入子从句及其中心文节前项范围，确保开头完整；
 *    状语/接续从句（adverbial）与主句保持 L7.3 原始小句切成员范围，不向左侧连用链扩张吞并前句；
 * 2. 剔除与状语从句完全重复的 clausal_modifier，并去重覆盖相同文节段的重复词组；
 * 3. 按真实包含嵌套关系自内向外分配 lane，主句位于被其包围或重叠成分之外/同层，且标出分段间是否夹有从句。
 */
/**
 * 解析文节对应的最佳 L9 语法下钻键（用于文节托盘与范围托盘点击直达右侧完整解释）：
 * 优先级：构式骨架/尾活用 > 句法出边关联词条 > 多步连续活用 > 关联句法关系。
 */
export function resolveBunsetsuGrammarKey(params: {
  bunsetsu: GlobalBunsetsu;
  primaryEdge?: UnifiedSyntaxEdge;
  constructions?: GlobalConstructionOccurrence[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
}): string | undefined {
  const b = params.bunsetsu;
  const occHits = (params.constructions ?? []).filter(
    (occ) =>
      !occ.supersededByGlobalKey
      && (occ.skeletonRanges.some((sr) => overlaps(sr, b.globalRange))
        || (occ.tailRange ? overlaps(occ.tailRange, b.globalRange) : false)),
  );
  if (occHits.length > 0) {
    occHits.sort(
      (a, c) =>
        (a.category === "correlative_frame" ? 0 : 1) - (c.category === "correlative_frame" ? 0 : 1)
        || (c.fullSpanRange[1] - c.fullSpanRange[0]) - (a.fullSpanRange[1] - a.fullSpanRange[0]),
    );
    return occHits[0].globalKey;
  }

  if (params.primaryEdge?.grammarKey) {
    return params.primaryEdge.grammarKey;
  }

  const mgHits = (params.morphologyGroups ?? []).filter((mg) => overlaps(mg.charRange, b.globalRange));
  if (mgHits.length > 0) {
    mgHits.sort(
      (a, c) =>
        c.enclosesOperatorIds.length - a.enclosesOperatorIds.length
        || (c.charRange[1] - c.charRange[0]) - (a.charRange[1] - a.charRange[0]),
    );
    return mgHits[0].globalKey;
  }

  const relHits = (params.relationExplanations ?? []).filter(
    (rel) =>
      (rel.representativeRange[1] > rel.representativeRange[0] && overlaps(rel.representativeRange, b.globalRange))
      || overlaps(rel.sourceRange, b.globalRange),
  );
  if (relHits.length > 0) {
    relHits.sort((a, c) => c.particleStack.length - a.particleStack.length);
    return relHits[0].relatedOccurrenceGlobalKey ?? relHits[0].globalKey;
  }

  return undefined;
}

export function buildSentenceScopeTrays(params: {
  sentence: GlobalLogicalSentence;
  bunsetsu: GlobalBunsetsu[];
  clauses: GlobalClause[];
  phrases: GlobalPhrase[];
  modifications: GlobalModification[];
  caseRelations: GlobalCaseRelation[];
  coordinations?: GlobalCoordination[];
  constructions?: GlobalConstructionOccurrence[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
  primaryEdgeBySrc?: Map<string, UnifiedSyntaxEdge>;
}): SentenceScopeTray[] {
  const orderedBunsetsu = [...params.bunsetsu].sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  if (!orderedBunsetsu.length) return [];

  const idxByKey = new Map<string, number>();
  const bunsetsuByKey = new Map<string, GlobalBunsetsu>();
  orderedBunsetsu.forEach((b, idx) => {
    idxByKey.set(b.globalKey, idx);
    bunsetsuByKey.set(b.globalKey, b);
  });

  const sentenceClauses = params.clauses.filter(
    (c) => c.logicalSentenceGlobalKey === params.sentence.globalKey,
  );
  const clauseByKey = new Map(sentenceClauses.map((c) => [c.globalKey, c]));

  // L9 从句折叠：合并复合谓语产生的机械双层从句（不新增额外构式托盘）
  const foldedInnerToOuter = new Map<string, string>();
  const foldedOuterExtras = new Map<string, Set<string>>();
  for (const occ of params.constructions ?? []) {
    const hint = occ.clauseFoldingHint;
    if (!hint?.innerClauseGlobalKey || !hint?.outerClauseGlobalKey) continue;
    if (hint.innerClauseGlobalKey === hint.outerClauseGlobalKey) continue;
    const innerC = clauseByKey.get(hint.innerClauseGlobalKey);
    const outerC = clauseByKey.get(hint.outerClauseGlobalKey);
    if (!innerC || !outerC || innerC.kind === "main") continue;
    foldedInnerToOuter.set(innerC.globalKey, outerC.globalKey);
    let bucket = foldedOuterExtras.get(outerC.globalKey);
    if (!bucket) {
      bucket = new Set<string>();
      foldedOuterExtras.set(outerC.globalKey, bucket);
    }
    for (const mk of innerC.memberGlobalKeys) {
      if (idxByKey.has(mk)) bucket.add(mk);
    }
  }

  const childClausesByParent = new Map<string, string[]>();
  for (const c of sentenceClauses) {
    if (!c.parentGlobalKey) continue;
    const effectiveParent = foldedInnerToOuter.get(c.parentGlobalKey) ?? c.parentGlobalKey;
    const list = childClausesByParent.get(effectiveParent) ?? [];
    list.push(c.globalKey);
    childClausesByParent.set(effectiveParent, list);
  }

  const modBySrc = new Map<string, GlobalModification>();
  for (const m of params.modifications) {
    if (idxByKey.has(m.modifierGlobalKey) && !modBySrc.has(m.modifierGlobalKey)) {
      modBySrc.set(m.modifierGlobalKey, m);
    }
  }
  const caseByArg = new Map<string, GlobalCaseRelation>();
  for (const cr of params.caseRelations) {
    if (cr.predicateBunsetsuGlobalKey && idxByKey.has(cr.argumentBunsetsuGlobalKey) && !caseByArg.has(cr.argumentBunsetsuGlobalKey)) {
      caseByArg.set(cr.argumentBunsetsuGlobalKey, cr);
    }
  }

  interface DraftTray {
    key: string;
    source: "clause" | "phrase";
    kind: ClauseKind | PhraseKind;
    isMain: boolean;
    headGlobalKey: string;
    shortLabel: string;
    fullLabel: string;
    color: string;
    softBg: string;
    border: string;
    dashed: boolean;
    memberIndices: number[];
    memberKeys: Set<string>;
    bunsetsuSpans: [number, number][];
    charRanges: CharRange[];
    outerMin: number;
    outerMax: number;
    wrappedClauseKey?: string;
    wrappedByPhraseKey?: string;
    tooltip: string;
  }

  const drafts: DraftTray[] = [];
  const seenSignatures = new Set<string>();

  const buildCharRangesFromSpans = (spans: [number, number][]): CharRange[] =>
    spans.map(([startIdx, endIdx]) => [
      orderedBunsetsu[startIdx].globalRange[0],
      orderedBunsetsu[endIdx].globalRange[1],
    ]);

  // 1. 收集小句（仅对连体/主语/引用补语等嵌入式从句展开完整前项范围；主句与状语/接续从句严格保留原始小句切分）
  for (const c of sentenceClauses) {
    if (foldedInnerToOuter.has(c.globalKey)) continue;
    const memberKeys = new Set<string>();
    for (const mk of c.memberGlobalKeys) {
      if (idxByKey.has(mk)) memberKeys.add(mk);
    }
    const foldedMembers = foldedOuterExtras.get(c.globalKey);
    if (foldedMembers) {
      for (const mk of foldedMembers) memberKeys.add(mk);
    }

    if (c.kind !== "main" && c.kind !== "adverbial") {
      const stack = [...(childClausesByParent.get(c.globalKey) ?? [])];
      const visitedClauses = new Set<string>([c.globalKey]);
      while (stack.length) {
        const cid = stack.pop()!;
        if (visitedClauses.has(cid)) continue;
        visitedClauses.add(cid);
        const childClause = clauseByKey.get(cid);
        if (!childClause) continue;
        if (childClause.kind === "adverbial") {
          const childHeadB = bunsetsuByKey.get(childClause.headGlobalKey);
          if (childHeadB && isCommaSeparatedCoordinatingAdvcl(childHeadB)) {
            continue;
          }
        }
        for (const mk of childClause.memberGlobalKeys) {
          if (idxByKey.has(mk)) memberKeys.add(mk);
        }
        for (const grandId of childClausesByParent.get(cid) ?? []) {
          stack.push(grandId);
        }
      }

      // 与中心文节对应关系的高亮范围对齐，确保不丢失修饰/论元开头
      const headB = bunsetsuByKey.get(c.headGlobalKey);
      if (headB) {
        memberKeys.add(headB.globalKey);
        const relRanges: CharRange[] =
          modBySrc.get(headB.globalKey)?.fullModifierRanges
          ?? caseByArg.get(headB.globalKey)?.fullArgumentRanges
          ?? headB.constituentRanges;
        for (const [rs, re] of relRanges) {
          for (const b of orderedBunsetsu) {
            if (b.globalRange[0] < re && rs < b.globalRange[1] && b.globalRange[1] <= headB.globalRange[1]) {
              memberKeys.add(b.globalKey);
            }
          }
        }
      }
    }

    const memberIndices = [...memberKeys]
      .map((k) => idxByKey.get(k))
      .filter((i): i is number => i !== undefined)
      .sort((a, b) => a - b);
    if (!memberIndices.length) continue;

    const bunsetsuSpans = spansFromSortedIndices(memberIndices);
    const sig = bunsetsuSpans.map(([s, e]) => `${s}-${e}`).join("|");
    if (seenSignatures.has(sig)) continue;
    seenSignatures.add(sig);

    const charRanges = buildCharRangesFromSpans(bunsetsuSpans);
    const meta = CLAUSE_KIND_META[c.kind];
    const segTexts = bunsetsuSpans.map(([s, e]) =>
      orderedBunsetsu.slice(s, e + 1).map((b) => b.surface).join(""),
    );
    drafts.push({
      key: `scope-cl:${c.globalKey}`,
      source: "clause",
      kind: c.kind,
      isMain: c.kind === "main",
      headGlobalKey: c.headGlobalKey,
      shortLabel: meta.short,
      fullLabel: meta.label,
      color: meta.color,
      softBg: meta.softBg,
      border: meta.border,
      dashed: false,
      memberIndices,
      memberKeys,
      bunsetsuSpans,
      charRanges,
      outerMin: memberIndices[0],
      outerMax: memberIndices[memberIndices.length - 1],
      tooltip: `${meta.label}：${segTexts.join(" … ")}`,
    });
  }

  // 2. 收集闭合词组：先剔除与状语从句重复的 clausal_modifier 与单文节词组，
  //    再对连续单线名词词组链（如「その中」⊂「その中のひとり」、「会話を中断した八つ」⊂「会話を中断した八つの目」）仅保留最外围一个，
  //    并列词组（coordination_phrase）内部各自独立的并列枝（如「武力による威嚇」「武力の行使」）予以保留，
  //    最后与已收集小句按文节段去重（保证「我が校」先归并入「我が校のトップスター」后再与同跨度连体从句去重）。
  const NOMINAL_CHAIN_KINDS = new Set<PhraseKind>([
    "nominal_phrase",
    "compound_nominal",
    "nominalized_phrase",
  ]);

  interface PhraseCandidate {
    ph: GlobalPhrase;
    memberKeys: Set<string>;
    memberIndices: number[];
    bunsetsuSpans: [number, number][];
    sig: string;
  }

  const phraseCandidates: PhraseCandidate[] = [];
  const seenPhraseSigs = new Set<string>();
  for (const ph of params.phrases) {
    if (ph.kind === "clausal_modifier") continue;
    if (!idxByKey.has(ph.headGlobalKey)) continue;
    const memberKeys = new Set<string>();
    for (const mk of ph.memberGlobalKeys) {
      if (idxByKey.has(mk)) memberKeys.add(mk);
    }
    const memberIndices = [...memberKeys]
      .map((k) => idxByKey.get(k))
      .filter((i): i is number => i !== undefined)
      .sort((a, b) => a - b);
    if (memberIndices.length <= 1) continue;
    const bunsetsuSpans = spansFromSortedIndices(memberIndices);
    const sig = bunsetsuSpans.map(([s, e]) => `${s}-${e}`).join("|");
    if (seenPhraseSigs.has(sig)) continue;
    seenPhraseSigs.add(sig);
    phraseCandidates.push({ ph, memberKeys, memberIndices, bunsetsuSpans, sig });
  }

  const isSubset = (sub: Set<string>, sup: Set<string>): boolean => {
    if (sub.size > sup.size) return false;
    for (const key of sub) {
      if (!sup.has(key)) return false;
    }
    return true;
  };
  const isStrictSubset = (sub: Set<string>, sup: Set<string>): boolean =>
    sub.size < sup.size && isSubset(sub, sup);

  const nonMainClauseDrafts = drafts.filter((d) => !d.isMain);

  for (const cand of phraseCandidates) {
    // 连续单线名词构词/の修饰链：若当前名词词组严格包含于另一单线名词词组内，且两者间没有非主句从句隔开，则仅保留外围词组
    if (NOMINAL_CHAIN_KINDS.has(cand.ph.kind)) {
      const coveredByDirectOuterNominal = phraseCandidates.some(
        (outer) =>
          outer !== cand
          && NOMINAL_CHAIN_KINDS.has(outer.ph.kind)
          && isStrictSubset(cand.memberKeys, outer.memberKeys)
          && !nonMainClauseDrafts.some(
            (cl) => isSubset(cand.memberKeys, cl.memberKeys) && isStrictSubset(cl.memberKeys, outer.memberKeys),
          ),
      );
      if (coveredByDirectOuterNominal) continue;
    }

    if (seenSignatures.has(cand.sig)) continue;
    seenSignatures.add(cand.sig);

    const { ph, memberKeys, memberIndices, bunsetsuSpans } = cand;
    const charRanges: CharRange[] =
      bunsetsuSpans.length === 1 && ph.globalRange[1] > ph.globalRange[0]
        ? [ph.globalRange]
        : buildCharRangesFromSpans(bunsetsuSpans);
    const meta = PHRASE_KIND_META[ph.kind];
    drafts.push({
      key: `scope-ph:${ph.globalKey}`,
      source: "phrase",
      kind: ph.kind,
      isMain: false,
      headGlobalKey: ph.headGlobalKey,
      shortLabel: meta.short,
      fullLabel: meta.label,
      color: meta.color,
      softBg: meta.softBg,
      border: meta.border,
      dashed: true,
      memberIndices,
      memberKeys,
      bunsetsuSpans,
      charRanges,
      outerMin: memberIndices[0],
      outerMax: memberIndices[memberIndices.length - 1],
      tooltip: `${meta.label}「${ph.surface}」`,
    });
  }

  // 2b. 识别「连体修饰从句 ⊂ 名词词组/名词化词组」直接包裹配对：
  //     取外围词组内部最外层（未被其他连体从句包含）的连体修饰从句；若外围词组内除此之外无其他非子集干扰成分，同行以内嵌双框形式展示。
  //     由此诸如「人気のない踊り場」⊂「人気のない踊り場についた途端」多层交替嵌套可规整地压成上下两行。
  const WRAPPABLE_PHRASE_KINDS = new Set<PhraseKind>(["nominal_phrase", "nominalized_phrase"]);
  const pairedClauseKeys = new Set<string>();
  const orderedWrappableOuters = drafts
    .filter((d) => d.source === "phrase" && WRAPPABLE_PHRASE_KINDS.has(d.kind as PhraseKind))
    .sort((a, b) => a.memberIndices.length - b.memberIndices.length);

  for (const outer of orderedWrappableOuters) {
    const candidateInners = drafts
      .filter(
        (d) =>
          d.source === "clause"
          && d.kind === "adnominal"
          && !pairedClauseKeys.has(d.key)
          && isStrictSubset(d.memberKeys, outer.memberKeys),
      )
      .sort((a, b) => b.memberIndices.length - a.memberIndices.length);
    const inner = candidateInners[0];
    if (!inner) continue;
    const hasInterference = drafts.some(
      (other) =>
        other !== outer
        && other !== inner
        && !other.isMain
        && isSubset(other.memberKeys, outer.memberKeys)
        && !isSubset(other.memberKeys, inner.memberKeys),
    );
    if (hasInterference) continue;
    outer.wrappedClauseKey = inner.key;
    inner.wrappedByPhraseKey = outer.key;
    pairedClauseKeys.add(inner.key);
  }

  // 3. 按真实包含关系自内向外分配嵌套层级（非主句按跨度从小到大排布，主句置后避免浮在嵌入从句上方；
  //    已配对的「连体修饰从句 ⊂ 名词词组」共享同一层级，排布时以外围词组跨度参与防碰撞）。
  const nonMain = drafts
    .filter((d) => !d.isMain && !d.wrappedByPhraseKey)
    .sort(
      (a, b) =>
        a.memberIndices.length - b.memberIndices.length
        || (a.outerMax - a.outerMin) - (b.outerMax - b.outerMin)
        || a.outerMin - b.outerMin
        || (a.source === "phrase" ? 0 : 1) - (b.source === "phrase" ? 0 : 1),
    );
  const mains = drafts
    .filter((d) => d.isMain)
    .sort((a, b) => a.outerMin - b.outerMin);

  const draftByKey = new Map(drafts.map((d) => [d.key, d]));
  const placed: (DraftTray & { lane: number })[] = [];
  for (const item of [...nonMain, ...mains]) {
    let minLane = 0;
    for (const prev of placed) {
      if (bunsetsuSpansOverlap(item.bunsetsuSpans, prev.bunsetsuSpans)) {
        minLane = Math.max(minLane, prev.lane + 1);
      } else if (item.outerMin <= prev.outerMin && prev.outerMax <= item.outerMax) {
        // 被包裹在当前多段范围空隙中的内层从句/词组，外层不得排在其上方
        minLane = Math.max(minLane, prev.lane);
      }
    }
    let lane = minLane;
    while (placed.some((p) => p.lane === lane && bunsetsuSpansOverlap(item.bunsetsuSpans, p.bunsetsuSpans))) {
      lane += 1;
    }
    placed.push({ ...item, lane });
    if (item.wrappedClauseKey) {
      const inner = draftByKey.get(item.wrappedClauseKey);
      if (inner) {
        placed.push({ ...inner, lane });
      }
    }
  }

  // 4. 判定多段范围的相邻分段空隙内是否存在嵌入从句（用于主句虚线下方绕行）
  return placed.map((item) => {
    const gapHasEmbeddedClause: boolean[] = [];
    for (let k = 0; k < item.bunsetsuSpans.length - 1; k += 1) {
      const gapStart = item.bunsetsuSpans[k][1];
      const gapEnd = item.bunsetsuSpans[k + 1][0];
      const hasClause = placed.some(
        (other) =>
          other.key !== item.key
          && !other.isMain
          && other.source === "clause"
          && other.outerMax > gapStart
          && other.outerMin < gapEnd,
      );
      gapHasEmbeddedClause.push(hasClause);
    }
    const headB = bunsetsuByKey.get(item.headGlobalKey);
    const grammarKey = headB
      ? resolveBunsetsuGrammarKey({
          bunsetsu: headB,
          primaryEdge: params.primaryEdgeBySrc?.get(headB.globalKey),
          constructions: params.constructions,
          relationExplanations: params.relationExplanations,
          morphologyGroups: params.morphologyGroups,
        })
      : undefined;
    return {
      key: item.key,
      sentenceKey: params.sentence.globalKey,
      source: item.source,
      kind: item.kind,
      isMain: item.isMain,
      headGlobalKey: item.headGlobalKey,
      grammarKey,
      anchorRange: headB?.globalRange,
      shortLabel: item.shortLabel,
      fullLabel: item.fullLabel,
      color: item.color,
      softBg: item.softBg,
      border: item.border,
      dashed: item.dashed,
      memberIndices: item.memberIndices,
      memberKeys: item.memberKeys,
      bunsetsuSpans: item.bunsetsuSpans,
      charRanges: item.charRanges,
      lane: item.lane,
      wrappedClauseKey: item.wrappedClauseKey,
      wrappedByPhraseKey: item.wrappedByPhraseKey,
      gapHasEmbeddedClause,
      tooltip: item.tooltip,
    };
  });
}

export interface UnifiedBottomTrayInput {
  id: string;
  groupId: string;
  layer: "bunsetsu" | "scope";
  lineIndex: number;
  left: number;
  right: number;
  /** 仅 scope 层使用：来自 buildSentenceScopeTrays 的真实嵌套层级。 */
  logicalLane: number;
  /** 配对同行包裹的另一组 groupId，在轨道分配时免予互相碰撞。 */
  wrappedPairGroupId?: string;
}

/**
 * 为正文下方的「文节托盘 + 范围托盘」分配紧凑视觉轨道：
 * - 文节层固定占第 0 行（开启且该行存在文节时）；
 * - 范围层按各视觉行内实际出现的 logicalLane 升序紧缩映射，严格保持嵌套顺序，
 *   并确保同一 groupId 在同行的多段（如分段主句）处于同一视觉行。
 */
export function layoutUnifiedBottomTrays(
  items: UnifiedBottomTrayInput[],
): { lanesById: Map<string, number>; rowCountByLine: Map<number, number> } {
  const lanesById = new Map<string, number>();
  const rowCountByLine = new Map<number, number>();

  const byLine = new Map<number, UnifiedBottomTrayInput[]>();
  for (const item of items) {
    const list = byLine.get(item.lineIndex) ?? [];
    list.push(item);
    byLine.set(item.lineIndex, list);
  }

  const OVERLAP_EPSILON = 1;

  for (const [lineIndex, lineItems] of byLine.entries()) {
    let rowOffset = 0;
    const bunsetsuItems = lineItems.filter((item) => item.layer === "bunsetsu");
    if (bunsetsuItems.length) {
      for (const item of bunsetsuItems) {
        lanesById.set(item.id, rowOffset);
      }
      rowOffset += 1;
    }

    const scopeItems = lineItems.filter((item) => item.layer === "scope");
    if (scopeItems.length) {
      // 按 (logicalLane, groupId) 分组，确保同组多段共享同一轨道
      const byGroup = new Map<string, {
        groupId: string;
        logicalLane: number;
        wrappedPairGroupId?: string;
        items: UnifiedBottomTrayInput[];
      }>();
      for (const item of scopeItems) {
        const entry = byGroup.get(item.groupId) ?? {
          groupId: item.groupId,
          logicalLane: item.logicalLane,
          wrappedPairGroupId: item.wrappedPairGroupId,
          items: [],
        };
        entry.items.push(item);
        byGroup.set(item.groupId, entry);
      }

      const distinctLogical = [...new Set([...byGroup.values()].map((g) => g.logicalLane))].sort((a, b) => a - b);
      const compactRank = new Map<number, number>();
      distinctLogical.forEach((lvl, idx) => compactRank.set(lvl, idx));

      const sortedGroups = [...byGroup.values()].sort(
        (a, b) =>
          a.logicalLane - b.logicalLane
          || Math.min(...a.items.map((x) => x.left)) - Math.min(...b.items.map((x) => x.left)),
      );

      const placed: { minX: number; maxX: number; lane: number; groupId: string; wrappedPairGroupId?: string }[] = [];
      let maxLocalLane = 0;

      for (const group of sortedGroups) {
        let localLane = compactRank.get(group.logicalLane) ?? 0;
        const collidesAt = (candidateLane: number) =>
          group.items.some((seg) =>
            placed.some(
              (p) =>
                p.lane === candidateLane
                && p.groupId !== group.wrappedPairGroupId
                && p.wrappedPairGroupId !== group.groupId
                && p.minX + OVERLAP_EPSILON < seg.right
                && seg.left + OVERLAP_EPSILON < p.maxX,
            ),
          );
        while (collidesAt(localLane)) {
          localLane += 1;
        }
        for (const seg of group.items) {
          placed.push({
            minX: seg.left,
            maxX: seg.right,
            lane: localLane,
            groupId: group.groupId,
            wrappedPairGroupId: group.wrappedPairGroupId,
          });
          lanesById.set(seg.id, rowOffset + localLane);
        }
        if (localLane > maxLocalLane) maxLocalLane = localLane;
      }
      rowOffset += maxLocalLane + 1;
    }

    if (rowOffset > 0) {
      rowCountByLine.set(lineIndex, rowOffset);
    }
  }

  return { lanesById, rowCountByLine };
}
