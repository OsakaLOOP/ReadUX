import type { HighlightColor, SavedSelection } from "../types/reader.ts";

const COLOR_LABELS: Record<HighlightColor, string> = {
  yellow: "黄色",
  green: "绿色",
  blue: "蓝色",
  pink: "粉色",
};

/**
 * 将 ISO 时间字符串格式化为简洁可读的本地日期时间。
 */
export function formatCompactDateTime(iso?: string | null, now = new Date()): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const mm = String(date.getMonth() + 1).padStart(2, "0");
  const dd = String(date.getDate()).padStart(2, "0");
  const hh = String(date.getHours()).padStart(2, "0");
  const mi = String(date.getMinutes()).padStart(2, "0");
  if (date.getFullYear() === now.getFullYear()) {
    return `${mm}-${dd} ${hh}:${mi}`;
  }
  return `${date.getFullYear()}-${mm}-${dd}`;
}

export interface ExportNotesMarkdownOptions {
  bookTitle: string;
  author?: string;
  selections: SavedSelection[];
  resolveChapter?: (offset: number) => string;
  pageNumberForOffset?: (offset: number) => number | undefined;
  exportedAt?: Date;
}

/**
 * 将划线与笔记导出为按章节分组的 Markdown 文档。
 */
export function buildSelectionsMarkdown(options: ExportNotesMarkdownOptions): string {
  const { bookTitle, author, selections, resolveChapter, pageNumberForOffset } = options;
  const now = options.exportedAt ?? new Date();
  const lines: string[] = [];
  lines.push(`# ${bookTitle || "阅读笔记"}`);
  const metaParts: string[] = [];
  if (author) metaParts.push(`作者：${author}`);
  metaParts.push(`共 ${selections.length} 条`);
  metaParts.push(`导出时间：${now.toLocaleString("zh-CN")}`);
  lines.push("");
  lines.push(metaParts.join(" · "));
  lines.push("");

  const sorted = [...selections].sort((a, b) => a.start - b.start);
  let lastChapter = "";

  for (const sel of sorted) {
    const chapter = resolveChapter?.(sel.start) || "正文";
    if (chapter !== lastChapter) {
      lines.push(`## ${chapter}`);
      lines.push("");
      lastChapter = chapter;
    }
    const page = pageNumberForOffset?.(sel.start);
    const colorLabel = COLOR_LABELS[sel.color || "yellow"] || "黄色";
    const meta: string[] = [];
    if (page !== undefined) meta.push(`P.${page}`);
    meta.push(colorLabel);
    const timeText = formatCompactDateTime(sel.created_at, now);
    if (timeText) meta.push(timeText);

    const quoted = sel.surface.trim().replace(/\r?\n/g, "\n> ");
    lines.push(`> ${quoted}`);
    lines.push("");
    if (sel.note && sel.note.trim()) {
      lines.push(`- 笔记：${sel.note.trim()}`);
    }
    lines.push(`- 位置：${meta.join(" · ")}`);
    lines.push("");
  }

  return lines.join("\n").trimEnd() + "\n";
}

export function triggerTextDownload(content: string, filename: string, mimeType: string) {
  const safeName = filename.replace(/[<>:"/\\|?*]+/g, "_");
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = safeName;
  link.click();
  URL.revokeObjectURL(url);
}

/**
 * 将纯文本写入系统剪贴板（优先 Clipboard API，降级 execCommand）。
 */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 降级处理
  }
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.setAttribute("readonly", "true");
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}
