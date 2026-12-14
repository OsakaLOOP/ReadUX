import type { RichSectionNode, RichTocNode } from "../ast/types.ts";
import type { ReaderChapter } from "../document.ts";
import type { BookPaginationIndex } from "./paginator.ts";
import { findPageIndexByCharOffset } from "./paginator.ts";

export interface ChapterNavPoint {
  id: string;
  title: string;
  level: number;
  charOffset: number;
  sectionIndex: number;
  globalPageIndex: number;
}

export interface ScrubberTick {
  id: string;
  title: string;
  charOffset: number;
  globalPageIndex: number;
  percent: number;
}

export type JumpTargetResult =
  | { kind: "page"; globalPageIndex: number; pageNumber: number }
  | { kind: "percent"; percent: number; charOffset: number }
  | { kind: "invalid"; reason: string };

/**
 * 根据目录树、章节列表或分节列表构建按 `charOffset` 升序排列的章节导航点序列。
 */
export function buildChapterNavPoints(
  toc: RichTocNode[] | undefined,
  chapters: ReaderChapter[],
  sections: RichSectionNode[],
  paginationIndex: BookPaginationIndex,
): ChapterNavPoint[] {
  const raw: Array<{ id: string; title: string; level: number; charOffset: number }> = [];

  if (toc && toc.length > 0) {
    const walk = (nodes: RichTocNode[], depth: number) => {
      for (const node of nodes) {
        const title = node.title.trim();
        if (title) {
          raw.push({
            id: node.id,
            title,
            level: Math.max(1, node.level || depth + 1),
            charOffset: Math.max(0, node.charOffset),
          });
        }
        if (node.children.length > 0) {
          walk(node.children, depth + 1);
        }
      }
    };
    walk(toc, 0);
  } else if (chapters.length > 0) {
    for (const ch of chapters) {
      raw.push({
        id: ch.id,
        title: ch.title.trim() || "正文",
        level: Math.max(1, ch.level || 1),
        charOffset: Math.max(0, ch.charOffset),
      });
    }
  } else {
    sections.forEach((sec, idx) => {
      raw.push({
        id: sec.id,
        title: `第 ${idx + 1} 节`,
        level: 1,
        charOffset: Math.max(0, sec.charRange[0]),
      });
    });
  }

  raw.sort((a, b) => a.charOffset - b.charOffset || a.level - b.level);

  // 对同一字符偏移去重，保留层级更浅的条目
  const deduped: typeof raw = [];
  for (const item of raw) {
    const prev = deduped[deduped.length - 1];
    if (prev && prev.charOffset === item.charOffset) {
      continue;
    }
    deduped.push(item);
  }

  return deduped.map((item) => {
    const sectionIndex = paginationIndex.findSectionIndexByCharOffset(item.charOffset);
    const sec = sections[sectionIndex];
    const measured = sec ? paginationIndex.getSectionMap(sec.id) : undefined;
    const pageInSec = measured
      ? findPageIndexByCharOffset(measured.pages, item.charOffset)
      : sec && sec.charRange[1] > sec.charRange[0]
        ? Math.floor(
          ((item.charOffset - sec.charRange[0]) / (sec.charRange[1] - sec.charRange[0]))
            * paginationIndex.getSectionPageCount(sectionIndex),
        )
        : 0;
    return {
      ...item,
      sectionIndex,
      globalPageIndex: paginationIndex.toGlobalPageIndex(sectionIndex, pageInSec),
    };
  });
}

/**
 * 解析当前偏移量对应的上一章或下一章导航目标。
 */
export function resolveAdjacentChapter(
  points: ChapterNavPoint[],
  currentOffset: number,
  direction: -1 | 1,
): ChapterNavPoint | null {
  if (points.length === 0) return null;
  let currentIdx = -1;
  for (let i = 0; i < points.length; i++) {
    if (points[i].charOffset <= currentOffset) {
      currentIdx = i;
    } else {
      break;
    }
  }

  if (direction > 0) {
    const nextIdx = currentIdx + 1;
    return nextIdx >= 0 && nextIdx < points.length ? points[nextIdx] : null;
  }

  // 上一章：始终跳至上一章节节点；若位于第一章内且偏离章首则不跨出，若已无更前章返回 null
  if (currentIdx > 0) {
    return points[currentIdx - 1];
  }
  return null;
}

/**
 * 解析任意字符偏移量所属章节标题。
 */
export function resolveChapterTitleForOffset(
  points: ChapterNavPoint[],
  charOffset: number,
  fallback = "正文",
): string {
  let best = "";
  for (const point of points) {
    if (point.charOffset <= charOffset) {
      best = point.title;
    } else {
      break;
    }
  }
  return best || fallback;
}

/**
 * 为寻页滑块生成稀疏化的章节分界刻度点，避免密集章节在轨道上视觉重叠。
 */
export function buildScrubberTicks(
  points: ChapterNavPoint[],
  totalPages: number,
  minGapPercent = 1.8,
): ScrubberTick[] {
  if (points.length === 0 || totalPages <= 1) return [];
  const minLevel = Math.min(...points.map((p) => p.level));
  const topLevel = points.filter((p) => p.level === minLevel);
  const source = topLevel.length >= 2 ? topLevel : points;
  const denom = Math.max(1, totalPages - 1);

  const ticks: ScrubberTick[] = [];
  let lastPercent = -Infinity;
  for (const point of source) {
    const percent = Math.max(0, Math.min(100, (point.globalPageIndex / denom) * 100));
    if (percent < 1 || percent > 99) continue;
    if (percent - lastPercent < minGapPercent) continue;
    ticks.push({
      id: point.id,
      title: point.title,
      charOffset: point.charOffset,
      globalPageIndex: point.globalPageIndex,
      percent,
    });
    lastPercent = percent;
  }
  return ticks;
}

/**
 * 解析页码或百分比直达输入。
 * 在页码模式下若输入以 `%` 结尾，自动识别为百分比跳转。
 */
export function parseJumpInput(
  raw: string,
  mode: "page" | "percent",
  totalPages: number,
  totalChars: number,
): JumpTargetResult {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { kind: "invalid", reason: mode === "page" ? `请输入 1–${Math.max(1, totalPages)} 的页码` : "请输入 0–100 的百分比" };
  }

  const effectiveMode: "page" | "percent" = trimmed.endsWith("%") ? "percent" : mode;
  const numericText = trimmed.endsWith("%") ? trimmed.slice(0, -1).trim() : trimmed;
  const value = Number(numericText);
  if (!Number.isFinite(value)) {
    return { kind: "invalid", reason: "请输入有效数字" };
  }

  if (effectiveMode === "percent") {
    if (value < 0 || value > 100) {
      return { kind: "invalid", reason: "百分比需在 0–100 之间" };
    }
    const ratio = value / 100;
    const charOffset = Math.min(
      Math.max(0, totalChars - 1),
      Math.max(0, Math.round(totalChars * ratio)),
    );
    return { kind: "percent", percent: value, charOffset };
  }

  const safeTotal = Math.max(1, totalPages);
  const pageNumber = Math.round(value);
  if (pageNumber < 1 || pageNumber > safeTotal) {
    return { kind: "invalid", reason: `页码需在 1–${safeTotal} 之间` };
  }
  return {
    kind: "page",
    globalPageIndex: pageNumber - 1,
    pageNumber,
  };
}
