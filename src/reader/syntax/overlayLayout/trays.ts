// 句法叠层阶段 2：文节托盘与嵌套范围托盘（含标签分配、嵌套包裹与主句绕行虚线）。

import type { BookWritingMode } from "../../ast/types";
import { logicalToPhysicalPoint } from "../../paged/axis";
import type {
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
} from "../../construction/model";
import type { SyntaxDisplayOptions } from "../options";
import {
  buildSentenceScopeTrays,
  layoutUnifiedBottomTrays,
  resolveBunsetsuGrammarKey,
  resolveBunsetsuVisualRole,
  type UnifiedBottomTrayInput,
} from "../model";
import type {
  CharRange,
  GlobalBunsetsu,
  GlobalCaseRelation,
  GlobalLogicalSentence,
  GlobalModification,
  L7CorpusIndex,
} from "../types";
import {
  assignTrayGroupLabels,
  buildBypassDetourPath,
  overlapsRange as overlaps,
} from "../overlayGeometry";
import { formatPosChinese } from "../taxonomy";
import { trimRangeWhitespace } from "./domMeasure";
import type {
  LogicalPartNode,
  MeasureSegmentsFn,
  OverlayBottomTray,
  SentenceScopeTrayList,
  UnifiedEdgeSet,
} from "./types";

export const TRAY_THICKNESS = 14.5;
export const TRAY_STEP = 17.5;
export const TRAY_START_GAP = 4.5;
export const BYPASS_DROP = 5.5;
export const WRAP_TOP_PAD = 1.5;
export const WRAP_BOTTOM_PAD = 1.5;
const WRAP_PAD = 1.5;

interface PendingTray extends UnifiedBottomTrayInput {
  segIdx: number;
  rectIdx: number;
  inlineStart: number;
  inlineSpan: number;
  baseBlockEnd: number;
  color: string;
  fill: string;
  border: string;
  dashed: boolean;
  label: string;
  fallbackLabel: string;
  fullLabel: string;
  showLabel: boolean;
  displayLabel: string;
  labelFontSize: number;
  labelInline?: number;
  range: CharRange;
  tooltip: string;
  isMain: boolean;
  gapHasEmbeddedClause: boolean[];
  wrappedRole?: "outer" | "inner";
  grammarKey?: string;
  anchorRange?: CharRange;
}

export function buildBottomTrays(params: {
  writingMode: BookWritingMode;
  visibleRange: CharRange;
  partNodes: LogicalPartNode[];
  lineMaxBlockEnd: Map<number, number>;
  visibleBunsetsu: GlobalBunsetsu[];
  corpus: L7CorpusIndex;
  options: SyntaxDisplayOptions;
  effectiveFocusBunsetsuKey: string | null;
  effectiveLogicalSentence: GlobalLogicalSentence | null;
  caseRelations: GlobalCaseRelation[];
  modifications: GlobalModification[];
  constructions: GlobalConstructionOccurrence[];
  relationExplanations: GlobalRelationExplanation[];
  morphologyGroups: GlobalMorphologyGroup[];
  primaryEdgeBySrc: UnifiedEdgeSet["primaryEdgeBySrc"];
  independentByKey: UnifiedEdgeSet["independentByKey"];
  measure: MeasureSegmentsFn;
}): {
  bottomTrays: OverlayBottomTray[];
  sentenceScopeTrays: SentenceScopeTrayList;
  lineEndReach: Map<number, number>;
  maxTrayBlockExtent: number;
} {
  const {
    writingMode: wm,
    visibleRange,
    partNodes,
    lineMaxBlockEnd,
    visibleBunsetsu,
    corpus,
    options,
    effectiveFocusBunsetsuKey,
    effectiveLogicalSentence,
    caseRelations,
    modifications,
    constructions,
    relationExplanations,
    morphologyGroups,
    primaryEdgeBySrc,
    independentByKey,
    measure,
  } = params;

  const toPhysical = (inline: number, block: number) => logicalToPhysicalPoint(inline, block, wm);
  const nextTrays: OverlayBottomTray[] = [];
  const pendingTrays: PendingTray[] = [];

  const collectTrayGroup = (group: {
    layer: "bunsetsu" | "scope";
    keyPrefix: string;
    ranges: CharRange[];
    shortLabel: string;
    fallbackLabel?: string;
    fullLabel?: string;
    color: string;
    fill: string;
    border: string;
    dashed: boolean;
    tooltip: string;
    logicalLane: number;
    isMain?: boolean;
    gapHasEmbeddedClause?: boolean[];
    wrappedRole?: "outer" | "inner";
    wrappedPairGroupId?: string;
    grammarKey?: string;
    anchorRange?: CharRange;
  }) => {
    const insetI = 0.75;
    group.ranges.forEach((rawRange, segIdx) => {
      if (!overlaps(rawRange, visibleRange)) return;
      const segRange = trimRangeWhitespace(partNodes, rawRange);
      if (!segRange) return;
      const segs = measure(segRange);
      if (!segs.length) return;
      segs.forEach((seg, rIdx) => {
        const rawSpan = Math.max(6, seg.inlineEnd - seg.inlineStart);
        const iStart = seg.inlineStart + insetI;
        const iSpan = Math.max(4, rawSpan - insetI * 2);
        pendingTrays.push({
          id: `${group.keyPrefix}:${segIdx}:${rIdx}`,
          groupId: group.keyPrefix,
          segIdx,
          rectIdx: rIdx,
          layer: group.layer,
          lineIndex: seg.lineIndex,
          left: seg.inlineStart,
          right: seg.inlineEnd,
          logicalLane: group.logicalLane,
          wrappedPairGroupId: group.wrappedPairGroupId,
          wrappedRole: group.wrappedRole,
          inlineStart: iStart,
          inlineSpan: iSpan,
          baseBlockEnd: lineMaxBlockEnd.get(seg.lineIndex) ?? seg.blockEnd,
          color: group.color,
          fill: group.fill,
          border: group.border,
          dashed: group.dashed,
          label: group.shortLabel,
          fallbackLabel: group.fallbackLabel ?? group.shortLabel,
          fullLabel: group.fullLabel ?? group.shortLabel,
          showLabel: false,
          displayLabel: group.shortLabel,
          labelFontSize: 8.4,
          range: segRange,
          tooltip: group.tooltip,
          isMain: Boolean(group.isMain),
          gapHasEmbeddedClause: group.gapHasEmbeddedClause ?? [],
          grammarKey: group.grammarKey,
          anchorRange: group.anchorRange,
        });
      });
    });
  };

  let sentenceScopeTrays: SentenceScopeTrayList = [];
  if (options.showClauses && effectiveLogicalSentence) {
    const sentKeys = new Set(effectiveLogicalSentence.bunsetsuGlobalKeys);
    const scopeBunsetsu = effectiveLogicalSentence.bunsetsuGlobalKeys
      .map((k) => corpus.bunsetsuByKey.get(k))
      .filter((b): b is GlobalBunsetsu => Boolean(b));
    const scopeMods = modifications.filter((m) => sentKeys.has(m.modifierGlobalKey) && sentKeys.has(m.headGlobalKey));
    const scopeCases = caseRelations.filter(
      (c) => sentKeys.has(c.argumentBunsetsuGlobalKey) && (!c.predicateBunsetsuGlobalKey || sentKeys.has(c.predicateBunsetsuGlobalKey)),
    );
    if (scopeBunsetsu.length) {
      sentenceScopeTrays = buildSentenceScopeTrays({
        sentence: effectiveLogicalSentence,
        bunsetsu: scopeBunsetsu,
        clauses: corpus.clauses,
        phrases: corpus.phrases,
        modifications: scopeMods,
        caseRelations: scopeCases,
        constructions,
        relationExplanations,
        morphologyGroups,
        primaryEdgeBySrc,
      });
    }
  }

  if (options.showBunsetsu && effectiveFocusBunsetsuKey) {
    const focusB =
      visibleBunsetsu.find((b) => b.globalKey === effectiveFocusBunsetsuKey)
      ?? corpus.bunsetsuByKey.get(effectiveFocusBunsetsuKey);
    if (focusB) {
      const role = resolveBunsetsuVisualRole(focusB, primaryEdgeBySrc.get(focusB.globalKey), independentByKey.get(focusB.globalKey));
      const baseTip = focusB.headBaseSurface !== focusB.headSurface
        ? `${focusB.headBaseSurface}（原文：${focusB.headSurface}）`
        : focusB.headSurface;
      const posLabel = formatPosChinese(focusB.head_identity.ud_pos, focusB.head_identity.subkind);
      const bunsetsuGrammarKey = resolveBunsetsuGrammarKey({
        bunsetsu: focusB,
        primaryEdge: primaryEdgeBySrc.get(focusB.globalKey),
        constructions,
        relationExplanations,
        morphologyGroups,
      });
      collectTrayGroup({
        layer: "bunsetsu",
        keyPrefix: `tray-nb:${focusB.globalKey}`,
        ranges: [focusB.globalRange],
        shortLabel: focusB.headBaseSurface,
        fallbackLabel: focusB.headSurface,
        color: role.color,
        fill: role.softBg,
        border: role.border,
        dashed: false,
        tooltip: `文节：${baseTip}${focusB.attachmentSurface ? `｜${focusB.attachmentSurface}` : ""}（${role.roleLabel ? `${role.roleLabel} · ` : ""}${posLabel}）`,
        logicalLane: 0,
        grammarKey: bunsetsuGrammarKey,
        anchorRange: focusB.globalRange,
      });
    }
  }

  if (options.showClauses && sentenceScopeTrays.length) {
    const visibleTrays = sentenceScopeTrays.filter((t) =>
      Boolean(effectiveFocusBunsetsuKey && t.memberKeys.has(effectiveFocusBunsetsuKey)),
    );
    for (const tray of visibleTrays) {
      collectTrayGroup({
        layer: "scope",
        keyPrefix: tray.key,
        ranges: tray.charRanges,
        shortLabel: tray.shortLabel,
        fullLabel: tray.fullLabel,
        color: tray.color,
        fill: tray.softBg,
        border: tray.border,
        dashed: tray.dashed,
        tooltip: tray.tooltip,
        logicalLane: tray.lane,
        isMain: tray.isMain,
        gapHasEmbeddedClause: tray.gapHasEmbeddedClause,
        wrappedRole: tray.wrappedClauseKey ? "outer" : tray.wrappedByPhraseKey ? "inner" : undefined,
        wrappedPairGroupId: tray.wrappedClauseKey ?? tray.wrappedByPhraseKey,
        grammarKey: tray.grammarKey,
        anchorRange: tray.anchorRange,
      });
    }
  }

  const { hasActivePair } = assignTrayGroupLabels(pendingTrays, {
    bunsetsuPrimary: 8.4,
    bunsetsuCompact: 7.2,
    bunsetsuFallback: 7.6,
    scopeBase: 8.4,
    wrapShort: 8.0,
    wrapChar: 7.4,
  });

  const { lanesById } = layoutUnifiedBottomTrays(pendingTrays);
  const wrappedLanesByLine = new Map<number, number[]>();
  for (const item of pendingTrays) {
    if (!hasActivePair(item)) continue;
    const lane = lanesById.get(item.id) ?? 0;
    const list = wrappedLanesByLine.get(item.lineIndex) ?? [];
    if (!list.includes(lane)) {
      list.push(lane);
      list.sort((a, b) => a - b);
      wrappedLanesByLine.set(item.lineIndex, list);
    }
  }

  const lineEndReach = new Map<number, number>();
  let maxTrayBlockExtent = 0;
  const lastEndByGroup = new Map<string, { lineIndex: number; endInline: number; span: number; blockPos: number }>();

  for (const item of pendingTrays) {
    const lane = lanesById.get(item.id) ?? 0;
    const wrappedList = wrappedLanesByLine.get(item.lineIndex) ?? [];
    const wrappedBefore = wrappedList.filter((l) => l < lane).length;
    const isWrappedRow = wrappedList.includes(lane);
    const blockBase =
      item.baseBlockEnd
      + TRAY_START_GAP
      + lane * TRAY_STEP
      + wrappedBefore * WRAP_PAD * 2
      + (isWrappedRow ? WRAP_PAD : 0);

    const activeWrapped = hasActivePair(item) ? item.wrappedRole : undefined;
    const boxI = activeWrapped === "inner" ? item.inlineStart + 2 : item.inlineStart;
    const boxSpan = activeWrapped === "inner" ? Math.max(6, item.inlineSpan - 4) : item.inlineSpan;
    const boxB = activeWrapped === "outer" ? blockBase - 1.5 : activeWrapped === "inner" ? blockBase + 0.5 : blockBase;
    const boxThick = activeWrapped === "outer" ? TRAY_THICKNESS + 2.5 : activeWrapped === "inner" ? TRAY_THICKNESS - 1 : TRAY_THICKNESS;
    const boxRx = activeWrapped === "outer" ? 4.5 : activeWrapped === "inner" ? 3 : 3.5;

    const prevEnd = lastEndByGroup.get(item.groupId);
    let bridgePath: string | undefined;
    if (
      item.segIdx > 0
      && item.rectIdx === 0
      && prevEnd
      && prevEnd.lineIndex === item.lineIndex
      && Math.abs(prevEnd.blockPos - blockBase) < 2
    ) {
      const useBypass = item.isMain && Boolean(item.gapHasEmbeddedClause[item.segIdx - 1]);
      if (useBypass) {
        bridgePath = buildBypassDetourPath(prevEnd.endInline, prevEnd.span, boxI, boxSpan, boxB + boxThick, BYPASS_DROP, toPhysical, 4.5, 4.5);
      } else {
        const midB = boxB + boxThick / 2;
        const p1 = logicalToPhysicalPoint(prevEnd.endInline, midB, wm);
        const p2 = logicalToPhysicalPoint(boxI, midB, wm);
        bridgePath = `M ${p1.x.toFixed(1)},${p1.y.toFixed(1)} L ${p2.x.toFixed(1)},${p2.y.toFixed(1)}`;
      }
    }

    const labelI = item.labelInline ?? boxI + boxSpan / 2;
    if (wm === "vertical-rl") {
      const topLeft = logicalToPhysicalPoint(boxI, boxB + boxThick, wm);
      const labelPos = logicalToPhysicalPoint(labelI, boxB + boxThick / 2, wm);
      nextTrays.push({
        key: item.id,
        x: topLeft.x,
        y: topLeft.y,
        width: boxThick,
        height: boxSpan,
        rx: boxRx,
        color: item.color,
        fill: item.fill,
        border: item.border,
        dashed: item.dashed,
        label: item.displayLabel,
        labelX: labelPos.x,
        labelY: labelPos.y,
        labelFontSize: item.labelFontSize,
        showLabel: item.showLabel,
        verticalLabel: true,
        range: item.range,
        tooltip: item.tooltip,
        bridgePath,
        wrappedRole: activeWrapped,
        grammarKey: item.grammarKey,
        anchorRange: item.anchorRange,
      });
    } else {
      nextTrays.push({
        key: item.id,
        x: boxI,
        y: boxB,
        width: boxSpan,
        height: boxThick,
        rx: boxRx,
        color: item.color,
        fill: item.fill,
        border: item.border,
        dashed: item.dashed,
        label: item.displayLabel,
        labelX: labelI,
        labelY: boxB + boxThick / 2 + 3.0,
        labelFontSize: item.labelFontSize,
        showLabel: item.showLabel,
        verticalLabel: false,
        range: item.range,
        tooltip: item.tooltip,
        bridgePath,
        wrappedRole: activeWrapped,
        grammarKey: item.grammarKey,
        anchorRange: item.anchorRange,
      });
    }
    lastEndByGroup.set(item.groupId, { lineIndex: item.lineIndex, endInline: boxI + boxSpan, span: boxSpan, blockPos: blockBase });
    const extraBottom = bridgePath ? BYPASS_DROP + 3 : 0;
    const trayReach = (boxB + boxThick - item.baseBlockEnd) + extraBottom + 4;
    lineEndReach.set(item.lineIndex, Math.max(lineEndReach.get(item.lineIndex) ?? 0, trayReach));
    maxTrayBlockExtent = Math.max(maxTrayBlockExtent, boxB + boxThick + extraBottom + 4);
  }
  nextTrays.sort((a, b) => (a.wrappedRole === "outer" ? 0 : 1) - (b.wrappedRole === "outer" ? 0 : 1));

  return {
    bottomTrays: nextTrays,
    sentenceScopeTrays,
    lineEndReach,
    maxTrayBlockExtent,
  };
}

/** 按逻辑句内各文节计算单独激活时的托盘行净空需求（用于句级包络行撑杆）。 */
export function buildSentenceTrayProbeInputs(params: {
  sentKeys: string[];
  visibleRange: CharRange;
  partNodes: LogicalPartNode[];
  corpus: L7CorpusIndex;
  options: SyntaxDisplayOptions;
  sentenceScopeTrays: SentenceScopeTrayList;
  measure: MeasureSegmentsFn;
  reachMode?: "scroll" | "paged";
}): {
  perBunsetsuEndReach: Map<string, Map<number, number>>;
} {
  const {
    sentKeys,
    visibleRange,
    partNodes,
    corpus,
    options,
    sentenceScopeTrays,
    measure,
    reachMode = "scroll",
  } = params;
  const perBunsetsuEndReach = new Map<string, Map<number, number>>();
  if (!options.showBunsetsu && !options.showClauses) {
    return { perBunsetsuEndReach };
  }

  const scopeInputsByKey = new Map<string, UnifiedBottomTrayInput[]>();
  const scopeExtraByKey = new Map<string, { wrapped: boolean; hasBypass: boolean }>();
  if (options.showClauses && sentenceScopeTrays.length) {
    for (const tray of sentenceScopeTrays) {
      const inputs: UnifiedBottomTrayInput[] = [];
      const wrappedPairGroupId = tray.wrappedClauseKey ?? tray.wrappedByPhraseKey;
      let hasBypass = false;
      tray.charRanges.forEach((rawRange, segIdx) => {
        if (!overlaps(rawRange, visibleRange)) return;
        const segRange = trimRangeWhitespace(partNodes, rawRange);
        if (!segRange) return;
        const segs = measure(segRange);
        if (segIdx > 0 && tray.isMain && tray.gapHasEmbeddedClause[segIdx - 1]) {
          hasBypass = true;
        }
        segs.forEach((seg, rIdx) => {
          inputs.push({
            id: `${tray.key}:${segIdx}:${rIdx}`,
            groupId: tray.key,
            layer: "scope",
            lineIndex: seg.lineIndex,
            left: seg.inlineStart,
            right: seg.inlineEnd,
            logicalLane: tray.lane,
            wrappedPairGroupId,
          });
        });
      });
      scopeInputsByKey.set(tray.key, inputs);
      scopeExtraByKey.set(tray.key, { wrapped: Boolean(wrappedPairGroupId), hasBypass });
    }
  }

  for (const bKey of sentKeys) {
    const b = corpus.bunsetsuByKey.get(bKey);
    if (!b || !overlaps(b.globalRange, visibleRange)) continue;
    const bInputs: UnifiedBottomTrayInput[] = [];
    if (options.showBunsetsu) {
      const bSegs = measure(b.globalRange);
      bSegs.forEach((seg, rIdx) => {
        bInputs.push({
          id: `env-nb:${bKey}:${rIdx}`,
          groupId: `env-nb:${bKey}`,
          layer: "bunsetsu",
          lineIndex: seg.lineIndex,
          left: seg.inlineStart,
          right: seg.inlineEnd,
          logicalLane: 0,
        });
      });
    }
    let hasBypass = false;
    let hasWrapped = false;
    if (options.showClauses) {
      for (const tray of sentenceScopeTrays) {
        if (!tray.memberKeys.has(bKey)) continue;
        const inputs = scopeInputsByKey.get(tray.key);
        if (inputs?.length) bInputs.push(...inputs);
        const ex = scopeExtraByKey.get(tray.key);
        if (ex?.hasBypass) hasBypass = true;
        if (ex?.wrapped) hasWrapped = true;
      }
    }
    if (!bInputs.length) continue;
    const { rowCountByLine: envRows } = layoutUnifiedBottomTrays(bInputs);
    const reachMap = new Map<number, number>();
    for (const [idx, rowCount] of envRows.entries()) {
      if (rowCount > 0) {
        const reach =
          reachMode === "paged"
            ? TRAY_START_GAP
              + (rowCount - 1) * TRAY_STEP
              + TRAY_THICKNESS
              + (hasWrapped ? WRAP_TOP_PAD + WRAP_BOTTOM_PAD : 0)
              + (hasBypass ? BYPASS_DROP + 3 : 0)
              + 4
            : TRAY_START_GAP
              + rowCount * TRAY_STEP
              + (hasWrapped ? WRAP_TOP_PAD + WRAP_BOTTOM_PAD : 0)
              + (hasBypass ? BYPASS_DROP + 3 : 0)
              + 2;
        reachMap.set(idx, reach);
      }
    }
    if (reachMap.size > 0) {
      perBunsetsuEndReach.set(bKey, reachMap);
    }
  }

  return { perBunsetsuEndReach };
}
