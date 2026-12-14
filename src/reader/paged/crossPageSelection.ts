export const MAX_CROSS_PAGE_SELECTION_CHARS = 5000;

export interface CrossPageSelectionState {
  anchorStart: number;
  anchorEnd: number;
  focusStart: number;
  focusEnd: number;
  resolvedRange: [number, number];
}

/**
 * 将起止锚点合并为有序且不超过单次最大跨度上限的全局字符区间。
 */
export function clampCrossPageRange(
  anchorStart: number,
  anchorEnd: number,
  focusStart: number,
  focusEnd: number,
  maxChars = MAX_CROSS_PAGE_SELECTION_CHARS,
): [number, number] {
  const start = Math.max(0, Math.min(anchorStart, focusStart));
  const rawEnd = Math.max(anchorEnd, focusEnd);
  if (rawEnd <= start) return [start, start];
  if (rawEnd - start <= maxChars) {
    return [start, rawEnd];
  }
  // 超过跨度上限时沿选择方向截断
  if (focusStart < anchorStart) {
    return [Math.max(0, anchorEnd - maxChars), anchorEnd];
  }
  return [anchorStart, anchorStart + maxChars];
}

export function startCrossPageSelection(start: number, end: number): CrossPageSelectionState {
  const safeStart = Math.max(0, Math.min(start, end));
  const safeEnd = Math.max(safeStart, end);
  return {
    anchorStart: safeStart,
    anchorEnd: safeEnd,
    focusStart: safeStart,
    focusEnd: safeEnd,
    resolvedRange: [safeStart, safeEnd],
  };
}

export function extendCrossPageSelection(
  state: CrossPageSelectionState,
  targetStart: number,
  targetEnd: number,
  maxChars = MAX_CROSS_PAGE_SELECTION_CHARS,
): CrossPageSelectionState {
  const safeStart = Math.max(0, Math.min(targetStart, targetEnd));
  const safeEnd = Math.max(safeStart, targetEnd);
  return {
    ...state,
    focusStart: safeStart,
    focusEnd: safeEnd,
    resolvedRange: clampCrossPageRange(
      state.anchorStart,
      state.anchorEnd,
      safeStart,
      safeEnd,
      maxChars,
    ),
  };
}
