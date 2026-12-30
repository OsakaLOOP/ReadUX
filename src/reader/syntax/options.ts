/** 阅读器 L7 句法辅助显示选项。 */
export type SyntaxHighlightMode = "off" | "focus";

export interface SyntaxDisplayOptions {
  /** 语法高亮：无（off）或仅焦点（focus，包含主辞/附属成分着色、焦点弧线与范围高亮）。 */
  highlight: SyntaxHighlightMode;
  /** 重点表达下划线：在不撑开行距的情况下显示构式、呼应框架、助词叠加栈与连续活用的细下划线。 */
  showGrammarHints: boolean;
  /** 结构显示：是否展示正文下方的文节结构托盘。 */
  showBunsetsu: boolean;
  /** 结构显示：是否展示正文下方的从句/词组范围结构托盘。 */
  showClauses: boolean;
}

export interface LineStrutSpec {
  heightPx: number;
  verticalAlignPx: number;
}

export interface ParagraphSyntaxMetrics {
  topPadding: number;
  bottomPadding: number;
  minLineHeightPx: number;
  /** 仅针对当前激活句涉及的视觉行注入零宽撑杆（key 为锚定 partKey），其余行保持原排版。 */
  lineStruts?: Record<string, LineStrutSpec>;
}

/** 词典 Header 右上第三栏展示的 L7 全中文语法身份（普通文字格式）。 */
export interface SyntaxHeaderIdentity {
  /** 主身份行，例如「专有名词」「动词」「形式名词」。 */
  primary: string;
  /** 补充行，例如「人名」「复合名词」「句根」「多义候选」。 */
  secondary: string[];
}

export const SYNTAX_OPTIONS_STORAGE_KEY = "readux.reader.syntaxOptions";

export const DEFAULT_READER_SYNTAX_OPTIONS: SyntaxDisplayOptions = {
  highlight: "off",
  showGrammarHints: false,
  showBunsetsu: false,
  showClauses: false,
};

export const DEFAULT_INSPECTOR_SYNTAX_OPTIONS: SyntaxDisplayOptions = {
  highlight: "focus",
  showGrammarHints: false,
  showBunsetsu: false,
  showClauses: false,
};

export function normalizeSyntaxDisplayOptions(
  input: Partial<SyntaxDisplayOptions> | null | undefined,
  fallback: SyntaxDisplayOptions = DEFAULT_READER_SYNTAX_OPTIONS,
): SyntaxDisplayOptions {
  return {
    highlight: input?.highlight === "focus" ? "focus" : input?.highlight === "off" ? "off" : fallback.highlight,
    showGrammarHints: typeof input?.showGrammarHints === "boolean" ? input.showGrammarHints : fallback.showGrammarHints,
    showBunsetsu: typeof input?.showBunsetsu === "boolean" ? input.showBunsetsu : fallback.showBunsetsu,
    showClauses: typeof input?.showClauses === "boolean" ? input.showClauses : fallback.showClauses,
  };
}

export function loadSyntaxDisplayOptions(
  fallback: SyntaxDisplayOptions = DEFAULT_READER_SYNTAX_OPTIONS,
): SyntaxDisplayOptions {
  if (typeof localStorage === "undefined") return { ...fallback };
  try {
    const raw = localStorage.getItem(SYNTAX_OPTIONS_STORAGE_KEY);
    if (!raw) return { ...fallback };
    return normalizeSyntaxDisplayOptions(JSON.parse(raw) as Partial<SyntaxDisplayOptions>, fallback);
  } catch {
    return { ...fallback };
  }
}

export function saveSyntaxDisplayOptions(options: SyntaxDisplayOptions): void {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(SYNTAX_OPTIONS_STORAGE_KEY, JSON.stringify(options));
  } catch {
    // 忽略受限环境存储异常
  }
}

/** 是否启用了需要句法聚焦与行距预留的叠加功能（不含无行距的重点表达下划线）。 */
export function hasActiveSyntaxDecoration(options: SyntaxDisplayOptions): boolean {
  return options.highlight === "focus" || options.showBunsetsu || options.showClauses;
}

/** 是否启用了任一语法显示开关（用于顶栏「语法显示」按钮激活态指示）。 */
export function hasAnySyntaxDisplayOption(options: SyntaxDisplayOptions): boolean {
  return hasActiveSyntaxDecoration(options) || options.showGrammarHints;
}
