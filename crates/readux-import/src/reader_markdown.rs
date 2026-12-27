use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// 阅读器 Markdown 到 `analysisText` 的协议版本。
///
/// 修改清理、块间距或正文保留规则时必须升版，并同步共享 fixture。
pub const ANALYSIS_TEXT_PROTOCOL_VERSION: &str = "readux.reader-analysis-text.v1";

static FRONTMATTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)^\u{feff}?---\r?\n.*?\r?\n---(?:\r?\n|$)").unwrap());
static RAW_HTML_FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(```|~~~)\s*(?:\{=html\}|html|svg)\s*$").unwrap());
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#{1,6})[ \t]+(.+?)\s*$").unwrap());
static EMPTY_ANCHOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\[\]\{#[^}]+\}\s*$").unwrap());
static PANDOC_DIV: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*:::(?:\s+\S.*)?\s*$").unwrap());
static STANDALONE_HTML_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^</?(?:div|svg)(?:\s[^>]*)?>$").unwrap());
static HORIZONTAL_RULE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*_]\s*){3,}$").unwrap());
static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"!\[([^\]]*)\]\((?:<([^>]+)>|([^\s)]+))(?:\s+["']([^"']*)["'])?\)(?:\{[^}]*\})?"#)
        .unwrap()
});
static LINKED_IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(!\[[^\]]*\]\([^)]+\)(?:\{[^}]*\})?)\]\([^)]+\)(?:\{[^}]*\})?").unwrap()
});
static MARKDOWN_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]+\]\([^)]+\)").unwrap());
static EPUB_TARGET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:x?html?|toc[-_#]|a_m\d+|b_m\d+)").unwrap());
static PANDOC_RUBY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"`<ruby>`\{=html\}(.+?)`<rt>`\{=html\}(.+?)`</rt>`\{=html\}`</ruby>`\{=html\}")
        .unwrap()
});
static WIKI_ALIAS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[#[^\]|]+\|([^\]]+)\]\]").unwrap());
static WIKI_LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[#([^\]]+)\]\]").unwrap());
static PANDOC_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\[\]]*)\]\{[^}\n]*\}").unwrap());
static INLINE_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\((?:<[^>]+>|[^)]+)\)(?:\{[^}]*\})?").unwrap());
static ATTRIBUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{(?:[.#][^}\n]*|[^}\n]*=[^}\n]*)\}").unwrap());
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)&(#x[\da-f]+|#\d+|[a-z]+);").unwrap());
static STRONG_STAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*(.+?)\*\*").unwrap());
static STRONG_UNDERSCORE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"__(.+?)__").unwrap());
static STRIKETHROUGH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"~~(.+?)~~").unwrap());
static INLINE_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`]+)`").unwrap());
static BLOCKQUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*>\s?").unwrap());
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[-+*]\s+").unwrap());
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([\\`*{}\[\]()#+.!_-])").unwrap());

/// 编译后的阅读分析正文及章节坐标。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisChapter {
    pub id: String,
    pub title: String,
    pub level: usize,
    pub char_offset: usize,
}

/// 与 Web 阅读器一致的分析正文及章节目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledAnalysisDocument {
    pub analysis_text: String,
    pub chapters: Vec<AnalysisChapter>,
}

struct DraftTextBlock {
    heading_level: Option<usize>,
    text: String,
}

/// 将 EPUB 导入产出的规范 Markdown 编译为与 Web 阅读器一致的分析正文。
pub fn compile_analysis_text(source: &str) -> String {
    compile_analysis_document(source).analysis_text
}

/// 将规范 Markdown 编译为分析正文与章节坐标，保持与前端 `compileReaderDocument` 一致。
pub fn compile_analysis_document(source: &str) -> CompiledAnalysisDocument {
    let body = extract_body(source);
    let normalized;
    let body = if body.contains('\r') {
        normalized = body.replace("\r\n", "\n").replace('\r', "\n");
        normalized.as_str()
    } else {
        body
    };
    let mut blocks: Vec<DraftTextBlock> = Vec::new();
    let mut paragraph_lines = Vec::new();
    let mut raw_fence: Option<String> = None;
    let mut skipping_navigation = false;

    for raw_line in body.split('\n') {
        let trimmed = raw_line.trim();
        if let Some(fence) = raw_fence.as_deref() {
            if trimmed.starts_with(fence) {
                raw_fence = None;
            }
            continue;
        }
        if (trimmed.starts_with("```") || trimmed.starts_with("~~~"))
            && RAW_HTML_FENCE.is_match(trimmed)
        {
            if let Some(captures) = RAW_HTML_FENCE.captures(trimmed) {
                flush_paragraph(&mut paragraph_lines, &mut blocks);
                raw_fence = Some(captures[1].to_string());
                continue;
            }
        }
        if trimmed.starts_with("[]") && EMPTY_ANCHOR.is_match(trimmed) {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }
        if trimmed.starts_with(":::") && PANDOC_DIV.is_match(trimmed)
            || (trimmed.starts_with('<') && STANDALONE_HTML_BLOCK.is_match(trimmed))
        {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }
        if (trimmed.starts_with('\\') && trimmed[1..].trim().is_empty())
            || ((trimmed.starts_with('-') || trimmed.starts_with('*') || trimmed.starts_with('_'))
                && HORIZONTAL_RULE.is_match(trimmed))
            || is_script_control_divider(trimmed)
        {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }
        if is_epub_notice(trimmed) {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }
        if trimmed.starts_with('#') {
            if let Some(captures) = HEADING.captures(trimmed) {
                flush_paragraph(&mut paragraph_lines, &mut blocks);
                let title = normalize_spaced_title(&clean_inline(&captures[2]));
                if title.is_empty() {
                    continue;
                }
                if is_toc_title(&title) {
                    skipping_navigation = true;
                    continue;
                }
                skipping_navigation = false;
                if blocks
                    .last()
                    .is_some_and(|prev| prev.heading_level.is_some() && prev.text == title)
                {
                    continue;
                }
                blocks.push(DraftTextBlock {
                    heading_level: Some(captures[1].len()),
                    text: title,
                });
                continue;
            }
        }
        if looks_like_navigation_line(trimmed) {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            skipping_navigation = true;
            continue;
        }

        if raw_line.contains("![") {
            let unwrapped = if raw_line.contains('[') {
                LINKED_IMAGE.replace_all(raw_line, "$1")
            } else {
                std::borrow::Cow::Borrowed(raw_line)
            };
            let images: Vec<_> = IMAGE.captures_iter(&unwrapped).collect();
            if !images.is_empty() {
                skipping_navigation = false;
                let mut cursor = 0;
                for image in images {
                    let whole = image.get(0).unwrap();
                    let prefix = clean_inline(&unwrapped[cursor..whole.start()]);
                    if !prefix.is_empty() {
                        paragraph_lines.push(prefix);
                    }
                    flush_paragraph(&mut paragraph_lines, &mut blocks);
                    cursor = whole.end();
                }
                let suffix = clean_inline(&unwrapped[cursor..]);
                if !suffix.is_empty() {
                    paragraph_lines.push(suffix);
                }
                continue;
            }
        }
        if skipping_navigation {
            continue;
        }
        let cleaned = clean_inline(raw_line);
        if !cleaned.is_empty() {
            paragraph_lines.push(cleaned);
        }
    }
    flush_paragraph(&mut paragraph_lines, &mut blocks);

    let total_bytes: usize =
        blocks.iter().map(|b| b.text.len()).sum::<usize>() + blocks.len().saturating_sub(1) * 2;
    let mut analysis_text = String::with_capacity(total_bytes);
    let mut chapters = Vec::new();
    let mut char_offset = 0usize;
    for block in blocks {
        if !analysis_text.is_empty() {
            analysis_text.push_str("\n\n");
            char_offset += 2;
        }
        let start = char_offset;
        char_offset += prepared_char_len(&block.text);
        analysis_text.push_str(&block.text);
        if let Some(level) = block.heading_level {
            chapters.push(AnalysisChapter {
                id: slugify_heading(&block.text, chapters.len()),
                title: block.text,
                level,
                char_offset: start,
            });
        }
    }
    CompiledAnalysisDocument {
        analysis_text,
        chapters,
    }
}

fn is_kanji(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2fa1f}'
            | '々'
            | '〇'
    )
}

fn is_kana(character: char) -> bool {
    matches!(
        character,
        '\u{3041}'..='\u{3096}'
            | '\u{309d}'..='\u{309f}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{30fd}'..='\u{30ff}'
            | 'ー'
    )
}

/// 与 `readux-nlp/src/prepare.rs` 及前端 `preparedCharacterLength` 保持一致的字符长度计算。
fn prepared_char_len(value: &str) -> usize {
    if !value.contains('《') {
        return value.chars().count();
    }
    let characters: Vec<char> = value.chars().collect();
    let mut prepared: Vec<char> = Vec::with_capacity(characters.len());
    let mut base_boundary = 0usize;
    let mut index = 0usize;

    while index < characters.len() {
        if characters[index] != '《' {
            let ch = characters[index];
            prepared.push(ch);
            if !is_kanji(ch) && !is_kana(ch) {
                base_boundary = prepared.len();
            }
            index += 1;
            continue;
        }
        let Some(rel_end) = characters[index + 1..].iter().position(|&c| c == '》') else {
            prepared.push(characters[index]);
            base_boundary = prepared.len();
            index += 1;
            continue;
        };
        let annotation_end = index + 1 + rel_end;
        let reading = &characters[index + 1..annotation_end];
        let valid_reading = !reading.is_empty() && reading.iter().copied().all(is_kana);
        let include_kana = prepared.last().copied().is_some_and(is_kana);
        let mut base_start = prepared.len();
        while base_start > base_boundary
            && (is_kanji(prepared[base_start - 1])
                || (include_kana && is_kana(prepared[base_start - 1])))
        {
            base_start -= 1;
        }
        if valid_reading
            && base_start < prepared.len()
            && prepared[base_start..].iter().copied().any(is_kanji)
        {
            base_boundary = prepared.len();
            index = annotation_end + 1;
            continue;
        }
        prepared.extend_from_slice(&characters[index..=annotation_end]);
        base_boundary = prepared.len();
        index = annotation_end + 1;
    }

    prepared.len()
}

fn slugify_heading(title: &str, index: usize) -> String {
    let normalized = title.nfkc().collect::<String>().to_lowercase();
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in normalized.chars() {
        if ch.is_alphabetic() || ch.is_numeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            slug.push(ch);
            pending_dash = false;
        } else if !slug.is_empty() {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        slug.push_str("untitled");
    }
    format!("chapter-{}-{slug}", index + 1)
}

fn extract_body(source: &str) -> &str {
    if let Some(found) = FRONTMATTER.find(source) {
        source[found.end()..].trim_start_matches(['\r', '\n'])
    } else {
        source.strip_prefix('\u{feff}').unwrap_or(source)
    }
}

fn flush_paragraph(lines: &mut Vec<String>, blocks: &mut Vec<DraftTextBlock>) {
    if !lines.is_empty() {
        let text = lines.join("\n");
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            blocks.push(DraftTextBlock {
                heading_level: None,
                text: trimmed.to_string(),
            });
        }
        lines.clear();
    }
}

fn normalize_spaced_title(value: &str) -> String {
    let characters: Vec<char> = value.trim().chars().collect();
    let visible: Vec<_> = characters
        .iter()
        .enumerate()
        .filter(|(_, character)| !character.is_whitespace())
        .collect();
    if visible.len() < 3 {
        return value.trim().to_string();
    }
    let spaced_boundaries = visible
        .windows(2)
        .filter(|pair| {
            let previous = pair[0].0;
            let current = pair[1].0;
            current > previous + 1
                && characters[previous + 1..current]
                    .iter()
                    .all(|character| character.is_whitespace())
        })
        .count();
    if spaced_boundaries >= 2 && spaced_boundaries * 2 >= visible.len() - 1 {
        visible
            .into_iter()
            .map(|(_, character)| character)
            .collect()
    } else {
        value.trim().to_string()
    }
}

fn is_toc_title(value: &str) -> bool {
    matches!(
        value.to_lowercase().as_str(),
        "目次" | "もくじ" | "contents" | "table of contents"
    )
}

fn is_epub_notice(value: &str) -> bool {
    value.contains("この本は縦書きでレイアウトされています")
        || value.contains("ご覧になる機種により、表示の差が認められることがあります")
        || value.contains("ご覧になる機種により表示の差が認められることがあります")
}

fn looks_like_navigation_line(line: &str) -> bool {
    let normalized = normalize_spaced_title(line);
    let markdown_links = MARKDOWN_LINK.find_iter(line).count();
    let epub_targets = EPUB_TARGET.find_iter(line).count();
    is_toc_title(&normalized)
        || (normalized.to_lowercase().starts_with("contents") && markdown_links > 0)
        || (markdown_links >= 2 && epub_targets >= 2)
        || line.trim_start().starts_with("- [[#")
        || line.trim_start().starts_with("* [[#")
}

fn clean_inline(source: &str) -> String {
    let mut value = if source.contains('`') {
        PANDOC_RUBY.replace_all(source, "$1《$2》").into_owned()
    } else {
        source.to_string()
    };
    if value.contains('[') {
        if value.contains("[[#") {
            value = WIKI_ALIAS.replace_all(&value, "$1").into_owned();
            value = WIKI_LINK.replace_all(&value, "$1").into_owned();
        }
        if value.contains('{') {
            loop {
                let cleaned = PANDOC_SPAN.replace_all(&value, "$1").into_owned();
                if cleaned == value {
                    break;
                }
                value = cleaned;
            }
        }
        if value.contains('(') {
            value = INLINE_LINK.replace_all(&value, "$1").into_owned();
        }
    }
    if value.contains('{') {
        value = ATTRIBUTE.replace_all(&value, "").into_owned();
    }
    if value.contains('<') {
        value = strip_html_tags(&value);
    }
    if value.contains('&') {
        value = decode_html_entities(&value);
    }
    if value.contains('*') {
        value = STRONG_STAR.replace_all(&value, "$1").into_owned();
    }
    if value.contains('_') {
        value = STRONG_UNDERSCORE.replace_all(&value, "$1").into_owned();
    }
    if value.contains('~') {
        value = STRIKETHROUGH.replace_all(&value, "$1").into_owned();
    }
    if value.contains('`') {
        value = INLINE_CODE.replace_all(&value, "$1").into_owned();
    }
    if value.contains('>') {
        value = BLOCKQUOTE.replace(&value, "").into_owned();
    }
    if value.contains('-') || value.contains('+') || value.contains('*') {
        value = LIST_ITEM.replace(&value, "• ").into_owned();
    }
    if value.contains('\\') {
        value = ESCAPE.replace_all(&value, "$1").into_owned();
    }
    if value.contains('"') {
        value = strip_isolated_empty_quotes(&value);
    }
    value.trim().to_string()
}

/// 识别孤立的单/双星号分隔行（如 `*`、`**`、`＊`）或孤立空引号对（如 `""`、`" "`）。
fn is_script_control_divider(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    let has_star = trimmed.chars().any(|c| matches!(c, '*' | '＊'));
    if has_star
        && trimmed
            .chars()
            .all(|c| matches!(c, '*' | '＊') || c.is_whitespace())
    {
        return true;
    }
    trimmed.len() >= 2
        && trimmed.starts_with('"')
        && trimmed.ends_with('"')
        && trimmed[1..trimmed.len() - 1]
            .chars()
            .all(char::is_whitespace)
}

/// 剥离行内孤立的空 ASCII 双引号对（如 `" "`），避免破坏成对正常引文 `"foo" "bar"`。
fn strip_isolated_empty_quotes(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        let prev_is_boundary = i == 0 || chars[i - 1].is_whitespace();
        if chars[i] == '"' && prev_is_boundary {
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], ' ' | '\t' | '\u{3000}') {
                j += 1;
            }
            if j < chars.len()
                && chars[j] == '"'
                && (j + 1 == chars.len() || chars[j + 1].is_whitespace())
            {
                // 跳过孤立空引号对及其后多余空格，保留词间至多一个空格。
                i = j + 1;
                if out.ends_with(char::is_whitespace) {
                    while i < chars.len() && matches!(chars[i], ' ' | '\t') {
                        i += 1;
                    }
                }
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn strip_html_tags(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // 仅在 `<` 后紧跟 `/` 或 ASCII 字母且同行内存在匹配 `>` 时作为 HTML 标签剥离，
            // 遇到数学比较符 `x < 5` 或 `<3` 时保留原文。
            let next_is_tag_start = bytes
                .get(i + 1)
                .is_some_and(|&b| b == b'/' || b.is_ascii_alphabetic());
            if next_is_tag_start {
                let rest = &value[i + 1..];
                if let Some(rel_end) = rest.find(|c| c == '>' || c == '\n' || c == '\r') {
                    if rest.as_bytes()[rel_end] == b'>' {
                        i += 1 + rel_end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = value[i..].chars().next().unwrap();
        result.push(ch);
        i += ch.len_utf8();
    }
    result
}

fn decode_html_entities(value: &str) -> String {
    ENTITY
        .replace_all(value, |captures: &regex::Captures<'_>| {
            let name = &captures[1];
            let decoded = if let Some(hexadecimal) =
                name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"))
            {
                u32::from_str_radix(hexadecimal, 16)
                    .ok()
                    .and_then(char::from_u32)
            } else if let Some(decimal) = name.strip_prefix('#') {
                decimal.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match name.to_ascii_lowercase().as_str() {
                    "amp" => Some('&'),
                    "apos" => Some('\''),
                    "gt" => Some('>'),
                    "lt" => Some('<'),
                    "nbsp" | "ensp" | "emsp" | "thinsp" => Some(' '),
                    "quot" => Some('"'),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "copy" => Some('©'),
                    "reg" => Some('®'),
                    "trade" => Some('™'),
                    "lsquo" => Some('‘'),
                    "rsquo" => Some('’'),
                    "ldquo" => Some('“'),
                    "rdquo" => Some('”'),
                    "laquo" => Some('«'),
                    "raquo" => Some('»'),
                    "bull" => Some('•'),
                    "middot" => Some('·'),
                    "times" => Some('×'),
                    "divide" => Some('÷'),
                    "minus" => Some('−'),
                    "yen" => Some('¥'),
                    _ => None,
                }
            };
            decoded
                .map(|character| character.to_string())
                .unwrap_or_else(|| captures[0].to_string())
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        name: String,
        source: String,
        analysis_text: String,
    }

    #[test]
    fn shared_reader_fixtures_match_analysis_text() {
        let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
            "../../../src/reader/fixtures/markdown_analysis_cases.json"
        ))
        .unwrap();
        for fixture in fixtures {
            assert_eq!(
                compile_analysis_text(&fixture.source),
                fixture.analysis_text,
                "{}",
                fixture.name
            );
        }
    }

    #[test]
    fn compiled_document_chapters_match_prepared_char_offsets() {
        let doc = compile_analysis_document(
            "可愛らしい《かわいらしい》神々《かみがみ》かな《かな》\n\n## 次章",
        );
        let prepared_len = "可愛らしい神々かな《かな》".chars().count();
        assert_eq!(doc.chapters.len(), 1);
        assert_eq!(doc.chapters[0].title, "次章");
        assert_eq!(doc.chapters[0].level, 2);
        assert_eq!(doc.chapters[0].char_offset, prepared_len + 2);
        assert_eq!(doc.chapters[0].id, "chapter-1-次章");
    }

    #[test]
    fn strip_html_tags_preserves_math_and_kaomoji() {
        assert_eq!(strip_html_tags("<span>甲</span>"), "甲");
        assert_eq!(strip_html_tags("x < 5 かつ y > 3"), "x < 5 かつ y > 3");
        assert_eq!(strip_html_tags("I <3 Rust"), "I <3 Rust");
        assert_eq!(strip_html_tags("<unclosed tag"), "<unclosed tag");
    }

    #[test]
    fn decode_html_entities_handles_extended_entities() {
        assert_eq!(
            decode_html_entities(
                "&mdash;&ndash;&hellip;&nbsp;&copy;&lsquo;a&rsquo;&ldquo;b&rdquo;"
            ),
            "—–… ©‘a’“b”"
        );
    }

    #[test]
    fn compile_analysis_text_cleans_script_control_residues_without_hurting_prose() {
        let md = "第一段。\n\n*\n\n**\n\n\" \"\n\n台詞 \" \" 続き。\n\n\"foo\" \"bar\"";
        let compiled = compile_analysis_text(md);
        assert_eq!(compiled, "第一段。\n\n台詞 続き。\n\n\"foo\" \"bar\"");
    }
}
