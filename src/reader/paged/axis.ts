import type { BookWritingMode, PageProgression, RichBookAst } from "../ast/types.ts";
import type { ReaderColumnMode, ReaderWritingModeSetting } from "../reading.ts";

export interface PhysicalRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  height: number;
}

export interface LogicalRect {
  inlineStart: number;
  inlineEnd: number;
  blockStart: number;
  blockEnd: number;
}

export interface VerticalQuantization {
  linePitch: number;
  columnsPerPage: number;
  pageWidth: number;
  extraPaddingX: number;
}

export function resolveEffectiveWritingMode(
  setting: ReaderWritingModeSetting,
  ast?: RichBookAst | null,
  sectionOverride?: BookWritingMode,
): BookWritingMode {
  if (sectionOverride) return sectionOverride;
  if (setting === "vertical-rl" || setting === "horizontal-tb") return setting;
  return ast?.publication.defaultWritingMode ?? "horizontal-tb";
}

export function resolvePageProgression(
  writingMode: BookWritingMode,
  ast?: RichBookAst | null,
): "ltr" | "rtl" {
  if (writingMode === "vertical-rl") return "rtl";
  if (ast?.publication.pageProgression === "rtl") return "rtl";
  return "ltr";
}

export function resolveColumnCount(
  columnMode: ReaderColumnMode,
  viewportWidth: number,
  writingMode: BookWritingMode,
): 1 | 2 {
  if (writingMode === "vertical-rl") return 1;
  if (columnMode === "single") return 1;
  if (columnMode === "double") return 2;
  return viewportWidth >= 1100 ? 2 : 1;
}

/**
 * 竖排列宽量化：确保页宽为单列行距 `linePitch = fontSize * lineHeight` 的整数倍，
 * 将余量均分至左右内边距，防止规则正文列在页边界被半列裁切。
 */
export function quantizeVerticalPageWidth(
  availableWidth: number,
  fontSize: number,
  lineHeight: number,
): VerticalQuantization {
  const safeAvailable = Math.max(120, availableWidth);
  const linePitch = Math.max(16, fontSize * lineHeight);
  const columnsPerPage = Math.max(1, Math.floor(safeAvailable / linePitch));
  const pageWidth = Math.min(safeAvailable, columnsPerPage * linePitch);
  const extraPaddingX = Math.max(0, (safeAvailable - pageWidth) / 2);
  return {
    linePitch,
    columnsPerPage,
    pageWidth,
    extraPaddingX,
  };
}

/**
 * 将竖排段落间距对齐至列网格。
 */
export function alignVerticalParagraphGap(paragraphGap: number, linePitch: number): number {
  if (linePitch <= 0) return Math.max(0, paragraphGap);
  return Math.max(0, Math.round(paragraphGap / linePitch) * linePitch);
}

/**
 * 计算目标画布 `translate3d(x, 0, 0)` 位移。
 * - LTR（横排）：第 i 页向左平移 `-offsetPx`
 * - RTL（竖排）：第 0 页在最右侧，第 i 页向右平移 `+offsetPx`
 */
export function pageTranslateX(offsetPx: number, progression: "ltr" | "rtl"): number {
  const safe = Math.max(0, offsetPx);
  return progression === "rtl" ? safe : -safe;
}

/**
 * 将屏幕左右方向映射为页码增减量（-1 上一页 / +1 下一页）。
 */
export function mapPhysicalDirectionToPageDelta(
  physicalSide: "left" | "right",
  progression: "ltr" | "rtl",
): -1 | 1 {
  if (progression === "rtl") {
    return physicalSide === "left" ? 1 : -1;
  }
  return physicalSide === "right" ? 1 : -1;
}

/**
 * 将物理矩形转换为逻辑区间 `(inlineStart, inlineEnd, blockStart, blockEnd)`。
 * - 横排：`inline = X`（左至右），`block = Y`（上至下）
 * - 竖排：`inline = Y`（上至下），`block = -X`（右至左，值越大越靠左）
 */
export function rectToLogical(rect: PhysicalRect, writingMode: BookWritingMode): LogicalRect {
  if (writingMode === "vertical-rl") {
    return {
      inlineStart: rect.top,
      inlineEnd: rect.bottom,
      blockStart: -rect.right,
      blockEnd: -rect.left,
    };
  }
  return {
    inlineStart: rect.left,
    inlineEnd: rect.right,
    blockStart: rect.top,
    blockEnd: rect.bottom,
  };
}

/**
 * 将逻辑坐标 `(inlinePos, blockPos)` 逆映射回 SVG 物理坐标 `(x, y)`。
 */
export function logicalToPhysicalPoint(
  inlinePos: number,
  blockPos: number,
  writingMode: BookWritingMode,
): { x: number; y: number } {
  if (writingMode === "vertical-rl") {
    return { x: -blockPos, y: inlinePos };
  }
  return { x: inlinePos, y: blockPos };
}

export function resolvePageProgressionLabel(progression: PageProgression): "ltr" | "rtl" {
  return progression === "rtl" ? "rtl" : "ltr";
}
