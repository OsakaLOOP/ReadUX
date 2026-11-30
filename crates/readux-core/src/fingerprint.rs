//! 段落级纯文本指纹（忽略排版差异）计算模块。
//!
//! - `para_sha256`：用于精确匹配云端/静态预推理资源，仅完全一致时消费。
//! - `para_simhash`：用于检测跨压制/修订版本的高相似段落，向用户发出重下或重提提醒。

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static HTML_RUBY_RT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<rt\b[^>]*>.*?</rt>|<rp\b[^>]*>.*?</rp>").unwrap());
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());
static AOZORA_OR_READUX_RUBY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[｜|]?([^｜|\n《》]+)《[^《》\n]+》").unwrap());

/// 单段标准化纯文本指纹结构。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParagraphFingerprint {
    /// 段落序号（从 0 开始）。
    pub para_index: usize,
    /// 在 `prepared.text` 或 `analysis_text` 中的 Unicode scalar 字符范围 `[start, end)`。
    pub char_range: [usize; 2],
    /// 标准化后纯文本字符数。
    pub norm_char_len: usize,
    /// 标准化纯文本的 SHA-256 小写十六进制摘要（用于精确匹配）。
    pub para_sha256: String,
    /// 基于滑动 3-gram 字符窗口的 64-bit SimHash（用于相似版本提醒）。
    pub para_simhash: u64,
}

/// 判断字符是否属于可忽略的纯排版/装饰符号（保留中日英核心文字与标点）。
#[inline]
fn is_ignorable_formatting_char(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(
            ch,
            '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202f}'
                | '\u{feff}'
                | '\u{3000}'
                | '｜'
                | '─'
                | '━'
                | '═'
                | '―'
                | '‐'
                | '‑'
                | '•'
                | '◦'
                | '▪'
                | '▫'
        )
}

/// 对单段文本执行忽略排版差异的纯文本标准化：
/// 1. 剥离 `<rt>`/`<rp>` 与通用 HTML 标签；
/// 2. 剥离 `漢字《かな》` / `｜漢字《かな》` 注音标记，仅保留基底文字；
/// 3. 执行 Unicode NFC 规范化并移除全部空白、控制符与排版装饰符。
pub fn normalize_paragraph_for_fingerprint(raw_para: &str) -> String {
    let without_rt = HTML_RUBY_RT.replace_all(raw_para, "");
    let without_tags = HTML_TAG.replace_all(&without_rt, "");
    let without_ruby = AOZORA_OR_READUX_RUBY.replace_all(&without_tags, "$1");
    without_ruby
        .nfc()
        .filter(|&ch| !is_ignorable_formatting_char(ch))
        .collect()
}

/// 计算标准化段落纯文本的 SHA-256 小写十六进制摘要。
pub fn para_sha256(normalized_para: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(normalized_para.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[inline]
fn hash_gram64(chars: &[char]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &ch in chars {
        let code = ch as u32 as u64;
        h ^= code & 0xff;
        h = h.wrapping_mul(0x100000001b3);
        h ^= (code >> 8) & 0xff;
        h = h.wrapping_mul(0x100000001b3);
        h ^= (code >> 16) & 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^= h >> 31;
    h
}

/// 基于滑动字符 2-gram + 3-gram（含汉字窗口加权 2）计算 64-bit SimHash。
pub fn para_simhash(normalized_para: &str) -> u64 {
    let chars: Vec<char> = normalized_para.chars().collect();
    if chars.is_empty() {
        return 0;
    }
    let mut weights = [0i32; 64];
    let add_feature = |weights: &mut [i32; 64], gram: &[char], w: i32| {
        let h = hash_gram64(gram);
        for (bit, slot) in weights.iter_mut().enumerate() {
            if (h >> bit) & 1 == 1 {
                *slot += w;
            } else {
                *slot -= w;
            }
        }
    };
    if chars.len() == 1 {
        add_feature(&mut weights, &chars, 1);
    } else {
        for window in chars.windows(2) {
            let has_kanji = window.iter().any(|&c| ('\u{4e00}'..='\u{9fff}').contains(&c));
            add_feature(&mut weights, window, if has_kanji { 2 } else { 1 });
        }
        for window in chars.windows(3) {
            let has_kanji = window.iter().any(|&c| ('\u{4e00}'..='\u{9fff}').contains(&c));
            add_feature(&mut weights, window, if has_kanji { 2 } else { 1 });
        }
    }
    let mut result = 0u64;
    for (bit, &w) in weights.iter().enumerate() {
        if w > 0 {
            result |= 1u64 << bit;
        }
    }
    result
}

/// 计算两个 64-bit SimHash 的汉明距离。
#[inline]
pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// 按自然段边界从分析正文/准备文本提取全部非空段落的 `para_sha256` 与 `para_simhash`。
pub fn compute_paragraph_fingerprints(text: &str) -> Vec<ParagraphFingerprint> {
    let mut result = Vec::new();
    let mut char_offset = 0usize;
    let mut para_index = 0usize;

    for raw_line in text.split('\n') {
        let line_chars = raw_line.chars().count();
        let norm = normalize_paragraph_for_fingerprint(raw_line);
        let norm_char_len = norm.chars().count();
        if norm_char_len > 0 {
            result.push(ParagraphFingerprint {
                para_index,
                char_range: [char_offset, char_offset + line_chars],
                norm_char_len,
                para_sha256: para_sha256(&norm),
                para_simhash: para_simhash(&norm),
            });
            para_index += 1;
        }
        char_offset += line_chars + 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_html_ruby_and_whitespace_formatting_differences() {
        let a = "<p>　<ruby>王塚真唯<rt>おうつかまい</rt></ruby>とだけは　目を合わせない。</p>";
        let b = "王塚真唯《おうつかまい》とだけは目を合わせない。";
        let na = normalize_paragraph_for_fingerprint(a);
        let nb = normalize_paragraph_for_fingerprint(b);
        assert_eq!(na, nb);
        assert_eq!(para_sha256(&na), para_sha256(&nb));
        assert_eq!(para_simhash(&na), para_simhash(&nb));
    }

    #[test]
    fn minor_edit_changes_sha256_but_keeps_simhash_close() {
        let v1 = normalize_paragraph_for_fingerprint(
            "放課後の踊り場で、彼女は静かに窓の外を見つめながら長い息を吐いた。",
        );
        let v2 = normalize_paragraph_for_fingerprint(
            "放課後の踊り場で、彼女は静かに窓の外を見つめながら深い息を吐いた。",
        );
        assert_ne!(para_sha256(&v1), para_sha256(&v2));
        let dist = hamming_distance(para_simhash(&v1), para_simhash(&v2));
        assert!(dist <= 8, "expected small hamming distance, got {dist}");
    }
}
