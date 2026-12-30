//! 内置表达目录的只读候选扫描器（默认从 `readux-pack` 知识包装载，支持运行期热重载）。
use readux_nlp::{
    expression::{ExpressionArtifact, ExpressionOccurrence, ExpressionStatus},
    external::fast_digest,
    model::MorphemeToken,
};
use serde::Deserialize;
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PatternFile {
    pub patterns: Vec<Pattern>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Pattern {
    pub id: String,
    pub expression_type: Option<String>,
    pub label: String,
    pub description: String,
    pub category: String,
    pub atoms: Vec<Atom>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Atom {
    pub lemmas: Vec<String>,
    pub surfaces: Vec<String>,
    pub pos: Option<String>,
}

struct CachedPatterns {
    digest: String,
    file: PatternFile,
}

static PATTERNS: OnceLock<RwLock<Arc<CachedPatterns>>> = OnceLock::new();

fn load() -> Result<Arc<CachedPatterns>, String> {
    let lock = PATTERNS.get_or_init(|| {
        let pack = readux_pack::default_knowledge_pack()
            .expect("默认知识包装载失败（请检查 packs/free.rkpack 或 READUX_KNOWLEDGE_PACK）");
        let (file, digest) = match pack
            .read_expression_patterns_bytes()
            .expect("默认知识包读取 expression_patterns 段失败")
        {
            Some(bytes) => {
                let file: PatternFile = rmp_serde::from_slice(&bytes)
                    .expect("默认知识包 expression_patterns MessagePack 解析失败");
                let sec = pack.section_digests().expression_patterns;
                let effective = if sec.is_empty() {
                    fast_digest(&bytes)
                } else {
                    sec
                };
                (file, effective)
            }
            None => (PatternFile::default(), "expr:empty".into()),
        };
        RwLock::new(Arc::new(CachedPatterns { digest, file }))
    });
    Ok(Arc::clone(&lock.read().unwrap()))
}

/// 预编译但尚未写入全局槽位的表达模式表，供多段知识包原子热装载使用。
pub struct PreparedExpressionCatalog(Arc<CachedPatterns>);

/// 从 MessagePack 字节流预解析表达模式表（不修改全局状态）。
pub fn prepare_expression_catalog_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<PreparedExpressionCatalog, String> {
    let file: PatternFile = rmp_serde::from_slice(bytes)
        .map_err(|e| format!("表达目录 MessagePack 解析失败：{e}"))?;
    let effective = digest.unwrap_or_else(|| fast_digest(bytes));
    Ok(PreparedExpressionCatalog(Arc::new(CachedPatterns {
        digest: effective,
        file,
    })))
}

/// 原子提交预编译的表达模式表至全局槽位（不可失败）。
pub fn commit_prepared_expression_catalog(prepared: PreparedExpressionCatalog) -> String {
    let compiled = prepared.0;
    let effective = compiled.digest.clone();
    let mut initialized = false;
    let lock = PATTERNS.get_or_init(|| {
        initialized = true;
        RwLock::new(Arc::clone(&compiled))
    });
    if !initialized {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = compiled;
    }
    effective
}

/// 安装已反序列化的表达模式表（供 `readux-pack` 运行期装配）。
pub fn install_expression_catalog(file: PatternFile, digest: Option<String>) -> String {
    let effective = digest.unwrap_or_else(|| format!("expr:{}", file.patterns.len()));
    commit_prepared_expression_catalog(PreparedExpressionCatalog(Arc::new(CachedPatterns {
        digest: effective,
        file,
    })))
}

/// 从 MessagePack 字节流热装载表达模式表（`.rkpack` `expression_patterns` 段入口）。
pub fn reload_expression_catalog_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<String, String> {
    let prepared = prepare_expression_catalog_from_msgpack(bytes, digest)?;
    Ok(commit_prepared_expression_catalog(prepared))
}

pub fn expression_catalog_digest() -> String {
    load().map(|p| p.digest.clone()).unwrap_or_default()
}

fn atom_matches(atom: &Atom, token: &MorphemeToken) -> bool {
    let lemma_match = atom.lemmas.is_empty()
        || atom
            .lemmas
            .iter()
            .any(|value| value == token.lemma.as_deref().unwrap_or("") || value == &token.surface);
    let surface_match =
        atom.surfaces.is_empty() || atom.surfaces.iter().any(|value| value == &token.surface);
    let pos_match = atom
        .pos
        .as_deref()
        .map(|value| token.pos.iter().flatten().any(|item| item == value))
        .unwrap_or(true);
    lemma_match && surface_match && pos_match
}

/// 在连续 UniDic token 上生成表达候选；不跨越 gap，也不修改原始 token。
pub fn collect(text: &str, morphemes: &[MorphemeToken]) -> Result<ExpressionArtifact, String> {
    let cached = load()?;
    let patterns = &cached.file.patterns;
    let text_chars = text.chars().count();
    let mut occurrences = Vec::new();
    for pattern in patterns {
        if pattern.atoms.is_empty() || pattern.atoms.len() > morphemes.len() {
            continue;
        }
        for start in 0..=morphemes.len() - pattern.atoms.len() {
            let end = start + pattern.atoms.len();
            if !pattern
                .atoms
                .iter()
                .zip(&morphemes[start..end])
                .all(|(atom, token)| atom_matches(atom, token))
            {
                continue;
            }
            let char_range = [
                morphemes[start].char_range[0],
                morphemes[end - 1].char_range[1],
            ];
            if char_range[1] > text_chars {
                return Err(format!("表达 {} 范围超出文本", pattern.id));
            }
            let expression_type = pattern
                .expression_type
                .clone()
                .unwrap_or_else(|| "grammar_construction".into());
            let mut labels = Vec::new();
            if !pattern.label.is_empty() {
                labels.push(pattern.label.clone());
            }
            if !pattern.category.is_empty() {
                labels.push(format!("category:{}", pattern.category));
            }
            occurrences.push(ExpressionOccurrence {
                id: format!("expression:{}:{}", pattern.id, start),
                rule_id: Some(pattern.id.clone()),
                char_range,
                morpheme_indices: (start..end).collect(),
                status: ExpressionStatus::Candidate,
                provider: "builtin-expression-catalog".into(),
                source_id: Some(pattern.id.clone()),
                expression_type,
                labels,
                evidence: vec![
                    "catalog:expression_patterns.json".into(),
                    format!("description:{}", pattern.description),
                ],
            });
        }
    }
    Ok(ExpressionArtifact {
        schema: readux_nlp::expression::SCHEMA.into(),
        occurrences,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_and_exposes_candidates() {
        let morphemes = [
            MorphemeToken {
                id: "m0".into(),
                source_index: 0,
                surface: "耳".into(),
                char_range: [0, 1],
                pos: [Some("名詞".into()), None, None, None],
                lemma: Some("耳".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m1".into(),
                source_index: 1,
                surface: "を".into(),
                char_range: [1, 2],
                pos: [Some("助詞".into()), None, None, None],
                lemma: Some("を".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m2".into(),
                source_index: 2,
                surface: "傾ける".into(),
                char_range: [2, 5],
                pos: [Some("動詞".into()), None, None, None],
                lemma: Some("傾ける".into()),
                reading: None,
                query_forms: Vec::new(),
            },
        ];
        let artifact = collect("耳を傾ける", &morphemes).unwrap();
        assert!(artifact
            .occurrences
            .iter()
            .any(|item| item.rule_id.as_deref() == Some("idiom_mimi_wo_katamukeru")));
    }
}
