export type ReaderViewMode = "scroll" | "paged";
export type ReaderWritingModeSetting = "auto" | "horizontal-tb" | "vertical-rl";
export type ReaderColumnMode = "auto" | "single" | "double";
export type ReaderFontFamily = "gothic" | "mincho" | "maru" | "system";
export type ReaderTheme = "paper" | "sepia" | "dark" | "oled" | "eink";
export type ReaderRubyMode = "all" | "author" | "none";
export type PageTurnAnimation = "slide" | "fade" | "none";
export type ReaderTextAlign = "justify" | "start";
export type ReaderStatusBarMode = "full" | "minimal" | "off";
export type ReaderHighlightTone = "yellow" | "green" | "blue" | "pink";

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
  pageMarginX: number;                   // 24 - 120 px，默认 36
  pageMarginY: number;                   // 24 - 88 px，默认 28
  paragraphIndent: boolean;              // 日文首行 1em 缩进，默认 true
  textAlign: ReaderTextAlign;            // 默认 "justify"
  theme: ReaderTheme;                    // 默认 "paper"
  rubyMode: ReaderRubyMode;              // 默认 "author"
  pageAnimation: PageTurnAnimation;      // 默认 "slide"
  tapZoneTurnPage: boolean;              // 触摸屏点击左右边缘翻页，默认 true
  wheelTurnPage: boolean;                // 滚轮翻页，默认 true
  immersiveChrome: boolean;              // 沉浸模式，默认 false
  statusBarMode: ReaderStatusBarMode;    // 页内常态页脚显示档位，默认 "full"
  showRunningHeader: boolean;            // 页内常态页眉显示开关，默认 true
  showClockInStatusBar: boolean;         // 常态页脚右侧显示系统时间，默认 true
  lastHighlightColor: ReaderHighlightTone; // 最近使用高亮颜色，默认 "yellow"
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
  pageMarginX: 36,
  pageMarginY: 28,
  paragraphIndent: true,
  textAlign: "justify",
  theme: "paper",
  rubyMode: "author",
  pageAnimation: "slide",
  tapZoneTurnPage: true,
  wheelTurnPage: true,
  immersiveChrome: false,
  statusBarMode: "full",
  showRunningHeader: true,
  showClockInStatusBar: true,
  lastHighlightColor: "yellow",
};

const VIEW_MODES = new Set<ReaderViewMode>(["scroll", "paged"]);
const WRITING_MODES = new Set<ReaderWritingModeSetting>(["auto", "horizontal-tb", "vertical-rl"]);
const COLUMN_MODES = new Set<ReaderColumnMode>(["auto", "single", "double"]);
const FONT_FAMILIES = new Set<ReaderFontFamily>(["gothic", "mincho", "maru", "system"]);
const THEMES = new Set<ReaderTheme>(["paper", "sepia", "dark", "oled", "eink"]);
const RUBY_MODES = new Set<ReaderRubyMode>(["all", "author", "none"]);
const PAGE_ANIMATIONS = new Set<PageTurnAnimation>(["slide", "fade", "none"]);
const TEXT_ALIGNS = new Set<ReaderTextAlign>(["justify", "start"]);
const STATUS_BAR_MODES = new Set<ReaderStatusBarMode>(["full", "minimal", "off"]);
const HIGHLIGHT_TONES = new Set<ReaderHighlightTone>(["yellow", "green", "blue", "pink"]);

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
    statusBarMode: pickEnum(value.statusBarMode, STATUS_BAR_MODES, DEFAULT_READER_APPEARANCE.statusBarMode),
    showRunningHeader: typeof value.showRunningHeader === "boolean"
      ? value.showRunningHeader
      : DEFAULT_READER_APPEARANCE.showRunningHeader,
    showClockInStatusBar: typeof value.showClockInStatusBar === "boolean"
      ? value.showClockInStatusBar
      : DEFAULT_READER_APPEARANCE.showClockInStatusBar,
    lastHighlightColor: pickEnum(
      value.lastHighlightColor,
      HIGHLIGHT_TONES,
      DEFAULT_READER_APPEARANCE.lastHighlightColor,
    ),
  };
}

const COMPLETION_TIME_FORMATTER = typeof Intl !== "undefined"
  ? new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" })
  : null;

export function readingEstimate(
  current: number,
  total: number,
  now = new Date(),
  charsPerMinute = 400,
) {
  const boundedTotal = Math.max(0, total);
  const boundedCurrent = Math.min(Math.max(0, current), boundedTotal);
  const remainingCharacters = boundedTotal - boundedCurrent;
  const safeSpeed = Number.isFinite(charsPerMinute) ? Math.min(1200, Math.max(80, charsPerMinute)) : 400;
  const remainingMinutes = Math.ceil(remainingCharacters / safeSpeed);
  const completion = new Date(now.getTime() + remainingMinutes * 60_000);
  const completionLabel = COMPLETION_TIME_FORMATTER
    ? COMPLETION_TIME_FORMATTER.format(completion)
    : completion.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return {
    percent: boundedTotal === 0 ? 0 : boundedCurrent / boundedTotal,
    remainingCharacters,
    remainingMinutes,
    charsPerMinute: Math.round(safeSpeed),
    completionLabel,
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
