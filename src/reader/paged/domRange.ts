export interface ScalarTextNodeSegment {
  node: Text;
  start: number;
  end: number;
}

const HIGHLIGHT_NAMES = [
  "readux-hl-yellow",
  "readux-hl-green",
  "readux-hl-blue",
  "readux-hl-pink",
  "readux-search-hit",
  "readux-cross-select",
] as const;

let activeHighlightOwner: symbol | null = null;

/**
 * 声明当前渲染实例为全局 `CSS.highlights` 的唯一持有者并清空旧高亮。
 */
export function claimCustomHighlightsOwner(
  owner: symbol,
  registry: Map<string, unknown> | undefined = (globalThis as unknown as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights,
): void {
  activeHighlightOwner = owner;
  if (registry) {
    for (const name of HIGHLIGHT_NAMES) {
      registry.delete(name);
    }
  }
}

/**
 * 仅当 `owner` 仍是当前高亮持有者时清理 `CSS.highlights`，避免双实例（主画布与句法透镜）互相误清。
 */
export function clearCustomHighlightsForOwner(
  owner: symbol,
  registry: Map<string, unknown> | undefined = (globalThis as unknown as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights,
): boolean {
  if (activeHighlightOwner !== owner) return false;
  activeHighlightOwner = null;
  if (registry) {
    for (const name of HIGHLIGHT_NAMES) {
      registry.delete(name);
    }
  }
  return true;
}

export interface CrossPageScalarPiece {
  charStart: number;
  charEnd: number;
  bin: number;
}

/**
 * 统计字符串的 Unicode scalar（码点）长度，与 `Array.from(text).length` 一致。
 */
export function scalarLength(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; ) {
    const code = text.codePointAt(i)!;
    i += code > 0xffff ? 2 : 1;
    count += 1;
  }
  return count;
}

/**
 * 将字符串内的 Unicode scalar 偏移映射为 UTF-16 代码单元偏移。
 */
export function scalarToUtf16Offset(text: string, scalarOffset: number): number {
  if (scalarOffset <= 0) return 0;
  let scalars = 0;
  let i = 0;
  while (i < text.length && scalars < scalarOffset) {
    const code = text.codePointAt(i)!;
    i += code > 0xffff ? 2 : 1;
    scalars += 1;
  }
  return i;
}

function isInsideRubyAnnotation(node: Node, root: Element): boolean {
  let cur: Node | null = node.parentNode;
  while (cur && cur !== root) {
    if (cur.nodeType === 1) {
      const tag = (cur as Element).tagName;
      if (tag === "RT" || tag === "RP") return true;
    }
    cur = cur.parentNode;
  }
  return false;
}

/**
 * 收集元素内排除 `<rt>`/`<rp>` 注音后的文本节点及其相对 Unicode scalar 区间。
 */
export function collectElementTextNodes(root: Element): {
  segments: ScalarTextNodeSegment[];
  totalScalars: number;
} {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const segments: ScalarTextNodeSegment[] = [];
  let cursor = 0;
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    if (!node.data || isInsideRubyAnnotation(node, root)) continue;
    const len = scalarLength(node.data);
    if (len <= 0) continue;
    segments.push({ node, start: cursor, end: cursor + len });
    cursor += len;
  }
  return { segments, totalScalars: cursor };
}

function locateTextBoundary(
  segments: ScalarTextNodeSegment[],
  scalarOffset: number,
  preferEnd: boolean,
): { node: Text; offset: number } | null {
  if (segments.length === 0) return null;
  if (scalarOffset <= 0) {
    return { node: segments[0].node, offset: 0 };
  }
  const last = segments[segments.length - 1];
  if (scalarOffset >= last.end) {
    return { node: last.node, offset: last.node.data.length };
  }
  for (const seg of segments) {
    if (preferEnd ? scalarOffset <= seg.end : scalarOffset < seg.end) {
      return {
        node: seg.node,
        offset: scalarToUtf16Offset(seg.node.data, Math.max(0, scalarOffset - seg.start)),
      };
    }
  }
  return { node: last.node, offset: last.node.data.length };
}

/**
 * 根据全局字符范围 `[targetStart, targetEnd)` 在元素 `[rootStart, rootEnd)` 内构建精确 DOM `Range`。
 */
export function createScalarSubRange(
  root: Element,
  rootStart: number,
  rootEnd: number,
  targetStart: number,
  targetEnd: number,
): Range | null {
  const rootLen = rootEnd - rootStart;
  if (rootLen <= 0) return null;
  const relStart = Math.max(0, targetStart - rootStart);
  const relEnd = Math.min(rootLen, targetEnd - rootStart);
  if (relEnd <= relStart) return null;

  const range = document.createRange();
  if (relStart === 0 && relEnd >= rootLen) {
    range.selectNodeContents(root);
    return range;
  }

  const { segments, totalScalars } = collectElementTextNodes(root);
  if (segments.length === 0 || totalScalars <= 0) {
    range.selectNodeContents(root);
    return range;
  }

  const clampedStart = Math.min(relStart, totalScalars);
  const clampedEnd = Math.min(relEnd, totalScalars);
  if (clampedEnd <= clampedStart) {
    return null;
  }

  const startBound = locateTextBoundary(segments, clampedStart, false);
  const endBound = locateTextBoundary(segments, clampedEnd, true);
  if (!startBound || !endBound) {
    range.selectNodeContents(root);
    return range;
  }
  range.setStart(startBound.node, startBound.offset);
  range.setEnd(endBound.node, endBound.offset);
  return range;
}

/**
 * 利用二分查找将跨页元素区间 `[startScalar, endScalar)` 按单字所在页桶切分为连续不重叠片段。
 */
export function partitionCrossPageScalars(
  startScalar: number,
  endScalar: number,
  binAtChar: (charIndex: number) => number,
): CrossPageScalarPiece[] {
  if (endScalar <= startScalar) return [];
  const out: CrossPageScalarPiece[] = [];
  let cur = startScalar;
  while (cur < endScalar) {
    const curBin = binAtChar(cur);
    if (cur + 1 >= endScalar || binAtChar(endScalar - 1) <= curBin) {
      out.push({ charStart: cur, charEnd: endScalar, bin: curBin });
      break;
    }
    let lo = cur + 1;
    let hi = endScalar;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (binAtChar(mid) <= curBin) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    const split = Math.max(cur + 1, lo);
    out.push({ charStart: cur, charEnd: split, bin: curBin });
    cur = split;
  }
  return out;
}

/**
 * 测量可能跨页的文本元素：同页快速返回；跨页时基于 DOM `Range` 二分精确切分各页字符区间与矩形。
 */
export function measureElementCrossPageRects(
  el: HTMLElement,
  charStart: number,
  charEnd: number,
  getRectBin: (rect: DOMRect) => number,
): Array<{ rect: DOMRect; charStart: number; charEnd: number }> {
  const rects = Array.from(el.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
  if (rects.length === 0) return [];
  if (charEnd <= charStart + 1) {
    return rects.map((rect) => ({ rect, charStart, charEnd }));
  }

  const firstBin = getRectBin(rects[0]);
  let crossesPages = false;
  for (let i = 1; i < rects.length; i++) {
    if (getRectBin(rects[i]) !== firstBin) {
      crossesPages = true;
      break;
    }
  }
  if (!crossesPages) {
    return rects.map((rect) => ({ rect, charStart, charEnd }));
  }

  const { segments, totalScalars } = collectElementTextNodes(el);
  if (segments.length === 0 || totalScalars <= 1) {
    return rects.map((rect) => ({ rect, charStart, charEnd }));
  }

  const probeRange = document.createRange();
  const totalSpan = charEnd - charStart;
  const toRelScalar = (absOffset: number) => {
    const rel = Math.floor(((absOffset - charStart) * totalScalars) / totalSpan);
    return Math.max(0, Math.min(totalScalars - 1, rel));
  };

  const binAtChar = (absOffset: number): number => {
    const rel = toRelScalar(absOffset);
    const sBound = locateTextBoundary(segments, rel, false);
    const eBound = locateTextBoundary(segments, Math.min(totalScalars, rel + 1), true);
    if (!sBound || !eBound) return firstBin;
    probeRange.setStart(sBound.node, sBound.offset);
    probeRange.setEnd(eBound.node, eBound.offset);
    const charRects = Array.from(probeRange.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
    const targetRect = charRects[0] ?? probeRange.getBoundingClientRect();
    if (targetRect.width <= 0 && targetRect.height <= 0) return firstBin;
    return getRectBin(targetRect);
  };

  const pieces = partitionCrossPageScalars(charStart, charEnd, binAtChar);
  const out: Array<{ rect: DOMRect; charStart: number; charEnd: number }> = [];
  for (const piece of pieces) {
    const sRel = Math.max(0, Math.min(totalScalars - 1, Math.floor(((piece.charStart - charStart) * totalScalars) / totalSpan)));
    const eRel = Math.max(sRel + 1, Math.min(totalScalars, Math.ceil(((piece.charEnd - charStart) * totalScalars) / totalSpan)));
    const sBound = locateTextBoundary(segments, sRel, false);
    const eBound = locateTextBoundary(segments, eRel, true);
    if (sBound && eBound) {
      probeRange.setStart(sBound.node, sBound.offset);
      probeRange.setEnd(eBound.node, eBound.offset);
      const subRects = Array.from(probeRange.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
      if (subRects.length > 0) {
        for (const r of subRects) {
          out.push({ rect: r, charStart: piece.charStart, charEnd: piece.charEnd });
        }
        continue;
      }
    }
    out.push({ rect: rects[0], charStart: piece.charStart, charEnd: piece.charEnd });
  }
  return out;
}
