import type { RichSectionNode } from "../ast/types.ts";

export interface PageSlice {
  pageIndexInSection: number;
  /** 目标画布平移距离（非负数，渲染时按 LTR/RTL 乘以 -1 或 +1） */
  offsetPx: number;
  /** 该页有效可视宽度 */
  widthPx: number;
  /** 该页包含的准备后字符范围 */
  charRange: [number, number];
  /** 该页是否仅包含图片/插图而无正文字符 */
  imageOnly?: boolean;
  /** 纯图片页在 AST 中的固定字符锚点（优先于邻近空区间起止坐标） */
  imageAnchorOffset?: number;
}

export interface HorizontalImageRange {
  left: number;
  right: number;
  charOffset?: number;
}

export interface SectionPageMap {
  sectionId: string;
  pages: PageSlice[];
  /** true 表示已通过 DOM 测量；false 表示基于字符数估算 */
  measured: boolean;
  layoutSignature: string;
}

export interface VerticalMeasuredItem {
  left: number;
  right: number;
  charStart?: number;
  charEnd?: number;
  atomic?: boolean;
  isImage?: boolean;
  imageCharOffset?: number;
}

export interface BookPageTarget {
  sectionIndex: number;
  pageIndexInSection: number;
  estimatedCharOffset: number;
}

/**
 * 横排 CSS Multi-column 分页切分。
 */
export function computeHorizontalPages(
  scrollWidth: number,
  innerWidth: number,
  columnGap: number,
  sectionCharRange: [number, number],
  itemRanges?: Array<{ left: number; right: number; charStart: number; charEnd: number }>,
  imageRanges?: HorizontalImageRange[],
): PageSlice[] {
  const safeInner = Math.max(100, innerWidth);
  const safeGap = Math.max(0, columnGap);
  const stride = safeInner + safeGap;
  const count = Math.max(1, Math.ceil((Math.max(safeInner, scrollWidth) + safeGap - 1) / stride));

  const pages: PageSlice[] = [];
  for (let i = 0; i < count; i++) {
    const offsetPx = i * stride;
    pages.push({
      pageIndexInSection: i,
      offsetPx,
      widthPx: safeInner,
      charRange: [sectionCharRange[0], sectionCharRange[0]],
    });
  }

  const binOfHorizontalRect = (left: number, right: number) => {
    // 取矩形左缘内缩探测点，避免亚像素排版舍入（如 stride - 0.3px）将下一页首行划入上一页
    const probe = left + Math.min(2, Math.max(0, (right - left) * 0.5));
    return Math.max(0, Math.min(count - 1, Math.floor(Math.max(0, probe) / stride)));
  };

  if (itemRanges && itemRanges.length > 0) {
    assignCharRangesByBins(pages, itemRanges, (item) => binOfHorizontalRect(item.left, item.right));
  } else {
    distributeCharRangeEvenly(pages, sectionCharRange);
  }

  if (imageRanges && imageRanges.length > 0) {
    const hasImage = new Array<boolean>(count).fill(false);
    const imageAnchor = new Array<number | undefined>(count).fill(undefined);
    for (const img of imageRanges) {
      const bin = binOfHorizontalRect(img.left, img.right);
      hasImage[bin] = true;
      if (img.charOffset !== undefined && Number.isFinite(img.charOffset) && imageAnchor[bin] === undefined) {
        imageAnchor[bin] = Math.max(0, Math.floor(img.charOffset));
      }
    }
    for (let i = 0; i < count; i++) {
      if (hasImage[i] && pages[i].charRange[1] <= pages[i].charRange[0]) {
        pages[i].imageOnly = true;
        if (imageAnchor[i] !== undefined) {
          pages[i].imageAnchorOffset = imageAnchor[i];
        }
      }
    }
  }
  return pages;
}

/**
 * 竖排（vertical-rl）基于节点物理右/左边界的贪心切分，避免不规则块/插图跨页半列裁切。
 */
export function computeVerticalPages(
  stageRight: number,
  totalContentWidth: number,
  pageWidth: number,
  sectionCharRange: [number, number],
  items: VerticalMeasuredItem[],
): PageSlice[] {
  const safePageWidth = Math.max(80, pageWidth);
  const safeTotal = Math.max(safePageWidth, totalContentWidth);

  if (items.length === 0) {
    const count = Math.max(1, Math.ceil(safeTotal / safePageWidth));
    const pages: PageSlice[] = [];
    for (let i = 0; i < count; i++) {
      pages.push({
        pageIndexInSection: i,
        offsetPx: i * safePageWidth,
        widthPx: safePageWidth,
        charRange: [sectionCharRange[0], sectionCharRange[0]],
      });
    }
    distributeCharRangeEvenly(pages, sectionCharRange);
    return pages;
  }

  // 按右边缘从大到小（从右向左阅读顺序）排序
  const sorted = [...items].sort((a, b) => b.right - a.right);
  const pages: PageSlice[] = [];
  let pageStartOffset = 0; // 距 stageRight 的偏移量（>= 0）
  let currentStartChar: number | null = null;
  let currentEndChar = sectionCharRange[0];
  let currentHasImage = false;
  let currentImageAnchor: number | undefined;

  const flushPage = (nextOffset: number) => {
    const width = Math.max(1, Math.min(safePageWidth, nextOffset - pageStartOffset || safePageWidth));
    const start = currentStartChar ?? currentEndChar;
    const end = Math.max(start, currentEndChar);
    const imageOnly = currentHasImage && end <= start;
    pages.push({
      pageIndexInSection: pages.length,
      offsetPx: pageStartOffset,
      widthPx: width,
      charRange: [start, end],
      ...(imageOnly ? { imageOnly: true } : {}),
      ...(imageOnly && currentImageAnchor !== undefined ? { imageAnchorOffset: currentImageAnchor } : {}),
    });
    pageStartOffset = nextOffset;
    currentStartChar = null;
    currentHasImage = false;
    currentImageAnchor = undefined;
  };

  for (const item of sorted) {
    const itemRightOffset = Math.max(0, stageRight - item.right);
    const itemLeftOffset = Math.max(itemRightOffset, stageRight - item.left);
    const itemWidth = itemLeftOffset - itemRightOffset;

    // 若当前元素跨越当前页左边界，且当前页已有内容，则将其整体推至下一页起点
    if (
      itemLeftOffset > pageStartOffset + safePageWidth + 1
      && itemRightOffset > pageStartOffset + 1
      && itemWidth <= safePageWidth + 2
    ) {
      flushPage(itemRightOffset);
    }

    if (item.isImage) {
      currentHasImage = true;
      if (
        item.imageCharOffset !== undefined
        && Number.isFinite(item.imageCharOffset)
        && currentImageAnchor === undefined
      ) {
        currentImageAnchor = Math.max(0, Math.floor(item.imageCharOffset));
      }
    }

    if (item.charStart !== undefined && item.charEnd !== undefined) {
      if (currentStartChar === null) currentStartChar = item.charStart;
      else currentStartChar = Math.min(currentStartChar, item.charStart);
      currentEndChar = Math.max(currentEndChar, item.charEnd);
    }

    // 超宽元素跨越单页时推进多页
    while (itemLeftOffset > pageStartOffset + safePageWidth + 1) {
      flushPage(pageStartOffset + safePageWidth);
      if (item.isImage) {
        currentHasImage = true;
        if (item.imageCharOffset !== undefined && Number.isFinite(item.imageCharOffset)) {
          currentImageAnchor = Math.max(0, Math.floor(item.imageCharOffset));
        }
      }
    }
  }

  flushPage(Math.max(pageStartOffset + safePageWidth, safeTotal));
  return pages;
}

function assignCharRangesByBins(
  pages: PageSlice[],
  items: Array<{ left: number; right: number; charStart: number; charEnd: number }>,
  binOf: (item: { left: number; right: number; charStart: number; charEnd: number }) => number,
) {
  const mins = new Array<number>(pages.length).fill(Number.POSITIVE_INFINITY);
  const maxs = new Array<number>(pages.length).fill(-1);
  for (const item of items) {
    const bin = binOf(item);
    if (item.charStart < mins[bin]) mins[bin] = item.charStart;
    if (item.charEnd > maxs[bin]) maxs[bin] = item.charEnd;
  }
  let lastEnd = pages[0]?.charRange[0] ?? 0;
  for (let i = 0; i < pages.length; i++) {
    if (Number.isFinite(mins[i]) && maxs[i] >= mins[i]) {
      pages[i].charRange = [mins[i], maxs[i]];
      lastEnd = maxs[i];
    } else {
      pages[i].charRange = [lastEnd, lastEnd];
    }
  }
}

function distributeCharRangeEvenly(pages: PageSlice[], sectionRange: [number, number]) {
  const total = Math.max(0, sectionRange[1] - sectionRange[0]);
  const n = pages.length;
  if (n === 0) return;
  for (let i = 0; i < n; i++) {
    const start = sectionRange[0] + Math.floor((total * i) / n);
    const end = i === n - 1
      ? sectionRange[1]
      : sectionRange[0] + Math.floor((total * (i + 1)) / n);
    pages[i].charRange = [start, Math.max(start, end)];
  }
}

function pageImageAnchor(page: PageSlice): number {
  return Math.max(0, Math.floor(page.imageAnchorOffset ?? page.charRange[0]));
}

/**
 * 基于 `charOffset` 的二分寻页：返回满足 `charRange[0] <= charOffset < charRange[1]` 的页索引。
 * 当提供 `imageOnlyOrdinal` 时，优先定位同偏移下的对应纯图片页，避免被相邻正文页跳过。
 */
export function findPageIndexByCharOffset(
  pages: PageSlice[],
  charOffset: number,
  options?: { imageOnlyOrdinal?: number | null },
): number {
  if (pages.length <= 1) return 0;
  const imageOrdinal = options?.imageOnlyOrdinal ?? null;
  if (imageOrdinal !== null && imageOrdinal >= 0) {
    const targetAnchor = Math.max(0, Math.floor(charOffset));
    let matched = -1;
    let seen = 0;
    for (let i = 0; i < pages.length; i++) {
      const page = pages[i];
      if (page.imageOnly && pageImageAnchor(page) === targetAnchor) {
        matched = i;
        if (seen === imageOrdinal) {
          return i;
        }
        seen += 1;
      }
    }
    if (matched !== -1) {
      return matched;
    }
  }
  if (charOffset <= pages[0].charRange[0]) return 0;
  const lastIdx = pages.length - 1;
  const last = pages[lastIdx];
  if (charOffset >= last.charRange[1]) return lastIdx;

  let lo = 0;
  let hi = lastIdx;
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1;
    const [start, end] = pages[mid].charRange;
    if (charOffset < start) {
      hi = mid - 1;
    } else if (charOffset >= end && end > start) {
      lo = mid + 1;
    } else if (start === end) {
      if (charOffset > end) {
        lo = mid + 1;
      } else {
        // 命中无文本空页边界时，若右侧紧邻包含该偏移的非空正文页则优先跳转至正文页
        let probe = mid + 1;
        while (
          probe < pages.length
          && pages[probe].charRange[0] === pages[probe].charRange[1]
          && pages[probe].charRange[0] === charOffset
        ) {
          probe += 1;
        }
        if (
          probe < pages.length
          && pages[probe].charRange[0] <= charOffset
          && charOffset < pages[probe].charRange[1]
        ) {
          return probe;
        }
        return mid;
      }
    } else {
      return mid;
    }
  }
  return Math.max(0, Math.min(lastIdx, lo));
}

export function estimateSectionPageCount(sectionChars: number, estimatedCharsPerPage: number): number {
  if (sectionChars <= 0) return 1;
  return Math.max(1, Math.ceil(sectionChars / Math.max(80, estimatedCharsPerPage)));
}

function blockCharRange(block: RichSectionNode["blocks"][number]): [number, number] {
  return "charRange" in block ? block.charRange : [block.charOffset, block.charOffset];
}

/**
 * 将超长分节按块边界拆分为有界布局子分节，避免单章过长导致浏览器同步排版与 DOM 挂载卡死。
 * 不改变原始 AST 与全局字符坐标；常规篇幅章节保持原样返回。
 */
export function splitOversizedSections(
  sections: RichSectionNode[],
  options?: { maxChars?: number; maxBlocks?: number },
): RichSectionNode[] {
  const maxChars = Math.max(2000, options?.maxChars ?? 10000);
  const maxBlocks = Math.max(30, options?.maxBlocks ?? 150);
  const out: RichSectionNode[] = [];

  for (const section of sections) {
    const totalChars = Math.max(0, section.charRange[1] - section.charRange[0]);
    if (section.blocks.length <= maxBlocks && totalChars <= maxChars) {
      out.push(section);
      continue;
    }

    let chunkBlocks: RichSectionNode["blocks"] = [];
    let chunkStart: number | null = null;
    let chunkEnd = section.charRange[0];
    let partIdx = 0;

    const flushChunk = () => {
      if (chunkBlocks.length === 0) return;
      partIdx += 1;
      const start = chunkStart ?? chunkEnd;
      const end = Math.max(start, chunkEnd);
      out.push({
        ...section,
        id: `${section.id}#part-${partIdx}`,
        charRange: [start, end],
        blocks: chunkBlocks,
      });
      chunkBlocks = [];
      chunkStart = null;
    };

    for (const block of section.blocks) {
      const [bStart, bEnd] = blockCharRange(block);
      const nextStart = chunkStart === null ? bStart : Math.min(chunkStart, bStart);
      const nextEnd = Math.max(chunkEnd, bEnd);
      const wouldExceed =
        chunkBlocks.length > 0
        && (chunkBlocks.length >= maxBlocks || nextEnd - nextStart > maxChars);
      if (wouldExceed) {
        flushChunk();
      }
      if (chunkStart === null) chunkStart = bStart;
      else chunkStart = Math.min(chunkStart, bStart);
      chunkEnd = Math.max(chunkEnd, bEnd);
      chunkBlocks.push(block);
    }
    flushChunk();
  }

  return out;
}

/**
 * 全书分页缓存与页码估算器。
 */
export class BookPaginationIndex {
  private sections: RichSectionNode[];
  private maps = new Map<string, SectionPageMap>();
  private layoutSignature = "";
  private estimatedCharsPerPage = 650;
  private prefixPages: number[] = [];
  private cachedTotalPages = 1;
  private countsDirty = true;

  constructor(sections: RichSectionNode[], initialCharsPerPage = 650) {
    this.sections = sections;
    this.estimatedCharsPerPage = Math.max(120, initialCharsPerPage);
  }

  setSections(sections: RichSectionNode[]) {
    this.sections = sections;
    this.maps.clear();
    this.countsDirty = true;
  }

  invalidateIfSignatureChanged(signature: string): boolean {
    if (this.layoutSignature === signature) return false;
    this.layoutSignature = signature;
    this.maps.clear();
    this.countsDirty = true;
    return true;
  }

  setMeasuredSection(sectionId: string, pages: PageSlice[], layoutSignature: string) {
    this.layoutSignature = layoutSignature;
    this.maps.set(sectionId, {
      sectionId,
      pages,
      measured: true,
      layoutSignature,
    });
    this.recomputeCharsPerPageEstimate();
    this.countsDirty = true;
  }

  getSectionMap(sectionId: string): SectionPageMap | undefined {
    return this.maps.get(sectionId);
  }

  getSectionPageCount(sectionIndex: number): number {
    const section = this.sections[sectionIndex];
    if (!section) return 1;
    const measured = this.maps.get(section.id);
    if (measured && measured.pages.length > 0) return measured.pages.length;
    const chars = Math.max(0, section.charRange[1] - section.charRange[0]);
    return estimateSectionPageCount(chars, this.estimatedCharsPerPage);
  }

  private ensurePrefixCounts() {
    if (!this.countsDirty) return;
    const len = this.sections.length;
    const prefix = new Array<number>(len + 1);
    prefix[0] = 0;
    for (let i = 0; i < len; i++) {
      prefix[i + 1] = prefix[i] + this.getSectionPageCount(i);
    }
    this.prefixPages = prefix;
    this.cachedTotalPages = Math.max(1, prefix[len] ?? 0);
    this.countsDirty = false;
  }

  getTotalPages(): number {
    this.ensurePrefixCounts();
    return this.cachedTotalPages;
  }

  toGlobalPageIndex(sectionIndex: number, pageIndexInSection: number): number {
    if (this.sections.length === 0) return 0;
    this.ensurePrefixCounts();
    const boundedSec = Math.max(0, Math.min(this.sections.length - 1, sectionIndex));
    const offset = this.prefixPages[boundedSec] ?? 0;
    const secCount = (this.prefixPages[boundedSec + 1] ?? offset + 1) - offset;
    return offset + Math.max(0, Math.min(secCount - 1, pageIndexInSection));
  }

  fromGlobalPageIndex(globalPageIndex: number): BookPageTarget {
    if (this.sections.length === 0) {
      return { sectionIndex: 0, pageIndexInSection: 0, estimatedCharOffset: 0 };
    }
    this.ensurePrefixCounts();
    const total = this.cachedTotalPages;
    const bounded = Math.max(0, Math.min(total - 1, Math.floor(globalPageIndex)));
    let lo = 0;
    let hi = this.sections.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.prefixPages[mid + 1] <= bounded) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    const secIdx = lo;
    const section = this.sections[secIdx];
    const count = Math.max(1, (this.prefixPages[secIdx + 1] ?? 1) - (this.prefixPages[secIdx] ?? 0));
    const pageInSec = Math.min(count - 1, Math.max(0, bounded - (this.prefixPages[secIdx] ?? 0)));
    const measured = this.maps.get(section.id);
    const estimatedCharOffset = measured?.pages[pageInSec]
      ? measured.pages[pageInSec].charRange[0]
      : section.charRange[0]
        + Math.floor(((section.charRange[1] - section.charRange[0]) * pageInSec) / count);
    return {
      sectionIndex: secIdx,
      pageIndexInSection: pageInSec,
      estimatedCharOffset,
    };
  }

  findSectionIndexByCharOffset(charOffset: number): number {
    if (this.sections.length <= 1) return 0;
    for (let i = 0; i < this.sections.length; i++) {
      const [start, end] = this.sections[i].charRange;
      if (charOffset >= start && charOffset < end) return i;
      if (charOffset < start) return Math.max(0, i - 1);
    }
    return this.sections.length - 1;
  }

  /**
   * 计算字符偏移在指定分节内的页索引：已测量分节使用精确二分寻页，未测量分节按字符比例估算。
   */
  findPageIndexInSectionByCharOffset(sectionIndex: number, charOffset: number): number {
    const section = this.sections[sectionIndex];
    if (!section) return 0;
    const measured = this.maps.get(section.id);
    if (measured && measured.pages.length > 0) {
      return findPageIndexByCharOffset(measured.pages, charOffset);
    }
    const count = this.getSectionPageCount(sectionIndex);
    if (count <= 1) return 0;
    const [sStart, sEnd] = section.charRange;
    const span = sEnd - sStart;
    if (span <= 0) return 0;
    const ratio = Math.max(0, Math.min(0.999999, (charOffset - sStart) / span));
    return Math.max(0, Math.min(count - 1, Math.floor(ratio * count)));
  }

  private recomputeCharsPerPageEstimate() {
    let measuredChars = 0;
    let measuredPages = 0;
    for (const section of this.sections) {
      const map = this.maps.get(section.id);
      if (!map || !map.measured || map.pages.length === 0) continue;
      const chars = Math.max(0, section.charRange[1] - section.charRange[0]);
      if (chars > 0) {
        measuredChars += chars;
        measuredPages += map.pages.length;
      }
    }
    if (measuredPages > 0 && measuredChars > 0) {
      this.estimatedCharsPerPage = Math.max(120, Math.round(measuredChars / measuredPages));
    }
  }
}

/**
 * 分页阅读器稳定字符锚点：由偏移决定页码，不在重排时用新页边界反写偏移。
 * 仅在初始化、显式翻页/跳转及页内焦点切换提交时更新，避免高频计算。
 */
export class PagedAnchorTracker {
  private anchorOffset: number;
  private anchorImageOrdinal: number | null = null;

  constructor(initialOffset = 0) {
    this.anchorOffset = Math.max(0, Math.floor(initialOffset));
  }

  get offset(): number {
    return this.anchorOffset;
  }

  /** 若当前锚定于纯图片页，返回同偏移下的图片页序号（0 起）；否则返回 null。 */
  get imageOrdinal(): number | null {
    return this.anchorImageOrdinal;
  }

  /** 当前锚点是否停留在纯图片页。 */
  get isImageOnly(): boolean {
    return this.anchorImageOrdinal !== null;
  }

  /** 章节切换、全局跳转或初始化时显式设置锚点。 */
  setExplicit(offset: number): number {
    if (Number.isFinite(offset)) {
      this.anchorOffset = Math.max(0, Math.floor(offset));
      this.anchorImageOrdinal = null;
    }
    return this.anchorOffset;
  }

  /** 翻页落定后将锚点同步至当前页（纯图片页保留同偏移下的图页序号）。 */
  syncToPage(pages: readonly PageSlice[], pageIndex: number): number {
    const page = pages[pageIndex];
    if (!page || !Number.isFinite(page.charRange[0])) {
      return this.anchorOffset;
    }
    if (page.imageOnly) {
      const imgAnchor = pageImageAnchor(page);
      this.anchorOffset = imgAnchor;
      let ordinal = 0;
      for (let i = 0; i < pageIndex; i++) {
        if (pages[i].imageOnly && pageImageAnchor(pages[i]) === imgAnchor) {
          ordinal += 1;
        }
      }
      this.anchorImageOrdinal = ordinal;
    } else {
      this.anchorOffset = Math.max(0, Math.floor(page.charRange[0]));
      this.anchorImageOrdinal = null;
    }
    return this.anchorOffset;
  }

  /** 查词、选区或句法焦点提交时，仅当焦点区间与当前页重叠才跟随更新锚点。 */
  followFocus(focusRange: readonly [number, number], pageRange: readonly [number, number]): boolean {
    const [fStart, fEnd] = focusRange;
    const [pStart, pEnd] = pageRange;
    if (
      !Number.isFinite(fStart)
      || !Number.isFinite(fEnd)
      || !Number.isFinite(pStart)
      || !Number.isFinite(pEnd)
    ) {
      return false;
    }
    const effEnd = Math.max(fStart + 1, fEnd);
    if (pEnd <= pStart) {
      if (fStart <= pStart && effEnd > pStart) {
        this.anchorOffset = Math.max(0, Math.floor(pStart));
        this.anchorImageOrdinal = null;
        return true;
      }
      return false;
    }
    if (effEnd <= pStart || fStart >= pEnd) {
      return false;
    }
    this.anchorOffset = Math.max(0, Math.floor(Math.max(pStart, Math.min(pEnd - 1, fStart))));
    this.anchorImageOrdinal = null;
    return true;
  }
}
