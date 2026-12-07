import type {
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
} from "../construction/model.ts";
import { isCommaSeparatedCoordinatingAdvcl, overlaps } from "./corpusIndex.ts";
import { resolveBunsetsuGrammarKey } from "./labels.ts";
import {
  CLAUSE_KIND_META,
  PHRASE_KIND_META,
  type ClauseKind,
  type PhraseKind,
} from "./taxonomy.ts";
import type {
  CharRange,
  GlobalBunsetsu,
  GlobalCaseRelation,
  GlobalClause,
  GlobalCoordination,
  GlobalLogicalSentence,
  GlobalModification,
  GlobalPhrase,
  L7CorpusIndex,
  L7FocusContext,
  ParagraphL7Slice,
  SentenceScopeTray,
  UnifiedSyntaxEdge,
} from "./types.ts";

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
