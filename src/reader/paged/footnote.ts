import type { RichBlockNode, RichInlineNode, RichSectionNode } from "../ast/types.ts";

export interface ResolvedFootnoteTarget {
  section: RichSectionNode;
  sectionIndex: number;
  blocks: RichBlockNode[];
  targetCharOffset: number;
  pageNumber?: number;
}

interface AnchorMatch {
  block: RichBlockNode;
  siblings: RichBlockNode[];
  indexInSiblings: number;
}

function findAnchorRecursive(blocks: RichBlockNode[], anchorId: string): AnchorMatch | null {
  for (let i = 0; i < blocks.length; i++) {
    const block = blocks[i];
    if ("anchorIds" in block && block.anchorIds?.includes(anchorId)) {
      return { block, siblings: blocks, indexInSiblings: i };
    }
    if (block.kind === "blockquote" || block.kind === "aside") {
      const nested = findAnchorRecursive(block.children, anchorId);
      if (nested) return nested;
    } else if (block.kind === "list") {
      for (const item of block.items) {
        const nested = findAnchorRecursive(item.blocks, anchorId);
        if (nested) return nested;
      }
    }
  }
  return null;
}

function blockStartOffset(block: RichBlockNode): number {
  return "charRange" in block ? block.charRange[0] : block.charOffset;
}

/**
 * 递归解析脚注锚点，支持 `<aside>` / `<blockquote>` 容器及多段连续尾注。
 */
export function resolveFootnoteTarget(
  sections: RichSectionNode[],
  currentSectionIndex: number,
  targetSectionId?: string,
  targetAnchorId?: string,
  pageNumberForOffset?: (offset: number) => number | undefined,
): ResolvedFootnoteTarget | null {
  let sectionIndex = currentSectionIndex;
  if (targetSectionId) {
    const foundIdx = sections.findIndex(
      (s) => s.id === targetSectionId || s.id.startsWith(`${targetSectionId}#part-`),
    );
    if (foundIdx >= 0) sectionIndex = foundIdx;
  }
  const section = sections[sectionIndex];
  if (!section) return null;

  let match: AnchorMatch | null = null;
  if (targetAnchorId) {
    match = findAnchorRecursive(section.blocks, targetAnchorId);
    // 若指定分节内未命中，全局扫描其余分节兜底
    if (!match) {
      for (let i = 0; i < sections.length; i++) {
        if (i === sectionIndex) continue;
        const hit = findAnchorRecursive(sections[i].blocks, targetAnchorId);
        if (hit) {
          sectionIndex = i;
          match = hit;
          break;
        }
      }
    }
  }

  const resolvedSection = sections[sectionIndex];
  if (!resolvedSection) return null;

  if (!match) {
    const firstBlock = resolvedSection.blocks[0];
    const offset = firstBlock ? blockStartOffset(firstBlock) : resolvedSection.charRange[0];
    return {
      section: resolvedSection,
      sectionIndex,
      blocks: firstBlock ? [firstBlock] : [],
      targetCharOffset: offset,
      pageNumber: pageNumberForOffset?.(offset),
    };
  }

  const { block, siblings, indexInSiblings } = match;
  let collected: RichBlockNode[];
  if ((block.kind === "aside" || block.kind === "blockquote") && block.children.length > 0) {
    collected = block.children;
  } else {
    collected = [block];
    // 收集紧随其后、同属尾注样式且未开启新锚点的连续段落
    for (let i = indexInSiblings + 1; i < siblings.length && collected.length < 8; i++) {
      const next = siblings[i];
      if ("anchorIds" in next && next.anchorIds && next.anchorIds.length > 0) break;
      const variant = "style" in next ? next.style?.variant : undefined;
      if (variant === "note") {
        collected.push(next);
      } else {
        break;
      }
    }
  }

  const targetCharOffset = blockStartOffset(block);
  return {
    section: resolvedSection,
    sectionIndex,
    blocks: collected,
    targetCharOffset,
    pageNumber: pageNumberForOffset?.(targetCharOffset),
  };
}

function extractInlinesPlainText(inlines: RichInlineNode[]): string {
  return inlines
    .map((node) => {
      if (node.kind === "text") return node.text;
      if (node.kind === "ruby") return node.runs.map((r) => r.base).join("");
      if (node.kind === "mark" || node.kind === "link") return extractInlinesPlainText(node.children);
      if (node.kind === "lineBreak") return "\n";
      return "";
    })
    .join("");
}

/**
 * 递归提取块列表纯文本（用于复制脚注或回退展示）。
 */
export function extractBlocksPlainText(blocks: RichBlockNode[]): string {
  const parts: string[] = [];
  for (const block of blocks) {
    if (block.kind === "heading" || block.kind === "paragraph") {
      parts.push(extractInlinesPlainText(block.inlines));
    } else if (block.kind === "blockquote" || block.kind === "aside") {
      parts.push(extractBlocksPlainText(block.children));
    } else if (block.kind === "list") {
      for (const item of block.items) {
        parts.push(extractBlocksPlainText(item.blocks));
      }
    } else if (block.kind === "preformatted") {
      parts.push(block.text);
    }
  }
  return parts.filter(Boolean).join("\n\n").trim();
}
