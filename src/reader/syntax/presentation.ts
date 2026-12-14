import type { LanguageExplanation } from "../../types/nlp";
import {
  classifyIndependentBunsetsu,
  type CharRange,
  type GlobalBunsetsu,
  type GlobalPhrase,
  type L7CorpusIndex,
  type L7FocusContext,
} from "./model.ts";
import type { SyntaxHeaderIdentity } from "./options.ts";
import {
  ADJUSTMENT_LABELS,
  CASE_MARKER_KIND_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  COORDINATION_EDGE_META,
  FIXED_GROUP_LABELS,
  MODIFICATION_META,
  PHRASE_KIND_META,
  SUBKIND_LABELS,
  UD_POS_META,
  WORD_FORMATION_META,
  formatEntityChinese,
  formatIdentityShort,
  resolveDepLabelMeta,
} from "./taxonomy.ts";

export interface SyntaxBunsetsuPart {
  roleLabel: string;
  surface: string;
  baseSurface?: string;
  kind: "head" | "attachment";
  range: CharRange;
}

export interface SyntaxBunsetsuAction {
  roleLabel: string;
  marker?: string;
  markerKindLabel?: string;
  targetSurface?: string;
  targetRange?: CharRange;
  note?: string;
  highlightRanges?: CharRange[];
}

export interface SyntaxBunsetsuIncoming {
  roleLabel: string;
  surface: string;
  marker?: string;
  range: CharRange;
  anchorRange: CharRange;
}

export interface SyntaxBunsetsuFormation {
  label: string;
  kindColor?: string;
  surface: string;
  components: string[];
  resultLabel: string;
  resultColor?: string;
  resultBg?: string;
  resultBorder?: string;
  range: CharRange;
}

export interface SyntaxBunsetsuBreakdown {
  surface: string;
  range: CharRange;
  headSurface: string;
  headBaseSurface: string;
  attachmentSurface: string;
  /** 这个文节在句中的核心作用摘要（供无出向边时兜底展示）。 */
  roleSummary: string;
  /** 这个文节在句中承担的动作/修饰/句根职责列表。 */
  actions: SyntaxBunsetsuAction[];
  /** 若为主辞/谓语，承接的入向论元与修饰成分。 */
  incoming: SyntaxBunsetsuIncoming[];
  /** 文节内部组成（主辞 + 各类功能附属成分）。 */
  parts: SyntaxBunsetsuPart[];
  /** 词级构词构成明细。 */
  formations: SyntaxBunsetsuFormation[];
  /** 非活用固定功能表达。 */
  fixedGroups: { label: string; color?: string; surface: string; range: CharRange }[];
  /** L7.2 文节边界调整说明。 */
  adjustments: string[];
}

export interface SyntaxPhrasePart {
  roleLabel: string;
  surface: string;
  range: CharRange;
}

export interface SyntaxPhraseConstituent {
  key: string;
  kindLabel: string;
  surface: string;
  range: CharRange;
  /** 这个词组在句中作为什么成分（格角色、修饰目标或整体句法身份）。 */
  roleSummary: string;
  roleTargetRange?: CharRange;
  /** 这个词组是如何形成的（构成模式简述）。 */
  formationSummary: string;
  /** 内部构成部件（子词组、连体从句、修饰语、中心语或并列/名词化成员），可悬停高亮与点击聚焦。 */
  parts: SyntaxPhrasePart[];
}

export interface SyntaxGrammarNote {
  id: string;
  title: string;
  summary: string;
  range?: CharRange;
}

export interface SyntaxPanelView {
  headerIdentity: SyntaxHeaderIdentity | null;
  bunsetsu: SyntaxBunsetsuBreakdown | null;
  phrases: SyntaxPhraseConstituent[];
  grammarNotes: SyntaxGrammarNote[];
  hasBody: boolean;
}

function rangeContained(inner: CharRange, outer: CharRange): boolean {
  return inner[0] >= outer[0] && inner[1] <= outer[1];
}

function rangesEqual(a: CharRange, b: CharRange): boolean {
  return a[0] === b[0] && a[1] === b[1];
}

function resolveAttachmentRoleLabel(
  b: GlobalBunsetsu,
  morphemeIndex: number,
  udPos: string,
  subkind: string | null,
): string {
  if (b.attachments.case_morpheme_indices.includes(morphemeIndex)) {
    return (subkind && SUBKIND_LABELS[subkind]) || "格助词";
  }
  if (b.attachments.connective_morpheme_indices.includes(morphemeIndex)) {
    return (subkind && SUBKIND_LABELS[subkind]) || "接续助词";
  }
  if (b.attachments.auxiliary_morpheme_indices.includes(morphemeIndex)) {
    return (subkind && SUBKIND_LABELS[subkind]) || "助动词";
  }
  if (b.attachments.discourse_conjunction_indices.includes(morphemeIndex)) {
    return "话语接续";
  }
  if (b.attachments.final_particle_indices.includes(morphemeIndex)) {
    return "终助词";
  }
  if (subkind && SUBKIND_LABELS[subkind]) return SUBKIND_LABELS[subkind];
  if (udPos === "AUX") return "助动词";
  if (udPos === "SCONJ") return "接续助词";
  if (udPos === "PART") return "终助词";
  return "附属成分";
}

function buildBunsetsuParts(
  b: GlobalBunsetsu,
  focus: L7FocusContext,
  corpus: L7CorpusIndex | null | undefined,
): SyntaxBunsetsuPart[] {
  const parts: SyntaxBunsetsuPart[] = [
    {
      roleLabel: b.is_predicate ? "谓语主辞" : "文节主辞",
      surface: b.headSurface,
      baseSurface: b.headBaseSurface !== b.headSurface ? b.headBaseSurface : undefined,
      kind: "head",
      range: b.globalHeadRange,
    },
  ];

  const sourceTokens = (corpus?.tokenIdentities ?? focus.tokens)
    .filter((t) => rangeContained(t.globalRange, b.globalRange))
    .sort((a, c) => a.globalRange[0] - c.globalRange[0]);

  const headSet = new Set(b.head_morpheme_indices);
  const punctSet = new Set(b.attachments.punctuation_indices);
  const attachmentTokens = sourceTokens.filter((t) => {
    if (headSet.has(t.morpheme_index) || punctSet.has(t.morpheme_index)) return false;
    if (t.identity.ud_pos === "PUNCT" || t.identity.ud_pos === "SYM") return false;
    return t.globalRange[0] >= b.globalHeadRange[1];
  });

  if (attachmentTokens.length) {
    for (const tok of attachmentTokens) {
      const roleLabel = resolveAttachmentRoleLabel(
        b,
        tok.morpheme_index,
        tok.identity.ud_pos,
        tok.identity.subkind,
      );
      const prev = parts[parts.length - 1];
      if (
        prev
        && prev.kind === "attachment"
        && prev.roleLabel === roleLabel
        && prev.range[1] === tok.globalRange[0]
      ) {
        prev.surface += tok.surface;
        prev.range = [prev.range[0], tok.globalRange[1]];
      } else {
        parts.push({
          roleLabel,
          surface: tok.surface,
          kind: "attachment",
          range: tok.globalRange,
        });
      }
    }
  } else if (b.globalAttachmentRange) {
    // 最小测试夹具可能未填充附属语素 TokenIdentity，回退使用清洗标点后的附属表层
    const attText = b.attachmentSurface.replace(/[。、．，！？「」『』（）\(\)…\s]+$/u, "");
    if (attText) {
      parts.push({
        roleLabel: "附属成分",
        surface: attText,
        kind: "attachment",
        range: b.globalAttachmentRange,
      });
    }
  }

  return parts;
}

function buildBunsetsuActions(
  b: GlobalBunsetsu,
  focus: L7FocusContext,
  corpus: L7CorpusIndex | null | undefined,
): { roleSummary: string; actions: SyntaxBunsetsuAction[] } {
  const actions: SyntaxBunsetsuAction[] = [];
  const hasIncoming =
    focus.incomingCase.length > 0
    || focus.incomingMods.length > 0
    || focus.bunsetsuChildren.length > 0;
  const independentMarker =
    !focus.outgoingCase.length && !focus.outgoingMods.length
      ? classifyIndependentBunsetsu(b, {
          hasOutgoingEdge: false,
          hasIncomingEdge: hasIncoming,
          quoteScopes: focus.quoteScopes,
        })
      : null;

  if (independentMarker) {
    actions.push({
      roleLabel: independentMarker.fullLabel,
      note: "独立成分（不连接其他语素）",
    });
    return {
      roleSummary: independentMarker.fullLabel,
      actions,
    };
  }

  if (b.dep_label === "ROOT") {
    const isTrailingSuspended =
      b.adjustments.includes("promote_trailing_predicate_root")
      || (b.is_predicate && b.attachments.connective_morpheme_indices.length > 0);
    actions.push({
      roleLabel: "句根谓语",
      note: isTrailingSuspended ? "悬垂句谓语（省略后项）" : "全句核心谓语",
    });
  }

  for (const cr of focus.outgoingCase) {
    const meta = CASE_ROLE_META[cr.role];
    const startRange = cr.fullArgumentRanges[0];
    const endRange = cr.fullArgumentRanges[cr.fullArgumentRanges.length - 1];
    const markerLabel =
      cr.marker_surface || (cr.marker_kind === "zero_marked" ? "零标记" : undefined);
    actions.push({
      roleLabel: meta.label,
      marker: markerLabel,
      markerKindLabel: CASE_MARKER_KIND_LABELS[cr.marker_kind],
      targetSurface: cr.predicateSurface || undefined,
      targetRange: cr.globalPredicateRange ?? undefined,
      highlightRanges: startRange && endRange ? [[startRange[0], endRange[1]]] : undefined,
    });
  }

  for (const m of focus.outgoingMods) {
    const meta = MODIFICATION_META[m.method];
    actions.push({
      roleLabel: meta.label,
      marker: m.marker_surface || undefined,
      targetSurface: m.headSurface || undefined,
      targetRange: m.globalHeadAnchorRange,
      highlightRanges: m.fullModifierRanges.length ? m.fullModifierRanges : undefined,
    });
  }

  for (const coord of focus.outgoingCoords ?? []) {
    const tgt = corpus?.bunsetsuByKey.get(coord.rightGlobalKey);
    actions.push({
      roleLabel: COORDINATION_EDGE_META.label,
      marker: coord.marker_surface || undefined,
      targetSurface: tgt ? tgt.headSurface || tgt.surface : undefined,
      targetRange: tgt?.globalHeadRange,
      highlightRanges: b.constituentRanges.length ? b.constituentRanges : undefined,
    });
  }

  // 若文节本身是非主句的中心谓语，补充其在所属从句中的句法身份
  const headClause = focus.clauses.find((c) => c.headGlobalKey === b.globalKey && c.kind !== "main");
  if (headClause) {
    const clauseMeta = CLAUSE_KIND_META[headClause.kind];
    if (!actions.some((a) => a.roleLabel.includes("从句") || a.roleLabel.includes("连体") || a.roleLabel.includes("状语"))) {
      actions.push({
        roleLabel: `${clauseMeta.label}谓语`,
        marker: headClause.connective_surface || undefined,
        highlightRanges: headClause.globalTextRanges,
      });
    } else if (actions[0] && !actions[0].note) {
      actions[0].note = `充当${clauseMeta.label}谓语`;
    }
  }

  if (!actions.length && b.dep_label && b.dep_label !== "ROOT" && b.dep_label !== "punct") {
    const depMeta = resolveDepLabelMeta(b.dep_label);
    const target = b.targetGlobalKey ? corpus?.bunsetsuByKey.get(b.targetGlobalKey) ?? null : null;
    const sameSentence =
      !focus.logicalSentence
      || !target
      || focus.logicalSentence.bunsetsuGlobalKeys.includes(target.globalKey);
    if (target && sameSentence && target.head_identity.ud_pos !== "PUNCT" && target.head_identity.ud_pos !== "SYM") {
      actions.push({
        roleLabel: depMeta.name,
        targetSurface: target.headSurface || target.surface,
        targetRange: target.globalHeadRange,
      });
    }
  }

  if (!actions.length && b.is_predicate) {
    actions.push({
      roleLabel: "谓语核心",
      note: "在句中作谓语",
    });
  }

  if (!actions.length) {
    const entityZh = formatEntityChinese(b.head_identity.entity_label);
    return {
      roleSummary: entityZh ? `独立${entityZh}成分` : "独立成分",
      actions: [],
    };
  }

  // 若当前文节承载非覆盖 L9 构式骨架且带精化角色，用纯净中文 refinedRole 取代粗糙的通用出向角色标签
  const correlativeHead = (corpus?.constructions ?? []).find((occ) => {
    if (occ.supersededByGlobalKey || occ.category !== "correlative_frame" || occ.skeletonRanges.length < 2) {
      return false;
    }
    const headSpan = occ.skeletonRanges[0];
    return b.globalRange[0] < headSpan[1] && headSpan[0] < b.globalRange[1];
  });
  if (correlativeHead) {
    const headSpan = correlativeHead.skeletonRanges[0];
    const tailRaw = correlativeHead.skeletonRanges[correlativeHead.skeletonRanges.length - 1];
    const tailEnd = correlativeHead.tailRange
      ? Math.max(tailRaw[1], correlativeHead.tailRange[1])
      : tailRaw[1];
    const tailSpan: CharRange = [tailRaw[0], tailEnd];
    const roleLabel = correlativeHead.refinedRole || "呼应框架";
    const isAdvHead =
      b.globalHeadRange[0] >= headSpan[0]
      && b.globalHeadRange[1] <= headSpan[1]
      && b.attachments.case_morpheme_indices.length === 0
      && b.attachments.connective_morpheme_indices.length === 0;
    let updated = false;
    for (const act of actions) {
      const hitsTail =
        act.targetRange
        && act.targetRange[0] < tailSpan[1]
        && tailSpan[0] < act.targetRange[1];
      const isSpuriousAdvmod =
        isAdvHead && (act.roleLabel === "副词直接修饰" || act.roleLabel === "指示/连体限定");
      if (hitsTail || isSpuriousAdvmod) {
        act.roleLabel = roleLabel;
        if (isSpuriousAdvmod && !hitsTail) {
          const tailB = corpus?.bunsetsu.find(
            (cand) => cand.globalKey !== b.globalKey && cand.globalRange[0] < tailSpan[1] && tailSpan[0] < cand.globalRange[1],
          );
          if (tailB) {
            act.targetSurface = tailB.headSurface || tailB.surface;
            act.targetRange = tailB.globalHeadRange;
          }
        }
        updated = true;
      }
    }
    if (!updated) {
      const tailB = corpus?.bunsetsu.find(
        (cand) => cand.globalKey !== b.globalKey && cand.globalRange[0] < tailSpan[1] && tailSpan[0] < cand.globalRange[1],
      );
      if (tailB) {
        actions.push({
          roleLabel,
          targetSurface: tailB.headSurface || tailB.surface,
          targetRange: tailB.globalHeadRange,
          highlightRanges: [headSpan],
        });
      }
    }
  }

  const activeColloc = (corpus?.constructions ?? []).find((occ) => {
    if (occ.supersededByGlobalKey || occ.category !== "idiomatic_collocation" || !occ.refinedRole) {
      return false;
    }
    const argSlot = occ.slots.find((s) => s.name === "arg");
    return Boolean(argSlot && b.globalHeadRange[0] < argSlot.globalRange[1] && argSlot.globalRange[0] < b.globalHeadRange[1]);
  });
  if (activeColloc?.refinedRole) {
    const predSlot = activeColloc.slots.find((s) => s.name === "pred");
    if (predSlot) {
      for (const act of actions) {
        if (
          act.targetRange
          && act.targetRange[0] < predSlot.globalRange[1]
          && predSlot.globalRange[0] < act.targetRange[1]
        ) {
          act.roleLabel = activeColloc.refinedRole;
        }
      }
    }
  }

  const activeOutgoingConstruction = (corpus?.constructions ?? []).find((occ) => {
    if (
      occ.supersededByGlobalKey
      || !occ.refinedRole
      || occ.category === "correlative_frame"
      || occ.category === "idiomatic_collocation"
    ) {
      return false;
    }
    const skelStart = occ.skeletonRanges[0]?.[0] ?? occ.fullSpanRange[0];
    const skelEnd = occ.tailRange
      ? Math.max(occ.skeletonRanges[occ.skeletonRanges.length - 1]?.[1] ?? occ.fullSpanRange[1], occ.tailRange[1])
      : (occ.skeletonRanges[occ.skeletonRanges.length - 1]?.[1] ?? occ.fullSpanRange[1]);
    return b.globalRange[0] < skelEnd && skelStart < b.globalRange[1];
  });
  if (activeOutgoingConstruction?.refinedRole && actions.length > 0) {
    const skelStart = activeOutgoingConstruction.skeletonRanges[0]?.[0] ?? activeOutgoingConstruction.fullSpanRange[0];
    const skelEnd = activeOutgoingConstruction.tailRange
      ? Math.max(
          activeOutgoingConstruction.skeletonRanges[activeOutgoingConstruction.skeletonRanges.length - 1]?.[1]
            ?? activeOutgoingConstruction.fullSpanRange[1],
          activeOutgoingConstruction.tailRange[1],
        )
      : (activeOutgoingConstruction.skeletonRanges[activeOutgoingConstruction.skeletonRanges.length - 1]?.[1]
          ?? activeOutgoingConstruction.fullSpanRange[1]);
    for (const act of actions) {
      if (
        act.targetRange
        && !(act.targetRange[0] < skelEnd && skelStart < act.targetRange[1])
      ) {
        act.roleLabel = activeOutgoingConstruction.refinedRole;
      }
    }
  }

  const first = actions[0];
  const markerPart = first.marker ? `（${first.marker}）` : "";
  const targetPart = first.targetSurface ? ` → ${first.targetSurface}` : "";
  return {
    roleSummary: `${first.roleLabel}${markerPart}${targetPart}`,
    actions,
  };
}

function buildPhraseRoleSummary(
  ph: GlobalPhrase,
  corpus: L7CorpusIndex | null | undefined,
): { roleSummary: string; roleTargetRange?: CharRange } {
  const memberSet = new Set(ph.memberGlobalKeys);

  // 1. 优先匹配以当前词组整体作为论元的外部格关系
  const phraseCase = corpus?.caseRelations.find(
    (cr) =>
      (cr.argumentPhraseGlobalKey === ph.globalKey
        || (cr.argumentBunsetsuGlobalKey === ph.headGlobalKey && memberSet.has(cr.argumentBunsetsuGlobalKey)))
      && Boolean(cr.predicateBunsetsuGlobalKey && !memberSet.has(cr.predicateBunsetsuGlobalKey)),
  );
  if (phraseCase) {
    const meta = CASE_ROLE_META[phraseCase.role];
    const marker = phraseCase.marker_surface ? `(${phraseCase.marker_surface})` : "";
    return {
      roleSummary: `作「${meta.label}${marker}」→ ${phraseCase.predicateSurface}`,
      roleTargetRange: phraseCase.globalPredicateRange ?? undefined,
    };
  }

  // 2. 匹配以词组中心文节作为起点的外部修饰关系
  const outerMod = corpus?.modifications.find(
    (m) => m.modifierGlobalKey === ph.headGlobalKey && !memberSet.has(m.headGlobalKey),
  );
  if (outerMod) {
    const meta = MODIFICATION_META[outerMod.method];
    return {
      roleSummary: `作「${meta.label}」→ ${outerMod.headSurface}`,
      roleTargetRange: outerMod.globalHeadAnchorRange,
    };
  }

  // 3. 依据词组中心文节的句根或外部依存给出角色
  const headB = corpus?.bunsetsuByKey.get(ph.headGlobalKey);
  if (headB) {
    if (headB.dep_label === "ROOT") {
      return { roleSummary: "充当句根谓语" };
    }
    if (headB.targetGlobalKey && !memberSet.has(headB.targetGlobalKey)) {
      const targetB = corpus?.bunsetsuByKey.get(headB.targetGlobalKey);
      if (targetB && targetB.head_identity.ud_pos !== "PUNCT" && targetB.head_identity.ud_pos !== "SYM") {
        const depName = resolveDepLabelMeta(headB.dep_label).name;
        return {
          roleSummary: `以「${depName}」→ ${targetB.headSurface || targetB.surface}`,
          roleTargetRange: targetB.globalHeadRange,
        };
      }
    }
  }

  switch (ph.kind) {
    case "nominalized_phrase":
      return { roleSummary: "整体名词化为体言成分" };
    case "adverbial_phrase":
      return { roleSummary: "整体作副词性修饰成分" };
    case "predicate_phrase":
      return { roleSummary: "整体作谓语成分" };
    case "coordination_phrase":
      return { roleSummary: "并列组合为整体体言" };
    default:
      return { roleSummary: "组合为整体体言成分" };
  }
}

function sliceBunsetsuInPhrase(b: GlobalBunsetsu, phraseRange: CharRange): { surface: string; range: CharRange } {
  const start = Math.max(b.globalRange[0], phraseRange[0]);
  const end = Math.min(b.globalRange[1], phraseRange[1]);
  if (end <= start) return { surface: b.headSurface || b.surface, range: b.globalHeadRange };
  if (start === b.globalRange[0] && end === b.globalRange[1]) {
    return { surface: b.surface, range: b.globalRange };
  }
  const chars = Array.from(b.surface);
  return {
    surface: chars.slice(start - b.globalRange[0], end - b.globalRange[0]).join("") || b.headSurface,
    range: [start, end],
  };
}

function buildPhraseFormation(
  ph: GlobalPhrase,
  corpus: L7CorpusIndex | null | undefined,
): { formationSummary: string; parts: SyntaxPhrasePart[] } {
  if (!corpus) {
    return {
      formationSummary: PHRASE_KIND_META[ph.kind]?.label ?? "词组组合",
      parts: [],
    };
  }

  const memberSet = new Set(ph.memberGlobalKeys);
  const members = ph.memberGlobalKeys
    .map((key) => corpus.bunsetsuByKey.get(key))
    .filter((b): b is GlobalBunsetsu => Boolean(b))
    .sort((a, b) => a.globalRange[0] - b.globalRange[0]);
  const headB = corpus.bunsetsuByKey.get(ph.headGlobalKey) ?? members[members.length - 1] ?? null;

  if (ph.kind === "nominalized_phrase") {
    const parts: SyntaxPhrasePart[] = [];
    const preceding = members.filter((m) => m.globalKey !== headB?.globalKey);
    if (preceding.length) {
      const preRange: CharRange = [preceding[0].globalRange[0], preceding[preceding.length - 1].globalRange[1]];
      parts.push({
        roleLabel: "前置谓语/小句",
        surface: preceding.map((m) => m.surface).join(""),
        range: preRange,
      });
    }
    if (headB) {
      if (!preceding.length && headB.globalAttachmentRange) {
        parts.push({
          roleLabel: "前接成分",
          surface: headB.headSurface,
          range: headB.globalHeadRange,
        });
        parts.push({
          roleLabel: "名词化标记",
          surface: headB.attachmentSurface.replace(/[。、．，！？\s]+$/u, ""),
          range: headB.globalAttachmentRange,
        });
      } else {
        const clipped = sliceBunsetsuInPhrase(headB, ph.globalRange);
        parts.push({
          roleLabel: "名词化中心",
          surface: clipped.surface,
          range: clipped.range,
        });
      }
    }
    return {
      formationSummary: "谓语或小句 + 名词化形式成分（の/こと/さ等）",
      parts,
    };
  }

  if (ph.kind === "coordination_phrase") {
    const parts: SyntaxPhrasePart[] = members.map((m) => {
      const clipped = sliceBunsetsuInPhrase(m, ph.globalRange);
      return {
        roleLabel: m.globalKey === ph.headGlobalKey ? "并列尾项" : "并列项",
        surface: clipped.surface,
        range: clipped.range,
      };
    });
    return {
      formationSummary: `由 ${members.length} 个体言成分并列连接形成`,
      parts,
    };
  }

  if (ph.kind === "adverbial_phrase") {
    const parts: SyntaxPhrasePart[] = members.map((m, idx) => {
      const clipped = sliceBunsetsuInPhrase(m, ph.globalRange);
      return {
        roleLabel: idx === members.length - 1 ? "状语核心" : "修饰前置",
        surface: clipped.surface,
        range: clipped.range,
      };
    });
    return {
      formationSummary: "由副词/拟态或连用成分组合为状语",
      parts,
    };
  }

  if (ph.kind === "predicate_phrase") {
    const parts: SyntaxPhrasePart[] = members.map((m) => {
      const clipped = sliceBunsetsuInPhrase(m, ph.globalRange);
      return {
        roleLabel: m.globalKey === ph.headGlobalKey ? "核心谓语" : "补助/辅助成分",
        surface: clipped.surface,
        range: clipped.range,
      };
    });
    return {
      formationSummary: "核心谓语与补助/句末功能成分组合",
      parts,
    };
  }

  if (ph.kind === "compound_nominal") {
    const parts: SyntaxPhrasePart[] = members.map((m) => {
      const clipped = sliceBunsetsuInPhrase(m, ph.globalRange);
      return {
        roleLabel: m.globalKey === ph.headGlobalKey ? "末位中心" : "前置词干",
        surface: clipped.surface,
        range: clipped.range,
      };
    });
    return {
      formationSummary: "连续体言复合形成整体名词",
      parts,
    };
  }

  // nominal_phrase：优先结合子词组、内嵌连体从句与内部修饰边拆解“如何形成”，并严格对齐词组边界
  const parts: SyntaxPhrasePart[] = [];
  const covered: CharRange[] = [];
  const isCovered = (range: CharRange) =>
    covered.some((c) => c[0] <= range[0] && range[1] <= c[1]);

  const internalClauses = corpus.clauses
    .filter(
      (c) =>
        c.kind === "adnominal"
        && c.memberGlobalKeys.some((mk) => memberSet.has(mk))
        && c.globalRange[0] >= ph.globalRange[0]
        && c.globalRange[1] < (headB?.globalRange[1] ?? ph.globalRange[1]),
    )
    .sort((a, b) => a.globalRange[0] - b.globalRange[0] || (b.globalRange[1] - b.globalRange[0]) - (a.globalRange[1] - a.globalRange[0]));

  for (const c of internalClauses) {
    if (isCovered(c.globalRange)) continue;
    parts.push({
      roleLabel: CLAUSE_KIND_META[c.kind].label,
      surface: c.segments.join(" … "),
      range: c.globalRange,
    });
    covered.push(c.globalRange);
  }

  const children = ph.childGlobalKeys
    .map((k) => corpus.phraseByKey.get(k))
    .filter((child): child is GlobalPhrase => Boolean(child && child.memberGlobalKeys.length > 1))
    .sort((a, b) => a.globalRange[0] - b.globalRange[0]);

  for (const child of children) {
    if (isCovered(child.globalRange)) continue;
    parts.push({
      roleLabel: `子${PHRASE_KIND_META[child.kind]?.label ?? "词组"}`,
      surface: child.surface,
      range: child.globalRange,
    });
    covered.push(child.globalRange);
  }

  const internalMods = corpus.modifications
    .filter(
      (m) =>
        memberSet.has(m.modifierGlobalKey)
        && memberSet.has(m.headGlobalKey)
        && m.headGlobalKey === ph.headGlobalKey,
    )
    .sort((a, b) => a.globalModifierRange[0] - b.globalModifierRange[0]);

  for (const m of internalMods) {
    const modRange: CharRange = [
      m.fullModifierRanges[0]?.[0] ?? m.globalModifierRange[0],
      m.fullModifierRanges[m.fullModifierRanges.length - 1]?.[1] ?? m.globalModifierRange[1],
    ];
    if (isCovered(modRange) || isCovered(m.globalModifierRange)) continue;
    parts.push({
      roleLabel: MODIFICATION_META[m.method].short,
      surface: m.fullModifierSurface || m.modifierSurface,
      range: modRange,
    });
    covered.push(modRange);
  }

  if (!parts.length) {
    for (const m of members) {
      if (m.globalKey === headB?.globalKey) continue;
      const clipped = sliceBunsetsuInPhrase(m, ph.globalRange);
      const depMeta = resolveDepLabelMeta(m.dep_label);
      parts.push({
        roleLabel: depMeta.name !== "未知关联" && depMeta.name !== "关联" ? depMeta.name : "前项修饰",
        surface: clipped.surface,
        range: clipped.range,
      });
    }
  }

  if (headB) {
    const clipped = sliceBunsetsuInPhrase(headB, ph.globalRange);
    parts.push({
      roleLabel: "中心体言",
      surface: clipped.surface,
      range: clipped.range,
    });
  }

  parts.sort((a, b) => a.range[0] - b.range[0]);
  const modLabels = [...new Set(parts.slice(0, -1).map((p) => p.roleLabel))];
  const formationSummary =
    modLabels.length && headB
      ? `由「${modLabels.join(" + ")}」修饰中心「${headB.headSurface || headB.surface}」形成`
      : "前置修饰成分与中心体言组合形成";

  return { formationSummary, parts };
}

/**
 * 构建词典 Header 右上第三栏所需的 L7 全中文语法身份（普通文字格式，不暴露英文内部标签）。
 */
export function buildSyntaxHeaderIdentity(focus: L7FocusContext | null): SyntaxHeaderIdentity | null {
  if (!focus) return null;
  const token = focus.primaryToken;
  if (!token) return null;

  const primary = formatIdentityShort(token.identity.ud_pos, token.identity.subkind);
  const secondary: string[] = [];

  const entityZh = formatEntityChinese(token.identity.entity_label);
  if (entityZh) {
    secondary.push(entityZh);
  }

  for (const wf of focus.wordFormations) {
    const label = WORD_FORMATION_META[wf.kind]?.label;
    if (label && label !== primary && !secondary.includes(label)) {
      secondary.push(label);
    }
  }

  for (const fg of focus.fixedGroups) {
    const label = FIXED_GROUP_LABELS[fg.groupKind]?.label;
    if (label && label !== primary && !secondary.includes(label)) {
      secondary.push(label);
    }
  }

  if (focus.bunsetsu?.dep_label === "ROOT") {
    secondary.push("句根");
  } else if (token.identity.status === "candidate") {
    secondary.push("多义候选");
  }

  return {
    primary,
    secondary: secondary.slice(0, 2),
  };
}

/**
 * 构建右侧「语法」面板视图：
 * - 「文节构成」：明确说明当前文节在句中的句法作用（充当何种格/修饰/谓语角色、指向或承接谁）及内部构成；
 * - 「词组构成」：明确说明包含焦点的词组在句中作为什么成分、如何由子词组/从句/修饰语与中心语形成；
 * - 「语法解说」：承载命中规则及后续 L8/L9 语法说明。
 */
export function buildSyntaxPanelView(
  focus: L7FocusContext | null,
  explanations: LanguageExplanation[] = [],
  contextOffset = 0,
  corpus: L7CorpusIndex | null = null,
): SyntaxPanelView {
  const headerIdentity = buildSyntaxHeaderIdentity(focus);
  if (!focus) {
    return {
      headerIdentity: null,
      bunsetsu: null,
      phrases: [],
      grammarNotes: [],
      hasBody: false,
    };
  }

  let bunsetsu: SyntaxBunsetsuBreakdown | null = null;
  if (focus.bunsetsu) {
    const b = focus.bunsetsu;
    const { roleSummary, actions } = buildBunsetsuActions(b, focus, corpus);
    const parts = buildBunsetsuParts(b, focus, corpus);

    const incoming: SyntaxBunsetsuIncoming[] = [
      ...focus.incomingCase.map((cr) => {
        const s = cr.fullArgumentRanges[0]?.[0] ?? cr.globalArgumentRange[0];
        const e = cr.fullArgumentRanges[cr.fullArgumentRanges.length - 1]?.[1] ?? cr.globalArgumentRange[1];
        return {
          roleLabel: CASE_ROLE_META[cr.role].short,
          surface: cr.fullArgumentSurface,
          marker: cr.marker_surface || undefined,
          range: [s, e] as CharRange,
          anchorRange: cr.globalArgumentAnchorRange,
        };
      }),
      ...focus.incomingMods.map((m) => {
        const s = m.fullModifierRanges[0]?.[0] ?? m.globalModifierRange[0];
        const e = m.fullModifierRanges[m.fullModifierRanges.length - 1]?.[1] ?? m.globalModifierRange[1];
        return {
          roleLabel: MODIFICATION_META[m.method].short,
          surface: m.fullModifierSurface,
          marker: m.marker_surface || undefined,
          range: [s, e] as CharRange,
          anchorRange: m.globalModifierAnchorRange,
        };
      }),
    ].sort((a, c) => a.range[0] - c.range[0]);

    const formations: SyntaxBunsetsuFormation[] = focus.wordFormations
      .filter((wf) => rangeContained(wf.globalRange, b.globalRange))
      .map((wf) => {
        const subTokens = corpus
          ? corpus.tokenIdentities
              .filter((t) => rangeContained(t.globalRange, wf.globalRange))
              .sort((a, c) => a.globalRange[0] - c.globalRange[0])
              .map((t) => t.surface)
          : [];
        const kindMeta = WORD_FORMATION_META[wf.kind];
        const posMeta = UD_POS_META[wf.overall_identity.ud_pos];
        return {
          label: kindMeta?.label ?? "构词",
          kindColor: kindMeta?.color,
          surface: wf.surface,
          components: subTokens.length > 1 ? subTokens : [],
          resultLabel: formatIdentityShort(wf.overall_identity.ud_pos, wf.overall_identity.subkind),
          resultColor: posMeta?.color,
          resultBg: posMeta?.softBg,
          resultBorder: posMeta?.border,
          range: wf.globalRange,
        };
      });

    const fixedGroups = focus.fixedGroups
      .filter((fg) => rangeContained(fg.globalRange, b.globalRange))
      .map((fg) => {
        const meta = FIXED_GROUP_LABELS[fg.groupKind];
        return {
          label: meta?.label ?? "固定表达",
          color: meta?.color,
          surface: fg.surface,
          range: fg.globalRange,
        };
      });

    bunsetsu = {
      surface: b.surface,
      range: b.globalRange,
      headSurface: b.headSurface,
      headBaseSurface: b.headBaseSurface,
      attachmentSurface: b.attachmentSurface,
      roleSummary,
      actions,
      incoming,
      parts,
      formations,
      fixedGroups,
      adjustments: b.adjustments.map((a) => ADJUSTMENT_LABELS[a] ?? a),
    };
  }

  // 词组构成：过滤 clausal_modifier 与单文节等价包裹，按包含结构保留有区分度的外层与内层词组
  const bunsetsuRange = focus.bunsetsu?.globalRange ?? null;
  const rawPhrases = focus.phrases.filter((ph) => {
    if (ph.kind === "clausal_modifier") return false;
    if (
      bunsetsuRange
      && rangesEqual(ph.globalRange, bunsetsuRange)
      && ph.memberGlobalKeys.length <= 1
    ) {
      return false;
    }
    return true;
  });

  // 仅当两个同类名词词组存在纯嵌套链时保留外围（若内层与外层有不同外部格角色或被不同从句切分则保留）
  const dedupedPhrases = rawPhrases.filter((ph, idx) => {
    if (ph.kind !== "nominal_phrase") return true;
    const outerSameKind = rawPhrases.find(
      (other, otherIdx) =>
        otherIdx !== idx
        && other.kind === "nominal_phrase"
        && other.globalRange[0] <= ph.globalRange[0]
        && other.globalRange[1] >= ph.globalRange[1]
        && (other.globalRange[1] - other.globalRange[0]) > (ph.globalRange[1] - ph.globalRange[0]),
    );
    return !outerSameKind;
  });

  const phrases: SyntaxPhraseConstituent[] = dedupedPhrases.map((ph) => {
    const { roleSummary, roleTargetRange } = buildPhraseRoleSummary(ph, corpus);
    const { formationSummary, parts } = buildPhraseFormation(ph, corpus);
    return {
      key: ph.globalKey,
      kindLabel: PHRASE_KIND_META[ph.kind]?.label ?? "词组",
      surface: ph.surface,
      range: ph.globalRange,
      roleSummary,
      roleTargetRange,
      formationSummary,
      parts,
    };
  });

  const grammarNotes: SyntaxGrammarNote[] = [];
  const seenNoteIds = new Set<string>();
  for (const exp of explanations) {
    const gStart = exp.char_range[0] + contextOffset;
    const gEnd = exp.char_range[1] + contextOffset;
    if (gEnd <= focus.range[0] || gStart >= focus.range[1]) continue;
    if (!exp.title && !exp.summary) continue;
    const noteId = exp.id || `${gStart}:${gEnd}:${exp.title}`;
    if (seenNoteIds.has(noteId)) continue;
    seenNoteIds.add(noteId);
    grammarNotes.push({
      id: noteId,
      title: exp.title,
      summary: exp.summary,
      range: [gStart, gEnd],
    });
  }

  return {
    headerIdentity,
    bunsetsu,
    phrases,
    grammarNotes,
    hasBody: Boolean(bunsetsu || phrases.length || grammarNotes.length),
  };
}
