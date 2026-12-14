// DOM 文本字符区间裁剪与多行客户端矩形采集工具（供连续/分页句法叠层复用）。

import type { CharRange } from "../model";
import type { LogicalPartNode } from "./types";

/** 裁剪托盘字符区间两端的前导/尾随空白字符，避免换行处空白产生无文字幽灵托盘。 */
export function trimRangeWhitespace(
  partNodes: ReadonlyArray<{ el: HTMLElement; start: number; end: number }>,
  range: CharRange,
): CharRange | null {
  let [start, end] = range;
  if (end <= start) return null;
  const charAt = (offset: number): string | null => {
    for (const node of partNodes) {
      if (offset >= node.start && offset < node.end) {
        const chars = Array.from(node.el.textContent ?? "");
        return chars[offset - node.start] ?? null;
      }
    }
    return null;
  };
  while (start < end) {
    const ch = charAt(start);
    if (ch !== null && /\s/u.test(ch)) start += 1;
    else break;
  }
  while (end > start) {
    const ch = charAt(end - 1);
    if (ch !== null && /\s/u.test(ch)) end -= 1;
    else break;
  }
  return end > start ? [start, end] : null;
}

/** 测量单个 DOM 片段在指定全局字符范围上的客户端矩形，全覆盖时优先复用首轮缓存避免重复触发布局。 */
export function collectNodeRects(node: LogicalPartNode, range: CharRange): DOMRect[] {
  if (node.start >= range[0] && node.end <= range[1]) {
    if (node.cachedRects) return node.cachedRects;
    const rects = Array.from(node.el.getClientRects());
    node.cachedRects = rects;
    return rects;
  }
  const clipStart = Math.max(range[0], node.start) - node.start;
  const clipEnd = Math.min(range[1], node.end) - node.start;
  if (clipEnd <= clipStart) return [];

  const walker = document.createTreeWalker(node.el, NodeFilter.SHOW_TEXT);
  const domRange = document.createRange();
  let codePointOffset = 0;
  let startBound: { textNode: Text; offset: number } | null = null;
  let endBound: { textNode: Text; offset: number } | null = null;

  while (walker.nextNode()) {
    const textNode = walker.currentNode as Text;
    const chars = Array.from(textNode.data);
    const nextOffset = codePointOffset + chars.length;
    if (!startBound && clipStart >= codePointOffset && clipStart <= nextOffset) {
      startBound = { textNode, offset: chars.slice(0, clipStart - codePointOffset).join("").length };
    }
    if (!endBound && clipEnd >= codePointOffset && clipEnd <= nextOffset) {
      endBound = { textNode, offset: chars.slice(0, clipEnd - codePointOffset).join("").length };
      break;
    }
    codePointOffset = nextOffset;
  }

  if (!startBound || !endBound) {
    return Array.from(node.el.getClientRects());
  }
  domRange.setStart(startBound.textNode, startBound.offset);
  domRange.setEnd(endBound.textNode, endBound.offset);
  return Array.from(domRange.getClientRects());
}
