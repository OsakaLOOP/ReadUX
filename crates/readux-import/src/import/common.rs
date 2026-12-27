use crate::import::rich_ast::{
    parse_inline_ruby_runs, BookWritingMode, FigureLayout, PageProgression, RenditionLayout,
    RichAstCursor, RichBlockNode, RichBookAst, RichImageRef, RichInlineNode, RichPublicationMeta,
    RichSectionNode, RichSectionRole, RichTocNode, RICH_AST_SCHEMA,
};
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

/// 统一的电子书导入结果（EPUB / MOBI / AZW3 / HTML / TXT / Markdown 共用）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportedEpub {
    pub source_name: String,
    pub title: String,
    pub author: String,
    pub date: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    pub markdown: String,
    pub chapter_titles: Vec<String>,
    pub resources: Vec<ImportedEpubResource>,
    pub warnings: Vec<String>,
    pub rich_ast: RichBookAst,
}

/// 统一的电子书内嵌资源（封面、插图等）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportedEpubResource {
    pub href: String,
    pub media_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(skip_serializing)]
    pub bytes: Vec<u8>,
}

pub type ImportedBook = ImportedEpub;
pub type ImportedResource = ImportedEpubResource;

#[derive(Debug, Clone)]
pub(crate) struct Metadata {
    pub title: String,
    pub author: String,
    pub date: String,
    pub language: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct LayoutHints {
    pub page_progression: PageProgression,
    pub rendition_layout: RenditionLayout,
    pub writing_mode: Option<BookWritingMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocumentRole {
    Cover,
    Illustration,
    Toc,
    Notice,
    TitlePage,
    Backmatter,
    Content,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CanonicalBlock {
    Heading(String),
    Paragraph(String),
    Image { href: String, alt: String },
}

#[derive(Debug, Clone)]
pub(crate) enum InlinePart {
    Text(String),
    Break,
    Heading(String),
    Image { href: String, alt: String },
}

pub(crate) fn append_inline_parts(blocks: &mut Vec<CanonicalBlock>, parts: Vec<InlinePart>) {
    let mut text = String::new();
    let flush = |blocks: &mut Vec<CanonicalBlock>, text: &mut String| {
        let paragraph = normalize_paragraph(text);
        text.clear();
        if !paragraph.is_empty() {
            push_paragraph(blocks, paragraph);
        }
    };
    for part in parts {
        match part {
            InlinePart::Text(value) => text.push_str(&value),
            InlinePart::Break => flush(blocks, &mut text),
            InlinePart::Heading(title) => {
                flush(blocks, &mut text);
                push_heading(blocks, title);
            }
            InlinePart::Image { href, alt } => {
                flush(blocks, &mut text);
                blocks.push(CanonicalBlock::Image { href, alt });
            }
        }
    }
    flush(blocks, &mut text);
}

pub(crate) fn push_heading(blocks: &mut Vec<CanonicalBlock>, title: String) {
    let title = normalize_spaced_title(&normalize_paragraph(&title));
    if title.is_empty() {
        return;
    }
    if blocks.last().is_some_and(|block| match block {
        CanonicalBlock::Heading(previous) => heading_equivalent(previous, &title),
        _ => false,
    }) {
        return;
    }
    blocks.push(CanonicalBlock::Heading(title));
}

pub(crate) fn push_paragraph(blocks: &mut Vec<CanonicalBlock>, paragraph: String) {
    if blocks.last().is_some_and(|block| match block {
        CanonicalBlock::Heading(title) => heading_equivalent(title, &paragraph),
        _ => false,
    }) {
        return;
    }
    blocks.push(CanonicalBlock::Paragraph(paragraph));
}

pub(crate) fn normalize_blocks(blocks: &mut Vec<CanonicalBlock>) {
    blocks.dedup_by(|right, left| match (&*left, &*right) {
        (CanonicalBlock::Heading(a), CanonicalBlock::Heading(b)) => heading_equivalent(a, b),
        (CanonicalBlock::Image { href: a, .. }, CanonicalBlock::Image { href: b, .. }) => {
            a.eq_ignore_ascii_case(b)
        }
        _ => false,
    });
}

pub(crate) fn extract_chapter_titles(blocks: &[CanonicalBlock]) -> Vec<String> {
    blocks
        .iter()
        .filter_map(|block| match block {
            CanonicalBlock::Heading(title) if !is_toc_title(title) => Some(title.clone()),
            _ => None,
        })
        .collect()
}

pub(crate) fn serialize_markdown(
    metadata: &Metadata,
    chapter_titles: &[String],
    blocks: &[CanonicalBlock],
) -> String {
    let mut sections = vec![format!(
        "---\ntitle: \"{}\"\nauthor: \"{}\"\ndate: \"{}\"\nlanguage: \"{}\"\n---",
        escape_yaml(&metadata.title),
        escape_yaml(&metadata.author),
        escape_yaml(&metadata.date),
        escape_yaml(&metadata.language)
    )];
    if !chapter_titles.is_empty() {
        let mut toc = vec!["## 目次".to_string()];
        toc.extend(chapter_titles.iter().map(|title| format!("- [[#{title}]]")));
        sections.push(toc.join("\n"));
    }
    sections.extend(blocks.iter().map(|block| match block {
        CanonicalBlock::Heading(title) => format!("## {title}"),
        CanonicalBlock::Paragraph(text) => text.clone(),
        CanonicalBlock::Image { href, alt } => {
            let href = if href
                .chars()
                .any(|value| value.is_whitespace() || matches!(value, '(' | ')'))
            {
                format!("<{href}>")
            } else {
                href.clone()
            };
            format!("![{}]({href})", escape_markdown_alt(alt))
        }
    }));
    format!("{}\n", sections.join("\n\n"))
}

pub(crate) fn map_document_role(role: DocumentRole) -> RichSectionRole {
    match role {
        DocumentRole::Cover => RichSectionRole::Cover,
        DocumentRole::TitlePage => RichSectionRole::Titlepage,
        DocumentRole::Toc => RichSectionRole::Toc,
        DocumentRole::Illustration => RichSectionRole::Illustration,
        DocumentRole::Backmatter => RichSectionRole::Backmatter,
        DocumentRole::Content | DocumentRole::Notice => RichSectionRole::Content,
    }
}

pub(crate) fn build_rich_book_ast(
    metadata: &Metadata,
    layout: LayoutHints,
    section_blocks: &[(String, DocumentRole, Vec<CanonicalBlock>)],
    deduped_blocks: &[CanonicalBlock],
    resources: &[ImportedEpubResource],
) -> RichBookAst {
    let default_writing_mode = layout.writing_mode.unwrap_or_else(|| {
        if layout.page_progression == PageProgression::Rtl {
            BookWritingMode::VerticalRl
        } else {
            BookWritingMode::HorizontalTb
        }
    });

    let dim_map: HashMap<String, (Option<u32>, Option<u32>)> = resources
        .iter()
        .map(|r| (r.href.to_ascii_lowercase(), (r.width, r.height)))
        .collect();

    // 将全局去重后的 CanonicalBlock 按原始分节边界归属回各 RichSectionNode，
    // 保证 RichBookAst 的文本序列与 serialize_markdown -> compile_analysis_text 逐字符一致。
    let mut section_cursor = 0usize;
    let mut block_in_section = 0usize;
    let mut grouped: Vec<(String, DocumentRole, Vec<CanonicalBlock>)> = section_blocks
        .iter()
        .map(|(path, role, _)| (path.clone(), *role, Vec::new()))
        .collect();

    for block in deduped_blocks {
        let mut placed = false;
        while section_cursor < section_blocks.len() {
            let list = &section_blocks[section_cursor].2;
            if let Some(pos) = list[block_in_section..].iter().position(|b| b == block) {
                grouped[section_cursor].2.push(block.clone());
                block_in_section += pos + 1;
                placed = true;
                break;
            }
            section_cursor += 1;
            block_in_section = 0;
        }
        if !placed {
            if let Some(last) = grouped.last_mut() {
                last.2.push(block.clone());
            } else {
                grouped.push(("body".to_string(), DocumentRole::Content, vec![block.clone()]));
            }
        }
    }

    let mut block_seq = 0usize;
    let mut img_seq = 0usize;
    let mut sections: Vec<RichSectionNode> = Vec::new();
    for (sec_idx, (spine_path, role, items)) in grouped.into_iter().enumerate() {
        if items.is_empty() {
            continue;
        }
        let section_id = format!("section-{}", sec_idx + 1);
        let mut rich_blocks = Vec::with_capacity(items.len());
        for item in items {
            block_seq += 1;
            let block_id = format!("block-{block_seq}");
            match item {
                CanonicalBlock::Heading(title) => {
                    let inlines = parse_inline_ruby_runs(&title);
                    rich_blocks.push(RichBlockNode::Heading {
                        id: block_id,
                        level: 2,
                        char_range: [0, 0],
                        inlines,
                        style: None,
                        anchor_ids: None,
                    });
                }
                CanonicalBlock::Paragraph(text) => {
                    let inlines = parse_inline_ruby_runs(&text);
                    rich_blocks.push(RichBlockNode::Paragraph {
                        id: block_id,
                        char_range: [0, 0],
                        inlines,
                        style: None,
                        anchor_ids: None,
                    });
                }
                CanonicalBlock::Image { href, alt } => {
                    img_seq += 1;
                    let (width, height) = dim_map
                        .get(&href.to_ascii_lowercase())
                        .copied()
                        .unwrap_or((None, None));
                    let layout = if matches!(role, DocumentRole::Cover | DocumentRole::Illustration)
                    {
                        FigureLayout::FullPage
                    } else {
                        FigureLayout::Single
                    };
                    rich_blocks.push(RichBlockNode::Figure {
                        id: block_id,
                        char_offset: 0,
                        layout,
                        images: vec![RichImageRef {
                            id: format!("img-{img_seq}"),
                            src: href,
                            alt,
                            width,
                            height,
                        }],
                        caption: None,
                    });
                }
            }
        }
        sections.push(RichSectionNode {
            id: section_id,
            spine_path: Some(spine_path),
            role: map_document_role(role),
            char_range: [0, 0],
            writing_mode_override: None,
            blocks: rich_blocks,
        });
    }

    let mut cursor = RichAstCursor::new();
    let _ = cursor.assign_sections(&mut sections);
    let total_prepared_chars = cursor.offset();

    let mut toc: Vec<RichTocNode> = Vec::new();
    let mut toc_idx = 0usize;
    for section in &sections {
        for block in &section.blocks {
            if let RichBlockNode::Heading {
                id,
                level,
                char_range,
                inlines,
                ..
            } = block
            {
                let title = collect_plain_inline_title(inlines);
                if title.is_empty() || is_toc_title(&title) {
                    continue;
                }
                toc_idx += 1;
                toc.push(RichTocNode {
                    id: format!("toc-{toc_idx}"),
                    title,
                    level: *level,
                    section_id: section.id.clone(),
                    target_block_id: Some(id.clone()),
                    char_offset: char_range[0],
                    children: Vec::new(),
                });
            }
        }
    }

    RichBookAst {
        schema: RICH_AST_SCHEMA.to_string(),
        book_id: None,
        publication: RichPublicationMeta {
            title: metadata.title.clone(),
            author: metadata.author.clone(),
            language: metadata.language.clone(),
            page_progression: layout.page_progression,
            default_writing_mode,
            rendition_layout: layout.rendition_layout,
        },
        total_prepared_chars,
        toc,
        sections,
    }
}

pub(crate) fn finalize_imported_book(
    source_name: &str,
    metadata: Metadata,
    layout: LayoutHints,
    section_blocks: &[(String, DocumentRole, Vec<CanonicalBlock>)],
    mut blocks: Vec<CanonicalBlock>,
    resources: Vec<ImportedEpubResource>,
    warnings: Vec<String>,
) -> ImportedEpub {
    normalize_blocks(&mut blocks);
    let chapter_titles = extract_chapter_titles(&blocks);
    let markdown = serialize_markdown(&metadata, &chapter_titles, &blocks);
    let rich_ast = build_rich_book_ast(&metadata, layout, section_blocks, &blocks, &resources);
    ImportedEpub {
        source_name: source_name.to_string(),
        title: metadata.title,
        author: metadata.author,
        date: metadata.date,
        language: metadata.language,
        description: metadata.description,
        publisher: metadata.publisher,
        markdown,
        chapter_titles,
        resources,
        warnings,
        rich_ast,
    }
}

fn collect_plain_inline_title(inlines: &[RichInlineNode]) -> String {
    let mut out = String::new();
    for node in inlines {
        match node {
            RichInlineNode::Text { text, .. } => out.push_str(text),
            RichInlineNode::Ruby { runs, .. } => {
                for run in runs {
                    out.push_str(&run.base);
                }
            }
            RichInlineNode::Mark { children, .. } | RichInlineNode::Link { children, .. } => {
                out.push_str(&collect_plain_inline_title(children));
            }
            RichInlineNode::LineBreak { .. } | RichInlineNode::InlineImage { .. } => {}
        }
    }
    out.trim().to_string()
}

pub(crate) fn image_media_type(path: &str) -> Option<&'static str> {
    let extension = path.rsplit('.').next()?.to_ascii_lowercase();
    match extension.as_str() {
        "jpeg" | "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        _ => None,
    }
}

/// 根据字节头识别常见内嵌图片格式及默认扩展名。
pub(crate) fn image_media_type_from_bytes(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(("image/png", "png"));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    if bytes.starts_with(b"BM") && bytes.len() >= 14 {
        return Some(("image/bmp", "bmp"));
    }
    let head = bytes
        .get(..256)
        .unwrap_or(bytes)
        .iter()
        .copied()
        .take_while(|b| *b != 0)
        .collect::<Vec<_>>();
    if let Ok(text) = std::str::from_utf8(&head) {
        let trimmed = text.trim_start_matches('\u{feff}').trim_start();
        if trimmed.starts_with("<svg")
            || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return Some(("image/svg+xml", "svg"));
        }
    }
    None
}

/// 将任意编码的文本字节解码为 UTF-8 字符串，支持 BOM、UTF-8、Shift_JIS、EUC-JP 与 Windows-1252。
pub(crate) fn decode_text_bytes(bytes: &[u8], encoding_hint: Option<&str>) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    if let Some(hint) = encoding_hint.and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes())) {
        let (decoded, _, had_errors) = hint.decode(bytes);
        if !had_errors || hint == encoding_rs::WINDOWS_1252 {
            return decoded.into_owned();
        }
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    // 对未知编码的日文纯文本或旧式 HTML 自动比较 Shift_JIS 与 EUC-JP。
    let (sjis, _, sjis_err) = encoding_rs::SHIFT_JIS.decode(bytes);
    let (euc, _, euc_err) = encoding_rs::EUC_JP.decode(bytes);
    if !sjis_err && euc_err {
        return sjis.into_owned();
    }
    if !euc_err && sjis_err {
        return euc.into_owned();
    }
    if japanese_char_score(&sjis) >= japanese_char_score(&euc) {
        sjis.into_owned()
    } else {
        euc.into_owned()
    }
}

fn japanese_char_score(text: &str) -> isize {
    let mut score = 0isize;
    for ch in text.chars().take(4096) {
        match ch {
            '\u{FFFD}' => score -= 10,
            '\u{3040}'..='\u{30FF}' => score += 3, // 平假名与片假名
            '\u{4E00}'..='\u{9FFF}' => score += 1, // 常用汉字
            _ => {}
        }
    }
    score
}

pub(crate) fn token_list(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(|character: char| {
            character.is_whitespace() || matches!(character, '/' | '\\' | '.' | '_' | '-')
        })
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
        .collect()
}

pub(crate) fn normalize_spaced_title(input: &str) -> String {
    let trimmed = input.trim();
    let characters = trimmed.chars().collect::<Vec<_>>();
    let visible = characters
        .iter()
        .enumerate()
        .filter(|(_, character)| !character.is_whitespace())
        .collect::<Vec<_>>();
    if visible.len() < 3 {
        return trimmed.to_string();
    }
    let spaced_boundaries = visible
        .windows(2)
        .filter(|pair| {
            characters[pair[0].0 + 1..pair[1].0]
                .iter()
                .all(|value| value.is_whitespace())
        })
        .filter(|pair| pair[1].0 > pair[0].0 + 1)
        .count();
    if spaced_boundaries >= 2 && spaced_boundaries * 2 >= visible.len() - 1 {
        visible
            .into_iter()
            .map(|(_, character)| *character)
            .collect()
    } else {
        trimmed.to_string()
    }
}

/// 判断字符是否为需要剥离的零宽或不可见格式控制字符。
fn is_invisible_format_char(character: char) -> bool {
    matches!(character, '\u{200B}'..='\u{200F}' | '\u{FEFF}' | '\u{00AD}')
}

/// 判断字符是否为非 ASCII 空白（不含全角空格 `\u{3000}`）。
fn is_non_ascii_space(character: char) -> bool {
    matches!(
        character,
        '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}'
    )
}

pub(crate) fn normalize_inline_text(input: &str) -> String {
    let mut collapsed = String::new();
    let mut pending_space = false;
    let mut pending_non_ascii_space: Option<(char, usize)> = None;

    let flush_non_ascii_space =
        |collapsed: &mut String, pending_non_ascii_space: &mut Option<(char, usize)>| {
            if let Some((ch, count)) = pending_non_ascii_space.take() {
                if ch == '\u{3000}' {
                    // 连续 2 个及以上全角空格折叠为单个全角空格，保留单全角缩进。
                    if !collapsed.ends_with('\u{3000}') {
                        collapsed.push('\u{3000}');
                    }
                } else if count >= 2 {
                    // 连续 2 个及以上非 ASCII 空白折叠为单个空格。
                    if !collapsed.ends_with(' ') && !collapsed.ends_with('\u{3000}') {
                        collapsed.push(' ');
                    }
                } else {
                    // 单个 `\u{00A0}` 保持原字符以兼容既有实体解析契约；其余窄空白归一化为单个空格。
                    let emitted = if ch == '\u{00A0}' { '\u{00A0}' } else { ' ' };
                    if !collapsed.ends_with(emitted) {
                        collapsed.push(emitted);
                    }
                }
            }
        };

    for character in input.replace('…', "...").chars() {
        if is_invisible_format_char(character) {
            continue;
        }
        if character == '\u{3000}' {
            pending_space = false;
            match pending_non_ascii_space {
                Some(('\u{3000}', ref mut count)) => *count += 1,
                _ => {
                    flush_non_ascii_space(&mut collapsed, &mut pending_non_ascii_space);
                    pending_non_ascii_space = Some(('\u{3000}', 1));
                }
            }
            continue;
        }
        if is_non_ascii_space(character) {
            pending_space = false;
            match pending_non_ascii_space {
                Some((ch, ref mut count)) if ch != '\u{3000}' => *count += 1,
                _ => {
                    flush_non_ascii_space(&mut collapsed, &mut pending_non_ascii_space);
                    pending_non_ascii_space = Some((character, 1));
                }
            }
            continue;
        }
        if character.is_ascii_whitespace() {
            if let Some((ch, ref mut count)) = pending_non_ascii_space {
                if ch != '\u{3000}' {
                    // 非 ASCII 空白与 ASCII 空白相邻出现时合并为单个空格。
                    *count += 1;
                    continue;
                }
                flush_non_ascii_space(&mut collapsed, &mut pending_non_ascii_space);
                continue;
            }
            pending_space = !collapsed.is_empty();
            continue;
        }
        flush_non_ascii_space(&mut collapsed, &mut pending_non_ascii_space);
        if pending_space {
            let previous = collapsed.chars().next_back();
            // 保留 ASCII 词间空格，以及 ASCII 标点/闭括号与后续 ASCII 字母数字/开括号间的空格。
            let keep_space = previous.is_some_and(|value| {
                value.is_ascii_alphanumeric()
                    || matches!(value, '.' | ',' | ':' | ';' | '!' | '?' | ')' | ']')
            }) && (character.is_ascii_alphanumeric()
                || matches!(character, '(' | '['));
            if keep_space {
                collapsed.push(' ');
            }
            pending_space = false;
        }
        collapsed.push(character);
    }
    flush_non_ascii_space(&mut collapsed, &mut pending_non_ascii_space);
    collapsed
}

pub(crate) fn normalize_ruby_segment(input: &str) -> String {
    normalize_inline_text(input).trim().to_string()
}

pub(crate) fn normalize_paragraph(input: &str) -> String {
    normalize_inline_text(input)
        .trim_matches(|character: char| {
            character.is_ascii_whitespace() || is_non_ascii_space(character)
        })
        .to_string()
}

pub(crate) fn parts_text(parts: &[InlinePart]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            InlinePart::Text(value) => Some(value.as_str()),
            _ => None,
        })
        .collect()
}

pub(crate) fn heading_equivalent(left: &str, right: &str) -> bool {
    normalize_heading_key(left) == normalize_heading_key(right)
}

pub(crate) fn normalize_heading_key(value: &str) -> String {
    static RUBY: OnceLock<Regex> = OnceLock::new();
    static DASH: OnceLock<Regex> = OnceLock::new();
    let without_ruby = RUBY
        .get_or_init(|| Regex::new(r"《[^》]+》").unwrap())
        .replace_all(value, "");
    let normalized_dashes = DASH
        .get_or_init(|| Regex::new(r"[-‐‑‒–—―─━]+").unwrap())
        .replace_all(&without_ruby, "-");
    normalized_dashes
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

pub(crate) fn looks_like_chapter_title(title: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(
                r"(?i)(序章|終章|間章|外伝|付録|おまけ|あとがき|プロローグ|エピローグ|最終話|第[0-9０-９一二三四五六七八九十百]+[章話部節回]|^[0-9０-９一二三四五六七八九十百]+章|chapter|prologue|epilogue|afterword)",
            )
            .unwrap()
        })
        .is_match(title)
}

pub(crate) fn is_structural_navigation_title(title: &str) -> bool {
    matches!(
        normalize_heading_key(title).as_str(),
        "目次"
            | "もくじ"
            | "contents"
            | "tableofcontents"
            | "表紙"
            | "cover"
            | "扉"
            | "扉絵"
            | "titlepage"
            | "frontispiece"
            | "本文"
            | "start"
            | "beginreading"
    )
}

pub(crate) fn is_toc_title(title: &str) -> bool {
    matches!(
        normalize_heading_key(title).as_str(),
        "目次" | "もくじ" | "contents" | "tableofcontents"
    )
}

pub(crate) fn is_colophon_title(title: &str) -> bool {
    matches!(normalize_heading_key(title).as_str(), "奥付" | "colophon")
}

pub(crate) fn is_presentation_image(classes: &[String]) -> bool {
    let has = |value: &str| classes.iter().any(|class| class == value);
    (has("gaiji") && has("line"))
        || (has("keep") && has("space"))
        || has("spacer")
        || has("separator")
}

pub(crate) fn is_external_reference(reference: &str) -> bool {
    let lower = reference.trim().to_ascii_lowercase();
    lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("data:")
        || lower.starts_with("javascript:")
}

pub(crate) fn escape_yaml(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

pub(crate) fn escape_markdown_alt(value: &str) -> String {
    value.replace('\\', "\\\\").replace(']', "\\]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_inline_text_strips_invisible_collapses_spaces_and_preserves_ascii_punct_spaces() {
        // 清理零宽与控制字符
        assert_eq!(
            normalize_inline_text("彼\u{200B}は\u{200C}歩\u{200D}\u{200E}\u{200F}\u{FEFF}い\u{00AD}た。"),
            "彼は歩いた。"
        );
        // 折叠连续 2+ 全角空格并保留单个全角缩进
        assert_eq!(
            normalize_paragraph("\u{3000}\u{3000}\u{3000}本文\u{3000}\u{3000}続き"),
            "\u{3000}本文\u{3000}続き"
        );
        // 保留单个 \u{00A0}，折叠连续非 ASCII 空白
        assert_eq!(normalize_inline_text("A\u{00A0}B"), "A\u{00A0}B");
        assert_eq!(normalize_inline_text("A\u{00A0}\u{00A0}B"), "A B");
        assert_eq!(normalize_inline_text("A\u{2009}\u{2009}B"), "A B");
        // ASCII 标点/括号后的空格保留
        assert_eq!(normalize_inline_text("Mr. Smith"), "Mr. Smith");
        assert_eq!(
            normalize_inline_text("Chapter 1: Intro"),
            "Chapter 1: Intro"
        );
        assert_eq!(normalize_inline_text("(a) b"), "(a) b");
        assert_eq!(
            normalize_inline_text("[1] note; next, ok (yes)"),
            "[1] note; next, ok (yes)"
        );
        // 保持省略号替换且不在日文换行处插入空格
        assert_eq!(normalize_inline_text("彼は…\n歩いた。"), "彼は...歩いた。");
    }
}
