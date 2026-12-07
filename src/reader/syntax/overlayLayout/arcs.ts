// 句法叠层阶段 3：正交圆角句法弧线、跨行/跨页代理芯片与独立语标注布局。

import type { BookWritingMode } from "../../ast/types";
import { logicalToPhysicalPoint } from "../../paged/axis";
import {
  assignArcEndpointAnchors,
  fitArcPillLabel,
  layoutCrossLineProxyArc,
  layoutTopArcLanes,
  type GlobalBunsetsu,
} from "../model";
import {
  buildArrowPoints,
  buildOrthogonalArcPath,
  buildProxyElbowArcPath,
  buildSourceStubArcPath,
} from "../overlayGeometry";
import type {
  LogicalMeasuredSegment,
  MeasureSegmentsFn,
  OverlayArcItem,
  OverlayIndependentAnnotation,
  OverlayLayoutConstants,
  UnifiedEdgeSet,
} from "./types";

export interface PreparedArcGroup {
  preparedArcs: Array<
    | {
        arc: UnifiedEdgeSet["edges"][number];
        srcSeg: LogicalMeasuredSegment;
        tgtSeg: LogicalMeasuredSegment;
        sameLine: true;
        i1: number;
        i2: number;
        pillSpec: ReturnType<typeof fitArcPillLabel>;
        srcLabelI: number;
        proxy: null;
      }
    | {
        arc: UnifiedEdgeSet["edges"][number];
        srcSeg: LogicalMeasuredSegment | null;
        tgtSeg: LogicalMeasuredSegment | null;
        sameLine: false;
        i1: number;
        i2: number;
        pillSpec: ReturnType<typeof fitArcPillLabel>;
        srcLabelI: number;
        proxy: ReturnType<typeof layoutCrossLineProxyArc> | null;
      }
  >;
  measuredIndependent: Array<{
    marker: UnifiedEdgeSet["independentMarkers"][number];
    seg: LogicalMeasuredSegment;
    pillSpec: ReturnType<typeof fitArcPillLabel>;
    labelI: number;
  }>;
  arcLanesByKey: Map<string, number>;
  arcLineHasRuby: Map<number, boolean>;
}

export function layoutArcGroup(params: {
  writingMode: BookWritingMode;
  inlineAxisLength: number;
  edges: UnifiedEdgeSet["edges"];
  markers: UnifiedEdgeSet["independentMarkers"];
  measure: MeasureSegmentsFn;
  constants: OverlayLayoutConstants;
}): PreparedArcGroup {
  const { writingMode: wm, inlineAxisLength, edges, markers, measure, constants } = params;
  const pillInlineSpan = (spec: { pillW: number; pillH: number }) =>
    wm === "vertical-rl" ? spec.pillH : spec.pillW;

  const measured = edges
    .map((arc) => {
      const srcSegs = measure(arc.srcAnchorRange);
      const tgtSegs = measure(arc.targetRange);
      if (constants.allowOffPageProxy) {
        if (!srcSegs.length && !tgtSegs.length) return null;
      } else {
        if (!srcSegs.length || !tgtSegs.length) return null;
      }
      return {
        arc,
        srcSeg: srcSegs.length ? srcSegs[srcSegs.length - 1] : null,
        tgtSeg: tgtSegs.length ? tgtSegs[0] : null,
      };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const portInputs = measured.flatMap(({ arc, srcSeg, tgtSeg }) => {
    const sameLine = Boolean(srcSeg && tgtSeg && srcSeg.lineIndex === tgtSeg.lineIndex);
    if (sameLine && srcSeg && tgtSeg) {
      return [
        {
          key: arc.key,
          srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
          tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
          srcCenterX: srcSeg.inlineMid,
          srcWidth: srcSeg.inlineEnd - srcSeg.inlineStart,
          tgtCenterX: tgtSeg.inlineMid,
          tgtWidth: tgtSeg.inlineEnd - tgtSeg.inlineStart,
        },
      ];
    }
    const list: Parameters<typeof assignArcEndpointAnchors>[0] = [];
    if (srcSeg) {
      list.push({
        key: `${arc.key}:src`,
        srcNodeKey: `${srcSeg.lineIndex}:${arc.srcKey}`,
        tgtNodeKey: `__cross_stub__:${arc.key}`,
        srcCenterX: srcSeg.inlineMid,
        srcWidth: srcSeg.inlineEnd - srcSeg.inlineStart,
        tgtCenterX: srcSeg.inlineMid,
        tgtWidth: 0,
      });
    }
    if (tgtSeg) {
      const prelim = layoutCrossLineProxyArc({
        x2: tgtSeg.inlineMid,
        containerWidth: inlineAxisLength,
        srcHeadSurface: arc.srcHeadSurface,
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        baseFontSize: constants.baseFontSize,
      });
      list.push({
        key: `${arc.key}:tgt`,
        srcNodeKey: `__cross_proxy__:${arc.key}`,
        tgtNodeKey: `${tgtSeg.lineIndex}:${arc.tgtKey}`,
        srcCenterX: prelim.chipX + prelim.chipW / 2,
        srcWidth: prelim.chipW,
        tgtCenterX: tgtSeg.inlineMid,
        tgtWidth: tgtSeg.inlineEnd - tgtSeg.inlineStart,
      });
    }
    return list;
  });

  const portAnchors = assignArcEndpointAnchors(portInputs, {
    stepPx: constants.portStepPx,
    maxSpanPx: constants.portMaxSpanPx,
    maxWidthRatio: 0.38,
  });

  const arcLaneInputs: Parameters<typeof layoutTopArcLanes>[0] = [];
  const preparedArcs: PreparedArcGroup["preparedArcs"] = measured.map(({ arc, srcSeg, tgtSeg }) => {
    const sameLine = Boolean(srcSeg && tgtSeg && srcSeg.lineIndex === tgtSeg.lineIndex);
    if (sameLine && srcSeg && tgtSeg) {
      const anchor = portAnchors.get(arc.key);
      const i1 = anchor?.x1 ?? srcSeg.inlineMid;
      const i2 = anchor?.x2 ?? tgtSeg.inlineMid;
      const pillSpec = fitArcPillLabel({
        fullLabel: arc.label,
        roleShort: arc.roleShort,
        spanPx: Math.abs(i2 - i1),
        baseFontSize: constants.baseFontSize,
      });
      arcLaneInputs.push({
        key: arc.key,
        lineIndex: srcSeg.lineIndex,
        x1: i1,
        x2: i2,
        pillW: pillInlineSpan(pillSpec),
        crossLine: false,
      });
      return {
        arc,
        srcSeg,
        tgtSeg,
        sameLine: true as const,
        i1,
        i2,
        pillSpec,
        srcLabelI: (i1 + i2) / 2,
        proxy: null,
      };
    }

    const i1 = srcSeg ? (portAnchors.get(`${arc.key}:src`)?.x1 ?? srcSeg.inlineMid) : 0;
    const i2 = tgtSeg ? (portAnchors.get(`${arc.key}:tgt`)?.x2 ?? tgtSeg.inlineMid) : 0;
    const srcPillSpec = fitArcPillLabel({
      fullLabel: arc.label,
      roleShort: arc.roleShort,
      spanPx: Number.POSITIVE_INFINITY,
      baseFontSize: constants.baseFontSize,
    });
    const srcHalf = pillInlineSpan(srcPillSpec) / 2 + 4;
    const srcLabelI = srcSeg
      ? Math.max(srcHalf, Math.min(Math.max(srcHalf, inlineAxisLength - srcHalf), i1))
      : 0;
    const proxy = tgtSeg
      ? layoutCrossLineProxyArc({
          x2: i2,
          containerWidth: inlineAxisLength,
          srcHeadSurface: arc.srcHeadSurface,
          fullLabel: arc.label,
          roleShort: arc.roleShort,
          baseFontSize: constants.baseFontSize,
        })
      : null;

    if (srcSeg) {
      arcLaneInputs.push({
        key: `${arc.key}:src`,
        lineIndex: srcSeg.lineIndex,
        x1: Math.min(i1, srcLabelI - srcHalf + 4),
        x2: Math.max(i1, srcLabelI + srcHalf - 4),
        pillW: pillInlineSpan(srcPillSpec),
        crossLine: true,
      });
    }
    if (tgtSeg && proxy) {
      arcLaneInputs.push({
        key: `${arc.key}:tgt`,
        lineIndex: tgtSeg.lineIndex,
        x1: proxy.occMinX,
        x2: proxy.occMaxX,
        pillW: pillInlineSpan(proxy.pillSpec),
        crossLine: true,
      });
    }
    return {
      arc,
      srcSeg,
      tgtSeg,
      sameLine: false as const,
      i1,
      i2,
      pillSpec: srcPillSpec,
      srcLabelI,
      proxy,
    };
  });

  const measuredIndependent = markers
    .map((marker) => {
      const segs = measure(marker.anchorRange);
      if (!segs.length) return null;
      const seg = segs[segs.length - 1];
      const pillSpec = fitArcPillLabel({
        fullLabel: marker.label,
        roleShort: marker.label,
        spanPx: Number.POSITIVE_INFINITY,
        baseFontSize: constants.baseFontSize,
      });
      const half = pillInlineSpan(pillSpec) / 2 + 2;
      const labelI = Math.max(
        half,
        Math.min(Math.max(half, inlineAxisLength - half), seg.inlineMid),
      );
      arcLaneInputs.push({
        key: marker.key,
        lineIndex: seg.lineIndex,
        x1: Math.min(seg.inlineMid, labelI - half + 2),
        x2: Math.max(seg.inlineMid, labelI + half - 2),
        pillW: pillInlineSpan(pillSpec),
        crossLine: false,
      });
      return { marker, seg, pillSpec, labelI };
    })
    .filter((item): item is NonNullable<typeof item> => Boolean(item));

  const arcLanesByKey = layoutTopArcLanes(arcLaneInputs);
  const arcLineHasRuby = new Map<number, boolean>();
  for (const item of preparedArcs) {
    if (item.srcSeg?.hasRuby) arcLineHasRuby.set(item.srcSeg.lineIndex, true);
    if (item.tgtSeg?.hasRuby) arcLineHasRuby.set(item.tgtSeg.lineIndex, true);
  }
  for (const item of measuredIndependent) {
    if (item.seg.hasRuby) arcLineHasRuby.set(item.seg.lineIndex, true);
  }

  return { preparedArcs, measuredIndependent, arcLanesByKey, arcLineHasRuby };
}

/** 汇总弧线组所需的每行块轴起始净空（供句级包络复用，避免重复计算）。 */
export function collectArcGroupStartReaches(params: {
  layout: PreparedArcGroup;
  lineMinBlockStart: Map<number, number>;
  constants: OverlayLayoutConstants;
}): { reachByLine: Map<number, number>; minBlockRail: number } {
  const { layout, lineMinBlockStart, constants } = params;
  const { RUBY, PLAIN, RAIL_GAP, ARC_STEP } = {
    RUBY: constants.rubyClearance,
    PLAIN: constants.plainClearance,
    RAIL_GAP: constants.railGap,
    ARC_STEP: constants.arcStep,
  };
  const reachByLine = new Map<number, number>();
  let minBlockRail = 0;

  for (const item of layout.preparedArcs) {
    if (item.sameLine) {
      const lane = layout.arcLanesByKey.get(item.arc.key) ?? 0;
      const bStart = lineMinBlockStart.get(item.srcSeg.lineIndex) ?? Math.min(item.srcSeg.blockStart, item.tgtSeg.blockStart);
      const clear = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY : PLAIN;
      const railB = bStart - clear - RAIL_GAP - lane * ARC_STEP;
      const reach = Math.min(item.srcSeg.blockStart, item.tgtSeg.blockStart) - (railB - 9);
      reachByLine.set(item.srcSeg.lineIndex, Math.max(reachByLine.get(item.srcSeg.lineIndex) ?? 0, reach));
      minBlockRail = Math.min(minBlockRail, railB - 9);
    } else {
      if (item.srcSeg) {
        const srcLane = layout.arcLanesByKey.get(`${item.arc.key}:src`) ?? 0;
        const srcLineB = lineMinBlockStart.get(item.srcSeg.lineIndex) ?? item.srcSeg.blockStart;
        const srcClear = layout.arcLineHasRuby.get(item.srcSeg.lineIndex) ? RUBY : PLAIN;
        const srcRailB = srcLineB - srcClear - RAIL_GAP - srcLane * ARC_STEP;
        reachByLine.set(
          item.srcSeg.lineIndex,
          Math.max(reachByLine.get(item.srcSeg.lineIndex) ?? 0, item.srcSeg.blockStart - (srcRailB - 9)),
        );
        minBlockRail = Math.min(minBlockRail, srcRailB - 9);
      }
      if (item.tgtSeg && item.proxy) {
        const tgtLane = layout.arcLanesByKey.get(`${item.arc.key}:tgt`) ?? 0;
        const tgtLineB = lineMinBlockStart.get(item.tgtSeg.lineIndex) ?? item.tgtSeg.blockStart;
        const tgtClear = layout.arcLineHasRuby.get(item.tgtSeg.lineIndex) ? RUBY : PLAIN;
        const tgtRailB = tgtLineB - tgtClear - RAIL_GAP - tgtLane * ARC_STEP;
        reachByLine.set(
          item.tgtSeg.lineIndex,
          Math.max(reachByLine.get(item.tgtSeg.lineIndex) ?? 0, item.tgtSeg.blockStart - (tgtRailB - 10)),
        );
        minBlockRail = Math.min(minBlockRail, tgtRailB - 10);
      }
    }
  }

  for (const item of layout.measuredIndependent) {
    const lane = layout.arcLanesByKey.get(item.marker.key) ?? 0;
    const lineB = lineMinBlockStart.get(item.seg.lineIndex) ?? item.seg.blockStart;
    const clear = layout.arcLineHasRuby.get(item.seg.lineIndex) ? RUBY : PLAIN;
    const railB = lineB - clear - RAIL_GAP - lane * ARC_STEP;
    reachByLine.set(item.seg.lineIndex, Math.max(reachByLine.get(item.seg.lineIndex) ?? 0, item.seg.blockStart - (railB - 9)));
    minBlockRail = Math.min(minBlockRail, railB - 9);
  }

  return { reachByLine, minBlockRail };
}

export function buildArcsAndIndependent(params: {
  writingMode: BookWritingMode;
  svgWidth: number;
  svgHeight: number;
  lineMinBlockStart: Map<number, number>;
  activeEdges: UnifiedEdgeSet["edges"];
  independentMarkers: UnifiedEdgeSet["independentMarkers"];
  effectiveShowHighlight: boolean;
  effectiveFocusBunsetsuKey: string | null;
  hoveredBunsetsuList: GlobalBunsetsu[];
  roleTargetKeys: Set<string>;
  measure: MeasureSegmentsFn;
  constants: OverlayLayoutConstants;
}): {
  arcs: OverlayArcItem[];
  independentAnnotations: OverlayIndependentAnnotation[];
  lineStartReach: Map<number, number>;
  minArcBlockExtent: number;
} {
  const {
    writingMode: wm,
    svgWidth,
    svgHeight,
    lineMinBlockStart,
    activeEdges,
    independentMarkers,
    effectiveShowHighlight,
    effectiveFocusBunsetsuKey,
    hoveredBunsetsuList,
    roleTargetKeys,
    measure,
    constants,
  } = params;

  const RUBY_CLEARANCE = constants.rubyClearance;
  const PLAIN_CLEARANCE = constants.plainClearance;
  const RAIL_GAP = constants.railGap;
  const ARC_STEP = constants.arcStep;
  const toPhysical = (inline: number, block: number) => logicalToPhysicalPoint(inline, block, wm);
  const inlineAxisLength = wm === "vertical-rl" ? svgHeight : svgWidth;

  const activeIndependent = effectiveShowHighlight && effectiveFocusBunsetsuKey
    ? independentMarkers.filter((m) =>
        hoveredBunsetsuList.length > 1 ? roleTargetKeys.has(m.bunsetsuKey) : m.bunsetsuKey === effectiveFocusBunsetsuKey,
      )
    : [];

  const layout = layoutArcGroup({
    writingMode: wm,
    inlineAxisLength,
    edges: activeEdges,
    markers: activeIndependent,
    measure,
    constants,
  });

  const { preparedArcs, measuredIndependent, arcLanesByKey, arcLineHasRuby } = layout;
  const { reachByLine: lineStartReach, minBlockRail: minArcBlockExtent } = collectArcGroupStartReaches({
    layout,
    lineMinBlockStart,
    constants,
  });

  const verticalPillBoxes: Array<{ x: number; y: number; w: number; h: number }> = [];
  const resolveVerticalLabelPos = (x: number, y: number, w: number, h: number) => {
    let lx = x;
    const ly = y;
    for (let attempt = 0; attempt < 3; attempt++) {
      const hit = verticalPillBoxes.some((b) => Math.abs(b.x - lx) < (b.w + w) / 2 && Math.abs(b.y - ly) < (b.h + h) / 2);
      if (!hit) break;
      lx += 11;
    }
    verticalPillBoxes.push({ x: lx, y: ly, w, h });
    return { lx, ly };
  };

  const nextArcs: OverlayArcItem[] = [];
  const nextIndependent: OverlayIndependentAnnotation[] = [];

  for (const { arc, srcSeg, tgtSeg, sameLine, i1, i2, pillSpec, srcLabelI, proxy } of preparedArcs) {
    const sourceHighlightRects = arc.fullSourceRanges.flatMap((r) => measure(r).map((s) => s.rect));
    const markerHighlightRects = arc.markerRanges.flatMap((r) => measure(r).map((s) => s.rect));
    const targetHighlightRects = measure(arc.targetRange).map((s) => s.rect);

    if (sameLine && srcSeg && tgtSeg) {
      const lane = arcLanesByKey.get(arc.key) ?? 0;
      const bStart = lineMinBlockStart.get(srcSeg.lineIndex) ?? Math.min(srcSeg.blockStart, tgtSeg.blockStart);
      const lineClear = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const railB = bStart - lineClear - RAIL_GAP - lane * ARC_STEP;
      const b1 = srcSeg.blockStart - (srcSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const b2 = tgtSeg.blockStart - (tgtSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const srcPt = logicalToPhysicalPoint(i1, b1, wm);
      const rawMid = logicalToPhysicalPoint((i1 + i2) / 2, railB, wm);
      const labelPos = wm === "vertical-rl"
        ? resolveVerticalLabelPos(rawMid.x, rawMid.y, pillSpec.pillW, pillSpec.pillH)
        : { lx: rawMid.x, ly: rawMid.y };

      nextArcs.push({
        key: arc.key,
        edgeKey: arc.key,
        variant: "same-line",
        kind: arc.kind,
        path: buildOrthogonalArcPath(i1, b1, i2, b2, railB, toPhysical, 6.5, 1.5),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: arc.dashed,
        crossLine: false,
        lane,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX: labelPos.lx,
        labelY: labelPos.ly,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: srcPt,
        arrowPoints: buildArrowPoints(i2, b2, toPhysical, 3.1, 4.8),
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });
      continue;
    }

    if (srcSeg && (constants.allowOffPageProxy || proxy)) {
      const srcLane = arcLanesByKey.get(`${arc.key}:src`) ?? 0;
      const srcLineB = lineMinBlockStart.get(srcSeg.lineIndex) ?? srcSeg.blockStart;
      const srcLineClear = arcLineHasRuby.get(srcSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const srcRailB = srcLineB - srcLineClear - RAIL_GAP - srcLane * ARC_STEP;
      const b1 = srcSeg.blockStart - (srcSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const srcPt = logicalToPhysicalPoint(i1, b1, wm);
      const rawMid = logicalToPhysicalPoint(srcLabelI, srcRailB, wm);
      const labelPos = wm === "vertical-rl"
        ? resolveVerticalLabelPos(rawMid.x, rawMid.y, pillSpec.pillW, pillSpec.pillH)
        : { lx: rawMid.x, ly: rawMid.y };

      nextArcs.push({
        key: `${arc.key}:src`,
        edgeKey: arc.key,
        variant: "cross-src",
        kind: arc.kind,
        path: buildSourceStubArcPath(i1, b1, srcLabelI, srcRailB, pillSpec.pillW, pillSpec.pillH, toPhysical),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        lane: srcLane,
        label: pillSpec.label,
        labelFontSize: pillSpec.fontSize,
        labelX: labelPos.lx,
        labelY: labelPos.ly,
        pillW: pillSpec.pillW,
        pillH: pillSpec.pillH,
        srcDot: srcPt,
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });
    }

    if (tgtSeg && proxy && (constants.allowOffPageProxy || srcSeg)) {
      const tgtLane = arcLanesByKey.get(`${arc.key}:tgt`) ?? 0;
      const tgtLineB = lineMinBlockStart.get(tgtSeg.lineIndex) ?? tgtSeg.blockStart;
      const tgtLineClear = arcLineHasRuby.get(tgtSeg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
      const tgtRailB = tgtLineB - tgtLineClear - RAIL_GAP - tgtLane * ARC_STEP;
      const b2 = tgtSeg.blockStart - (tgtSeg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
      const connPt = logicalToPhysicalPoint(proxy.chipConnX, tgtRailB, wm);
      const pillPt = logicalToPhysicalPoint(proxy.pillX, tgtRailB, wm);
      const chipCenterPt = logicalToPhysicalPoint(proxy.chipX + proxy.chipW / 2, tgtRailB, wm);
      const chipW = wm === "vertical-rl" ? Math.max(proxy.chipW, 24) : proxy.chipW;
      const chipH = proxy.chipH;

      nextArcs.push({
        key: `${arc.key}:tgt`,
        edgeKey: arc.key,
        variant: "cross-tgt",
        kind: arc.kind,
        path: buildProxyElbowArcPath(proxy.chipConnX, tgtRailB, i2, b2, toPhysical, 6.5, 1.5),
        color: arc.color,
        sourceColor: arc.sourceColor,
        sourceSoftBg: arc.sourceSoftBg,
        targetColor: arc.targetColor,
        dashed: false,
        crossLine: true,
        lane: tgtLane,
        label: proxy.pillSpec.label,
        labelFontSize: proxy.pillSpec.fontSize,
        labelX: pillPt.x,
        labelY: pillPt.y,
        pillW: proxy.pillSpec.pillW,
        pillH: proxy.pillSpec.pillH,
        srcDot: connPt,
        arrowPoints: buildArrowPoints(i2, b2, toPhysical, 3.1, 4.8),
        proxyChip: {
          label: proxy.chipLabel,
          x: chipCenterPt.x - chipW / 2,
          y: chipCenterPt.y - chipH / 2,
          width: chipW,
          height: chipH,
          fontSize: proxy.chipFontSize,
          fullSurface: arc.srcHeadSurface,
        },
        srcAnchorRange: arc.srcAnchorRange,
        fullSourceRanges: arc.fullSourceRanges,
        markerRanges: arc.markerRanges,
        targetRange: arc.targetRange,
        sourceHighlightRects,
        markerHighlightRects,
        targetHighlightRects,
        tooltip: arc.tooltip,
        grammarKey: arc.grammarKey,
      });
    }
  }

  for (const { marker, seg, pillSpec, labelI } of measuredIndependent) {
    const lane = arcLanesByKey.get(marker.key) ?? 0;
    const lineB = lineMinBlockStart.get(seg.lineIndex) ?? seg.blockStart;
    const lineClear = arcLineHasRuby.get(seg.lineIndex) ? RUBY_CLEARANCE : PLAIN_CLEARANCE;
    const railB = lineB - lineClear - RAIL_GAP - lane * ARC_STEP;
    const b2 = seg.blockStart - (seg.hasRuby ? RUBY_CLEARANCE : PLAIN_CLEARANCE);
    const stemStartB = railB + pillSpec.pillH / 2;
    const pStart = logicalToPhysicalPoint(Math.abs(labelI - seg.inlineMid) < 1.5 ? seg.inlineMid : labelI, stemStartB, wm);
    const pEnd = logicalToPhysicalPoint(seg.inlineMid, b2, wm);
    const pillPt = logicalToPhysicalPoint(labelI, railB, wm);

    nextIndependent.push({
      key: marker.key,
      bunsetsuKey: marker.bunsetsuKey,
      anchorRange: marker.anchorRange,
      path: `M ${pStart.x.toFixed(1)},${pStart.y.toFixed(1)} L ${pEnd.x.toFixed(1)},${pEnd.y.toFixed(1)}`,
      arrowPoints: buildArrowPoints(seg.inlineMid, b2, toPhysical, 3.1, 4.8),
      color: marker.color,
      softBg: marker.softBg,
      label: pillSpec.label,
      labelFontSize: pillSpec.fontSize,
      labelX: pillPt.x,
      labelY: pillPt.y,
      pillW: pillSpec.pillW,
      pillH: pillSpec.pillH,
      highlightRects: measure(marker.anchorRange).map((s) => s.rect),
      tooltip: marker.tooltip,
    });
  }

  return {
    arcs: nextArcs,
    independentAnnotations: nextIndependent,
    lineStartReach,
    minArcBlockExtent,
  };
}
