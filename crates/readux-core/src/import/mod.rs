pub mod common;
pub mod epub;
pub mod fb2;
pub mod html_doc;
pub mod mobi;
pub mod rich_ast;
pub mod text;

pub use common::{ImportedBook, ImportedEpub, ImportedEpubResource, ImportedResource};
use std::io::Cursor;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use thiserror::Error;

/// 支持导入的书籍源格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookFormat {
    Epub,
    Mobi,
    Azw3,
    Azw,
    Prc,
    Fb2,
    Html,
    Markdown,
    Txt,
}

impl BookFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            BookFormat::Epub => "epub",
            BookFormat::Mobi => "mobi",
            BookFormat::Azw3 => "azw3",
            BookFormat::Azw => "azw",
            BookFormat::Prc => "prc",
            BookFormat::Fb2 => "fb2",
            BookFormat::Html => "html",
            BookFormat::Markdown => "markdown",
            BookFormat::Txt => "txt",
        }
    }

    pub fn default_extension(self) -> &'static str {
        match self {
            BookFormat::Epub => "epub",
            BookFormat::Mobi => "mobi",
            BookFormat::Azw3 => "azw3",
            BookFormat::Azw => "azw",
            BookFormat::Prc => "prc",
            BookFormat::Fb2 => "fb2",
            BookFormat::Html => "html",
            BookFormat::Markdown => "md",
            BookFormat::Txt => "txt",
        }
    }
}

#[derive(Debug, Error)]
pub enum BookImportError {
    #[error("无法读取书籍文件：{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Epub(#[from] epub::EpubImportError),
    #[error("{0}")]
    Mobi(#[from] mobi::MobiImportError),
    #[error("{0}")]
    Fb2(#[from] fb2::Fb2ImportError),
    #[error("不支持的书籍格式：{0}")]
    UnsupportedFormat(String),
}

/// 根据文件名扩展名与文件魔数识别电子书格式。
pub fn detect_book_format(source_name: &str, bytes: &[u8]) -> Option<BookFormat> {
    let ext = source_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "epub" => return Some(BookFormat::Epub),
        "mobi" => return Some(BookFormat::Mobi),
        "azw3" => return Some(BookFormat::Azw3),
        "azw" => return Some(BookFormat::Azw),
        "prc" => return Some(BookFormat::Prc),
        "fb2" => return Some(BookFormat::Fb2),
        "html" | "htm" | "xhtml" => return Some(BookFormat::Html),
        "md" | "markdown" => return Some(BookFormat::Markdown),
        "txt" => return Some(BookFormat::Txt),
        _ => {}
    }

    // 扩展名缺失时回退到字节魔数嗅探。
    if bytes.starts_with(b"PK\x03\x04") {
        return Some(BookFormat::Epub);
    }
    if bytes.len() >= 68 {
        let tc = &bytes[60..68];
        if tc == b"BOOKMOBI" || tc == b"TEXtREAd" {
            return Some(BookFormat::Mobi);
        }
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    if head.contains("<fictionbook") {
        return Some(BookFormat::Fb2);
    }
    if head.contains("<html") || head.contains("<!doctype html") {
        return Some(BookFormat::Html);
    }
    None
}

/// 从任意格式字节流解析电子书（桌面端与 WASM 端共用入口）。
pub fn import_book_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> Result<(BookFormat, ImportedBook), BookImportError> {
    let format = detect_book_format(source_name, bytes).ok_or_else(|| {
        BookImportError::UnsupportedFormat(source_name.to_string())
    })?;
    let imported = match format {
        BookFormat::Epub => {
            epub::import_epub_from_reader(source_name, fallback_title, Cursor::new(bytes))?
        }
        BookFormat::Mobi | BookFormat::Azw3 | BookFormat::Azw | BookFormat::Prc => {
            mobi::import_mobi_from_bytes(source_name, fallback_title, bytes)?
        }
        BookFormat::Fb2 => fb2::import_fb2_from_bytes(source_name, fallback_title, bytes)?,
        BookFormat::Html => html_doc::import_html_from_bytes(source_name, fallback_title, bytes),
        BookFormat::Markdown => {
            text::import_markdown_from_bytes(source_name, fallback_title, bytes)
        }
        BookFormat::Txt => text::import_txt_from_bytes(source_name, fallback_title, bytes),
    };
    Ok((format, imported))
}

/// 从本机文件路径读取并解析支持的电子书格式。
#[cfg(not(target_arch = "wasm32"))]
pub fn import_book(path: impl AsRef<Path>) -> Result<(BookFormat, ImportedBook), BookImportError> {
    let path = path.as_ref();
    let source_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("未命名")
        .to_string();
    let fallback_title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("未命名")
        .to_string();
    let bytes = std::fs::read(path)?;
    import_book_from_bytes(&source_name, &fallback_title, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_by_extension_and_magic_bytes() {
        assert_eq!(detect_book_format("a.mobi", &[]), Some(BookFormat::Mobi));
        assert_eq!(detect_book_format("a.AZW3", &[]), Some(BookFormat::Azw3));
        assert_eq!(detect_book_format("a.azw", &[]), Some(BookFormat::Azw));
        assert_eq!(detect_book_format("a.prc", &[]), Some(BookFormat::Prc));
        assert_eq!(detect_book_format("a.fb2", &[]), Some(BookFormat::Fb2));
        assert_eq!(detect_book_format("a.html", &[]), Some(BookFormat::Html));
        assert_eq!(detect_book_format("a.txt", &[]), Some(BookFormat::Txt));
        assert_eq!(detect_book_format("a.md", &[]), Some(BookFormat::Markdown));

        let mut mobi_magic = vec![0u8; 78];
        mobi_magic[60..68].copy_from_slice(b"BOOKMOBI");
        assert_eq!(detect_book_format("unknown", &mobi_magic), Some(BookFormat::Mobi));
    }
}
