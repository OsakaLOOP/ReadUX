/** 中日混排语法解说文本的语言分段结果。 */
export interface CjkSegment {
  text: string;
  lang: "ja" | "zh-CN";
}

const KANA_OR_TILDE_RE = /[\u3040-\u30ff〜～]/;
const QUOTED_SPAN_RE = /「([^」]+)」/g;
const KANA_RUN_RE = /(?:[〜～][\u3040-\u30ff\u30fc\u3005\u4e00-\u9fff]*|[〜～\u3040-\u30ff\u30fc\u3005]+)(?:[・／](?:[〜～][\u3040-\u30ff\u30fc\u3005\u4e00-\u9fff]*|[\u3040-\u30ff\u30fc\u3005]+))*/g;
const CN_META_HINT_RE = /(?:主语|宾语|主题|对象|连体|状修|副修|修饰|定语|从句|谓语|名词|动词|形容词|助词|即使|无论|或者|候选|可能|还是|省略|比较|基准|提示|限定|组合|中顿|连用)/;

function pushMerged(out: CjkSegment[], text: string, lang: "ja" | "zh-CN") {
  if (!text) return;
  const last = out[out.length - 1];
  if (last && last.lang === lang) {
    last.text += text;
  } else {
    out.push({ text, lang });
  }
}

function segmentPlainText(
  text: string,
  kanaHints: string[],
  out: CjkSegment[],
): void {
  if (!text) return;
  let cursor = 0;
  while (cursor < text.length) {
    // 优先匹配已知含假名/波浪号的日文片段（如「酸素を取り込んだ」「〜について」）
    let matchedHint = "";
    for (const hint of kanaHints) {
      if (text.startsWith(hint, cursor)) {
        matchedHint = hint;
        break;
      }
    }
    if (matchedHint) {
      pushMerged(out, matchedHint, "ja");
      cursor += matchedHint.length;
      continue;
    }

    KANA_RUN_RE.lastIndex = cursor;
    const m = KANA_RUN_RE.exec(text);
    if (!m) {
      pushMerged(out, text.slice(cursor), "zh-CN");
      break;
    }
    if (m.index > cursor) {
      pushMerged(out, text.slice(cursor, m.index), "zh-CN");
    }
    pushMerged(out, m[0], "ja");
    cursor = m.index + m[0].length;
  }
}

/**
 * 将混合了日文引用与中文解说的文本拆分为带 `lang` 标记的片段列表，
 * 使 Windows / 桌面端分别使用 `--font-ja` 与 `--font-zh` 渲染，避免中日字形混用。
 */
export function splitMixedCjkSegments(
  text: string,
  jaHints: Iterable<string> = [],
): CjkSegment[] {
  if (!text) return [];
  const exactJaSet = new Set<string>();
  const kanaHints: string[] = [];
  for (const raw of jaHints) {
    const item = raw.trim();
    if (!item) continue;
    exactJaSet.add(item);
    if (KANA_OR_TILDE_RE.test(item)) {
      kanaHints.push(item);
    }
  }
  kanaHints.sort((a, b) => b.length - a.length);

  // 「→ 喜ん」「→ 細胞」一类指向日文目标词的短行
  if (text.startsWith("→ ")) {
    const rest = text.slice(2);
    const out: CjkSegment[] = [{ text: "→ ", lang: "zh-CN" }];
    if (exactJaSet.has(rest) || KANA_OR_TILDE_RE.test(rest)) {
      pushMerged(out, rest, "ja");
    } else {
      segmentPlainText(rest, kanaHints, out);
    }
    return out;
  }

  if (exactJaSet.has(text)) {
    return [{ text, lang: "ja" }];
  }

  const out: CjkSegment[] = [];
  let cursor = 0;
  QUOTED_SPAN_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = QUOTED_SPAN_RE.exec(text)) !== null) {
    if (match.index > cursor) {
      segmentPlainText(text.slice(cursor, match.index), kanaHints, out);
    }
    const inner = match[1];
    pushMerged(out, "「", "zh-CN");
    if (exactJaSet.has(inner)) {
      pushMerged(out, inner, "ja");
    } else if (KANA_OR_TILDE_RE.test(inner) && !/[()]/.test(inner) && !CN_META_HINT_RE.test(inner)) {
      pushMerged(out, inner, "ja");
    } else {
      segmentPlainText(inner, kanaHints, out);
    }
    pushMerged(out, "」", "zh-CN");
    cursor = match.index + match[0].length;
  }
  if (cursor < text.length) {
    segmentPlainText(text.slice(cursor), kanaHints, out);
  }
  return out;
}
