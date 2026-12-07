// 句法叠层阶段 5：关闭弧线与托盘时的无行距简化正文装饰计算（兼容横排与竖排）。

import type { BookWritingMode } from "../../ast/types";
import type {
  GlobalConstructionOccurrence,
  GlobalMorphologyGroup,
  GlobalRelationExplanation,
} from "../../construction/model";
import type { CharRange } from "../types";
import type { SyntaxDisplayOptions } from "../options";
import { buildSimplifiedDecorationSpecs, overlapsRange as overlaps } from "../overlayGeometry";
import type {
  LogicalMeasuredSegment,
  MeasureSegmentsFn,
  OverlaySimplifiedDecoration,
} from "./types";

export function buildSimplifiedDecorations(params: {
  writingMode: BookWritingMode;
  options: SyntaxDisplayOptions;
  visibleRange: CharRange;
  constructions: GlobalConstructionOccurrence[];
  relationExplanations: GlobalRelationExplanation[];
  morphologyGroups: GlobalMorphologyGroup[];
  measure: MeasureSegmentsFn;
}): OverlaySimplifiedDecoration[] {
  const {
    writingMode: wm,
    options,
    visibleRange,
    constructions,
    relationExplanations,
    morphologyGroups,
    measure,
  } = params;

  const result: OverlaySimplifiedDecoration[] = [];
  for (const spec of buildSimplifiedDecorationSpecs({
    options,
    visibleRange,
    constructions,
    relationExplanations,
    morphologyGroups,
  })) {
    const segs: LogicalMeasuredSegment[] = [];
    for (const r of spec.dec.ranges) {
      if (!overlaps(r, visibleRange)) continue;
      segs.push(...measure(r));
    }
    if (!segs.length) continue;
    const items = segs.map((seg) => {
      if (wm === "vertical-rl") {
        return {
          lineX1: seg.rect.left - 0.5,
          lineY1: seg.rect.top + 1,
          lineX2: seg.rect.left - 0.5,
          lineY2: seg.rect.bottom - 1,
          hitX: seg.rect.left - 3,
          hitY: seg.rect.top,
          hitW: 6,
          hitH: Math.max(4, seg.rect.height),
        };
      }
      return {
        lineX1: seg.rect.left + 1,
        lineY1: seg.rect.bottom + 0.5,
        lineX2: seg.rect.right - 1,
        lineY2: seg.rect.bottom + 0.5,
        hitX: seg.rect.left,
        hitY: seg.rect.bottom - 3,
        hitW: Math.max(4, seg.rect.width),
        hitH: 6,
      };
    });
    result.push({
      key: spec.dec.key,
      grammarKey: spec.dec.grammarKey,
      category: spec.dec.category,
      items,
      anchorRange: spec.dec.anchorRange,
      allRanges: spec.dec.ranges,
      stroke: spec.stroke,
      dashed: spec.dashed,
      tooltip: spec.dec.tooltip,
    });
  }
  return result;
}
