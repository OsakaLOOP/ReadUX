use crate::dictionary::html::{parse_fragment, HtmlElement, HtmlNode};
use crate::import::common::{
    append_inline_parts, decode_text_bytes, finalize_imported_book, is_external_reference,
    is_presentation_image, is_toc_title, normalize_inline_text, normalize_paragraph,
    normalize_ruby_segment, normalize_spaced_title, parts_text, push_heading, token_list,
    CanonicalBlock, DocumentRole, InlinePart, LayoutHints, Metadata,
};
use crate::import::rich_ast::{BookWritingMode, PageProgression, RenditionLayout};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub(crate) struct HtmlSectionInput {
    pub path: String,
    pub html: String,
    pub role_hint: Option<DocumentRole>,
    pub heading_hint: Option<String>,
}

pub(crate) struct HtmlExtraction {
    pub doc_title: Option<String>,
    pub writing_mode: Option<BookWritingMode>,
    pub page_progression: PageProgression,
    pub blocks: Vec<CanonicalBlock>,
    pub section_blocks: Vec<(String, DocumentRole, Vec<CanonicalBlock>)>,
}

/// 将任意 HTML/XHTML/MOBI-HTML 片段序列解析为规范块列表与分节边界。
pub(crate) fn extract_html_sections(
    sections: &[HtmlSectionInput],
    resolve_image: &dyn Fn(&HtmlElement) -> Option<(String, String)>,
    warnings: &mut Vec<String>,
) -> HtmlExtraction {
    let mut doc_title: Option<String> = None;
    let mut writing_mode: Option<BookWritingMode> = None;
    let mut page_progression = PageProgression::Default;
    let mut all_blocks = Vec::new();
    let mut section_blocks = Vec::new();

    for section in sections {
        let prepared = preprocess_mobi_html(&section.html);
        let root = parse_fragment(&prepared);

        if doc_title.is_none() {
            doc_title = find_html_title(&root);
        }
        if writing_mode.is_none() {
            writing_mode = detect_html_writing_mode(&root, &section.html);
        }
        if page_progression == PageProgression::Default
            && (writing_mode == Some(BookWritingMode::VerticalRl) || has_rtl_dir(&root))
        {
            page_progression = PageProgression::Rtl;
        }

        // 若单篇 HTML 内含 <mbp:pagebreak>（已标准化为 <hr class="mbp-pagebreak">），拆分为多节。
        let body = find_first_tag(&root, "body").unwrap_or(&root);
        let role = section.role_hint.unwrap_or_else(|| infer_html_role(body));
        if matches!(role, DocumentRole::Toc | DocumentRole::Notice) {
            continue;
        }

        let mut renderer = HtmlRenderer {
            resolve_image,
            warnings,
            chunks: vec![Vec::new()],
        };
        if let Some(heading) = section.heading_hint.as_deref() {
            let trimmed = heading.trim();
            if !trimmed.is_empty() && !is_toc_title(trimmed) {
                push_heading(renderer.current_chunk_mut(), trimmed.to_string());
            }
        }
        if matches!(role, DocumentRole::Cover | DocumentRole::Illustration) {
            renderer.collect_images_only(body);
        } else {
            renderer.render_mixed_children(&body.children);
        }

        let multi = renderer.chunks.len() > 1;
        for (idx, chunk) in renderer.chunks.into_iter().enumerate() {
            if chunk.is_empty() {
                continue;
            }
            all_blocks.extend(chunk.iter().cloned());
            let sec_path = if multi {
                format!("{}#part-{}", section.path, idx + 1)
            } else {
                section.path.clone()
            };
            section_blocks.push((sec_path, role, chunk));
        }
    }

    HtmlExtraction {
        doc_title,
        writing_mode,
        page_progression,
        blocks: all_blocks,
        section_blocks,
    }
}

/// 将独立 `.html` / `.htm` / `.xhtml` 文件字节解析为 `ImportedEpub`。
pub fn import_html_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> crate::import::common::ImportedEpub {
    let hint = detect_html_charset_hint(bytes);
    let html = decode_text_bytes(bytes, hint.as_deref());
    let mut warnings = Vec::new();
    let sections = vec![HtmlSectionInput {
        path: source_name.to_string(),
        html,
        role_hint: None,
        heading_hint: None,
    }];
    let extracted = extract_html_sections(
        &sections,
        &|el| {
            let src = el
                .attr("src")
                .or_else(|| el.attr("xlink:href"))
                .or_else(|| el.attr("href"))
                .unwrap_or("")
                .trim();
            if src.is_empty() || is_external_reference(src) {
                return None;
            }
            // 独立单文件 HTML 无外挂图片包时记录提示。
            Some((src.to_string(), image_alt(el)))
        },
        &mut warnings,
    );
    let title = extracted
        .doc_title
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());
    let metadata = Metadata {
        title: normalize_spaced_title(&title),
        author: "未知".to_string(),
        date: "未知".to_string(),
        language: "ja".to_string(),
        description: None,
        publisher: None,
    };
    let layout = LayoutHints {
        page_progression: extracted.page_progression,
        rendition_layout: RenditionLayout::Reflowable,
        writing_mode: extracted.writing_mode,
    };
    finalize_imported_book(
        source_name,
        metadata,
        layout,
        &extracted.section_blocks,
        extracted.blocks,
        Vec::new(),
        warnings,
    )
}

fn detect_html_charset_hint(bytes: &[u8]) -> Option<String> {
    let head_len = bytes.len().min(2048);
    let ascii_head = String::from_utf8_lossy(&bytes[..head_len]);
    static META_CHARSET: OnceLock<Regex> = OnceLock::new();
    let re = META_CHARSET.get_or_init(|| {
        Regex::new(r#"(?i)(?:charset|encoding)\s*=\s*["']?([A-Za-z0-9._-]+)"#).unwrap()
    });
    re.captures(&ascii_head).map(|cap| cap[1].to_string())
}

fn preprocess_mobi_html(raw: &str) -> String {
    static PAGEBREAK: OnceLock<Regex> = OnceLock::new();
    static SELF_CLOSE_IMG: OnceLock<Regex> = OnceLock::new();
    let step1 = PAGEBREAK
        .get_or_init(|| Regex::new(r"(?i)<\s*mbp:pagebreak\b[^>]*>").unwrap())
        .replace_all(raw, r#"<hr class="mbp-pagebreak"/>"#);
    SELF_CLOSE_IMG
        .get_or_init(|| Regex::new(r"(?i)<\s*image\b([^>]*)>").unwrap())
        .replace_all(&step1, |cap: &regex::Captures<'_>| {
            let attrs = &cap[1];
            if attrs.trim_end().ends_with('/') {
                cap[0].to_string()
            } else {
                format!("<image{attrs}/>")
            }
        })
        .into_owned()
}

fn find_first_tag<'a>(root: &'a HtmlElement, tag: &str) -> Option<&'a HtmlElement> {
    if root.name == tag {
        return Some(root);
    }
    for child in &root.children {
        if let HtmlNode::Element(el) = child {
            if let Some(found) = find_first_tag(el, tag) {
                return Some(found);
            }
        }
    }
    None
}

fn find_html_title(root: &HtmlElement) -> Option<String> {
    let head = find_first_tag(root, "head")?;
    let title = find_first_tag(head, "title")?;
    let text = normalize_paragraph(&title.text());
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn has_rtl_dir(root: &HtmlElement) -> bool {
    find_first_tag(root, "html")
        .and_then(|el| el.attr("dir"))
        .is_some_and(|dir| dir.eq_ignore_ascii_case("rtl"))
        || find_first_tag(root, "body")
            .and_then(|el| el.attr("dir"))
            .is_some_and(|dir| dir.eq_ignore_ascii_case("rtl"))
}

fn detect_html_writing_mode(root: &HtmlElement, raw: &str) -> Option<BookWritingMode> {
    let mut styles = Vec::new();
    root.all_by_name("style", &mut styles);
    for style in styles {
        let lower = style.text().to_ascii_lowercase();
        if lower.contains("writing-mode: vertical-rl") || lower.contains("writing-mode:vertical-rl")
        {
            return Some(BookWritingMode::VerticalRl);
        }
        if lower.contains("writing-mode: horizontal-tb")
            || lower.contains("writing-mode:horizontal-tb")
        {
            return Some(BookWritingMode::HorizontalTb);
        }
    }
    let lower_raw = raw.to_ascii_lowercase();
    if lower_raw.contains("writing-mode: vertical-rl") || lower_raw.contains("writing-mode:vertical-rl")
    {
        return Some(BookWritingMode::VerticalRl);
    }
    None
}

fn infer_html_role(body: &HtmlElement) -> DocumentRole {
    let classes = token_list(body.attr("class"));
    let epub_type = token_list(body.attr("epub:type").or_else(|| body.attr("type")));
    let mut signals = classes;
    signals.extend(epub_type);
    let joined = signals.join(" ");
    let text_len = normalize_inline_text(&body.text()).chars().count();
    let mut imgs = Vec::new();
    body.all_by_name("img", &mut imgs);
    let mut svg_imgs = Vec::new();
    body.all_by_name("image", &mut svg_imgs);
    let image_count = imgs.len() + svg_imgs.len();

    if (joined.contains("cover") || joined.contains("表紙")) && image_count > 0 {
        return DocumentRole::Cover;
    }
    if (joined.contains("caution") || joined.contains("copyright")) && text_len < 2_000 {
        return DocumentRole::Notice;
    }
    if joined.contains("colophon") || joined.contains("奥付") {
        return DocumentRole::Backmatter;
    }
    if image_count > 0 && text_len == 0 {
        return DocumentRole::Illustration;
    }
    DocumentRole::Content
}

struct HtmlRenderer<'a> {
    resolve_image: &'a dyn Fn(&HtmlElement) -> Option<(String, String)>,
    warnings: &'a mut Vec<String>,
    chunks: Vec<Vec<CanonicalBlock>>,
}

impl HtmlRenderer<'_> {
    fn current_chunk_mut(&mut self) -> &mut Vec<CanonicalBlock> {
        if self.chunks.is_empty() {
            self.chunks.push(Vec::new());
        }
        self.chunks.last_mut().unwrap()
    }

    fn split_chunk(&mut self) {
        if self.chunks.last().is_some_and(|c| !c.is_empty()) {
            self.chunks.push(Vec::new());
        }
    }

    fn collect_images_only(&mut self, el: &HtmlElement) {
        if el.name == "img" || el.name == "image" {
            let parts = self.render_image(el);
            append_inline_parts(self.current_chunk_mut(), parts);
            return;
        }
        for child in &el.children {
            if let HtmlNode::Element(child_el) = child {
                self.collect_images_only(child_el);
            }
        }
    }

    fn render_mixed_children(&mut self, children: &[HtmlNode]) {
        let mut inline_buf: Vec<InlinePart> = Vec::new();
        for child in children {
            let is_block = match child {
                HtmlNode::Element(el) => is_block_element_or_wrapper(el),
                HtmlNode::Text(_) => false,
            };
            if is_block {
                if !inline_buf.is_empty() {
                    let parts = std::mem::take(&mut inline_buf);
                    append_inline_parts(self.current_chunk_mut(), parts);
                }
                if let HtmlNode::Element(el) = child {
                    self.render_element(el);
                }
            } else {
                inline_buf.extend(self.render_inline(child));
            }
        }
        if !inline_buf.is_empty() {
            append_inline_parts(self.current_chunk_mut(), inline_buf);
        }
    }

    fn render_element(&mut self, el: &HtmlElement) {
        match el.name.as_str() {
            "script" | "style" | "noscript" | "nav" | "head" => {}
            "hr" => {
                if el.has_class("mbp-pagebreak") {
                    self.split_chunk();
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let parts = self.render_inline_children(el);
                let title = normalize_spaced_title(&parts_text(&parts));
                if !title.is_empty() {
                    push_heading(self.current_chunk_mut(), title);
                }
            }
            "p" | "li" | "blockquote" | "dt" | "dd" | "pre" => {
                // 部分 MOBI4/6 HTML 省略 </p> 闭合标签导致 <p> 内嵌套块级元素时，先聚合行内片段再处理子块。
                if contains_block_children(el) {
                    self.render_mixed_children(&el.children);
                } else {
                    let parts = self.render_inline_children(el);
                    append_inline_parts(self.current_chunk_mut(), parts);
                }
            }
            "img" | "image" => {
                let parts = self.render_image(el);
                append_inline_parts(self.current_chunk_mut(), parts);
            }
            "ruby" => {
                let parts = vec![InlinePart::Text(render_html_ruby(el))];
                append_inline_parts(self.current_chunk_mut(), parts);
            }
            _ => {
                if is_heading_like_container(el) && !contains_block_children(el) {
                    let parts = self.render_inline_children(el);
                    let title = normalize_spaced_title(&parts_text(&parts));
                    if !title.is_empty() {
                        push_heading(self.current_chunk_mut(), title);
                        return;
                    }
                }
                self.render_mixed_children(&el.children);
            }
        }
    }

    fn render_inline_children(&mut self, el: &HtmlElement) -> Vec<InlinePart> {
        el.children
            .iter()
            .flat_map(|child| self.render_inline(child))
            .collect()
    }

    fn render_inline(&mut self, node: &HtmlNode) -> Vec<InlinePart> {
        match node {
            HtmlNode::Text(text) => vec![InlinePart::Text(text.clone())],
            HtmlNode::Element(el) => match el.name.as_str() {
                "script" | "style" | "noscript" | "rp" | "rt" | "rtc" => Vec::new(),
                "br" => vec![InlinePart::Break],
                "hr" => {
                    if el.has_class("mbp-pagebreak") {
                        vec![InlinePart::Break]
                    } else {
                        Vec::new()
                    }
                }
                "ruby" => vec![InlinePart::Text(render_html_ruby(el))],
                "img" | "image" => self.render_image(el),
                _ => self.render_inline_children(el),
            },
        }
    }

    fn render_image(&mut self, el: &HtmlElement) -> Vec<InlinePart> {
        let alt = image_alt(el);
        let classes = token_list(el.attr("class"));
        if classes.iter().any(|c| c == "gaiji") && !alt.is_empty() {
            return vec![InlinePart::Text(alt)];
        }
        if alt.is_empty() && is_presentation_image(&classes) {
            return Vec::new();
        }
        if let Some((href, resolved_alt)) = (self.resolve_image)(el) {
            let final_alt = if resolved_alt.is_empty() {
                alt
            } else {
                resolved_alt
            };
            vec![InlinePart::Image {
                href,
                alt: final_alt,
            }]
        } else {
            if let Some(src) = el.attr("src").or_else(|| el.attr("href")) {
                if is_external_reference(src) {
                    self.warnings.push(format!("已跳过外部图片：{src}"));
                }
            }
            Vec::new()
        }
    }
}

pub(crate) fn image_alt(el: &HtmlElement) -> String {
    el.attr("alt")
        .or_else(|| el.attr("aria-label"))
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn is_block_tag_name(name: &str) -> bool {
    matches!(
        name,
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "section" | "article" | "main"
            | "blockquote" | "ul" | "ol" | "li" | "dl" | "dt" | "dd" | "pre" | "table" | "hr"
            | "script" | "style" | "noscript" | "nav" | "head"
    )
}

fn is_block_element_or_wrapper(el: &HtmlElement) -> bool {
    is_block_tag_name(el.name.as_str()) || contains_block_children(el)
}

fn contains_block_children(el: &HtmlElement) -> bool {
    el.children.iter().any(|child| match child {
        HtmlNode::Element(child_el) => is_block_element_or_wrapper(child_el),
        HtmlNode::Text(_) => false,
    })
}

fn is_heading_like_container(el: &HtmlElement) -> bool {
    if el.attr("role") == Some("heading") {
        return true;
    }
    token_list(el.attr("class"))
        .iter()
        .any(|c| matches!(c.as_str(), "chapter" | "heading" | "headline" | "title"))
}

fn render_html_ruby(ruby: &HtmlElement) -> String {
    let mut output = String::new();
    let mut base = String::new();
    for child in &ruby.children {
        match child {
            HtmlNode::Text(text) => base.push_str(text),
            HtmlNode::Element(el) => match el.name.as_str() {
                "rt" => {
                    let reading = normalize_inline_text(&el.text());
                    let base_text = normalize_ruby_segment(&base);
                    if !base_text.is_empty() {
                        output.push_str(&base_text);
                        if !reading.is_empty() {
                            output.push('《');
                            output.push_str(reading.trim());
                            output.push('》');
                        }
                    }
                    base.clear();
                }
                "rp" | "rtc" => {}
                "ruby" => base.push_str(&render_html_ruby(el)),
                _ => base.push_str(&plain_html_inline(el)),
            },
        }
    }
    output.push_str(&normalize_ruby_segment(&base));
    output
}

fn plain_html_inline(el: &HtmlElement) -> String {
    if matches!(el.name.as_str(), "rt" | "rp" | "rtc" | "script" | "style") {
        return String::new();
    }
    if el.name == "ruby" {
        return render_html_ruby(el);
    }
    let mut out = String::new();
    for child in &el.children {
        match child {
            HtmlNode::Text(text) => out.push_str(text),
            HtmlNode::Element(child_el) => out.push_str(&plain_html_inline(child_el)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::rich_ast::validate_ast_coordinates;
    use crate::reader_markdown::compile_analysis_text;

    #[test]
    fn extracts_ruby_pagebreaks_and_vertical_css_from_html() {
        let html = r#"<html><head><title>テスト小説</title><style>body { writing-mode: vertical-rl; }</style></head>
        <body><h1>序章</h1><p>彼は<ruby><rb>煙草</rb><rp>(</rp><rt>たばこ</rt><rp>)</rp></ruby>を吸う。<mbp:pagebreak><h1>第一章</h1><p>次の段落。</p></body></html>"#;
        let imported = import_html_from_bytes("novel.html", "fallback", html.as_bytes());
        assert_eq!(imported.title, "テスト小説");
        assert_eq!(imported.chapter_titles, vec!["序章", "第一章"]);
        assert!(imported.markdown.contains("煙草《たばこ》"));
        assert_eq!(
            imported.rich_ast.publication.default_writing_mode,
            BookWritingMode::VerticalRl
        );
        let analysis = compile_analysis_text(&imported.markdown);
        validate_ast_coordinates(&imported.rich_ast, &analysis).unwrap();
    }
}
