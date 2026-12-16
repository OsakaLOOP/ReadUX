import type {
  GlobalClauseRelationRef,
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
  GlobalSuppressedRelation,
} from "../construction/model.ts";
import { NOMINAL_POS, overlaps } from "./corpusIndex.ts";
import {
  CASE_ROLE_META,
  COORDINATION_EDGE_META,
  INDEPENDENT_ROLE_META,
  MODIFICATION_META,
  ROOT_ROLE_META,
  formatPosChinese,
  resolveDepLabelMeta,
  type IndependentMarkerKind,
} from "./taxonomy.ts";
import type {
  BunsetsuVisualRole,
  CharRange,
  GlobalBunsetsu,
  GlobalCaseRelation,
  GlobalCoordination,
  GlobalLogicalSentence,
  GlobalModification,
  GlobalQuoteScope,
  IndependentSyntaxMarker,
  UnifiedSyntaxEdge,
} from "./types.ts";

export const COMPACT_ROLE_CHAR: Record<string, string> = {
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

const CONSTRUCTION_EDGE_META = {
  color: "#b45309",
  softBg: "rgba(180, 83, 9, 0.10)",
  border: "rgba(180, 83, 9, 0.38)",
};

function createConstructionEdge(params: {
  key: string;
  srcB: GlobalBunsetsu;
  tgtB: GlobalBunsetsu;
  occ: GlobalConstructionOccurrence;
  roleShort: string;
  roleFull?: string;
  fullSourceRanges?: CharRange[];
  markerRanges?: CharRange[];
}): UnifiedSyntaxEdge {
  const { srcB, tgtB, occ, roleShort } = params;
  const full = params.roleFull ?? roleShort;
  const srcSurf = srcB.headSurface || srcB.surface;
  const tgtSurf = tgtB.headSurface || tgtB.surface;
  return {
    key: params.key,
    kind: "construction",
    srcKey: srcB.globalKey,
    tgtKey: tgtB.globalKey,
    srcAnchorRange: srcB.globalHeadRange,
    fullSourceRanges: params.fullSourceRanges ?? srcB.constituentRanges,
    markerRanges: params.markerRanges ?? [],
    targetRange: tgtB.globalHeadRange,
    srcHeadSurface: srcSurf,
    roleShort,
    roleFull: full,
    label: roleShort,
    color: CONSTRUCTION_EDGE_META.color,
    softBg: CONSTRUCTION_EDGE_META.softBg,
    border: CONSTRUCTION_EDGE_META.border,
    sourceColor: CONSTRUCTION_EDGE_META.color,
    sourceSoftBg: CONSTRUCTION_EDGE_META.softBg,
    sourceBorder: CONSTRUCTION_EDGE_META.border,
    targetColor: CONSTRUCTION_EDGE_META.color,
    targetSoftBg: CONSTRUCTION_EDGE_META.softBg,
    dashed: true,
    tooltip: `${srcB.constituentSurface || srcSurf} → ${tgtSurf}（${full}）`,
    grammarKey: occ.globalKey,
  };
}

/**
 * 构建统一句法关系边集合：
 * 1. 优先采用语义更精确的格关系与修饰关系（按 src->tgt 去重）；
 * 2. 区分感叹/填充/插入语/独立呼语为仅带自指插入箭头的独立标记，不向其他语素连线；
 * 3. 对仍未覆盖、非跨句且非标点/符号的文节依存，使用「未知关联」等中文名称兜底；
 * 4. 协同 L9 构式完成骨架内部边排除、跨文节出边与惯用搭配改写、呼应框架边替代及自身关系边补全；
 * 5. 同时返回每个源文节的主出向边映射 primaryEdgeBySrc 与独立成分映射 independentByKey。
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
  suppressedRelations?: GlobalSuppressedRelation[];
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
  const suppressedByRefKey = new Map<string, GlobalSuppressedRelation>();
  const suppressedSrcKeys = new Set<string>();
  for (const sup of params.suppressedRelations ?? []) {
    suppressedByRefKey.set(sup.l7RefGlobalKey, sup);
  }

  for (const cr of params.caseRelations) {
    if (!cr.globalPredicateRange || !cr.predicateBunsetsuGlobalKey) continue;
    const srcKey = cr.argumentBunsetsuGlobalKey;
    const tgtKey = cr.predicateBunsetsuGlobalKey;
    if (srcKey === tgtKey) continue;
    const sup = suppressedByRefKey.get(cr.globalKey);
    if (sup && !sup.divert_to) {
      suppressedSrcKeys.add(srcKey);
      continue;
    }
    const pairKey = `${srcKey}->${tgtKey}`;
    if (seenPairs.has(pairKey)) continue;
    const srcBunsetsu = lookupBunsetsu(srcKey);
    if (sup?.divert_to === "modification.adverbial_direct") {
      const modMeta = MODIFICATION_META.adverbial_direct;
      const marker = cr.marker_surface ? ` ${cr.marker_surface}` : "";
      const divertedEdge: UnifiedSyntaxEdge = {
        key: `edge-mod-divert:${cr.globalKey}`,
        kind: "mod",
        modMethod: "adverbial_direct",
        srcKey,
        tgtKey,
        srcAnchorRange: cr.globalArgumentAnchorRange,
        fullSourceRanges: cr.fullArgumentRanges,
        markerRanges: cr.markerRanges,
        targetRange: cr.globalPredicateRange,
        srcHeadSurface: srcBunsetsu?.headSurface || srcBunsetsu?.surface || cr.argumentSurface,
        roleShort: modMeta.short,
        roleFull: modMeta.label,
        label: `${modMeta.short}${marker}`,
        color: modMeta.color,
        softBg: modMeta.softBg,
        border: modMeta.border,
        sourceColor: modMeta.color,
        sourceSoftBg: modMeta.softBg,
        sourceBorder: modMeta.border,
        targetColor: modMeta.color,
        targetSoftBg: modMeta.softBg,
        dashed: true,
        tooltip: `${cr.fullArgumentSurface} → ${cr.predicateSurface}（${modMeta.label}）`,
      };
      edges.push(divertedEdge);
      seenPairs.add(pairKey);
      if (!primaryEdgeBySrc.has(srcKey)) primaryEdgeBySrc.set(srcKey, divertedEdge);
      continue;
    }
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
    const sup = suppressedByRefKey.get(m.globalKey);
    if (sup && !sup.divert_to) {
      suppressedSrcKeys.add(srcKey);
      continue;
    }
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
    if (suppressedSrcKeys.has(b.globalKey)) continue;
    if (!b.targetGlobalKey || !b.dep_label || b.dep_label === "ROOT" || b.dep_label === "punct") continue;
    if (suppressedByRefKey.has(`${b.unitId}:bdep:${b.id}:${b.targetGlobalKey.split(":").pop()}`)) continue;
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

  const clearIndependentMarker = (bKey: string) => {
    if (!independentByKey.has(bKey)) return;
    independentByKey.delete(bKey);
    const idx = independentMarkers.findIndex((m) => m.bunsetsuKey === bKey);
    if (idx >= 0) independentMarkers.splice(idx, 1);
  };

  // L9 构式协同：
  // 1) 直接移除被同一非 G7 构式骨架覆盖的内部碎片 UD 关系箭头（源、目标文节主辞均落入同一连续骨架区间）；
  // 2) 保留并改写骨架与外层主辞之间的连接箭头，优先采用纯净中文 refinedRole 精化标签并去重；
  // 3) 惯用搭配（G7）论元指向搭配谓语的边改写为 refinedRole（缺失时补全自身关系边）；
  // 4) 呼应框架（G4）替代被其接管的 L7 UD 边（含陈述副词的误标「副修」），并显示头→尾呼应关系边；
  // 5) 对 L7 缺失出边的 G2/G5 构式（绑定了 consequent/host_clause 槽位）补全 L9 自身关系边。
  let finalEdges = edges;
  if (params.constructions?.length) {
    const constructionByKey = new Map<string, GlobalConstructionOccurrence>(
      params.constructions.map((o) => [o.globalKey, o]),
    );
    const resolveEffectiveConstruction = (occ: GlobalConstructionOccurrence): GlobalConstructionOccurrence => {
      let cur = occ;
      const visited = new Set<string>([cur.globalKey]);
      while (cur.supersededByGlobalKey && constructionByKey.has(cur.supersededByGlobalKey)) {
        const next = constructionByKey.get(cur.supersededByGlobalKey)!;
        if (visited.has(next.globalKey)) break;
        visited.add(next.globalKey);
        cur = next;
      }
      return cur;
    };

    const getSkeletonSpans = (occ: GlobalConstructionOccurrence): CharRange[] =>
      occ.skeletonRanges.map((r, i) => {
        if (i === occ.skeletonRanges.length - 1 && occ.tailRange) {
          return [r[0], Math.max(r[1], occ.tailRange[1])];
        }
        return r;
      });

    const contiguousSkeletonSpans: CharRange[] = [];
    for (const occ of params.constructions) {
      if (occ.supersededByGlobalKey || occ.category === "idiomatic_collocation") continue;
      for (const span of getSkeletonSpans(occ)) {
        contiguousSkeletonSpans.push(span);
      }
    }

    const headInside = (b: GlobalBunsetsu, span: CharRange): boolean =>
      b.globalHeadRange[0] >= span[0] && b.globalHeadRange[1] <= span[1];

    const sameSentence = (aKey: string, bKey: string): boolean => {
      if (sentenceByBunsetsuKey.size === 0) return true;
      const sa = sentenceByBunsetsuKey.get(aKey);
      const sb = sentenceByBunsetsuKey.get(bKey);
      return !sa || !sb || sa === sb;
    };

    const allKnownBunsetsu: GlobalBunsetsu[] = [...params.bunsetsu];
    if (params.bunsetsuByKey) {
      for (const b of params.bunsetsuByKey.values()) {
        if (!localMap.has(b.globalKey)) allKnownBunsetsu.push(b);
      }
    }
    const findSpanBunsetsu = (span: CharRange): GlobalBunsetsu | undefined => {
      const headHits = allKnownBunsetsu
        .filter((b) => overlaps(b.globalHeadRange, span))
        .sort((a, b) => b.globalRange[1] - a.globalRange[1]);
      if (headHits.length) return headHits[0];
      const fullHits = allKnownBunsetsu
        .filter((b) => overlaps(b.globalRange, span))
        .sort((a, b) => b.globalRange[1] - a.globalRange[1]);
      return fullHits[0];
    };

    const kept: UnifiedSyntaxEdge[] = [];
    const seenExternalBySkelTarget = new Map<string, number>();

    for (const edge of edges) {
      const srcB = lookupBunsetsu(edge.srcKey);
      const tgtB = lookupBunsetsu(edge.tgtKey);
      if (srcB && tgtB) {
        // 规则 1：屏蔽构式骨架内部无意义的 UD 关系箭头
        const insideSameSkeleton = contiguousSkeletonSpans.some(
          (span) => headInside(srcB, span) && headInside(tgtB, span),
        );
        if (insideSameSkeleton) {
          continue;
        }

        // 规则 3：G7 惯用搭配的论元 -> 谓语边改写为纯中文 refinedRole
        const matchedColloc = params.constructions.find((occ) => {
          if (occ.category !== "idiomatic_collocation" || occ.supersededByGlobalKey) return false;
          const argSlot = occ.slots.find((s) => s.name === "arg");
          const predSlot = occ.slots.find((s) => s.name === "pred");
          if (!argSlot || !predSlot) return false;
          return overlaps(srcB.globalHeadRange, argSlot.globalRange)
            && overlaps(tgtB.globalHeadRange, predSlot.globalRange);
        });
        if (matchedColloc) {
          edge.grammarKey = matchedColloc.globalKey;
          if (matchedColloc.refinedRole) {
            edge.roleShort = matchedColloc.refinedRole;
            edge.roleFull = matchedColloc.refinedRole;
            edge.label = matchedColloc.refinedRole;
            edge.tooltip = `${srcB.constituentSurface} → ${tgtB.headSurface || tgtB.surface}（${matchedColloc.refinedRole}）`;
          }
        } else {
          // 规则 2：构式骨架指向外层主辞/谓语的边保留，去重并改写标签（优先活跃构式，其次关联至外层呼应框架）
          const matchesOutgoing = (occ: GlobalConstructionOccurrence): boolean => {
            if (occ.category === "correlative_frame" || occ.category === "idiomatic_collocation") {
              return false;
            }
            const spans = getSkeletonSpans(occ);
            const skelStart = spans[0]?.[0] ?? occ.fullSpanRange[0];
            const skelEnd = spans[spans.length - 1]?.[1] ?? occ.fullSpanRange[1];
            const srcOverlapsSkel = overlaps(srcB.globalRange, [skelStart, skelEnd]);
            const tgtInsideSkel = spans.some((sr) => overlaps(tgtB.globalHeadRange, sr));
            const tgtIsAntecedent = occ.slots.some(
              (s) => s.name === "antecedent" && overlaps(tgtB.globalHeadRange, s.globalRange),
            );
            return srcOverlapsSkel && !tgtInsideSkel && !tgtIsAntecedent;
          };
          const outgoingConst =
            params.constructions.find((occ) => !occ.supersededByGlobalKey && matchesOutgoing(occ))
            ?? params.constructions.find((occ) => Boolean(occ.supersededByGlobalKey) && matchesOutgoing(occ));
          if (outgoingConst) {
            const effOcc = resolveEffectiveConstruction(outgoingConst);
            const dedupKey = `${effOcc.globalKey}->${edge.tgtKey}`;
            const prevIdx = seenExternalBySkelTarget.get(dedupKey);
            edge.grammarKey = effOcc.globalKey;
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

    // 规则 4：G4 呼应框架替代被其接管的 L7 UD 边（含陈述副词的误标 副修/限定），并显示自身头→尾呼应关系边
    for (const occ of params.constructions) {
      if (occ.supersededByGlobalKey || occ.category !== "correlative_frame" || occ.skeletonRanges.length < 2) {
        continue;
      }
      const spans = getSkeletonSpans(occ);
      const headSpan = spans[0];
      const tailSpan = spans[spans.length - 1];
      const headB = findSpanBunsetsu(headSpan);
      const tailB = findSpanBunsetsu(tailSpan);
      if (!headB || !tailB || headB.globalKey === tailB.globalKey) continue;
      if (!sameSentence(headB.globalKey, tailB.globalKey)) continue;

      const isAdverbialHead =
        headB.globalHeadRange[0] >= headSpan[0]
        && headB.globalHeadRange[1] <= headSpan[1]
        && headB.attachments.case_morpheme_indices.length === 0
        && headB.attachments.connective_morpheme_indices.length === 0;
      const roleShort = occ.refinedRole || "呼应框架";
      const l9Edge = createConstructionEdge({
        key: `edge-l9:${occ.globalKey}`,
        srcB: headB,
        tgtB: tailB,
        occ,
        roleShort,
        fullSourceRanges: [headSpan],
      });

      const isSupersededEdge = (e: UnifiedSyntaxEdge): boolean => {
        if (e.kind === "construction") return false;
        if (e.srcKey === headB.globalKey && e.tgtKey === tailB.globalKey) return true;
        return (
          isAdverbialHead
          && e.srcKey === headB.globalKey
          && ((e.kind === "mod" && (e.modMethod === "adverbial_direct" || e.modMethod === "determiner"))
            || e.kind === "dep")
        );
      };

      let replaced = false;
      for (let i = kept.length - 1; i >= 0; i--) {
        if (!isSupersededEdge(kept[i])) continue;
        if (!replaced) {
          kept[i] = l9Edge;
          replaced = true;
        } else {
          kept.splice(i, 1);
        }
      }
      if (!replaced) {
        const dup = kept.some(
          (e) => e.srcKey === headB.globalKey && e.tgtKey === tailB.globalKey && e.grammarKey === occ.globalKey,
        );
        if (!dup) {
          kept.push(l9Edge);
        }
      }
      clearIndependentMarker(headB.globalKey);
    }

    // 规则 5：当 L7 缺失直连边时，补全 G7 惯用搭配与 G2/G5 带后项槽构式的 L9 自身关系边
    for (const occ of params.constructions) {
      if (occ.supersededByGlobalKey) continue;
      if (occ.category === "idiomatic_collocation") {
        const argSlot = occ.slots.find((s) => s.name === "arg");
        const predSlot = occ.slots.find((s) => s.name === "pred");
        if (!argSlot || !predSlot) continue;
        const argB = findSpanBunsetsu(argSlot.globalRange);
        const predB = findSpanBunsetsu(predSlot.globalRange);
        if (!argB || !predB || argB.globalKey === predB.globalKey) continue;
        if (!sameSentence(argB.globalKey, predB.globalKey)) continue;
        if (kept.some((e) => e.srcKey === argB.globalKey && e.tgtKey === predB.globalKey)) continue;
        kept.push(
          createConstructionEdge({
            key: `edge-l9:${occ.globalKey}`,
            srcB: argB,
            tgtB: predB,
            occ,
            roleShort: occ.refinedRole || "惯用搭配",
            fullSourceRanges: [argSlot.globalRange],
          }),
        );
        clearIndependentMarker(argB.globalKey);
      } else if (occ.category === "clausal_connective" || occ.category === "adnominal_quotation") {
        const consSlot = occ.slots.find(
          (s) =>
            s.role === "consequent"
            || s.role === "host_clause"
            || s.role === "predicate_speech"
            || s.role === "predicate_perception",
        );
        if (!consSlot) continue;
        const spans = getSkeletonSpans(occ);
        const skelSpan = spans[spans.length - 1];
        if (!skelSpan) continue;
        const skelB = findSpanBunsetsu(skelSpan);
        const consB = findSpanBunsetsu(consSlot.globalRange);
        if (!skelB || !consB || skelB.globalKey === consB.globalKey) continue;
        if (skelB.dep_label === "ROOT" || !sameSentence(skelB.globalKey, consB.globalKey)) continue;
        if (kept.some((e) => e.srcKey === skelB.globalKey)) continue;
        kept.push(
          createConstructionEdge({
            key: `edge-l9:${occ.globalKey}`,
            srcB: skelB,
            tgtB: consB,
            occ,
            roleShort: occ.refinedRole || (occ.category === "adnominal_quotation" ? "同位" : "接续"),
          }),
        );
        clearIndependentMarker(skelB.globalKey);
      }
    }

    finalEdges = kept;
  }

  // L9 子域 B 关系短标签选择性精化与下钻键绑定：
  // 保留简洁自洽的 L7 短标签（preservesL7Label=true），仅精化高混杂粗标签（状修/斜格/对象/连用/复合格/dep 等）；
  // 已被子域 A 构式改写或新建的边不再被子域 B 标签覆写。
  if (params.relationExplanations?.length) {
    const relByRef = new Map<string, GlobalRelationExplanation>();
    for (const rel of params.relationExplanations) {
      relByRef.set(rel.l7RefId ? rel.l7RefGlobalKey : rel.globalKey, rel);
    }
    for (const edge of finalEdges) {
      if (edge.kind === "construction") continue;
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
      const governedBySubdomainA = Boolean(edge.grammarKey);
      if (!edge.grammarKey) {
        edge.grammarKey = rel.relatedOccurrenceGlobalKey ?? rel.globalKey;
      }
      if (!governedBySubdomainA && !rel.preservesL7Label && rel.shortLabel) {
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
