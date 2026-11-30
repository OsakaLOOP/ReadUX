import type { ReaderRow } from "./rows.ts";

export interface VirtualViewportItem {
  index: number;
  start: number;
  end: number;
}

export interface CoreViewportInput {
  offsetRestored: boolean;
  initialOffset: number;
  currentOffset: number;
  scrollTop: number;
  clientHeight: number;
  textLength: number;
  rows: readonly ReaderRow[];
  virtualItems: readonly VirtualViewportItem[];
}

/**
 * 计算严格对齐用户真实可视区的核心字符范围（剔除 overscan 与向前扩展）：
 * - 续读定位收敛前固定锚定 `[initialOffset, initialOffset + 1536]`，防止上文插队；
 * - 可视区全为图片行时，顺延至紧随其后的首段正文（或最末正文）；
 * - 仅用于向后端 `request_range` 提权，不用于前端缓存裁剪。
 */
export function computeCoreViewportRange(input: CoreViewportInput): [number, number] {
  const maxLen = Math.max(0, input.textLength);
  const clamp = (offset: number) => Math.max(0, Math.min(maxLen, offset));

  if (!input.offsetRestored) {
    const anchor = clamp(input.initialOffset || 0);
    return [anchor, clamp(anchor + 1536)];
  }

  const inView = input.clientHeight > 0
    ? input.virtualItems.filter(
        (item) => item.end > input.scrollTop && item.start < input.scrollTop + input.clientHeight,
      )
    : input.virtualItems;

  const textRanges: [number, number][] = [];
  for (const item of inView) {
    const row = input.rows[item.index];
    if (row?.kind === "text") {
      textRanges.push(row.paragraph.charRange);
    }
  }
  if (textRanges.length > 0) {
    return [
      Math.min(...textRanges.map((range) => range[0])),
      Math.max(...textRanges.map((range) => range[1])),
    ];
  }

  if (inView.length > 0) {
    const firstIndex = inView[0].index;
    for (let index = firstIndex; index < input.rows.length; index++) {
      const row = input.rows[index];
      if (row?.kind === "text") return row.paragraph.charRange;
    }
    for (let index = Math.min(firstIndex - 1, input.rows.length - 1); index >= 0; index--) {
      const row = input.rows[index];
      if (row?.kind === "text") return row.paragraph.charRange;
    }
  }

  const anchor = clamp(input.currentOffset || input.initialOffset || 0);
  return [anchor, clamp(anchor + 1536)];
}
