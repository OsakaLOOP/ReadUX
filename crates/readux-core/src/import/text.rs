use crate::import::common::{
    decode_text_bytes, finalize_imported_book, is_toc_title, looks_like_chapter_title,
    normalize_paragraph, normalize_spaced_title, CanonicalBlock, DocumentRole, ImportedEpub,
    LayoutHints, Metadata,
};
use regex::Regex;
use std::sync::OnceLock;

/// 从 `.md` / `.markdown` 字节流解析书籍（支持 YAML frontmatter 与 Markdown 标题/段落）。
pub fn import_markdown_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> ImportedEpub {
    let raw = decode_text_bytes(bytes, Some("utf-8"));
    let (front_title, front_author, front_date, front_language, body) =
        parse_markdown_frontmatter(&raw);

    let title = front_title.unwrap_or_else(|| fallback_title.to_string());
    let author = front_author.unwrap_or_else(|| "未知".to_string());
    let date = front_date.unwrap_or_else(|| "未知".to_string());
    let language = front_language.unwrap_or_else(|| "ja".to_string());

    let blocks = parse_markdown_blocks(&body);
    let metadata = Metadata {
        title: normalize_spaced_title(&title),
        author,
        date,
        language,
        description: None,
        publisher: None,
    };
    let section_blocks = vec![(source_name.to_string(), DocumentRole::Content, blocks.clone())];
    finalize_imported_book(
        source_name,
        metadata,
        LayoutHints::default(),
        &section_blocks,
        blocks,
        Vec::new(),
        Vec::new(),
    )
}

/// 从 `.txt` 字节流解析书籍（自动识别 UTF-8 / UTF-16 / Shift_JIS / EUC-JP、青空文库注音与章节）。
pub fn import_txt_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> ImportedEpub {
    let raw = decode_text_bytes(bytes, None).replace("\r\n", "\n").replace('\r', "\n");
    let (aozora_title, aozora_author, body) = extract_aozora_envelope(&raw);

    let mut blocks = Vec::new();
    let mut para_buf = Vec::new();
    let flush_para = |buf: &mut Vec<String>, out: &mut Vec<CanonicalBlock>| {
        if !buf.is_empty() {
            // 逐行规范化后保留单换行 `\n`，避免 normalize_paragraph 将 `\n` 折叠丢失
            let lines: Vec<String> = buf
                .drain(..)
                .map(|line| normalize_paragraph(&normalize_aozora_ruby(&line)))
                .filter(|line| !line.is_empty())
                .collect();
            if !lines.is_empty() {
                out.push(CanonicalBlock::Paragraph(lines.join("\n")));
            }
        }
    };

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_para(&mut para_buf, &mut blocks);
            continue;
        }
        if let Some(heading) = detect_txt_heading(trimmed) {
            flush_para(&mut para_buf, &mut blocks);
            let normalized = normalize_spaced_title(&normalize_aozora_ruby(heading));
            if !normalized.is_empty() {
                blocks.push(CanonicalBlock::Heading(normalized));
            }
            continue;
        }
        // 日文小说 TXT 常无空行：若上一行以句末/闭合引号结尾，或当前行以全角缩进/开引号开头，则拆分为独立段落
        if let Some(prev) = para_buf.last() {
            if is_txt_paragraph_boundary(prev, line) {
                flush_para(&mut para_buf, &mut blocks);
            }
        }
        para_buf.push(trimmed.to_string());
    }
    flush_para(&mut para_buf, &mut blocks);

    let metadata = Metadata {
        title: normalize_spaced_title(
            &aozora_title.unwrap_or_else(|| fallback_title.to_string()),
        ),
        author: aozora_author.unwrap_or_else(|| "未知".to_string()),
        date: "未知".to_string(),
        language: "ja".to_string(),
        description: None,
        publisher: None,
    };
    let section_blocks = vec![(source_name.to_string(), DocumentRole::Content, blocks.clone())];
    finalize_imported_book(
        source_name,
        metadata,
        LayoutHints::default(),
        &section_blocks,
        blocks,
        Vec::new(),
        Vec::new(),
    )
}

fn parse_markdown_blocks(body: &str) -> Vec<CanonicalBlock> {
    static HEADING_RE: OnceLock<Regex> = OnceLock::new();
    static IMAGE_RE: OnceLock<Regex> = OnceLock::new();
    let heading_re = HEADING_RE.get_or_init(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*$").unwrap());
    let image_re = IMAGE_RE.get_or_init(|| {
        Regex::new(r#"^!\[([^\]]*)\]\((?:<([^>]+)>|([^\s)]+))(?:\s+["'][^"']*["'])?\)$"#).unwrap()
    });

    let mut blocks = Vec::new();
    let mut para_lines = Vec::new();
    let mut in_fence = false;
    let flush = |lines: &mut Vec<String>, out: &mut Vec<CanonicalBlock>| {
        if !lines.is_empty() {
            // 逐行规范化后保留块内单换行 `\n`，与 compile_analysis_document 保持一致
            let normalized: Vec<String> = lines
                .drain(..)
                .map(|line| normalize_paragraph(&line))
                .filter(|line| !line.is_empty())
                .collect();
            if !normalized.is_empty() {
                out.push(CanonicalBlock::Paragraph(normalized.join("\n")));
            }
        }
    };

    for raw_line in body.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut para_lines, &mut blocks);
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut para_lines, &mut blocks);
            continue;
        }
        if let Some(cap) = heading_re.captures(trimmed) {
            flush(&mut para_lines, &mut blocks);
            let title = normalize_spaced_title(cap[2].trim());
            if !title.is_empty() && !is_toc_title(&title) {
                blocks.push(CanonicalBlock::Heading(title));
            }
            continue;
        }
        if let Some(cap) = image_re.captures(trimmed) {
            flush(&mut para_lines, &mut blocks);
            let href = cap
                .get(2)
                .or_else(|| cap.get(3))
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            if !href.is_empty() {
                blocks.push(CanonicalBlock::Image {
                    href,
                    alt: cap[1].to_string(),
                });
            }
            continue;
        }
        para_lines.push(trimmed.to_string());
    }
    flush(&mut para_lines, &mut blocks);
    blocks
}

fn parse_markdown_frontmatter(
    source: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
) {
    let trimmed = source.strip_prefix('\u{feff}').unwrap_or(source);
    let normalized = trimmed.replace("\r\n", "\n");
    if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n").or_else(|| rest.find("\n---")) {
            let header = &rest[..end];
            let body = &rest[end + 4..];
            let mut title = None;
            let mut author = None;
            let mut date = None;
            let mut language = None;
            for line in header.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    let key = key.trim();
                    let val = value.trim().trim_matches('"').trim_matches('\'').trim();
                    if val.is_empty() {
                        continue;
                    }
                    match key {
                        "title" => title = Some(val.to_string()),
                        "author" => author = Some(val.to_string()),
                        "date" => date = Some(val.to_string()),
                        "language" => language = Some(val.to_string()),
                        _ => {}
                    }
                }
            }
            return (title, author, date, language, body.to_string());
        }
    }
    (None, None, None, None, normalized)
}

fn extract_aozora_envelope(raw: &str) -> (Option<String>, Option<String>, &str) {
    let lines: Vec<&str> = raw.lines().collect();
    // 青空文库文本通常在开头以连续 `---` 包裹【テキスト中に現れる記号について】说明块。
    let mut fence_indices = Vec::new();
    for (idx, line) in lines.iter().enumerate().take(40) {
        let t = line.trim();
        if t.len() >= 10 && t.chars().all(|c| c == '-') {
            fence_indices.push(idx);
        }
    }
    let body_start = if fence_indices.len() >= 2
        && lines[fence_indices[0]..=fence_indices[1]]
            .iter()
            .any(|l| l.contains("テキスト中に現れる記号") || l.contains("ルビ"))
    {
        fence_indices[1] + 1
    } else {
        0
    };

    let (title, author) = if body_start >= 2 {
        let header_lines: Vec<&str> = lines[..fence_indices[0]]
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        (
            header_lines.first().map(|s| (*s).to_string()),
            header_lines.get(1).map(|s| (*s).to_string()),
        )
    } else {
        (None, None)
    };

    let mut byte_start = 0usize;
    for line in lines.iter().take(body_start) {
        byte_start += line.len() + 1;
    }
    let mut sliced = raw.get(byte_start..).unwrap_or(raw);
    if let Some(pos) = sliced.rfind("\n底本：") {
        // 仅当底本块位于末尾 30 行内时剥离青空文库尾部出版注记。
        if sliced[pos..].lines().count() <= 30 {
            sliced = &sliced[..pos];
        }
    }
    (title, author, sliced)
}

fn normalize_aozora_ruby(input: &str) -> String {
    static BAR_RUBY: OnceLock<Regex> = OnceLock::new();
    BAR_RUBY
        .get_or_init(|| Regex::new(r"[｜|]([^｜|《》\n]+)《([^《》\n]+)》").unwrap())
        .replace_all(input, "$1《$2》")
        .into_owned()
}

fn is_txt_paragraph_boundary(prev_trimmed: &str, raw_curr_line: &str) -> bool {
    let prev_ends_sentence = prev_trimmed.chars().next_back().is_some_and(|ch| {
        matches!(
            ch,
            '。' | '！' | '？' | '!' | '?' | '」' | '』' | '）' | ')' | '…' | '―'
        )
    });
    let curr_trimmed = raw_curr_line.trim_start_matches([' ', '\t']);
    let curr_starts_new = raw_curr_line.starts_with('\u{3000}')
        || curr_trimmed
            .chars()
            .next()
            .is_some_and(|ch| matches!(ch, '「' | '『' | '（'));
    prev_ends_sentence || curr_starts_new
}

fn detect_txt_heading(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix('#') {
        let trimmed = rest.trim_start_matches('#').trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if line.chars().count() <= 48 && looks_like_chapter_title(line) {
        return Some(line);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::rich_ast::validate_ast_coordinates;
    use crate::reader_markdown::compile_analysis_text;

    #[test]
    fn decodes_shift_jis_aozora_txt_and_preserves_ruby_and_chapters() {
        let text = "走れメロス\n太宰治\n\n-------------------------------------------------------\n【テキスト中に現れる記号について】\n｜：ルビ\n-------------------------------------------------------\n\n第一章　出発\n\nメロスは｜激怒《げきど》した。\n\n底本：「走れメロス」新潮文庫";
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(text);
        assert!(!had_errors);
        let imported = import_txt_from_bytes("melos.txt", "melos", &encoded);
        assert_eq!(imported.title, "走れメロス");
        assert_eq!(imported.author, "太宰治");
        assert_eq!(imported.chapter_titles, vec!["第一章　出発"]);
        assert!(imported.markdown.contains("メロスは激怒《げきど》した。"));
        assert!(!imported.markdown.contains("テキスト中に現れる記号"));
        assert!(!imported.markdown.contains("底本："));
        let analysis = compile_analysis_text(&imported.markdown);
        validate_ast_coordinates(&imported.rich_ast, &analysis).unwrap();
    }

    #[test]
    fn txt_and_markdown_import_preserve_line_breaks_without_blank_lines() {
        let txt = "「その次にね――」\n細君は妙な顔をした。\n「賞めたんでしょうか」";
        let imported_txt = import_txt_from_bytes("neko.txt", "neko", txt.as_bytes());
        let analysis_txt = compile_analysis_text(&imported_txt.markdown);
        assert!(analysis_txt.contains("「その次にね――」\n\n細君は妙な顔をした。"));
        assert!(analysis_txt.contains("細君は妙な顔をした。\n\n「賞めたんでしょうか」"));
        validate_ast_coordinates(&imported_txt.rich_ast, &analysis_txt).unwrap();

        let md = "第一行である。\n第二行である。";
        let imported_md = import_markdown_from_bytes("sample.md", "sample", md.as_bytes());
        let analysis_md = compile_analysis_text(&imported_md.markdown);
        assert!(analysis_md.contains("第一行である。\n第二行である。"));
        validate_ast_coordinates(&imported_md.rich_ast, &analysis_md).unwrap();
    }
}
