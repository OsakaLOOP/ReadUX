export type ReaderViewMode = "scroll" | "paged";
export type ReaderWritingModeSetting = "auto" | "horizontal-tb" | "vertical-rl";
export type ReaderColumnMode = "auto" | "single" | "double";
export type ReaderFontFamily = "gothic" | "mincho" | "maru" | "system";
export type ReaderTheme = "paper" | "sepia" | "dark" | "oled" | "eink";
export type ReaderRubyMode = "all" | "author" | "none";
export type PageTurnAnimation = "slide" | "fade" | "none";
export type ReaderTextAlign = "justify" | "start";

export interface ReaderAppearance {
  // 既有字段
  fontSize: number;          // 14 - 32 px，默认 19
  lineHeight: number;        // 1.5 - 2.8，默认 2.05
  paragraphGap: number;      // 8 - 40 px，默认 20
  contentWidth: number;      // 520 - 1040 px，默认 760

  // 分页与竖排新增字段
  viewMode: ReaderViewMode;              // 默认 "paged"
  writingMode: ReaderWritingModeSetting; // 默认 "auto"
  columnMode: ReaderColumnMode;          // 默认 "auto"
  fontFamily: ReaderFontFamily;          // 竖排默认 "mincho"，横排默认 "gothic"
  letterSpacing: number;                 // -0.02 - 0.12 em，默认 0
  pageMarginX: number;                   // 24 - 120 px，默认 56
  pageMarginY: number;                   // 24 - 88 px，默认 44
  paragraphIndent: boolean;              // 日文首行 1em 缩进，默认 true
  textAlign: ReaderTextAlign;            // 默认 "justify"
  theme: ReaderTheme;                    // 默认 "paper"
  rubyMode: ReaderRubyMode;              // 默认 "all"
  pageAnimation: PageTurnAnimation;      // 默认 "slide"
  tapZoneTurnPage: boolean;              // 点击左右边缘热区翻页，默认 true
  wheelTurnPage: boolean;                // 滚轮翻页，默认 true
  immersiveChrome: boolean;              // 沉浸模式，默认 false
}

export const DEFAULT_READER_APPEARANCE: ReaderAppearance = {
  fontSize: 19,
  lineHeight: 2.05,
  paragraphGap: 20,
  contentWidth: 760,
  viewMode: "paged",
  writingMode: "auto",
  columnMode: "auto",
  fontFamily: "gothic",
  letterSpacing: 0,
  pageMarginX: 56,
  pageMarginY: 44,
  paragraphIndent: true,
  textAlign: "justify",
  theme: "paper",
  rubyMode: "all",
  pageAnimation: "slide",
  tapZoneTurnPage: true,
  wheelTurnPage: true,
  immersiveChrome: false,
};

const VIEW_MODES = new Set<ReaderViewMode>(["scroll", "paged"]);
const WRITING_MODES = new Set<ReaderWritingModeSetting>(["auto", "horizontal-tb", "vertical-rl"]);
const COLUMN_MODES = new Set<ReaderColumnMode>(["auto", "single", "double"]);
const FONT_FAMILIES = new Set<ReaderFontFamily>(["gothic", "mincho", "maru", "system"]);
const THEMES = new Set<ReaderTheme>(["paper", "sepia", "dark", "oled", "eink"]);
const RUBY_MODES = new Set<ReaderRubyMode>(["all", "author", "none"]);
const PAGE_ANIMATIONS = new Set<PageTurnAnimation>(["slide", "fade", "none"]);
const TEXT_ALIGNS = new Set<ReaderTextAlign>(["justify", "start"]);

export function normalizeAppearance(value: Partial<ReaderAppearance>): ReaderAppearance {
  const theme = pickEnum(value.theme, THEMES, DEFAULT_READER_APPEARANCE.theme);
  const rawAnim = pickEnum(value.pageAnimation, PAGE_ANIMATIONS, DEFAULT_READER_APPEARANCE.pageAnimation);
  return {
    fontSize: clampNumber(value.fontSize, 14, 32, DEFAULT_READER_APPEARANCE.fontSize),
    lineHeight: clampNumber(value.lineHeight, 1.5, 2.8, DEFAULT_READER_APPEARANCE.lineHeight),
    paragraphGap: clampNumber(value.paragraphGap, 8, 40, DEFAULT_READER_APPEARANCE.paragraphGap),
    contentWidth: clampNumber(value.contentWidth, 520, 1040, DEFAULT_READER_APPEARANCE.contentWidth),
    viewMode: pickEnum(value.viewMode, VIEW_MODES, DEFAULT_READER_APPEARANCE.viewMode),
    writingMode: pickEnum(value.writingMode, WRITING_MODES, DEFAULT_READER_APPEARANCE.writingMode),
    columnMode: pickEnum(value.columnMode, COLUMN_MODES, DEFAULT_READER_APPEARANCE.columnMode),
    fontFamily: pickEnum(value.fontFamily, FONT_FAMILIES, DEFAULT_READER_APPEARANCE.fontFamily),
    letterSpacing: clampNumber(value.letterSpacing, -0.02, 0.12, DEFAULT_READER_APPEARANCE.letterSpacing),
    pageMarginX: clampNumber(value.pageMarginX, 24, 120, DEFAULT_READER_APPEARANCE.pageMarginX),
    pageMarginY: clampNumber(value.pageMarginY, 24, 88, DEFAULT_READER_APPEARANCE.pageMarginY),
    paragraphIndent: typeof value.paragraphIndent === "boolean"
      ? value.paragraphIndent
      : DEFAULT_READER_APPEARANCE.paragraphIndent,
    textAlign: pickEnum(value.textAlign, TEXT_ALIGNS, DEFAULT_READER_APPEARANCE.textAlign),
    theme,
    rubyMode: pickEnum(value.rubyMode, RUBY_MODES, DEFAULT_READER_APPEARANCE.rubyMode),
    pageAnimation: theme === "eink" ? "none" : rawAnim,
    tapZoneTurnPage: typeof value.tapZoneTurnPage === "boolean"
      ? value.tapZoneTurnPage
      : DEFAULT_READER_APPEARANCE.tapZoneTurnPage,
    wheelTurnPage: typeof value.wheelTurnPage === "boolean"
      ? value.wheelTurnPage
      : DEFAULT_READER_APPEARANCE.wheelTurnPage,
    immersiveChrome: typeof value.immersiveChrome === "boolean"
      ? value.immersiveChrome
      : DEFAULT_READER_APPEARANCE.immersiveChrome,
  };
}

export function readingEstimate(current: number, total: number, now = new Date()) {
  const boundedTotal = Math.max(0, total);
  const boundedCurrent = Math.min(Math.max(0, current), boundedTotal);
  const remainingCharacters = boundedTotal - boundedCurrent;
  const remainingMinutes = Math.ceil(remainingCharacters / 400);
  const completion = new Date(now.getTime() + remainingMinutes * 60_000);
  return {
    percent: boundedTotal === 0 ? 0 : boundedCurrent / boundedTotal,
    remainingCharacters,
    remainingMinutes,
    completionLabel: completion.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }),
  };
}

export function formatReadingDuration(minutes: number): string {
  if (minutes < 1) return "不足 1 分钟";
  if (minutes < 60) return `约 ${minutes} 分钟`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `约 ${hours} 小时` : `约 ${hours} 小时 ${rest} 分钟`;
}

function clampNumber(value: number | undefined, min: number, max: number, fallback: number): number {
  if (!Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value as number));
}

function pickEnum<T extends string>(value: T | undefined, allowed: Set<T>, fallback: T): T {
  return value && allowed.has(value) ? value : fallback;
}
