import type { BookWritingMode } from "../ast/types.ts";
import type { GrammarPanelResolution } from "../construction/model.ts";
import type { CharRange, L7CorpusIndex } from "../syntax/model.ts";

export interface PagedLineSlot {
  colBucket: 0 | 1;
  center: number;
}

export interface PagedStrutSettleDecision {
  shouldEmitStruts: boolean;
  shouldScheduleNextPass: boolean;
  shouldCommitOverlay: boolean;
}

export const MAX_PAGED_STRUT_SETTLE_PASSES = 3;
export const MAX_PAGED_LENS_SETTLED_ALIGNS = 2;

/**
 * 判断客户端矩形是否实际落入分页裁剪视口内（带 1px 容差），
 * 防止局部语法视窗末尾缓冲块中的离屏矩形被钳制后生成伪行号。
 */
export function isRectInClipBounds(
  rect: { left: number; right: number; top: number; bottom: number; width: number; height: number },
  clipRect: { left: number; right: number; top: number; bottom: number },
): boolean {
  return (
    rect.width >= 0.5
    && rect.height >= 0.5
    && rect.right >= clipRect.left + 1
    && rect.left <= clipRect.right - 1
    && rect.bottom >= clipRect.top + 1
    && rect.top <= clipRect.bottom - 1
  );
}

/**
 * 计算水平矩形所属分栏桶：仅在横排双栏模式下按裁剪视口中线划分为左栏（0）与右栏（1），
 * 单栏或竖排模式统一归入 0 号桶，避免单栏右侧片段被误拆为第二栏。
 */
export function resolvePagedColBucket(params: {
  writingMode: BookWritingMode;
  columnCount?: 1 | 2;
  rectLeft: number;
  rectRight: number;
  clipLeft: number;
  clipWidth: number;
}): 0 | 1 {
  if (params.writingMode !== "horizontal-tb" || (params.columnCount ?? 1) !== 2) {
    return 0;
  }
  if (params.clipWidth <= 0) return 0;
  const midX = (params.rectLeft + params.rectRight) / 2 - params.clipLeft;
  return midX > params.clipWidth * 0.5 ? 1 : 0;
}

/**
 * 在按 `(colBucket, center)` 排序的行槽表中查找或登记对应视觉行索引，
 * 确保双栏模式下左右栏同纵坐标行不会合并或交错。
 */
export function findOrRegisterPagedLineSlot(
  slots: PagedLineSlot[],
  colBucket: 0 | 1,
  center: number,
  tolerancePx = 12,
): number {
  const existingIdx = slots.findIndex(
    (s) => s.colBucket === colBucket && Math.abs(s.center - center) < tolerancePx,
  );
  if (existingIdx >= 0) return existingIdx;
  slots.push({ colBucket, center });
  slots.sort((a, b) => a.colBucket - b.colBucket || a.center - b.center);
  return slots.findIndex(
    (s) => s.colBucket === colBucket && Math.abs(s.center - center) < tolerancePx,
  );
}

/**
 * 仅在同一分栏桶的相邻视觉行之间计算上下展开留白，避免双栏模式下左栏末行与右栏首行跨栏配对。
 */
export function computePagedLineGapAdjustments(params: {
  lineBlocks: PagedLineSlot[];
  sentenceLineIndices: Set<number>;
  sentKeys: string[];
  perBunsetsuStartReach: Map<string, Map<number, number>>;
  perBunsetsuEndReach: Map<string, Map<number, number>>;
  lineHasRuby: Map<number, boolean>;
  naturalHalfLeading: number;
  naturalLineGap: number;
}): {
  abovePxByLine: Map<number, number>;
  belowPxByLine: Map<number, number>;
} {
  const abovePxByLine = new Map<number, number>();
  const belowPxByLine = new Map<number, number>();
  if (params.lineBlocks.length === 0 || params.sentenceLineIndices.size === 0) {
    return { abovePxByLine, belowPxByLine };
  }

  const indicesByCol = new Map<0 | 1, number[]>();
  params.lineBlocks.forEach((slot, idx) => {
    const list = indicesByCol.get(slot.colBucket) ?? [];
    list.push(idx);
    indicesByCol.set(slot.colBucket, list);
  });

  for (const colIndices of indicesByCol.values()) {
    if (!colIndices.length) continue;
    const firstIdx = colIndices[0];
    if (params.sentenceLineIndices.has(firstIdx)) {
      let top0 = 0;
      for (const bKey of params.sentKeys) {
        top0 = Math.max(top0, params.perBunsetsuStartReach.get(bKey)?.get(firstIdx) ?? 0);
      }
      if (top0 > params.naturalHalfLeading) {
        abovePxByLine.set(firstIdx, Math.ceil(top0 + 4));
      }
    }

    const lastIdx = colIndices[colIndices.length - 1];
    if (params.sentenceLineIndices.has(lastIdx)) {
      let botLast = 0;
      for (const bKey of params.sentKeys) {
        botLast = Math.max(botLast, params.perBunsetsuEndReach.get(bKey)?.get(lastIdx) ?? 0);
      }
      if (botLast > params.naturalHalfLeading) {
        belowPxByLine.set(lastIdx, Math.ceil(botLast + 4));
      }
    }

    for (let pos = 0; pos < colIndices.length - 1; pos++) {
      const currIdx = colIndices[pos];
      const nextIdx = colIndices[pos + 1];
      if (!params.sentenceLineIndices.has(currIdx) && !params.sentenceLineIndices.has(nextIdx)) continue;
      const nextHasRuby = Boolean(params.lineHasRuby.get(nextIdx));
      let maxGap = 0;
      let maxNeedBot = 0;
      let maxNeedTopNext = 0;
      for (const bKey of params.sentKeys) {
        const bBot = params.perBunsetsuEndReach.get(bKey)?.get(currIdx) ?? 0;
        const bTopNext = params.perBunsetsuStartReach.get(bKey)?.get(nextIdx) ?? 0;
        const needBot = bBot > 0 ? Math.ceil(bBot + 4 + (nextHasRuby && bTopNext <= 0 ? 5 : 0)) : 0;
        const needTopNext = bTopNext > 0 ? Math.ceil(bTopNext + 4) : 0;
        maxNeedBot = Math.max(maxNeedBot, needBot);
        maxNeedTopNext = Math.max(maxNeedTopNext, needTopNext);
        maxGap = Math.max(maxGap, needBot + needTopNext);
      }
      if (maxGap > params.naturalLineGap && maxNeedBot + maxNeedTopNext > 0) {
        const sumMax = maxNeedBot + maxNeedTopNext;
        const splitBelow = Math.round((maxGap * maxNeedBot) / sumMax);
        const splitAbove = maxGap - splitBelow;
        if (splitBelow > 0) belowPxByLine.set(currIdx, splitBelow);
        if (splitAbove > 0) abovePxByLine.set(nextIdx, splitAbove);
      }
    }
  }

  return { abovePxByLine, belowPxByLine };
}

/**
 * 仲裁多轮撑杆重排收敛策略：
 * - 允许最多 `maxSettlePasses`（默认 3）轮下发新撑杆并异步重测；
 * - 若达到上限轮次仍存在微调，则停止下发新撑杆，直接按当前稳定 DOM 提交叠加层坐标，保证 DOM 与 SVG 一致。
 */
export function resolvePagedStrutSettleDecision(params: {
  isHoverPreview: boolean;
  strutsChanged: boolean;
  settlePass: number;
  maxSettlePasses?: number;
}): PagedStrutSettleDecision {
  const maxPasses = params.maxSettlePasses ?? MAX_PAGED_STRUT_SETTLE_PASSES;
  if (params.isHoverPreview || !params.strutsChanged) {
    return {
      shouldEmitStruts: false,
      shouldScheduleNextPass: false,
      shouldCommitOverlay: true,
    };
  }
  if (params.settlePass < maxPasses) {
    return {
      shouldEmitStruts: true,
      shouldScheduleNextPass: true,
      shouldCommitOverlay: false,
    };
  }
  return {
    shouldEmitStruts: false,
    shouldScheduleNextPass: false,
    shouldCommitOverlay: true,
  };
}

/**
 * 判断分页句法视窗平移对齐是否应应用新位移并递增重绘代次：
 * 来自 `settled` 回调的二次对齐受次数上限与 1px 亚像素死区约束，防止与叠加层重算形成乒乓震荡。
 */
export function shouldApplyPagedLensTransform(params: {
  prevX: number;
  prevY: number;
  nextX: number;
  nextY: number;
  fromSettled: boolean;
  settledAlignCount: number;
  maxSettledAligns?: number;
}): boolean {
  const dx = Math.abs(params.nextX - params.prevX);
  const dy = Math.abs(params.nextY - params.prevY);
  if (dx === 0 && dy === 0) return false;
  if (!params.fromSettled) return true;
  const limit = params.maxSettledAligns ?? MAX_PAGED_LENS_SETTLED_ALIGNS;
  if (params.settledAlignCount >= limit) return false;
  if (params.settledAlignCount >= 1 && dx <= 1 && dy <= 1) return false;
  return true;
}

function rangesOverlap(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

/**
 * 判定分页阅读器当前页是否包含可展示「无行距重点表达下划线」的高信息量复合语法对象：
 * 仅在显式开启 `showGrammarHints` 且句法弧线与托盘均关闭时生效。
 */
export function hasPageSimplifiedDecorations(
  corpus: L7CorpusIndex | null | undefined,
  pageRange: CharRange | null | undefined,
  syntaxEnabled: boolean,
  showGrammarHints = false,
): boolean {
  if (!corpus || !pageRange || syntaxEnabled || !showGrammarHints) return false;
  const [pStart, pEnd] = pageRange;
  if (pEnd <= pStart) return false;
  return Boolean(
    corpus.constructions?.some(
      (c) => !c.supersededByGlobalKey && c.skeletonRanges.some((r) => rangesOverlap(r, pageRange)),
    )
    || corpus.relationExplanations?.some(
      (r) => r.particleStack.length >= 2 && rangesOverlap(r.representativeRange, pageRange),
    )
    || corpus.morphologyGroups?.some(
      (g) => g.enclosesOperatorIds.length >= 2 && rangesOverlap(g.charRange, pageRange),
    ),
  );
}

/**
 * 判定分页阅读器是否挂载句法叠加层 SVG：
 * 除弧线/托盘/结构图/悬停/构式高亮外，关闭装饰时若当前页存在简化正文装饰也应挂载。
 */
export function shouldMountPagedSyntaxOverlay(params: {
  corpus: L7CorpusIndex | null | undefined;
  syntaxEnabled: boolean;
  diagramOpen: boolean;
  hasActiveSentence: boolean;
  hasHoveredRanges: boolean;
  hasActiveConstruction: boolean;
  hasSimplifiedDecorations: boolean;
}): boolean {
  if (!params.corpus) return false;
  const anyFeature =
    params.syntaxEnabled
    || params.diagramOpen
    || params.hasHoveredRanges
    || params.hasActiveConstruction
    || params.hasSimplifiedDecorations;
  const anyTarget =
    params.hasActiveSentence
    || params.hasHoveredRanges
    || params.hasActiveConstruction
    || params.hasSimplifiedDecorations;
  return Boolean(anyFeature && anyTarget);
}

/**
 * 停靠栏已呈现 L9 完整语法解释时，抑制冗余内置助词弹窗，避免与右侧语法分区重复。
 */
export function shouldSuppressPagedParticlePopover(params: {
  docked: boolean;
  resolution: Pick<GrammarPanelResolution, "mode" | "full">;
}): boolean {
  return params.docked && params.resolution.mode === "full" && Boolean(params.resolution.full);
}
