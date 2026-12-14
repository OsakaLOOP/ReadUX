export const RICH_AST_SCHEMA = "readux.rich-ast.v1" as const;

export type PageProgression = "rtl" | "ltr" | "default";
export type BookWritingMode = "vertical-rl" | "horizontal-tb";
export type RenditionLayout = "reflowable" | "pre-paginated";

export interface RichBookAst {
  schema: typeof RICH_AST_SCHEMA;
  bookId?: string;
  /** 出版元数据：用于确定默认排版方向与翻页方向 */
  publication: {
    title: string;
    author: string;
    language: string;
    pageProgression: PageProgression;
    defaultWritingMode: BookWritingMode;
    renditionLayout: RenditionLayout;
  };
  /** 准备后总字符数，与 ReaderDocument.analysisText 准备长度相等 */
  totalPreparedChars: number;
  /** 层级目录树（优先 EPUB3 nav，其次 NCX，回退标题结构） */
  toc: RichTocNode[];
  /** 按 spine 划分的章节/分节，作为分页器按章挂载的基本单元 */
  sections: RichSectionNode[];
}

export interface RichTocNode {
  id: string;
  title: string;
  level: number;
  sectionId: string;
  targetBlockId?: string;
  charOffset: number;
  children: RichTocNode[];
}

export type RichSectionRole =
  | "cover"
  | "titlepage"
  | "toc"
  | "illustration"
  | "content"
  | "backmatter";

export interface RichSectionNode {
  id: string;
  spinePath?: string;
  role: RichSectionRole;
  /** 该分节的准备后字符范围（纯图片页为 [offset, offset]） */
  charRange: [number, number];
  /** 分节级排版覆盖（例如全图页或横排版权页） */
  writingModeOverride?: BookWritingMode;
  blocks: RichBlockNode[];
}

export type BlockAlign = "start" | "center" | "end" | "justify";

export interface BlockStyleHint {
  align?: BlockAlign;
  indent?: "auto" | "none" | "hanging";
  /** 语义样式分类，不透传原书私有 CSS class */
  variant?: "normal" | "epigraph" | "letter" | "verse" | "note" | "caption";
  pageBreakBefore?: boolean;
  pageBreakAfter?: boolean;
}

export interface RichImageRef {
  id: string;
  src: string;
  alt: string;
  width?: number;
  height?: number;
}

export interface RichCaption {
  charRange: [number, number];
  inlines: RichInlineNode[];
}

export type RichBlockNode =
  | {
      kind: "heading";
      id: string;
      level: 1 | 2 | 3 | 4 | 5 | 6;
      charRange: [number, number];
      inlines: RichInlineNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "paragraph";
      id: string;
      charRange: [number, number];
      inlines: RichInlineNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "blockquote" | "aside";
      id: string;
      charRange: [number, number];
      children: RichBlockNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "list";
      id: string;
      ordered: boolean;
      start?: number;
      charRange: [number, number];
      items: { id: string; charRange: [number, number]; blocks: RichBlockNode[] }[];
    }
  | {
      kind: "figure";
      id: string;
      charOffset: number;
      layout: "single" | "pair" | "symbols" | "full-page";
      images: RichImageRef[];
      caption?: RichCaption;
    }
  | {
      kind: "thematicBreak" | "pageBreak";
      id: string;
      charOffset: number;
      symbol?: string;
    }
  | {
      kind: "preformatted";
      id: string;
      charRange: [number, number];
      text: string;
    }
  | {
      kind: "table";
      id: string;
      charRange: [number, number];
      rows: {
        isHeader?: boolean;
        cells: { charRange: [number, number]; inlines: RichInlineNode[] }[];
      }[];
    };

export type InlineMark = "em" | "strong" | "bouten" | "tcy" | "sup" | "sub" | "underline";

export interface RichRubyRun {
  base: string;
  reading: string;
  charRange: [number, number];
}

export type RichInlineNode =
  | {
      kind: "text";
      text: string;
      charRange: [number, number];
    }
  | {
      kind: "ruby";
      /** 支持复合 ruby（如 <ruby>漢<rt>かん</rt>字<rt>じ</rt></ruby>） */
      runs: RichRubyRun[];
      charRange: [number, number];
    }
  | {
      kind: "mark";
      marks: InlineMark[];
      children: RichInlineNode[];
      charRange: [number, number];
    }
  | {
      kind: "link";
      /** 书内跳转目标（解析后的 sectionId 与 anchorId），外部链接降级为普通文本 */
      targetSectionId?: string;
      targetAnchorId?: string;
      isFootnoteRef?: boolean;
      children: RichInlineNode[];
      charRange: [number, number];
    }
  | {
      kind: "lineBreak";
      charOffset: number;
    }
  | {
      kind: "inlineImage";
      src: string;
      alt: string;
      width?: number;
      height?: number;
      charOffset: number;
    };
