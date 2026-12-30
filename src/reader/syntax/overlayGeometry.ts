import {
  collectSimplifiedGrammarDecorations,
  type GlobalConstructionOccurrence,
  type GlobalMorphologyGroup,
  type GlobalRelationExplanation,
  type SimplifiedGrammarDecoration,
} from "../construction/model.ts";
import { COMPACT_ROLE_CHAR } from "./labels.ts";
import type { LineStrutSpec, SyntaxDisplayOptions } from "./options.ts";
import type {
  ArcEndpointInput,
  ArcPillSpec,
  CharRange,
  CrossLineProxyLayoutInput,
  CrossLineProxyLayoutResult,
  GlobalBunsetsu,
  GlobalClause,
  GlobalLogicalSentence,
  GlobalPhrase,
  TopArcLayoutInput,
  TrayLayerSpec,
  TrayLayoutInput,
  UnifiedBottomTrayInput,
  UnifiedSyntaxEdge,
} from "./types.ts";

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

// ============================================================================
// 双端句法叠加层（横排连续 / 竖排分页）共享无 DOM 布局几何与筛选逻辑
// ============================================================================

export interface OverlayPoint {
  x: number;
  y: number;
}

export type LogicalToPhysicalFn = (inline: number, block: number) => OverlayPoint;

export const identityLogicalToPhysical: LogicalToPhysicalFn = (inline, block) => ({
  x: inline,
  y: block,
});

export function overlapsRange(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

export function colorWithAlpha(color: string, alpha: number): string {
  const match = /^#([0-9a-f]{6})$/i.exec(color.trim());
  if (!match) return `rgba(37, 99, 235, ${alpha})`;
  const value = Number.parseInt(match[1], 16);
  const r = (value >> 16) & 255;
  const g = (value >> 8) & 255;
  const b = value & 255;
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

export function estimateRawTextWidth(text: string, fontSize = 8.8): number {
  let width = 0;
  for (const ch of text) {
    width += ch.charCodeAt(0) > 127 ? fontSize : fontSize * 0.56;
  }
  return Math.ceil(width);
}

export function lineStrutsEqual(
  a: Record<string, LineStrutSpec>,
  b: Record<string, LineStrutSpec>,
  tolerancePx = 0,
): boolean {
  const keysA = Object.keys(a);
  const keysB = Object.keys(b);
  if (keysA.length !== keysB.length) return false;
  for (const key of keysA) {
    const va = a[key];
    const vb = b[key];
    if (!va || !vb) return false;
    if (tolerancePx <= 0) {
      if (va.heightPx !== vb.heightPx || va.verticalAlignPx !== vb.verticalAlignPx) return false;
    } else if (
      Math.abs(va.heightPx - vb.heightPx) >= tolerancePx
      || Math.abs(va.verticalAlignPx - vb.verticalAlignPx) >= tolerancePx
    ) {
      return false;
    }
  }
  return true;
}

function formatPt(pt: OverlayPoint): string {
  return `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`;
}

/** 生成正交圆角折线路径（横排在上方、竖排在列右侧）。 */
export function buildOrthogonalArcPath(
  i1: number,
  b1: number,
  i2: number,
  b2: number,
  railB: number,
  toPoint: LogicalToPhysicalFn = identityLogicalToPhysical,
  maxRadius = 7,
  minClearance = 2,
): string {
  const di = i2 - i1;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(
    0,
    Math.min(maxRadius, Math.abs(di) / 2, Math.max(0, b1 - railB - minClearance), Math.max(0, b2 - railB - minClearance)),
  );
  if (r < 1.2) {
    return `M ${formatPt(toPoint(i1, b1))} L ${formatPt(toPoint(i1, railB))} L ${formatPt(toPoint(i2, railB))} L ${formatPt(toPoint(i2, b2))}`;
  }
  return [
    `M ${formatPt(toPoint(i1, b1))}`,
    `L ${formatPt(toPoint(i1, railB + r))}`,
    `Q ${formatPt(toPoint(i1, railB))} ${formatPt(toPoint(i1 + dir * r, railB))}`,
    `L ${formatPt(toPoint(i2 - dir * r, railB))}`,
    `Q ${formatPt(toPoint(i2, railB))} ${formatPt(toPoint(i2, railB + r))}`,
    `L ${formatPt(toPoint(i2, b2))}`,
  ].join(" ");
}

/** 生成跨行关系源端入边路径。 */
export function buildSourceStubArcPath(
  i1: number,
  b1: number,
  labelInline: number,
  railB: number,
  labelSpan: number,
  pillB: number,
  toPoint: LogicalToPhysicalFn = identityLogicalToPhysical,
): string {
  if (Math.abs(labelInline - i1) <= Math.max(2, labelSpan / 2 - 4)) {
    return `M ${formatPt(toPoint(i1, b1))} L ${formatPt(toPoint(i1, railB))}`;
  }
  const elbowB = Math.min(b1 - 2, railB + pillB / 2 + 4);
  const di = labelInline - i1;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(
    0,
    Math.min(4.5, Math.abs(di) / 2, Math.max(0, b1 - elbowB - 1), Math.max(0, elbowB - railB - 1)),
  );
  if (r < 1) {
    return `M ${formatPt(toPoint(i1, b1))} L ${formatPt(toPoint(i1, elbowB))} L ${formatPt(toPoint(labelInline, elbowB))} L ${formatPt(toPoint(labelInline, railB))}`;
  }
  return [
    `M ${formatPt(toPoint(i1, b1))}`,
    `L ${formatPt(toPoint(i1, elbowB + r))}`,
    `Q ${formatPt(toPoint(i1, elbowB))} ${formatPt(toPoint(i1 + dir * r, elbowB))}`,
    `L ${formatPt(toPoint(labelInline - dir * r, elbowB))}`,
    `Q ${formatPt(toPoint(labelInline, elbowB))} ${formatPt(toPoint(labelInline, elbowB - r))}`,
    `L ${formatPt(toPoint(labelInline, railB))}`,
  ].join(" ");
}

/** 生成跨行关系目标端代理肘形连线路径。 */
export function buildProxyElbowArcPath(
  connInline: number,
  railB: number,
  i2: number,
  b2: number,
  toPoint: LogicalToPhysicalFn = identityLogicalToPhysical,
  maxRadius = 7,
  minClearance = 2,
): string {
  const di = i2 - connInline;
  const dir = di >= 0 ? 1 : -1;
  const r = Math.max(0, Math.min(maxRadius, Math.abs(di) - 1, Math.max(0, b2 - railB - minClearance)));
  if (r < 1.2) {
    return `M ${formatPt(toPoint(connInline, railB))} L ${formatPt(toPoint(i2, railB))} L ${formatPt(toPoint(i2, b2))}`;
  }
  return [
    `M ${formatPt(toPoint(connInline, railB))}`,
    `L ${formatPt(toPoint(i2 - dir * r, railB))}`,
    `Q ${formatPt(toPoint(i2, railB))} ${formatPt(toPoint(i2, railB + r))}`,
    `L ${formatPt(toPoint(i2, b2))}`,
  ].join(" ");
}

/** 生成分段主句外侧绕行虚线路径（横排在托盘下方、竖排在托盘左侧）。 */
export function buildBypassDetourPath(
  prevEnd: number,
  prevSpan: number,
  nextStart: number,
  nextSpan: number,
  trayOuterB: number,
  dropPx = 5.5,
  toPoint: LogicalToPhysicalFn = identityLogicalToPhysical,
  edgeInsetCap = 5,
  maxRadius = 4.8,
): string {
  const startI = prevEnd - Math.min(edgeInsetCap, prevSpan * 0.35);
  const endI = nextStart + Math.min(edgeInsetCap, nextSpan * 0.35);
  const detourB = trayOuterB + dropPx;
  const r = Math.max(1.5, Math.min(maxRadius, dropPx, (endI - startI) / 2));
  if (endI <= startI + 2) {
    return `M ${formatPt(toPoint(prevEnd, trayOuterB - 3.5))} L ${formatPt(toPoint(nextStart, trayOuterB - 3.5))}`;
  }
  return [
    `M ${formatPt(toPoint(startI, trayOuterB))}`,
    `L ${formatPt(toPoint(startI, detourB - r))}`,
    `Q ${formatPt(toPoint(startI, detourB))} ${formatPt(toPoint(startI + r, detourB))}`,
    `L ${formatPt(toPoint(endI - r, detourB))}`,
    `Q ${formatPt(toPoint(endI, detourB))} ${formatPt(toPoint(endI, detourB - r))}`,
    `L ${formatPt(toPoint(endI, trayOuterB))}`,
  ].join(" ");
}

/** 生成指向目标语素的 V 形箭头折线点集。 */
export function buildArrowPoints(
  inline: number,
  blockTip: number,
  toPoint: LogicalToPhysicalFn = identityLogicalToPhysical,
  halfW = 3.3,
  length = 5.2,
): string {
  const a = toPoint(inline - halfW, blockTip - length);
  const b = toPoint(inline, blockTip);
  const c = toPoint(inline + halfW, blockTip - length);
  return `${formatPt(a)} ${formatPt(b)} ${formatPt(c)}`;
}

export interface OverlayFocusResolution {
  hoverRanges: CharRange[];
  hoveredBunsetsuList: GlobalBunsetsu[];
  isHoverPreview: boolean;
  effectiveFocusBunsetsuKey: string | null;
  effectiveLogicalSentence: GlobalLogicalSentence | null;
}

/** 统一仲裁叠加层的悬停预览与焦点文节/逻辑句作用域。 */
export function resolveOverlayFocusState(params: {
  visibleRange: CharRange;
  hoveredRanges?: CharRange[] | null;
  visibleBunsetsu: GlobalBunsetsu[];
  phrases: GlobalPhrase[];
  clauses: GlobalClause[];
  logicalSentences: GlobalLogicalSentence[];
  focusBunsetsuKey: string | null;
  lockedSentence: GlobalLogicalSentence | null;
}): OverlayFocusResolution {
  const hoverRanges = params.hoveredRanges?.filter((r) => overlapsRange(r, params.visibleRange)) ?? [];
  const lockedKeys = params.lockedSentence ? new Set(params.lockedSentence.bunsetsuGlobalKeys) : null;
  const hoveredBunsetsuList = hoverRanges.length
    ? params.visibleBunsetsu.filter(
        (b) => hoverRanges.some((r) => overlapsRange(b.globalRange, r)) && (!lockedKeys || lockedKeys.has(b.globalKey)),
      )
    : [];
  const isHoverPreview = hoveredBunsetsuList.length > 0;

  let effectiveFocusBunsetsuKey: string | null = params.focusBunsetsuKey;
  if (hoveredBunsetsuList.length === 1) {
    effectiveFocusBunsetsuKey = hoveredBunsetsuList[0].globalKey;
  } else if (hoveredBunsetsuList.length > 1) {
    const hoveredKeys = new Set(hoveredBunsetsuList.map((b) => b.globalKey));
    const matchedPhrase = params.phrases.find(
      (ph) => hoveredKeys.has(ph.headGlobalKey) && hoverRanges.some((r) => ph.globalRange[0] === r[0] && ph.globalRange[1] === r[1]),
    );
    const matchedClause = params.clauses.find(
      (cl) => hoveredKeys.has(cl.headGlobalKey) && hoverRanges.some((r) => cl.globalRange[0] === r[0] && cl.globalRange[1] === r[1]),
    );
    effectiveFocusBunsetsuKey =
      matchedPhrase?.headGlobalKey
      ?? matchedClause?.headGlobalKey
      ?? hoveredBunsetsuList[hoveredBunsetsuList.length - 1].globalKey;
  }

  const effectiveLogicalSentence =
    (effectiveFocusBunsetsuKey
      ? params.logicalSentences.find((ls) => ls.bunsetsuGlobalKeys.includes(effectiveFocusBunsetsuKey))
      : null)
    ?? params.lockedSentence
    ?? null;

  return {
    hoverRanges,
    hoveredBunsetsuList,
    isHoverPreview,
    effectiveFocusBunsetsuKey,
    effectiveLogicalSentence,
  };
}

/** 计算焦点作用域内激活关系边与高亮目标文节集合。 */
export function resolveActiveOverlayTargets(params: {
  showHighlight: boolean;
  effectiveFocusBunsetsuKey: string | null;
  hoveredBunsetsuList: GlobalBunsetsu[];
  unifiedEdges: UnifiedSyntaxEdge[];
  sentenceBunsetsuKeys: Set<string> | null;
}): {
  activeEdges: UnifiedSyntaxEdge[];
  roleTargetKeys: Set<string>;
} {
  const activeEdges = params.showHighlight && params.effectiveFocusBunsetsuKey
    ? params.unifiedEdges.filter(
        (e) =>
          (e.srcKey === params.effectiveFocusBunsetsuKey || e.tgtKey === params.effectiveFocusBunsetsuKey)
          && (!params.sentenceBunsetsuKeys || (params.sentenceBunsetsuKeys.has(e.srcKey) && params.sentenceBunsetsuKeys.has(e.tgtKey))),
      )
    : [];

  const roleTargetKeys = new Set<string>();
  if (params.showHighlight) {
    if (params.hoveredBunsetsuList.length > 1) {
      for (const hb of params.hoveredBunsetsuList) roleTargetKeys.add(hb.globalKey);
    }
    if (params.effectiveFocusBunsetsuKey) {
      roleTargetKeys.add(params.effectiveFocusBunsetsuKey);
    }
    for (const e of activeEdges) {
      roleTargetKeys.add(e.srcKey);
      roleTargetKeys.add(e.tgtKey);
    }
  }
  return { activeEdges, roleTargetKeys };
}

export interface TrayLabelAssignableItem {
  groupId: string;
  layer: "bunsetsu" | "scope";
  lineIndex: number;
  inlineStart: number;
  inlineSpan: number;
  label: string;
  fallbackLabel: string;
  fullLabel: string;
  wrappedRole?: "outer" | "inner";
  wrappedPairGroupId?: string;
  showLabel: boolean;
  displayLabel: string;
  labelFontSize: number;
  labelInline?: number;
}

/** 为文节托盘、嵌套包裹词组托盘及常规范围托盘分配标签显示位置与自适应字号。 */
export function assignTrayGroupLabels<T extends TrayLabelAssignableItem>(
  pendingTrays: T[],
  fontPreset: {
    bunsetsuPrimary: number;
    bunsetsuCompact: number;
    bunsetsuFallback: number;
    scopeBase: number;
    wrapShort: number;
    wrapChar: number;
  } = {
    bunsetsuPrimary: 8.8,
    bunsetsuCompact: 7.5,
    bunsetsuFallback: 8.0,
    scopeBase: 8.8,
    wrapShort: 8.4,
    wrapChar: 7.6,
  },
): {
  traysByGroup: Map<string, T[]>;
  hasActivePair: (item: T) => boolean;
} {
  const traysByGroup = new Map<string, T[]>();
  for (const item of pendingTrays) {
    const group = traysByGroup.get(item.groupId) ?? [];
    group.push(item);
    traysByGroup.set(item.groupId, group);
  }
  const hasActivePair = (item: T): boolean =>
    Boolean(item.wrappedRole && item.wrappedPairGroupId && traysByGroup.has(item.wrappedPairGroupId));

  for (const group of traysByGroup.values()) {
    if (group[0].layer === "bunsetsu") {
      const best = [...group].sort((a, b) => b.inlineSpan - a.inlineSpan)[0];
      if (!best) continue;
      const primaryW = estimateRawTextWidth(best.label, fontPreset.bunsetsuPrimary) + 3;
      const compactW = estimateRawTextWidth(best.label, fontPreset.bunsetsuCompact) + 2;
      const fallbackW = estimateRawTextWidth(best.fallbackLabel, fontPreset.bunsetsuFallback) + 2;
      if (best.inlineSpan >= primaryW) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = fontPreset.bunsetsuPrimary;
      } else if (best.inlineSpan >= compactW) {
        best.showLabel = true;
        best.displayLabel = best.label;
        best.labelFontSize = fontPreset.bunsetsuCompact;
      } else if (best.fallbackLabel !== best.label && best.inlineSpan >= fallbackW) {
        best.showLabel = true;
        best.displayLabel = best.fallbackLabel;
        best.labelFontSize = fontPreset.bunsetsuFallback;
      }
    } else if (group[0].wrappedRole === "outer" && hasActivePair(group[0])) {
      const innerGroup = traysByGroup.get(group[0].wrappedPairGroupId!) ?? [];
      const minFull = estimateRawTextWidth(group[0].fullLabel, fontPreset.scopeBase) + 6;
      const minShort = estimateRawTextWidth(group[0].label, fontPreset.wrapShort) + 4;
      const minChar = estimateRawTextWidth("名", fontPreset.wrapChar) + 2;
      const byLine = new Map<number, T[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const [lineIdx, lineItems] of byLine.entries()) {
        const innerOnLine = innerGroup.filter((it) => it.lineIndex === lineIdx);
        let bestGap: { item: T; width: number; midI: number } | null = null;
        for (const item of lineItems) {
          const segStart = item.inlineStart;
          const segEnd = item.inlineStart + item.inlineSpan;
          if (!innerOnLine.length) {
            if (!bestGap || item.inlineSpan > bestGap.width) {
              bestGap = { item, width: item.inlineSpan, midI: (segStart + segEnd) / 2 };
            }
            continue;
          }
          const inMin = Math.min(...innerOnLine.map((it) => it.inlineStart));
          const inMax = Math.max(...innerOnLine.map((it) => it.inlineStart + it.inlineSpan));
          const leftGap = Math.max(0, Math.min(segEnd, inMin) - segStart);
          const rightGap = Math.max(0, segEnd - Math.max(segStart, inMax));
          const candW = rightGap >= leftGap ? rightGap : leftGap;
          const candMid = rightGap >= leftGap
            ? (Math.max(segStart, inMax) + segEnd) / 2
            : (segStart + Math.min(segEnd, inMin)) / 2;
          if (!bestGap || candW > bestGap.width) {
            bestGap = { item, width: candW, midI: candMid };
          }
        }
        if (!bestGap) continue;
        if (bestGap.width >= minFull) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.fullLabel;
          bestGap.item.labelFontSize = fontPreset.scopeBase;
          bestGap.item.labelInline = bestGap.midI;
        } else if (bestGap.width >= minShort) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = bestGap.item.label;
          bestGap.item.labelFontSize = fontPreset.wrapShort;
          bestGap.item.labelInline = bestGap.midI;
        } else if (bestGap.width >= minChar) {
          bestGap.item.showLabel = true;
          bestGap.item.displayLabel = Array.from(bestGap.item.label)[0] ?? "名";
          bestGap.item.labelFontSize = fontPreset.wrapChar;
          bestGap.item.labelInline = bestGap.midI;
        }
      }
    } else {
      const minShort = estimateRawTextWidth(group[0].label, fontPreset.scopeBase) + 4;
      const minFull = estimateRawTextWidth(group[0].fullLabel, fontPreset.scopeBase) + 6;
      const byLine = new Map<number, T[]>();
      for (const item of group) {
        const list = byLine.get(item.lineIndex) ?? [];
        list.push(item);
        byLine.set(item.lineIndex, list);
      }
      for (const lineItems of byLine.values()) {
        const best = lineItems
          .filter((item) => item.inlineSpan >= minShort)
          .sort((a, b) => b.inlineSpan - a.inlineSpan)[0];
        if (best) {
          best.showLabel = true;
          best.displayLabel = best.inlineSpan >= minFull ? best.fullLabel : best.label;
          best.labelFontSize = fontPreset.scopeBase;
        }
      }
    }
  }

  return { traysByGroup, hasActivePair };
}

export interface SimplifiedDecorationSpec {
  dec: SimplifiedGrammarDecoration;
  stroke: string;
  dashed: boolean;
}

/** 筛选显式开启「重点表达下划线」且未进入焦点/托盘模式时的无行距简化正文装饰。 */
export function buildSimplifiedDecorationSpecs(params: {
  options: SyntaxDisplayOptions;
  visibleRange: CharRange;
  constructions?: GlobalConstructionOccurrence[];
  relationExplanations?: GlobalRelationExplanation[];
  morphologyGroups?: GlobalMorphologyGroup[];
}): SimplifiedDecorationSpec[] {
  if (
    !params.options.showGrammarHints
    || params.options.highlight !== "off"
    || params.options.showBunsetsu
    || params.options.showClauses
  ) {
    return [];
  }
  const rawDecs = collectSimplifiedGrammarDecorations({
    constructions: params.constructions?.filter((c) => c.skeletonRanges.some((r) => overlapsRange(r, params.visibleRange))),
    relationExplanations: params.relationExplanations?.filter((r) => overlapsRange(r.representativeRange, params.visibleRange)),
    morphologyGroups: params.morphologyGroups?.filter((g) => overlapsRange(g.charRange, params.visibleRange)),
  });
  return rawDecs.map((dec) => ({
    dec,
    stroke: dec.category === "correlative"
      ? "rgba(180, 83, 9, 0.55)"
      : dec.category === "stack"
        ? "rgba(15, 118, 110, 0.55)"
        : dec.category === "morphology_group"
          ? "rgba(109, 40, 217, 0.45)"
          : "rgba(37, 99, 235, 0.52)",
    dashed: dec.category === "correlative" || dec.category === "morphology_group",
  }));
}
