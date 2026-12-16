use crate::import::common::{
    decode_text_bytes, finalize_imported_book, normalize_inline_text, normalize_paragraph,
    normalize_spaced_title, push_heading, push_paragraph, CanonicalBlock, DocumentRole,
    ImportedEpub, ImportedEpubResource, LayoutHints, Metadata,
};
use regex::Regex;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Fb2ImportError {
    #[error("FB2 XML 解析失败：{0}")]
    Xml(#[from] roxmltree::Error),
}

/// 从 FictionBook 2.0 (`.fb2`) 字节流解析书籍。
pub fn import_fb2_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> Result<ImportedEpub, Fb2ImportError> {
    let hint = detect_xml_encoding(bytes);
    let xml = decode_text_bytes(bytes, hint.as_deref());
    let cleaned = strip_xml_decl(&xml);
    let doc = Document::parse(cleaned)?;

    let mut warnings = Vec::new();
    let binaries = extract_binaries(&doc, &mut warnings);
    let binary_map: HashMap<String, &ImportedEpubResource> = binaries
        .iter()
        .map(|res| (res.href.to_ascii_lowercase(), res))
        .collect();

    let metadata = extract_fb2_metadata(&doc, fallback_title);

    let mut blocks = Vec::new();
    let mut section_blocks = Vec::new();

    // 封面图
    if let Some(cover_href) = find_cover_href(&doc) {
        if let Some(res) = binary_map.get(&cover_href.to_ascii_lowercase()) {
            let img = CanonicalBlock::Image {
                href: res.href.clone(),
                alt: "封面".to_string(),
            };
            blocks.push(img.clone());
            section_blocks.push(("cover".to_string(), DocumentRole::Cover, vec![img]));
        }
    }

    let mut sec_idx = 0usize;
    for body in doc.descendants().filter(|n| n.has_tag_name("body")) {
        let is_notes = body.attribute("name") == Some("notes");
        let role = if is_notes {
            DocumentRole::Backmatter
        } else {
            DocumentRole::Content
        };
        for child in body.children().filter(|n| n.is_element()) {
            if child.has_tag_name("section") {
                extract_section(child, &binary_map, role, &mut sec_idx, &mut blocks, &mut section_blocks);
            } else {
                let mut local = Vec::new();
                render_fb2_block(child, &binary_map, &mut local);
                if !local.is_empty() {
                    sec_idx += 1;
                    blocks.extend(local.iter().cloned());
                    section_blocks.push((format!("section-{sec_idx}"), role, local));
                }
            }
        }
    }

    Ok(finalize_imported_book(
        source_name,
        metadata,
        LayoutHints::default(),
        &section_blocks,
        blocks,
        binaries,
        warnings,
    ))
}

fn extract_section(
    section: Node<'_, '_>,
    binary_map: &HashMap<String, &ImportedEpubResource>,
    role: DocumentRole,
    sec_idx: &mut usize,
    all_blocks: &mut Vec<CanonicalBlock>,
    section_blocks: &mut Vec<(String, DocumentRole, Vec<CanonicalBlock>)>,
) {
    let mut local = Vec::new();
    let mut sub_sections = Vec::new();
    for child in section.children().filter(|n| n.is_element()) {
        if child.has_tag_name("section") {
            sub_sections.push(child);
        } else {
            render_fb2_block(child, binary_map, &mut local);
        }
    }
    if !local.is_empty() {
        *sec_idx += 1;
        all_blocks.extend(local.iter().cloned());
        section_blocks.push((format!("section-{}", *sec_idx), role, local));
    }
    for sub in sub_sections {
        extract_section(sub, binary_map, role, sec_idx, all_blocks, section_blocks);
    }
}

fn render_fb2_block(
    node: Node<'_, '_>,
    binary_map: &HashMap<String, &ImportedEpubResource>,
    blocks: &mut Vec<CanonicalBlock>,
) {
    match node.tag_name().name() {
        "title" | "subtitle" => {
            let text = normalize_inline_text(&collect_node_text(node));
            if !text.is_empty() {
                push_heading(blocks, text);
            }
        }
        "p" | "v" | "text-author" => {
            let text = normalize_paragraph(&collect_node_text(node));
            if !text.is_empty() {
                push_paragraph(blocks, text);
            }
        }
        "poem" | "stanza" | "cite" | "epigraph" => {
            for child in node.children().filter(|n| n.is_element()) {
                render_fb2_block(child, binary_map, blocks);
            }
        }
        "image" => {
            if let Some(href) = image_href(node) {
                if let Some(res) = binary_map.get(&href.to_ascii_lowercase()) {
                    let alt = node.attribute("alt").unwrap_or("").trim().to_string();
                    blocks.push(CanonicalBlock::Image {
                        href: res.href.clone(),
                        alt,
                    });
                }
            }
        }
        _ => {}
    }
}

fn collect_node_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        if desc.is_text() {
            if let Some(t) = desc.text() {
                out.push_str(t);
            }
        } else if desc.has_tag_name("empty-line") || desc.has_tag_name("p") {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    out
}

fn image_href(node: Node<'_, '_>) -> Option<String> {
    let raw = node
        .attributes()
        .find(|attr| attr.name() == "href" || attr.name().ends_with(":href"))
        .map(|attr| attr.value())?;
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn find_cover_href(doc: &Document<'_>) -> Option<String> {
    doc.descendants()
        .find(|n| n.has_tag_name("coverpage"))
        .and_then(|cp| cp.descendants().find(|n| n.has_tag_name("image")))
        .and_then(image_href)
}

fn extract_fb2_metadata(doc: &Document<'_>, fallback_title: &str) -> Metadata {
    let title_info = doc.descendants().find(|n| n.has_tag_name("title-info"));
    let title = title_info
        .and_then(|ti| ti.children().find(|n| n.has_tag_name("book-title")))
        .map(|n| normalize_paragraph(&collect_node_text(n)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());

    let author = title_info
        .map(|ti| {
            ti.children()
                .filter(|n| n.has_tag_name("author"))
                .filter_map(|auth| {
                    let parts: Vec<String> = ["last-name", "first-name", "middle-name", "nickname"]
                        .iter()
                        .filter_map(|tag| {
                            auth.children()
                                .find(|c| c.has_tag_name(*tag))
                                .map(|c| collect_node_text(c).trim().to_string())
                                .filter(|s| !s.is_empty())
                        })
                        .collect();
                    if parts.is_empty() {
                        None
                    } else {
                        Some(parts.join(" "))
                    }
                })
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未知".to_string());

    let language = title_info
        .and_then(|ti| ti.children().find(|n| n.has_tag_name("lang")))
        .map(|n| collect_node_text(n).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());

    let date = title_info
        .and_then(|ti| ti.children().find(|n| n.has_tag_name("date")))
        .map(|n| collect_node_text(n).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未知".to_string());

    let description = title_info
        .and_then(|ti| ti.children().find(|n| n.has_tag_name("annotation")))
        .map(|n| normalize_paragraph(&collect_node_text(n)))
        .filter(|s| !s.is_empty());

    let publisher = doc
        .descendants()
        .find(|n| n.has_tag_name("publish-info"))
        .and_then(|pi| pi.children().find(|n| n.has_tag_name("publisher")))
        .map(|n| normalize_paragraph(&collect_node_text(n)))
        .filter(|s| !s.is_empty());

    Metadata {
        title: normalize_spaced_title(&title),
        author,
        date,
        language,
        description,
        publisher,
    }
}

fn extract_binaries(
    doc: &Document<'_>,
    warnings: &mut Vec<String>,
) -> Vec<ImportedEpubResource> {
    let mut resources = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("binary")) {
        let Some(id) = node.attribute("id").filter(|s| !s.is_empty()) else {
            continue;
        };
        let media_type = node
            .attribute("content-type")
            .unwrap_or("application/octet-stream")
            .to_string();
        let raw_b64: String = node
            .descendants()
            .filter(|d| d.is_text())
            .filter_map(|d| d.text())
            .collect();
        let Ok(bytes) = decode_base64(&raw_b64) else {
            warnings.push(format!("FB2 内嵌资源解码失败：{id}"));
            continue;
        };
        let dimensions = imagesize::blob_size(&bytes).ok();
        resources.push(ImportedEpubResource {
            href: id.to_string(),
            media_type,
            width: dimensions.map(|s| s.width as u32),
            height: dimensions.map(|s| s.height as u32),
            bytes,
        });
    }
    resources
}

fn decode_base64(input: &str) -> Result<Vec<u8>, ()> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            buf[count] = 0;
            count += 1;
            pad += 1;
        } else {
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(()),
            };
            buf[count] = val;
            count += 1;
        }
        if count == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad == 0 {
                out.push((buf[2] << 6) | buf[3]);
            }
            count = 0;
            pad = 0;
        }
    }
    Ok(out)
}

fn detect_xml_encoding(bytes: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)encoding\s*=\s*["']([A-Za-z0-9._-]+)["']"#).unwrap())
        .captures(&head)
        .map(|cap| cap[1].to_string())
}

fn strip_xml_decl(input: &str) -> &str {
    let mut trimmed = input.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("<?xml") {
        trimmed = trimmed
            .find("?>")
            .map(|end| trimmed[end + 2..].trim_start())
            .unwrap_or(trimmed);
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::rich_ast::validate_ast_coordinates;
    use crate::reader_markdown::compile_analysis_text;

    #[test]
    fn imports_fb2_sections_metadata_and_inline_image() {
        let fb2 = r#"<?xml version="1.0" encoding="utf-8"?>
        <FictionBook xmlns:l="http://www.w3.org/1999/xlink">
          <description><title-info>
            <author><first-name>夏目</first-name><last-name>漱石</last-name></author>
            <book-title>こころ</book-title>
            <lang>ja</lang>
          </title-info></description>
          <body>
            <section><title><p>上　先生と私</p></title><p>私はその人を常に先生と呼んでいた。</p></section>
          </body>
        </FictionBook>"#;
        let imported = import_fb2_from_bytes("kokoro.fb2", "fallback", fb2.as_bytes()).unwrap();
        assert_eq!(imported.title, "こころ");
        assert_eq!(imported.author, "漱石 夏目");
        assert_eq!(imported.chapter_titles, vec!["上　先生と私"]);
        assert!(imported.markdown.contains("私はその人を常に先生と呼んでいた。"));
        let analysis = compile_analysis_text(&imported.markdown);
        validate_ast_coordinates(&imported.rich_ast, &analysis).unwrap();
    }
}
