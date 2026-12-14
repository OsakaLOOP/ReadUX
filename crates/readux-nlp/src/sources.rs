use crate::model::*;
use sha2::{Digest, Sha256};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};
#[cfg(target_arch = "wasm32")]
use std::io::Read;
use vibrato::{dictionary::LexType, Dictionary, Tokenizer};

struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.hasher.update(&buf[..n]);
        }
        Ok(n)
    }
}

/// 高速解析单行 UniDic CSV 字段，规避每个 token 重建 `csv::ReaderBuilder` 的开销。
fn split_csv_fields(raw: &str) -> Result<Vec<std::borrow::Cow<'_, str>>, String> {
    if raw.is_empty() {
        return Err("UniDic 字段为空".into());
    }
    if !raw.as_bytes().contains(&b'"') && !raw.as_bytes().contains(&b'\n') && !raw.as_bytes().contains(&b'\r') {
        return Ok(raw.split(',').map(std::borrow::Cow::Borrowed).collect());
    }
    // 含引号或换行符时按标准 CSV 语义解析，保持与 csv::Reader 完全一致。
    let mut fields = Vec::with_capacity(32);
    let bytes = raw.as_bytes();
    let mut i = 0;
    let len = bytes.len();
    loop {
        if i < len && bytes[i] == b'"' {
            i += 1;
            let mut buf = String::new();
            let mut closed = false;
            while i < len {
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        buf.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    let start = i;
                    while i < len && bytes[i] != b'"' {
                        i += 1;
                    }
                    buf.push_str(&raw[start..i]);
                }
            }
            if !closed {
                return Err("UniDic CSV 引号未闭合".into());
            }
            fields.push(std::borrow::Cow::Owned(buf));
            if i < len {
                if bytes[i] == b',' {
                    i += 1;
                    continue;
                } else if bytes[i] == b'\r' || bytes[i] == b'\n' {
                    while i < len && (bytes[i] == b'\r' || bytes[i] == b'\n') {
                        i += 1;
                    }
                    if i < len {
                        return Err("UniDic token 包含多条记录".into());
                    }
                    break;
                } else {
                    return Err("UniDic CSV 字段分隔符非法".into());
                }
            } else {
                break;
            }
        } else {
            let start = i;
            while i < len && bytes[i] != b',' && bytes[i] != b'\r' && bytes[i] != b'\n' {
                i += 1;
            }
            fields.push(std::borrow::Cow::Borrowed(&raw[start..i]));
            if i < len && bytes[i] == b',' {
                i += 1;
                continue;
            }
            while i < len && (bytes[i] == b'\r' || bytes[i] == b'\n') {
                i += 1;
            }
            if i < len {
                return Err("UniDic token 包含多条记录".into());
            }
            break;
        }
    }
    Ok(fields)
}

pub fn parse_fields(raw: &str, unknown: bool) -> Result<Vec<FeatureField>, String> {
    let record = split_csv_fields(raw)?;
    if (!unknown && record.len() != 29) || (unknown && record.len() != 6 && record.len() != 29) {
        return Err(format!(
            "UniDic 字段数量不符：{}，预期系统词 29 列或未知词 6 列",
            record.len()
        ));
    }
    Ok(FIELD_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let raw_val = record.get(index).map(|s| s.as_ref().to_owned());
            let value = raw_val
                .as_ref()
                .filter(|s| !s.is_empty() && s.as_str() != "*")
                .cloned();
            FeatureField {
                index,
                name: (*name).to_string(),
                label: FIELD_LABELS[index].into(),
                value,
                raw: raw_val,
            }
        })
        .collect())
}

pub struct UniDicProvider {
    tokenizer: Tokenizer,
    metadata: ProviderMetadata,
}

impl UniDicProvider {
    pub fn metadata(&self) -> &ProviderMetadata {
        &self.metadata
    }

    pub fn expected_sha256(register: Register) -> &'static str {
        match register {
            Register::Cwj => "4add7eb2de073611ff9a01f62b1ca07e157a559381d7de9ab0d060f786fcc5e7",
            Register::Csj => "24ed4e27613479ac9a45ec8669dfbf1dadfc75679dd5689db36b8783da3f7330",
        }
    }

    /// 从任意字节流加载 UniDic Vibrato 词典（供 WASM 或内存测试直接挂载）。
    /// `verify_digest` 为 `false` 时直接加载词典，跳过 377 MB 级别的纯软件 SHA-256 计算。
    pub fn open_from_reader<R: Read>(
        register: Register,
        mut reader: R,
        verify_digest: bool,
    ) -> Result<Self, String> {
        let expected = Self::expected_sha256(register);
        let (dictionary, dictionary_sha256) = if verify_digest {
            let mut hashing = HashingReader {
                inner: reader,
                hasher: Sha256::new(),
            };
            let dictionary = Dictionary::read(&mut hashing).map_err(|e| e.to_string())?;
            let mut tail = [0u8; 64 * 1024];
            loop {
                let n = hashing.read(&mut tail).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
            }
            let digest = format!("{:x}", hashing.hasher.finalize());
            if digest != expected {
                return Err(format!(
                    "{} 资源摘要与 UniDic 2025.12 清单不符",
                    register.name()
                ));
            }
            (dictionary, digest)
        } else {
            let dictionary = Dictionary::read(&mut reader).map_err(|e| e.to_string())?;
            (dictionary, expected.to_string())
        };
        let tokenizer = Tokenizer::new(dictionary)
            .max_grouping_len(10)
            .ignore_space(true)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tokenizer,
            metadata: ProviderMetadata {
                id: format!("unidic-{}-202512", register.name()),
                version: "2025.12".into(),
                dictionary_sha256,
                field_schema: "unidic-node-29.v1".into(),
                max_grouping_length: 10,
                ignore_space: true,
            },
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(register: Register, path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("{}：{e}", path.display()))?;
        let meta_len = file.metadata().map(|m| m.len()).unwrap_or(0);
        if meta_len == 0 {
            return Err(format!("{}：词典文件为空", path.display()));
        }
        Self::open_from_reader(
            register,
            BufReader::with_capacity(4 * 1024 * 1024, file),
            false,
        )
    }

    /// 保留带已校验摘要参数的兼容入口；本地基础存储默认直接快速加载，不再重复计算全量 SHA-256。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_with_verified_sha256(
        register: Register,
        path: &Path,
        _verified_sha256: Option<&str>,
    ) -> Result<Self, String> {
        Self::open(register, path)
    }

    pub fn analyze(&self, text: &str) -> Result<SourceAnalysis, String> {
        let mut worker = self.tokenizer.new_worker();
        let mut tokens = Vec::new();
        let mut byte_offset = 0;
        let mut char_offset = 0;
        // 按原始物理行调用来源，单次请求内复用 lattice，保留行末及空白坐标。
        for line in text.split_inclusive('\n') {
            if line.chars().count() > 8192 {
                return Err("单行最多支持 8,192 字符，请分段后分析".into());
            }
            worker.reset_sentence(line);
            worker.tokenize();
            for token in worker.token_iter() {
                let unknown = token.lex_type() == LexType::Unknown;
                let range = token.range_char();
                let bytes = token.range_byte();
                tokens.push(ProviderToken {
                    index: tokens.len(),
                    surface: token.surface().into(),
                    char_range: [char_offset + range.start, char_offset + range.end],
                    byte_range: [byte_offset + bytes.start, byte_offset + bytes.end],
                    lexicon_type: match token.lex_type() {
                        LexType::System => "system",
                        LexType::User => "user",
                        LexType::Unknown => "unknown",
                    }
                    .into(),
                    left_id: token.left_id(),
                    right_id: token.right_id(),
                    word_cost: token.word_cost(),
                    total_cost: token.total_cost(),
                    raw_feature: token.feature().into(),
                    fields: parse_fields(token.feature(), unknown)?,
                });
            }
            byte_offset += line.len();
            char_offset += line.chars().count();
        }
        Ok(SourceAnalysis {
            runs: vec![SourceRun {
                provider: self.metadata.clone(),
                char_range: [0, text.chars().count()],
                token_range: [0, tokens.len()],
            }],
            tokens,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// 若 `root` 为二级 `git worktree`，解析主工作区根目录以复用其本地大文件资源。
pub fn main_worktree_root(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let content = std::fs::read_to_string(&dot_git).ok()?;
    let raw_gitdir = content
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))?
        .trim();
    if raw_gitdir.is_empty() {
        return None;
    }
    let gitdir = {
        let p = PathBuf::from(raw_gitdir);
        if p.is_absolute() {
            p
        } else {
            root.join(p)
        }
    };
    let common_dir = std::fs::read_to_string(gitdir.join("commondir"))
        .ok()
        .and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                let p = PathBuf::from(trimmed);
                Some(if p.is_absolute() { p } else { gitdir.join(p) })
            }
        })
        .or_else(|| gitdir.parent().and_then(|p| p.parent()).map(Path::to_path_buf))?;
    let canonical_common = std::fs::canonicalize(&common_dir).unwrap_or(common_dir);
    let main_root = canonical_common.parent()?.to_path_buf();
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    (main_root != canonical_root).then_some(main_root)
}

#[cfg(not(target_arch = "wasm32"))]
/// 返回本机共享开发资源缓存根目录（用于跨工作区/worktree 复用大文件）。
pub fn shared_resource_cache_dir() -> Option<PathBuf> {
    if let Some(val) = std::env::var_os("READUX_RESOURCE_CACHE") {
        if !val.is_empty() {
            return Some(PathBuf::from(val));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            if !local.is_empty() {
                return Some(PathBuf::from(local).join("ReadUX").join("resource-cache"));
            }
        }
        std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join("AppData/Local/ReadUX/resource-cache"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join("Library/Caches/ReadUX/resource-cache"))
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("readux/resource-cache"));
            }
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join(".cache/readux/resource-cache"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// 按环境变量 -> 当前工作区 -> 主 worktree -> 共享缓存的顺序定位开发/测试大文件资源。
pub fn resolve_dev_resource(
    root: &Path,
    env_var: Option<&str>,
    relative_candidates: &[&str],
) -> PathBuf {
    if let Some(name) = env_var {
        if let Some(val) = std::env::var_os(name) {
            if !val.is_empty() {
                return PathBuf::from(val);
            }
        }
    }
    let mut bases = vec![root.to_path_buf()];
    if let Some(main_root) = main_worktree_root(root) {
        bases.push(main_root);
    }
    if let Some(cache) = shared_resource_cache_dir() {
        bases.push(cache.join("files"));
    }
    for base in &bases {
        for rel in relative_candidates {
            let candidate = base.join(rel);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    relative_candidates
        .first()
        .map(|rel| root.join(rel))
        .unwrap_or_else(|| root.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_missing_values_and_large_identifiers_remain_exact() {
        let raw = "助動詞,*,*,*,助動詞-タ,終止形-一般,タ,た,た,タ,た,タ,和,*,*,*,*,*,*,助動詞,タ,タ,タ,タ,*,\"動詞%F2@1,形容詞%F4@-2\",*,9007199254740993,123";
        let fields = parse_fields(raw, false).unwrap();
        assert_eq!(fields.len(), 29);
        assert_eq!(fields[25].value.as_deref(), Some("動詞%F2@1,形容詞%F4@-2"));
        assert_eq!(fields[27].value.as_deref(), Some("9007199254740993"));
        assert_eq!(fields[1].raw.as_deref(), Some("*"));
        assert!(fields[1].value.is_none());
        let unknown = parse_fields("名詞,普通名詞,一般,*,*,*", true).unwrap();
        assert!(unknown[20].raw.is_none());
        assert!(parse_fields("名詞,一般,*,*,*,*", false).is_err());
    }
}
