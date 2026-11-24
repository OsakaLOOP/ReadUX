import type { AnalysisUnit, UnitUpdate } from "../reader/session";
import type {
  BasicCaseRelation,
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
} from "../types/nlp";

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
  surface: string;
  headSurface: string;
  headBaseSurface: string;
  attachmentSurface: string;
  targetGlobalKey: string | null;
  constituentRanges: CharRange[];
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
  globalPredicateRange: CharRange | null;
  argumentSurface: string;
  fullArgumentSurface: string;
  predicateSurface: string;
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
  bunsetsuByKey: Map<string, GlobalBunsetsu>;
  clauseByKey: Map<string, GlobalClause>;
  phraseByKey: Map<string, GlobalPhrase>;
  scopeByKey: Map<string, GlobalQuoteScope>;
  sentenceByKey: Map<string, GlobalLogicalSentence>;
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
  logicalSentences: GlobalLogicalSentence[];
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

const NOMINAL_MOD_DEPS = new Set(["acl", "nmod", "amod", "det", "nummod", "compound", "appos", "conj"]);
const SKIP_SUBTREE_DEPS = new Set(["discourse", "dep", "punct", "dislocated"]);
const NOMINAL_POS = new Set(["NOUN", "PROPN", "PRON", "NUM"]);
const UTTERANCE_BREAK_RE = /[。！？…\.]{2,}|[。！？]/;

/**
 * 沿同一逻辑句内的文节依存子树递归收集前项完整句法成分范围：
 * - 体言节点仅吸收连体修饰/构词/并列成分，且不跨越句末标点或省略号；
 * - 谓语/从句节点吸收其所属论元与状语修饰子树，同时严格排除目标主辞及其右侧成分；
 * - 返回合并后的最小有序区间集合（非连续多段成分保留分段，不吞入无关中间正文）。
 */
function expandConstituentRanges(
  chars: string[],
  localBunsetsuMap: Map<string, GlobalBunsetsu>,
  childrenById: Map<string, string[]>,
  logicalSentenceOfBunsetsu: Map<string, string>,
  srcId: string,
  tgtId: string | null,
  excludeSrcAttachment: boolean,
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
        // 体言前项若与中心体言之间存在句号或省略号断隔，视为独立话语，不纳入连体成分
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
  for (const m of members) {
    let [start, end] = excludeSrcAttachment && m.id === srcId ? m.globalHeadRange : m.globalRange;
    while (start < end && /\s/u.test(chars[start] ?? "")) start += 1;
    while (end > start && /\s/u.test(chars[end - 1] ?? "")) end -= 1;
    if (start >= end) continue;
    const prev = ranges[ranges.length - 1];
    if (prev && start <= prev[1]) {
      prev[1] = Math.max(prev[1], end);
    } else {
      ranges.push([start, end]);
    }
  }
  return ranges.length ? ranges : [excludeSrcAttachment ? src.globalHeadRange : src.globalRange];
}

/** 将前 N 个静态单元的 L7 PhraseArtifact 投影为统一全局字符坐标索引，消除相邻单元上下文重叠重复。 */
export function buildL7CorpusIndex(
  preparedText: string,
  unitEntries: { plan: AnalysisUnit; update: UnitUpdate }[],
): L7CorpusIndex {
  const chars = Array.from(preparedText);
  const endOffset = unitEntries.length
    ? unitEntries[unitEntries.length - 1].plan.anchor.char_range[1]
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

  const bunsetsuByKey = new Map<string, GlobalBunsetsu>();
  const clauseByKey = new Map<string, GlobalClause>();
  const phraseByKey = new Map<string, GlobalPhrase>();
  const scopeByKey = new Map<string, GlobalQuoteScope>();
  const sentenceByKey = new Map<string, GlobalLogicalSentence>();

  const seenFixedKeys = new Set<string>();

  unitEntries.forEach(({ plan, update }, unitIndex) => {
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
    units.push(summary);
    if (!doc || !phrase) return;

    // 1. TokenIdentity（严格归属 anchor）
    const unitTokenRanges = new Map<number, CharRange>();
    for (const ti of phrase.token_identities) {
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

    // 收集聚合后的固定功能表达
    for (const ti of phrase.token_identities) {
      const fg = ti.identity.fixed_group;
      if (!fg) continue;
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
      const attachmentSurface = sliceText(chars, [globalHeadRange[1], globalRange[1]]);
      const gb: GlobalBunsetsu = {
        ...b,
        unitId: uid,
        unitIndex,
        globalKey: gKey(b.id),
        globalRange,
        globalHeadRange,
        surface: fullSurface,
        headSurface,
        headBaseSurface,
        attachmentSurface,
        targetGlobalKey: b.dep_target_bunsetsu_id ? gKey(b.dep_target_bunsetsu_id) : null,
        constituentRanges: [globalRange],
        constituentSurface: fullSurface,
      };
      localBunsetsuMap.set(b.id, gb);
      bunsetsuByKey.set(gb.globalKey, gb);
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
      scopeByKey.set(gqs.globalKey, gqs);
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
      sentenceByKey.set(gls.globalKey, gls);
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
      clauseByKey.set(gc.globalKey, gc);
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
      phraseByKey.set(gph.globalKey, gph);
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
    for (const gb of localBunsetsuMap.values()) {
      const expanded = expandConstituentRanges(
        chars,
        localBunsetsuMap,
        childrenById,
        logicalSentenceOfBunsetsu,
        gb.id,
        gb.dep_target_bunsetsu_id,
        false,
      );
      gb.constituentRanges = expanded;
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
      const fullModifierRanges = m.modifier_constituent_ranges?.length
        ? m.modifier_constituent_ranges.map((r) => shiftRange(r, offset))
        : expandConstituentRanges(
            chars,
            localBunsetsuMap,
            childrenById,
            logicalSentenceOfBunsetsu,
            m.modifier_id,
            m.head_id,
            false,
          );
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
      let fullArgumentRanges = expandConstituentRanges(
        chars,
        localBunsetsuMap,
        childrenById,
        logicalSentenceOfBunsetsu,
        cr.argument_bunsetsu_id,
        cr.predicate_bunsetsu_id,
        true,
      );
      if (
        cr.role === "quote_complement"
        && globalArgumentRange[1] > globalArgumentRange[0]
        && (globalArgumentRange[0] < fullArgumentRanges[0][0]
          || globalArgumentRange[1] > fullArgumentRanges[fullArgumentRanges.length - 1][1])
      ) {
        fullArgumentRanges = [globalArgumentRange];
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
        globalPredicateRange: predBunsetsu ? predBunsetsu.globalHeadRange : null,
        argumentSurface,
        fullArgumentSurface,
        predicateSurface: predBunsetsu ? predBunsetsu.headSurface || predBunsetsu.surface : "",
      });
      summary.counts.caseRelations += 1;
    }
  });

  // 排序确保稳定
  tokenIdentities.sort((a, b) => a.globalRange[0] - b.globalRange[0] || a.globalRange[1] - b.globalRange[1]);
  wordFormations.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  fixedGroups.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  bunsetsu.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  quoteScopes.sort((a, b) => a.globalRange[0] - b.globalRange[0] || a.depth - b.depth);
  logicalSentences.sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  clauses.sort((a, b) => a.globalRange[0] - b.globalRange[0] || (b.globalRange[1] - b.globalRange[0]) - (a.globalRange[1] - a.globalRange[0]));
  phrases.sort((a, b) => a.globalRange[0] - b.globalRange[0] || (a.globalRange[1] - a.globalRange[0]) - (b.globalRange[1] - b.globalRange[0]));

  const phenomena = buildPhenomenonCatalog({
    tokenIdentities,
    wordFormations,
    fixedGroups,
    bunsetsu,
    quoteScopes,
    logicalSentences,
    clauses,
    caseRelations,
  });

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
    bunsetsuByKey,
    clauseByKey,
    phraseByKey,
    scopeByKey,
    sentenceByKey,
    phenomena,
  };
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
      badge: c.kind,
    }));

  const reconstructed_sentence: PhenomenonItem[] = data.logicalSentences
    .filter((ls) => ls.reconstructed)
    .map((ls) => ({
      id: ls.globalKey,
      category: "reconstructed_sentence",
      unitIndex: ls.unitIndex,
      globalRange: ls.globalTextRanges[0] ?? ls.globalRange,
      title: ls.surface.slice(0, 42),
      subtitle: ls.diagnostics.join(", ") || "跨界重整",
      badge: `${ls.bunsetsuGlobalKeys.length} 文节`,
    }));

  const fixed_group: PhenomenonItem[] = data.fixedGroups.map((fg) => ({
    id: fg.globalKey,
    category: "fixed_group",
    unitIndex: fg.unitIndex,
    globalRange: fg.globalRange,
    title: fg.surface,
    subtitle: fg.groupKind,
    badge: fg.groupKind,
  }));

  const word_formation: PhenomenonItem[] = data.wordFormations.map((wf) => ({
    id: wf.globalKey,
    category: "word_formation",
    unitIndex: wf.unitIndex,
    globalRange: wf.globalRange,
    title: wf.surface,
    subtitle: `→ ${wf.overall_identity.ud_pos}${wf.overall_identity.subkind ? `(${wf.overall_identity.subkind})` : ""}`,
    badge: wf.kind,
  }));

  const compound_case: PhenomenonItem[] = data.caseRelations
    .filter((cr) => cr.marker_kind === "compound_case" || cr.role === "quote_complement")
    .map((cr) => ({
      id: cr.globalKey,
      category: "compound_case",
      unitIndex: cr.unitIndex,
      globalRange: cr.globalArgumentRange,
      title: `${cr.argumentSurface}【${cr.marker_surface}】→ ${cr.predicateSurface}`,
      subtitle: `${cr.marker_kind} · ${cr.role}`,
      badge: cr.role,
    }));

  const candidate_identity: PhenomenonItem[] = data.tokenIdentities
    .filter((ti) => ti.identity.status === "candidate")
    .map((ti) => ({
      id: `cand:${ti.unitId}:${ti.morpheme_index}`,
      category: "candidate_identity",
      unitIndex: ti.unitIndex,
      globalRange: ti.globalRange,
      title: ti.surface,
      subtitle: `主选 ${ti.identity.ud_pos} / 备选 ${ti.identity.candidate_identities.map(([p]) => p).join(", ")}`,
      badge: ti.identity.ud_pos,
    }));

  const bunsetsu_adjustment: PhenomenonItem[] = data.bunsetsu
    .filter((b) => b.adjustments.length > 0)
    .map((b) => ({
      id: b.globalKey,
      category: "bunsetsu_adjustment",
      unitIndex: b.unitIndex,
      globalRange: b.globalRange,
      title: b.surface,
      subtitle: b.adjustments.join(", "),
      badge: b.dep_label || "调整",
    }));

  const quote_scope: PhenomenonItem[] = data.quoteScopes.map((qs) => ({
    id: qs.globalKey,
    category: "quote_scope",
    unitIndex: qs.unitIndex,
    globalRange: qs.globalRange,
    title: qs.surface.slice(0, 38),
    subtitle: `深度 ${qs.depth}`,
    badge: qs.kind,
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
  return {
    bunsetsu: index.bunsetsu.filter((b) => overlaps(b.globalRange, paraRange)),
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
    logicalSentences: index.logicalSentences.filter((ls) =>
      ls.globalTextRanges.some((r) => overlaps(r, paraRange)),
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
  };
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
