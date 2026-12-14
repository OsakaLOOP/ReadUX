export interface FindMatch {
  start: number;
  end: number;
}

export interface FindOptions {
  caseInsensitive?: boolean;
  maxResults?: number;
}

export interface FindResultBundle {
  matches: FindMatch[];
  truncated: boolean;
}

export interface SearchHitPreview {
  index: number;
  start: number;
  end: number;
  before: string;
  match: string;
  after: string;
  chapterTitle: string;
  pageNumber?: number;
}

/**
 * 在准备后正文中检索子串，返回 Unicode scalar 坐标区间 `[start, end)`。
 * 当启用 `caseInsensitive` 且大小写折叠不改变 UTF-16 长度时使用原生 `indexOf` 加速；
 * 其余场景回退至标量遍历，确保与 `Array.from(text)` 坐标一致。
 */
export function findTextMatchesDetailed(
  text: string,
  query: string,
  options: FindOptions = {},
): FindResultBundle {
  const maxResults = Math.max(1, options.maxResults ?? 500);
  const caseInsensitive = options.caseInsensitive ?? false;
  if (!query || !text) {
    return { matches: [], truncated: false };
  }

  const haystack = caseInsensitive ? text.toLocaleLowerCase() : text;
  const needle = caseInsensitive ? query.toLocaleLowerCase() : query;
  if (!needle) {
    return { matches: [], truncated: false };
  }

  // 若大小写折叠未改变 UTF-16 长度，可直接用原生 indexOf 后单趟映射至 Unicode scalar 坐标
  if (haystack.length === text.length) {
    const utf16Starts: number[] = [];
    let truncated = false;
    let searchFrom = 0;
    while (searchFrom <= haystack.length - needle.length) {
      const idx = haystack.indexOf(needle, searchFrom);
      if (idx === -1) break;
      if (utf16Starts.length >= maxResults) {
        truncated = true;
        break;
      }
      utf16Starts.push(idx);
      searchFrom = idx + 1;
    }
    if (utf16Starts.length === 0) {
      return { matches: [], truncated };
    }

    const needleScalars = Array.from(query).length;
    const matches: FindMatch[] = [];
    let utf16Cursor = 0;
    let scalarCursor = 0;

    for (const targetUtf16 of utf16Starts) {
      while (utf16Cursor < targetUtf16) {
        const code = text.codePointAt(utf16Cursor)!;
        utf16Cursor += code > 0xffff ? 2 : 1;
        scalarCursor += 1;
      }
      matches.push({ start: scalarCursor, end: scalarCursor + needleScalars });
    }
    return { matches, truncated };
  }

  // 回退路径：按 Unicode scalar 逐字符比较
  const characters = Array.from(text).map((ch) => (caseInsensitive ? ch.toLocaleLowerCase() : ch));
  const needleChars = Array.from(query).map((ch) => (caseInsensitive ? ch.toLocaleLowerCase() : ch));
  if (!needleChars.length || needleChars.length > characters.length) {
    return { matches: [], truncated: false };
  }
  const matches: FindMatch[] = [];
  let truncated = false;
  for (let start = 0; start <= characters.length - needleChars.length; start++) {
    if (needleChars.every((character, offset) => characters[start + offset] === character)) {
      if (matches.length >= maxResults) {
        truncated = true;
        break;
      }
      matches.push({ start, end: start + needleChars.length });
    }
  }
  return { matches, truncated };
}

export function findTextMatches(text: string, query: string, options?: FindOptions): FindMatch[] {
  return findTextMatchesDetailed(text, query, options).matches;
}

function normalizeSnippet(raw: string): string {
  return raw.replace(/\s+/g, " ");
}

/**
 * 为检索命中生成上下文片段、章节归属与页码投影。
 */
export function buildSearchHitPreviews(
  preparedChars: string[],
  matches: FindMatch[],
  resolveChapter: (offset: number) => string,
  pageNumberForOffset?: (offset: number) => number | undefined,
  contextBefore = 16,
  contextAfter = 24,
): SearchHitPreview[] {
  const total = preparedChars.length;
  return matches.map((hit, index) => {
    const beforeStart = Math.max(0, hit.start - contextBefore);
    const afterEnd = Math.min(total, hit.end + contextAfter);
    const rawBefore = preparedChars.slice(beforeStart, hit.start).join("");
    const rawMatch = preparedChars.slice(hit.start, hit.end).join("");
    const rawAfter = preparedChars.slice(hit.end, afterEnd).join("");
    return {
      index,
      start: hit.start,
      end: hit.end,
      before: (beforeStart > 0 ? "…" : "") + normalizeSnippet(rawBefore),
      match: normalizeSnippet(rawMatch),
      after: normalizeSnippet(rawAfter) + (afterEnd < total ? "…" : ""),
      chapterTitle: resolveChapter(hit.start),
      pageNumber: pageNumberForOffset?.(hit.start),
    };
  });
}
