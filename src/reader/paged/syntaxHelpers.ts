import type { GrammarPanelResolution } from "../construction/model.ts";
import type { CharRange, L7CorpusIndex } from "../syntax/model.ts";

function rangesOverlap(a: CharRange, b: CharRange): boolean {
  return a[0] < b[1] && b[0] < a[1];
}

/**
 * 判定分页阅读器当前页是否包含可展示「无行距简化正文装饰」的高信息量复合语法对象：
 * 仅在句法弧线与托盘均关闭时生效，保持常规单格助词零干扰。
 */
export function hasPageSimplifiedDecorations(
  corpus: L7CorpusIndex | null | undefined,
  pageRange: CharRange | null | undefined,
  syntaxEnabled: boolean,
): boolean {
  if (!corpus || !pageRange || syntaxEnabled) return false;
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
 * 停靠栏已呈现 L9 关系完整解释时，抑制旧静态助词弹窗，避免与右侧语法分区重复。
 */
export function shouldSuppressPagedParticlePopover(params: {
  docked: boolean;
  resolution: Pick<GrammarPanelResolution, "mode" | "full">;
}): boolean {
  return (
    params.docked
    && params.resolution.mode === "full"
    && params.resolution.full?.kind === "relation"
  );
}
