//! L6.5 声明式词法掩码层（Morpheme Shield）：
//! 在词元身份解析之后、文节与基础格构建之前统一扫描 `shared_lexicon.json` 中的 `morpheme_shields` 规则，
//! 标记词汇化情态副词与训读送假名中的非格助词槽位，并输出构词合并指令，避免在 L7 多处硬编码。
use crate::{
    lexicon::{MorphemeShieldPattern, MorphemeShieldRule, ShieldRole, ShieldWordFormationKind},
    model::{MorphemeToken, ProviderToken},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MorphemeShieldHit {
    pub morpheme_index: usize,
    pub rule_id: String,
    pub role: ShieldRole,
}

#[derive(Debug, Clone)]
pub(crate) struct ShieldMergeSpan {
    pub rule_id: String,
    pub start_idx: usize,
    pub end_idx: usize, // inclusive
    pub head_idx: usize,
    pub word_formation_kind: ShieldWordFormationKind,
    pub evidence_tag: Option<String>,
}

fn token_matches(
    morphemes: &[MorphemeToken],
    idx: usize,
    pat: &MorphemeShieldPattern,
    source_tokens: Option<&[ProviderToken]>,
) -> bool {
    let tok = &morphemes[idx];
    if let Some(surf) = pat.surface.as_deref() {
        if tok.surface != surf {
            return false;
        }
    }
    if let Some(pos0) = pat.pos0.as_deref() {
        if tok.pos[0].as_deref() != Some(pos0) {
            return false;
        }
    }
    if let Some(pos1) = pat.pos1.as_deref() {
        if tok.pos[1].as_deref() != Some(pos1) {
            return false;
        }
    }
    let lem = tok.lemma.as_deref().unwrap_or(tok.surface.as_str());
    if !pat.lemma_in.is_empty() && !pat.lemma_in.iter().any(|x| x == lem) {
        return false;
    }
    if let Some(group) = pat.lemma_not_in_orthography.as_deref() {
        if crate::lexicon::in_orthography(group, lem) {
            return false;
        }
    }
    if let Some(group) = pat.surface_in_orthography.as_deref() {
        if !crate::lexicon::in_orthography(group, &tok.surface) {
            return false;
        }
    }
    if let Some(set) = pat.surface_in_semantic.as_deref() {
        if !crate::lexicon::in_semantic(set, &tok.surface) {
            return false;
        }
    }
    if pat.surface_not_eq_lemma && tok.surface == lem {
        return false;
    }
    if !pat.surface_not_ends_with.is_empty()
        && pat
            .surface_not_ends_with
            .iter()
            .any(|suf| tok.surface.ends_with(suf.as_str()))
    {
        return false;
    }
    if pat.cform_prefix.is_some() || pat.cform_not_contains.is_some() {
        if let Some(st) = source_tokens.and_then(|s| s.get(idx)) {
            let cform = st.fields.get(5).and_then(|f| f.value.as_deref()).unwrap_or("");
            if let Some(pref) = pat.cform_prefix.as_deref() {
                if !cform.starts_with(pref) {
                    return false;
                }
            }
            if let Some(ban) = pat.cform_not_contains.as_deref() {
                if cform.contains(ban) {
                    return false;
                }
            }
        }
    }
    true
}

fn rule_matches_at(
    rule: &MorphemeShieldRule,
    morphemes: &[MorphemeToken],
    start: usize,
    source_tokens: Option<&[ProviderToken]>,
) -> bool {
    let pat_len = rule.pattern.len();
    if pat_len == 0 || start + pat_len > morphemes.len() {
        return false;
    }
    for k in 0..pat_len {
        if k > 0 && morphemes[start + k - 1].char_range[1] != morphemes[start + k].char_range[0] {
            return false;
        }
        if !token_matches(morphemes, start + k, &rule.pattern[k], source_tokens) {
            return false;
        }
    }
    if source_tokens.is_none() && !rule.fallback_not_followed_by_surfaces.is_empty() {
        let end_idx = start + pat_len - 1;
        if let Some(next_tok) = morphemes.get(start + pat_len) {
            if morphemes[end_idx].char_range[1] == next_tok.char_range[0]
                && rule
                    .fallback_not_followed_by_surfaces
                    .iter()
                    .any(|s| s == &next_tok.surface)
            {
                return false;
            }
        }
    }
    true
}

/// 线性扫描词素序列，返回每个词素位对应的掩码角色及完整命中记录（按规则声明顺序先命中者生效）。
pub fn evaluate_morpheme_shields(
    morphemes: &[MorphemeToken],
) -> (Vec<Option<ShieldRole>>, Vec<MorphemeShieldHit>) {
    evaluate_morpheme_shields_with_sources(morphemes, None)
}

/// 携带原始 `ProviderToken` 活用形信息的 L6.5 扫描入口。
pub fn evaluate_morpheme_shields_with_sources(
    morphemes: &[MorphemeToken],
    source_tokens: Option<&[ProviderToken]>,
) -> (Vec<Option<ShieldRole>>, Vec<MorphemeShieldHit>) {
    let lex = crate::lexicon::shared();
    let mut roles: Vec<Option<ShieldRole>> = vec![None; morphemes.len()];
    let mut hits: Vec<MorphemeShieldHit> = Vec::new();
    if morphemes.is_empty() || lex.morpheme_shields.is_empty() {
        return (roles, hits);
    }

    for rule in &lex.morpheme_shields {
        let pat_len = rule.pattern.len();
        if pat_len == 0 || pat_len > morphemes.len() {
            continue;
        }
        for start in 0..=morphemes.len() - pat_len {
            if !rule_matches_at(rule, morphemes, start, source_tokens) {
                continue;
            }
            for &off in &rule.shield_offsets {
                if off < pat_len {
                    let target_idx = start + off;
                    if roles[target_idx].is_none() {
                        roles[target_idx] = Some(rule.role);
                        hits.push(MorphemeShieldHit {
                            morpheme_index: target_idx,
                            rule_id: rule.id.clone(),
                            role: rule.role,
                        });
                    }
                }
            }
        }
    }
    (roles, hits)
}

/// 收集声明了 `merge_bunsetsu: true` 的 Shield 命中构词区间，供 L7.1 构词与 L7.2 文节合并消费。
pub(crate) fn collect_merge_spans(
    morphemes: &[MorphemeToken],
    source_tokens: &[ProviderToken],
) -> Vec<ShieldMergeSpan> {
    let lex = crate::lexicon::shared();
    let mut spans = Vec::new();
    if morphemes.is_empty() || lex.morpheme_shields.is_empty() {
        return spans;
    }
    for rule in &lex.morpheme_shields {
        if !rule.merge_bunsetsu {
            continue;
        }
        let pat_len = rule.pattern.len();
        if pat_len < 2 || pat_len > morphemes.len() {
            continue;
        }
        for start in 0..=morphemes.len() - pat_len {
            if !rule_matches_at(rule, morphemes, start, Some(source_tokens)) {
                continue;
            }
            spans.push(ShieldMergeSpan {
                rule_id: rule.id.clone(),
                start_idx: start,
                end_idx: start + pat_len - 1,
                head_idx: start + pat_len - 1,
                word_formation_kind: rule
                    .word_formation_kind
                    .unwrap_or(ShieldWordFormationKind::CompoundNominal),
                evidence_tag: rule.word_formation_evidence.clone(),
            });
        }
    }
    spans
}

/// 局部窗口 O(1) 检查指定词素位置是否命中任意声明式词法掩码规则。
pub(crate) fn shielded_at(morphemes: &[MorphemeToken], target_idx: usize) -> Option<ShieldRole> {
    let lex = crate::lexicon::shared();
    if target_idx >= morphemes.len() || lex.morpheme_shields.is_empty() {
        return None;
    }
    for rule in &lex.morpheme_shields {
        let pat_len = rule.pattern.len();
        if pat_len == 0 || pat_len > morphemes.len() {
            continue;
        }
        for &off in &rule.shield_offsets {
            if off >= pat_len || target_idx < off {
                continue;
            }
            let start = target_idx - off;
            if rule_matches_at(rule, morphemes, start, None) {
                return Some(rule.role);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_tok(idx: usize, surface: &str, pos0: &str, lemma: &str, start: usize) -> MorphemeToken {
        let end = start + surface.chars().count();
        let mut pos: [Option<String>; 4] = Default::default();
        pos[0] = Some(pos0.into());
        MorphemeToken {
            id: format!("m{idx}"),
            source_index: idx,
            surface: surface.into(),
            char_range: [start, end],
            pos,
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        }
    }

    #[test]
    fn shields_lexicalized_to_and_ato_to_ashi() {
        let ms_free = vec![
            mk_tok(0, "どう", "副詞", "どう", 0),
            mk_tok(1, "も", "助詞", "も", 2),
        ];
        let (roles_free, hits_free) = evaluate_morpheme_shields(&ms_free);
        assert_eq!(roles_free[1], Some(ShieldRole::LexicalizedParticle));
        assert_eq!(hits_free[0].rule_id, "shield.lex_adverb.doumo");

        if !readux_pack::is_full_tier_active() {
            return;
        }

        let ms = vec![
            mk_tok(0, "何", "代名詞", "何", 0),
            mk_tok(1, "と", "助詞", "と", 1),
            mk_tok(2, "なく", "形容詞", "無い", 2),
        ];
        let (roles, hits) = evaluate_morpheme_shields(&ms);
        assert_eq!(roles[1], Some(ShieldRole::LexicalizedParticle));
        assert_eq!(hits[0].rule_id, "shield.lex_adverb.pronoun_to_naku");

        let ms2 = vec![
            mk_tok(0, "後", "名詞", "後", 0),
            mk_tok(1, "と", "助詞", "と", 1),
            mk_tok(2, "足", "名詞", "足", 2),
        ];
        let (roles2, hits2) = evaluate_morpheme_shields(&ms2);
        assert_eq!(roles2[1], Some(ShieldRole::WordFormationOkurigana));
        assert_eq!(hits2[0].rule_id, "shield.kunyomi.ato_to_ashi");
    }
}
