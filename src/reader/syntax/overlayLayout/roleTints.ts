// 句法叠层阶段 1：主谓宾角色着色、连体修饰小句完整范围补全与 L9 焦点构式高亮。

import type { BookWritingMode } from "../../ast/types";
import { resolveBunsetsuVisualRole, type CharRange, type GlobalBunsetsu, type L7CorpusIndex } from "../model";
import { overlapsRange as overlaps } from "../overlayGeometry";
import type {
  LogicalMeasuredSegment,
  MeasureSegmentsFn,
  OverlayRoleTint,
  OverlayRoleTintItem,
  UnifiedEdgeSet,
} from "./types";

function makeRoleItems(segs: LogicalMeasuredSegment[], wm: BookWritingMode): OverlayRoleTintItem[] {
  return segs.map((seg) => ({
    x: seg.rect.left,
    y: seg.rect.top,
    width: seg.rect.width,
    height: seg.rect.height,
    lineX1: wm === "vertical-rl" ? seg.rect.left - 0.5 : seg.rect.left + 1,
    lineY1: wm === "vertical-rl" ? seg.rect.top + 1 : seg.rect.bottom + 0.5,
    lineX2: wm === "vertical-rl" ? seg.rect.left - 0.5 : seg.rect.right - 1,
    lineY2: wm === "vertical-rl" ? seg.rect.bottom - 1 : seg.rect.bottom + 0.5,
  }));
}

export function buildRoleTints(params: {
  writingMode: BookWritingMode;
  visibleRange: CharRange;
  visibleBunsetsu: GlobalBunsetsu[];
  corpus: L7CorpusIndex;
  roleTargetKeys: Set<string>;
  effectiveShowHighlight: boolean;
  activeEdges: UnifiedEdgeSet["edges"];
  primaryEdgeBySrc: UnifiedEdgeSet["primaryEdgeBySrc"];
  independentByKey: UnifiedEdgeSet["independentByKey"];
  activeConstruction?: { skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null;
  measure: MeasureSegmentsFn;
}): OverlayRoleTint[] {
  const {
    writingMode: wm,
    visibleRange,
    visibleBunsetsu,
    corpus,
    roleTargetKeys,
    effectiveShowHighlight,
    activeEdges,
    primaryEdgeBySrc,
    independentByKey,
    activeConstruction,
    measure,
  } = params;

  const nextRoles: OverlayRoleTint[] = [];

  if (roleTargetKeys.size > 0) {
    for (const b of visibleBunsetsu) {
      if (!roleTargetKeys.has(b.globalKey)) continue;
      const role = resolveBunsetsuVisualRole(b, primaryEdgeBySrc.get(b.globalKey), independentByKey.get(b.globalKey));
      if (!role.hasRole) continue;
      const headSegs = measure(b.globalHeadRange);
      if (headSegs.length) {
        const last = headSegs[headSegs.length - 1];
        const rootDot = role.isRoot
          ? (wm === "vertical-rl"
              ? { x: last.rect.left - 0.5, y: last.inlineMid }
              : { x: last.inlineMid, y: last.rect.bottom + 0.5 })
          : undefined;
        nextRoles.push({
          key: `role-head:${b.globalKey}`,
          items: makeRoleItems(headSegs, wm),
          fill: role.softBg,
          bottomStroke: role.isRoot ? "rgba(200, 62, 62, 0.72)" : role.color,
          dashedBottom: role.dashedBottom,
          isRoot: role.isRoot,
          rootDot,
          tooltip: role.tooltip,
        });
      }
      if (b.globalAttachmentRange) {
        const attSegs = measure(b.globalAttachmentRange);
        if (attSegs.length) {
          nextRoles.push({
            key: `role-att:${b.globalKey}`,
            items: makeRoleItems(attSegs, wm),
            fill: "rgba(180, 83, 9, 0.055)",
            bottomStroke: "rgba(180, 83, 9, 0.36)",
            dashedBottom: true,
            tooltip: `附属成分：${b.attachmentSurface}`,
          });
        }
      }
    }
  }

  if (effectiveShowHighlight && activeEdges.length > 0) {
    const handled = new Set<string>();
    for (const e of activeEdges) {
      if (e.kind !== "mod" || e.modMethod !== "adnominal_clause" || !e.fullSourceRanges.length) continue;
      const srcB = corpus.bunsetsuByKey.get(e.srcKey) ?? visibleBunsetsu.find((x) => x.globalKey === e.srcKey);
      if (!srcB) continue;
      for (const b of visibleBunsetsu) {
        if (roleTargetKeys.has(b.globalKey) || handled.has(b.globalKey)) continue;
        if (b.globalRange[1] > srcB.globalRange[1]) continue;
        if (!e.fullSourceRanges.some((r) => overlaps(b.globalRange, r))) continue;
        handled.add(b.globalKey);
        const spanStart = Math.min(b.globalHeadRange[0], b.globalAttachmentRange?.[0] ?? b.globalHeadRange[0]);
        const spanEnd = Math.max(b.globalHeadRange[1], b.globalAttachmentRange?.[1] ?? b.globalHeadRange[1]);
        const segs = measure([spanStart, spanEnd]);
        if (!segs.length) continue;
        nextRoles.push({
          key: `role-acl-span:${e.key}:${b.globalKey}`,
          items: makeRoleItems(segs, wm),
          fill: e.sourceSoftBg,
          bottomStroke: e.sourceColor,
          dashedBottom: true,
          tooltip: e.tooltip,
        });
      }
    }
  }

  if (activeConstruction) {
    const label = activeConstruction.label || "构式";
    activeConstruction.skeletonRanges.forEach((r, idx) => {
      if (!overlaps(r, visibleRange)) return;
      const segs = measure(r);
      if (!segs.length) return;
      nextRoles.push({
        key: `const-skel:${idx}:${r[0]}:${r[1]}`,
        items: makeRoleItems(segs, wm),
        fill: "rgba(37, 99, 235, 0.11)",
        bottomStroke: "rgba(37, 99, 235, 0.72)",
        dashedBottom: false,
        tooltip: label,
      });
    });
    activeConstruction.argumentRanges.forEach((r, idx) => {
      if (!overlaps(r, visibleRange)) return;
      const segs = measure(r);
      if (!segs.length) return;
      nextRoles.push({
        key: `const-arg:${idx}:${r[0]}:${r[1]}`,
        items: makeRoleItems(segs, wm),
        fill: "rgba(37, 99, 235, 0.045)",
        bottomStroke: "rgba(37, 99, 235, 0.42)",
        dashedBottom: true,
        tooltip: `${label} · 关联内容`,
      });
    });
  }

  return nextRoles;
}
