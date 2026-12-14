import type { ReaderBlock, ReaderDocument } from "../document.ts";
import {
  RICH_AST_SCHEMA,
  type RichBlockNode,
  type RichBookAst,
  type RichInlineNode,
  type RichRubyRun,
  type RichSectionNode,
  type RichTocNode,
} from "./types.ts";

function isKanji(character: string): boolean {
  const codePoint = character.codePointAt(0) ?? 0;
  return (codePoint >= 0x3400 && codePoint <= 0x4dbf)
    || (codePoint >= 0x4e00 && codePoint <= 0x9fff)
    || (codePoint >= 0xf900 && codePoint <= 0xfaff)
    || (codePoint >= 0x20000 && codePoint <= 0x2fa1f)
    || character === "々"
    || character === "〇";
}

function isKana(character: string): boolean {
  const codePoint = character.codePointAt(0) ?? 0;
  return (codePoint >= 0x3041 && codePoint <= 0x3096)
    || (codePoint >= 0x309d && codePoint <= 0x309f)
    || (codePoint >= 0x30a1 && codePoint <= 0x30fa)
    || (codePoint >= 0x30fd && codePoint <= 0x30ff)
    || character === "ー";
}

/**
 * 将含 `base《reading》` 注音语法的文本解析为带精确准备后坐标的 `RichInlineNode[]`。
 * 与 `readux-nlp/src/prepare.rs::prepare_text` 与 `document.ts::preparedCharacterLength` 保持逐字符一致。
 */
export function parseInlineNodes(source: string, startOffset: number): {
  inlines: RichInlineNode[];
  endOffset: number;
} {
  const chars = Array.from(source);
  const nodes: RichInlineNode[] = [];
  let plainChars: string[] = [];
  let cursor = startOffset;
  let index = 0;

  const flushPlain = () => {
    if (plainChars.length === 0) return;
    const text = plainChars.join("");
    const len = plainChars.length;
    nodes.push({
      kind: "text",
      text,
      charRange: [cursor, cursor + len],
    });
    cursor += len;
    plainChars = [];
  };

  while (index < chars.length) {
    if (chars[index] !== "《") {
      plainChars.push(chars[index]);
      index += 1;
      continue;
    }

    const annotationEnd = chars.indexOf("》", index + 1);
    if (annotationEnd < 0) {
      plainChars.push(chars[index]);
      index += 1;
      continue;
    }

    const readingChars = chars.slice(index + 1, annotationEnd);
    const validReading = readingChars.length > 0 && readingChars.every(isKana);
    const includeKana = plainChars.length > 0 && isKana(plainChars[plainChars.length - 1]);
    let baseStart = plainChars.length;
    while (
      baseStart > 0
      && (isKanji(plainChars[baseStart - 1]) || (includeKana && isKana(plainChars[baseStart - 1])))
    ) {
      baseStart -= 1;
    }
    const baseSlice = plainChars.slice(baseStart);
    const hasKanji = baseSlice.some(isKanji);

    if (validReading && baseStart < plainChars.length && hasKanji) {
      const prefix = plainChars.slice(0, baseStart);
      plainChars = prefix;
      flushPlain();

      const base = baseSlice.join("");
      const reading = readingChars.join("");
      const runRange: [number, number] = [cursor, cursor + baseSlice.length];
      cursor += baseSlice.length;

      const run: RichRubyRun = { base, reading, charRange: runRange };
      const last = nodes[nodes.length - 1];
      if (last && last.kind === "ruby" && last.charRange[1] === runRange[0]) {
        last.runs.push(run);
        last.charRange = [last.charRange[0], runRange[1]];
      } else {
        nodes.push({
          kind: "ruby",
          runs: [run],
          charRange: runRange,
        });
      }
      index = annotationEnd + 1;
      continue;
    }

    plainChars.push(...chars.slice(index, annotationEnd + 1));
    index = annotationEnd + 1;
  }

  flushPlain();
  return { inlines: nodes, endOffset: cursor };
}

function clampHeadingLevel(level?: number): 1 | 2 | 3 | 4 | 5 | 6 {
  const n = Math.max(1, Math.min(6, Math.round(level ?? 2)));
  return n as 1 | 2 | 3 | 4 | 5 | 6;
}

function extractInlinePlainText(inlines: RichInlineNode[]): string {
  let out = "";
  for (const node of inlines) {
    if (node.kind === "text") out += node.text;
    else if (node.kind === "ruby") out += node.runs.map((r) => r.base).join("");
    else if (node.kind === "mark" || node.kind === "link") out += extractInlinePlainText(node.children);
  }
  return out.trim();
}

/**
 * 将已编译的 `ReaderDocument` 转换为结构等价、坐标完全同源的 `RichBookAst`。
 * 按顶级标题边界划分 `RichSectionNode`，同时构建层级 `toc` 树。
 */
export function richAstFromReaderDocument(
  document: ReaderDocument,
  options?: { bookId?: string },
): RichBookAst {
  const sections: RichSectionNode[] = [];
  const tocRoots: RichTocNode[] = [];
  const tocStack: RichTocNode[] = [];

  let currentBlocks: RichBlockNode[] = [];
  let sectionIndex = 0;
  let imageCounter = 0;
  let tocCounter = 0;
  let maxEnd = 0;

  const flushSection = () => {
    if (currentBlocks.length === 0) return;
    sectionIndex += 1;
    let start: number | null = null;
    let end = maxEnd;
    for (const block of currentBlocks) {
      if ("charRange" in block && block.charRange[1] > block.charRange[0]) {
        if (start === null) start = block.charRange[0];
        end = block.charRange[1];
      }
    }
    const onlyImages = currentBlocks.every((b) => b.kind === "figure");
    const firstOffset = currentBlocks[0].kind === "figure"
      ? currentBlocks[0].charOffset
      : "charRange" in currentBlocks[0]
        ? currentBlocks[0].charRange[0]
        : 0;
    sections.push({
      id: `section-${sectionIndex}`,
      role: onlyImages ? "illustration" : "content",
      charRange: start === null ? [firstOffset, firstOffset] : [start, end],
      blocks: currentBlocks,
    });
    currentBlocks = [];
  };

  for (const block of document.blocks) {
    if (block.kind === "heading" && (block.level ?? 2) <= 2 && currentBlocks.length > 0) {
      flushSection();
    }
    const richBlock = convertBlock(block, () => ++imageCounter);
    if ("charRange" in richBlock) {
      maxEnd = Math.max(maxEnd, richBlock.charRange[1]);
    }
    currentBlocks.push(richBlock);

    if (richBlock.kind === "heading") {
      const targetSectionId = `section-${sectionIndex + 1}`;
      const title = extractInlinePlainText(richBlock.inlines);
      if (title) {
        tocCounter += 1;
        const tocNode: RichTocNode = {
          id: `toc-${tocCounter}`,
          title,
          level: richBlock.level,
          sectionId: targetSectionId,
          targetBlockId: richBlock.id,
          charOffset: richBlock.charRange[0],
          children: [],
        };
        while (tocStack.length > 0 && tocStack[tocStack.length - 1].level >= tocNode.level) {
          tocStack.pop();
        }
        if (tocStack.length === 0) {
          tocRoots.push(tocNode);
        } else {
          tocStack[tocStack.length - 1].children.push(tocNode);
        }
        tocStack.push(tocNode);
      }
    }
  }
  flushSection();

  if (sections.length === 0) {
    sections.push({
      id: "section-1",
      role: "content",
      charRange: [0, 0],
      blocks: [],
    });
  }

  return {
    schema: RICH_AST_SCHEMA,
    bookId: options?.bookId,
    publication: {
      title: document.metadata.title ?? "",
      author: document.metadata.author ?? "",
      language: document.metadata.language ?? "ja",
      pageProgression: "default",
      defaultWritingMode: "horizontal-tb",
      renditionLayout: "reflowable",
    },
    totalPreparedChars: maxEnd,
    toc: tocRoots,
    sections,
  };
}

function convertBlock(block: ReaderBlock, nextImageId: () => number): RichBlockNode {
  if (block.kind === "image") {
    return {
      kind: "figure",
      id: block.id,
      charOffset: block.charOffset,
      layout: "single",
      images: [
        {
          id: `img-${nextImageId()}`,
          src: block.src,
          alt: block.alt,
        },
      ],
    };
  }
  const { inlines } = parseInlineNodes(block.text, block.charRange[0]);
  if (block.kind === "heading") {
    return {
      kind: "heading",
      id: block.id,
      level: clampHeadingLevel(block.level),
      charRange: block.charRange,
      inlines,
    };
  }
  return {
    kind: "paragraph",
    id: block.id,
    charRange: block.charRange,
    inlines,
  };
}

/**
 * 校验外部传入的 `RichBookAst` 是否与当前 `ReaderDocument` 坐标一致；
 * 若合法则直接返回，否则回退至 `richAstFromReaderDocument`。
 */
export function resolveRichBookAst(
  document: ReaderDocument,
  candidate?: RichBookAst | null,
  bookId?: string,
): RichBookAst {
  if (
    candidate
    && candidate.schema === RICH_AST_SCHEMA
    && Array.isArray(candidate.sections)
    && candidate.sections.length > 0
  ) {
    const lastTextBlock = [...document.blocks]
      .reverse()
      .find((b): b is Exclude<ReaderBlock, { kind: "image" }> => b.kind !== "image");
    const expectedTotal = lastTextBlock ? lastTextBlock.charRange[1] : 0;
    if (candidate.totalPreparedChars === expectedTotal) {
      return bookId && !candidate.bookId ? { ...candidate, bookId } : candidate;
    }
  }
  return richAstFromReaderDocument(document, { bookId });
}
