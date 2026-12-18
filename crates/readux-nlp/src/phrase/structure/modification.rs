//! 修饰分类、口语倒装阻断与修饰成分闭包扩展。

use crate::{
    model::MorphemeToken,
    morphology::{ConnectionForm, MorphologyArtifact},
    phrase::{
        is_adnominal_compound_case_surface, AnalysisStatus, ModificationMethod,
        ModificationRelation, NormalizedBunsetsu, SyntacticClause, TokenIdentity, UdPos,
    },
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(super) fn is_colloquial_inversion_blocked(
    mod_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
) -> bool {
    let has_comma = mod_b
        .attachments
        .punctuation_indices
        .iter()
        .any(|&m| token_identities[m].identity.has_subkind("comma"));
    if !has_comma {
        return false;
    }
    if !mod_b.attachments.final_particle_indices.is_empty() {
        return true;
    }
    if let Some(chain_id) = &mod_b.head_chain_id {
        if morphology
            .chains
            .iter()
            .find(|c| &c.chain_id == chain_id)
            .is_some_and(|c| c.final_state.form == ConnectionForm::Imperative)
        {
            return true;
        }
    }
    // 独立请求て形（如「待って、ハナタレさんっ」）
    mod_b
        .attachments
        .connective_morpheme_indices
        .iter()
        .any(|&m| matches!(morphemes[m].surface.as_str(), "て" | "で"))
        && mod_b.attachments.auxiliary_morpheme_indices.is_empty()
}

pub(super) fn has_parallel_particle(
    b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> bool {
    let ends_with_no = b
        .attachments
        .case_morpheme_indices
        .last()
        .is_some_and(|&m| morphemes[m].surface == "の");
    !ends_with_no
        && b.attachments
            .case_morpheme_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("parallel"))
}

pub(super) fn is_adnominal_case_combination(
    b: &NormalizedBunsetsu,
    case_surface: &str,
    token_identities: &[TokenIdentity],
) -> bool {
    let has_compound_case = b.attachments.case_morpheme_indices.iter().any(|&m| {
        token_identities[m].identity.has_subkind("compound_case_head")
            || token_identities[m]
                .identity
                .fixed_group
                .as_ref()
                .is_some_and(|fg| fg.group_kind == "compound_case")
    });
    is_adnominal_compound_case_surface(case_surface)
        || (has_compound_case && case_surface.ends_with('の') && case_surface.chars().count() >= 2)
}

pub(super) fn classify_modification(
    mod_b: &NormalizedBunsetsu,
    head_b: &NormalizedBunsetsu,
    dep_label: &str,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    head_has_wo_object: bool,
) -> Option<(ModificationMethod, Option<String>, Vec<String>)> {
    let case_surface: String = mod_b
        .attachments
        .case_morpheme_indices
        .iter()
        .map(|&m| morphemes[m].surface.as_str())
        .collect();
    let aux_surface: String = mod_b
        .attachments
        .auxiliary_morpheme_indices
        .iter()
        .map(|&m| morphemes[m].surface.as_str())
        .collect();

    if case_surface == "の"
        && matches!(dep_label, "nsubj" | "obl" | "nmod")
        && head_b.is_predicate
        && head_b.dep_label.as_deref() == Some("acl")
    {
        return Some((
            ModificationMethod::NoAttributive,
            Some(case_surface),
            vec![format!("ginza_{dep_label}_no")],
        ));
    }

    // 1. 连体修饰：の / 复合连体助词(における・による・との等) / という・といった / な・である / 动词・イ形容词连体小句 / det・amod
    if head_b.head_identity.ud_pos.is_nominal() {
        let is_appositive_tte = mod_b
            .attachments
            .case_morpheme_indices
            .iter()
            .any(|&m| morphemes[m].surface == "って" && token_identities[m].identity.has_subkind("appositive_tte"));
        if is_appositive_tte && matches!(dep_label, "nmod" | "obl" | "acl") {
            return Some((
                ModificationMethod::AppositiveToiu,
                Some("って".into()),
                vec![format!("ginza_{dep_label}_tte")],
            ));
        }
        if matches!(dep_label, "nmod" | "amod" | "acl") && !mod_b.is_predicate {
            if crate::phrase::is_toiu_appositive_surface(&case_surface) {
                return Some((
                    ModificationMethod::AppositiveToiu,
                    Some(case_surface),
                    vec!["ginza_nmod_toiu".into()],
                ));
            }
            if is_adnominal_case_combination(mod_b, &case_surface, token_identities) {
                return Some((
                    ModificationMethod::CaseAttributive,
                    Some(case_surface),
                    vec![format!("ginza_{dep_label}_case_attributive")],
                ));
            }
            if case_surface == "の"
                || (dep_label == "nmod"
                    && mod_b
                        .attachments
                        .case_morpheme_indices
                        .iter()
                        .any(|&m| morphemes[m].surface == "の" && token_identities[m].identity.has_subkind("case")))
            {
                return Some((
                    ModificationMethod::NoAttributive,
                    Some("の".into()),
                    vec![format!("ginza_{dep_label}_no")],
                ));
            }
        }
        if dep_label == "acl" {
            let has_na = mod_b
                .attachments
                .auxiliary_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "な" && token_identities[m].identity.has_subkind("na_inflection"));
            let has_dearu = aux_surface.contains("である");
            if has_na || has_dearu {
                let marker = if has_dearu { "である" } else { "な" };
                return Some((
                    ModificationMethod::CopulaAttributive,
                    Some(marker.into()),
                    vec!["ginza_acl_copula".into()],
                ));
            }
            if mod_b.head_identity.ud_pos == UdPos::Verb
                || mod_b.head_identity.has_subkind("i_adjective")
                || mod_b.is_predicate
            {
                return Some((
                    ModificationMethod::AdnominalClause,
                    None,
                    vec!["ginza_acl_clause".into()],
                ));
            }
        }
        if dep_label == "det" || dep_label == "amod" {
            return Some((
                ModificationMethod::Determiner,
                None,
                vec![format!("ginza_{dep_label}")],
            ));
        }
    }

    // 2. 连用修饰：advmod / 副词・タリ・情态形状詞「と」修饰谓语 / 形容词く形・形容动词に形 advcl / 状语小句 advcl
    let is_adverbial_to_head = (head_b.is_predicate
        || head_b.head_identity.ud_pos.is_inflectable_predicate())
        && super::is_adverbial_to_bunsetsu(mod_b, morphemes, None, head_has_wo_object);
    if dep_label == "advmod" || is_adverbial_to_head {
        let marker = if matches!(case_surface.as_str(), "と" | "として") {
            Some(case_surface)
        } else {
            None
        };
        let ev = if dep_label == "advmod" {
            "ginza_advmod"
        } else {
            "adverbial_to_predicate"
        };
        return Some((
            ModificationMethod::AdverbialDirect,
            marker,
            vec![ev.into()],
        ));
    }
    if dep_label == "advcl" || (dep_label == "dep" && mod_b.is_predicate) {
        let is_na_ni = mod_b
            .attachments
            .auxiliary_morpheme_indices
            .iter()
            .any(|&m| morphemes[m].surface == "に" && token_identities[m].identity.has_subkind("na_inflection"));
        let is_i_ku = !mod_b.is_predicate
            && mod_b.head_identity.has_subkind("i_adjective")
            && mod_b
                .head_morpheme_indices
                .last()
                .is_some_and(|&m| morphemes[m].surface.ends_with('く'));
        if dep_label == "advcl" && (is_na_ni || is_i_ku) {
            return Some((
                ModificationMethod::AdjectivalContinuative,
                if is_na_ni { Some("に".into()) } else { None },
                vec!["ginza_advcl_adjectival".into()],
            ));
        }
        if mod_b.is_predicate && !mod_b.attachments.connective_morpheme_indices.is_empty() {
            let conn: String = mod_b
                .attachments
                .connective_morpheme_indices
                .iter()
                .map(|&m| morphemes[m].surface.as_str())
                .collect();
            let ev = if dep_label == "dep" {
                "repaired_dep_connective_clausal"
            } else {
                "ginza_advcl_clause"
            };
            return Some((
                ModificationMethod::ClausalAdverbial,
                (!conn.is_empty()).then_some(conn),
                vec![ev.into()],
            ));
        }
        if dep_label == "advcl" && mod_b.is_predicate {
            return Some((
                ModificationMethod::ClausalAdverbial,
                None,
                vec!["ginza_advcl_clause".into()],
            ));
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_local_fallback_modifications(
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    seen_mod_pairs: &mut HashSet<(usize, usize)>,
    adnominal_modifiers_by_head: &mut BTreeMap<usize, Vec<usize>>,
    nominal_coord_links: &mut BTreeMap<usize, Vec<usize>>,
    modifications: &mut Vec<ModificationRelation>,
) {
    for b_idx in 0..bunsetsu_list.len().saturating_sub(1) {
        let next_idx = b_idx + 1;
        if bunsetsu_to_sentence.get(&b_idx) != bunsetsu_to_sentence.get(&next_idx) {
            continue;
        }
        let left = &bunsetsu_list[b_idx];
        let right = &bunsetsu_list[next_idx];
        let nominal = right.head_identity.ud_pos.is_nominal();
        // 「私の書いた手紙」中，格助词「の」引出连体谓语的主体。
        let clause_subject = right.is_predicate
            && right.attachments.punctuation_indices.is_empty()
            && right.attachments.connective_morpheme_indices.is_empty()
            && right.attachments.case_morpheme_indices.is_empty()
            && left.attachments.punctuation_indices.is_empty()
            && bunsetsu_to_sentence.get(&next_idx) == bunsetsu_to_sentence.get(&(next_idx + 1))
            && bunsetsu_list
                .get(next_idx + 1)
                .is_some_and(|head| head.head_identity.ud_pos.is_nominal());
        if !nominal && !clause_subject {
            continue;
        }
        if nominal
            && (left.head_identity.ud_pos == UdPos::Det
                || left.head_identity.has_subkind("adnominal"))
        {
            if seen_mod_pairs.insert((b_idx, next_idx)) {
                adnominal_modifiers_by_head
                    .entry(next_idx)
                    .or_default()
                    .push(b_idx);
                modifications.push(ModificationRelation {
                    id: format!("mod{}", modifications.len()),
                    modifier_id: left.id.clone(),
                    head_id: right.id.clone(),
                    modifier_range: left.char_range,
                    modifier_constituent_ranges: vec![left.char_range],
                    head_range: right.head_morpheme_range,
                    method: ModificationMethod::Determiner,
                    marker_surface: None,
                    evidence: vec!["local_fallback_det".into()],
                    status: AnalysisStatus::Observed,
                });
            }
            continue;
        }
        if left
            .attachments
            .case_morpheme_indices
            .iter()
            .any(|&m| morphemes[m].surface == "の" && token_identities[m].identity.has_subkind("case"))
        {
            if seen_mod_pairs.insert((b_idx, next_idx)) {
                if nominal {
                    adnominal_modifiers_by_head
                        .entry(next_idx)
                        .or_default()
                        .push(b_idx);
                }
                modifications.push(ModificationRelation {
                    id: format!("mod{}", modifications.len()),
                    modifier_id: left.id.clone(),
                    head_id: right.id.clone(),
                    modifier_range: left.char_range,
                    modifier_constituent_ranges: vec![left.char_range],
                    head_range: right.head_morpheme_range,
                    method: ModificationMethod::NoAttributive,
                    marker_surface: Some("の".into()),
                    evidence: vec!["local_fallback_no".into()],
                    status: AnalysisStatus::Observed,
                });
            }
            continue;
        }
        if !nominal {
            continue;
        }
        if left
            .attachments
            .auxiliary_morpheme_indices
            .iter()
            .any(|&m| morphemes[m].surface == "な" && token_identities[m].identity.has_subkind("na_inflection"))
        {
            if seen_mod_pairs.insert((b_idx, next_idx)) {
                adnominal_modifiers_by_head
                    .entry(next_idx)
                    .or_default()
                    .push(b_idx);
                modifications.push(ModificationRelation {
                    id: format!("mod{}", modifications.len()),
                    modifier_id: left.id.clone(),
                    head_id: right.id.clone(),
                    modifier_range: left.char_range,
                    modifier_constituent_ranges: vec![left.char_range],
                    head_range: right.head_morpheme_range,
                    method: ModificationMethod::CopulaAttributive,
                    marker_surface: Some("な".into()),
                    evidence: vec!["local_fallback_na".into()],
                    status: AnalysisStatus::Observed,
                });
            }
            continue;
        }
        if has_parallel_particle(left, morphemes, token_identities)
            && left.head_identity.ud_pos.is_nominal()
        {
            nominal_coord_links.entry(next_idx).or_default().push(b_idx);
        }
    }
}

pub(super) fn is_skipped_subtree_bunsetsu(b: &NormalizedBunsetsu) -> bool {
    b.head_identity.ud_pos == UdPos::Intj
        || matches!(
            b.dep_label.as_deref(),
            Some("discourse" | "dep" | "punct" | "dislocated")
        )
}

pub(super) fn has_utterance_break(chars: &[char], start: usize, end: usize) -> bool {
    if start >= end || start >= chars.len() {
        return false;
    }
    let slice = &chars[start..end.min(chars.len())];
    let mut dot_run = 0usize;
    for &ch in slice {
        if matches!(ch, '。' | '！' | '？' | '…') {
            return true;
        }
        if ch == '.' || ch == '・' {
            dot_run += 1;
            if dot_run >= 2 {
                return true;
            }
        } else {
            dot_run = 0;
        }
    }
    false
}

pub(super) fn is_comma_separated_coordinating_advcl(
    b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> bool {
    if !b.is_predicate || b.dep_label.as_deref() != Some("advcl") {
        return false;
    }
    let has_comma = b.attachments.punctuation_indices.iter().any(|&m| {
        token_identities
            .get(m)
            .is_some_and(|ti| ti.identity.has_subkind("comma"))
    });
    if !has_comma {
        return false;
    }
    b.attachments.connective_morpheme_indices.is_empty()
        || b.attachments.connective_morpheme_indices.iter().all(|&m| {
            morphemes
                .get(m)
                .is_some_and(|tok| matches!(tok.surface.as_str(), "て" | "で" | "たり"))
        })
}

/// 沿同逻辑句文节依存子树收集修饰前项所属文节索引集合（兼顾体言并列连词/副词修饰与谓语顿号分句截断）。
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_modifier_subtree_bunsetsu(
    mod_idx: usize,
    stop_head_idx: Option<usize>,
    chars: &[char],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    children_by_bunsetsu: &HashMap<usize, Vec<usize>>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    excluded_coord_children: Option<&BTreeMap<usize, Vec<usize>>>,
) -> BTreeSet<usize> {
    let mod_b = &bunsetsu_list[mod_idx];
    let left_of_head = stop_head_idx.is_some_and(|h| mod_b.char_range[1] <= bunsetsu_list[h].char_range[0]);
    let mod_sent = bunsetsu_to_sentence.get(&mod_idx).copied();

    let mut visited = BTreeSet::new();
    let mut stack = vec![mod_idx];
    visited.insert(mod_idx);
    while let Some(cur) = stack.pop() {
        let cur_b = &bunsetsu_list[cur];
        let cur_is_nominal = cur_b.head_identity.ud_pos.is_nominal() && !cur_b.is_predicate;
        let Some(children) = children_by_bunsetsu.get(&cur) else {
            continue;
        };
        for &child_idx in children {
            if Some(child_idx) == stop_head_idx || visited.contains(&child_idx) {
                continue;
            }
            if excluded_coord_children
                .and_then(|map| map.get(&cur))
                .is_some_and(|coords| coords.contains(&child_idx))
            {
                continue;
            }
            if mod_sent.is_some() && bunsetsu_to_sentence.get(&child_idx).copied() != mod_sent {
                continue;
            }
            let child_b = &bunsetsu_list[child_idx];
            if left_of_head && child_b.char_range[1] > mod_b.char_range[1] {
                continue;
            }
            if is_skipped_subtree_bunsetsu(child_b) {
                continue;
            }
            if cur_is_nominal {
                let is_nom_mod = matches!(
                    child_b.dep_label.as_deref(),
                    Some("acl" | "nmod" | "amod" | "det" | "nummod" | "compound" | "appos" | "conj" | "cc")
                ) || (child_b.dep_label.as_deref() == Some("advmod") && !child_b.is_predicate);
                if !is_nom_mod
                    || has_utterance_break(chars, child_b.head_morpheme_range[1], cur_b.char_range[0])
                {
                    continue;
                }
            } else {
                if is_comma_separated_coordinating_advcl(child_b, morphemes, token_identities)
                    || has_utterance_break(chars, child_b.head_morpheme_range[1], cur_b.char_range[0])
                {
                    continue;
                }
            }
            visited.insert(child_idx);
            stack.push(child_idx);
        }
    }
    visited
}

/// 沿同逻辑句文节依存子树展开修饰关系前项的完整句法成分区间集合。
#[allow(clippy::too_many_arguments)]
pub(super) fn expand_modifier_constituent_ranges(
    mod_idx: usize,
    head_idx: usize,
    chars: &[char],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    children_by_bunsetsu: &HashMap<usize, Vec<usize>>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
) -> Vec<[usize; 2]> {
    let mod_b = &bunsetsu_list[mod_idx];
    let visited = collect_modifier_subtree_bunsetsu(
        mod_idx,
        Some(head_idx),
        chars,
        morphemes,
        token_identities,
        bunsetsu_list,
        children_by_bunsetsu,
        bunsetsu_to_sentence,
        None,
    );

    let mut ranges: Vec<[usize; 2]> = Vec::new();
    for idx in visited {
        let [mut start, mut end] = bunsetsu_list[idx].char_range;
        while start < end && chars.get(start).is_some_and(|c| c.is_whitespace()) {
            start += 1;
        }
        while end > start && chars.get(end - 1).is_some_and(|c| c.is_whitespace()) {
            end -= 1;
        }
        if start >= end {
            continue;
        }
        if let Some(last) = ranges.last_mut() {
            if start <= last[1] {
                last[1] = last[1].max(end);
                continue;
            }
        }
        ranges.push([start, end]);
    }
    if ranges.is_empty() {
        vec![mod_b.char_range]
    } else {
        ranges
    }
}

/// 从中心体言文节出发，自底向上收集全部递归连体修饰、连体小句成员（含嵌套子从句与内部 の 链）及并列项，形成闭合文节集合。
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_nominal_closure(
    head_idx: usize,
    chars: &[char],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    clauses: &[SyntacticClause],
    id_to_b_idx: &HashMap<&str, usize>,
    children_by_bunsetsu: &HashMap<usize, Vec<usize>>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    adnominal_modifiers_by_head: &BTreeMap<usize, Vec<usize>>,
    nominal_coord_links: &BTreeMap<usize, Vec<usize>>,
    excluded_coord_children: Option<&BTreeMap<usize, Vec<usize>>>,
) -> Vec<usize> {
    let mut visited = BTreeSet::new();
    let mut stack = vec![head_idx];
    while let Some(cur) = stack.pop() {
        if !visited.insert(cur) {
            continue;
        }
        let cur_b = &bunsetsu_list[cur];
        if let Some(mods) = adnominal_modifiers_by_head.get(&cur) {
            for &m_b in mods {
                let mod_b = &bunsetsu_list[m_b];
                if m_b >= head_idx
                    || is_skipped_subtree_bunsetsu(mod_b)
                    || has_utterance_break(chars, mod_b.head_morpheme_range[1], cur_b.char_range[0])
                {
                    continue;
                }
                stack.push(m_b);
                // 沿依存子树递归收集内部合法成员（含「わが国全土にわたつて」「国会の議決した」等子从句与内部 の 链，受顿号分句截断保护）
                let subtree_members = collect_modifier_subtree_bunsetsu(
                    m_b,
                    Some(cur),
                    chars,
                    morphemes,
                    token_identities,
                    bunsetsu_list,
                    children_by_bunsetsu,
                    bunsetsu_to_sentence,
                    excluded_coord_children,
                );
                for sub_idx in subtree_members {
                    if sub_idx <= m_b
                        && sub_idx < head_idx
                        && !is_skipped_subtree_bunsetsu(&bunsetsu_list[sub_idx])
                    {
                        stack.push(sub_idx);
                    }
                }
                // 同时兼容小句直接成员列表（以防局部回退未体现在依存边上）
                if let Some(clause) = clauses
                    .iter()
                    .find(|c| c.head_bunsetsu_id == mod_b.id)
                {
                    for member_id in &clause.member_bunsetsu_ids {
                        if let Some(&member_idx) = id_to_b_idx.get(member_id.as_str()) {
                            let member_b = &bunsetsu_list[member_idx];
                            if member_idx <= m_b
                                && member_idx < head_idx
                                && !is_skipped_subtree_bunsetsu(member_b)
                                && !is_comma_separated_coordinating_advcl(
                                    member_b,
                                    morphemes,
                                    token_identities,
                                )
                                && !has_utterance_break(
                                    chars,
                                    member_b.head_morpheme_range[1],
                                    mod_b.char_range[0],
                                )
                            {
                                stack.push(member_idx);
                            }
                        }
                    }
                }
            }
        }
        if let Some(coords) = nominal_coord_links.get(&cur) {
            for &c_b in coords {
                if c_b < head_idx && !is_skipped_subtree_bunsetsu(&bunsetsu_list[c_b]) {
                    stack.push(c_b);
                }
            }
        }
    }
    visited.into_iter().collect()
}

/// 计算闭合词组去除末尾助词与标点后的正文范围（使词组范围精确对应体言/词组实体，不吞并外层格助词）。
pub(super) fn content_bounding_range(
    member_indices: &[usize],
    bunsetsu_list: &[NormalizedBunsetsu],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> [usize; 2] {
    let first_b = &bunsetsu_list[*member_indices.first().unwrap()];
    let last_b = &bunsetsu_list[*member_indices.last().unwrap()];
    let start = first_b.char_range[0];
    // 末尾文节若带准体助词「の」，保留到「の」；否则截止到末尾文节主辞短语终点。
    let last_nominalizer_end = last_b
        .attachments
        .connective_morpheme_indices
        .iter()
        .filter(|&&m| token_identities[m].identity.has_subkind("nominalizer"))
        .map(|&m| morphemes[m].char_range[1])
        .max();
    let end = last_nominalizer_end.unwrap_or(last_b.head_morpheme_range[1]);
    [start, end.max(start)]
}

pub(super) fn collect_child_phrases(
    member_indices: &[usize],
    head_to_phrase_ids: &HashMap<usize, Vec<String>>,
) -> Vec<String> {
    let mut children = Vec::new();
    for &b_idx in member_indices {
        if let Some(ids) = head_to_phrase_ids.get(&b_idx) {
            for id in ids {
                if !children.contains(id) {
                    children.push(id.clone());
                }
            }
        }
    }
    children
}

