//! L7.4 词组范围闭合、整体身份推导、八类基础修饰关系、并列归组、口语倒装阻断及基础格依存关系。
use crate::{
    model::MorphemeToken,
    morphology::MorphologyArtifact,
    phrase::{
        clause::{effective_quote_scope, is_compatible_scope_target},
        is_kunyomi_ichito_okurigana, is_lexicalized_pronoun_to_naku, AnalysisStatus,
        BasicCaseRelation, ClauseKind, CoordinationLink, GrammaticalIdentity, LogicalSentence,
        ModificationMethod, ModificationRelation, NormalizedBunsetsu, PhraseKind, PhraseUnit,
        QuoteScope, SyntacticClause, TokenIdentity, UdPos, WordFormationUnit,
        QUOTE_SPEECH_PREDICATE_LEMMAS,
    },
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};


mod case_relations;
mod modification;
#[cfg(test)]
mod tests;

use case_relations::build_basic_case_relations;
use modification::{
    add_local_fallback_modifications, classify_modification, collect_child_phrases,
    collect_nominal_closure, content_bounding_range, expand_modifier_constituent_ranges,
    has_parallel_particle, has_utterance_break, is_colloquial_inversion_blocked,
    is_skipped_subtree_bunsetsu,
};

#[allow(clippy::too_many_arguments)]
pub fn build_phrases_and_relations(
    text: &str,
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
    quote_scopes: &[QuoteScope],
    logical_sentences: &[LogicalSentence],
    bunsetsu_list: &[NormalizedBunsetsu],
    clauses: &[SyntacticClause],
    alignment: &SourceAlignmentIndex,
) -> (
    Vec<PhraseUnit>,
    Vec<ModificationRelation>,
    Vec<BasicCaseRelation>,
    Vec<CoordinationLink>,
) {
    let chars: Vec<char> = text.chars().collect();
    let id_to_b_idx: HashMap<&str, usize> = bunsetsu_list
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();

    // 建立文节 -> 直接子文节映射，供修饰前项展开完整句法成分范围使用
    let mut children_by_bunsetsu: HashMap<usize, Vec<usize>> = HashMap::new();
    for (idx, b) in bunsetsu_list.iter().enumerate() {
        if let Some(target_id) = b.dep_target_bunsetsu_id.as_deref() {
            if let Some(&target_idx) = id_to_b_idx.get(target_id) {
                if target_idx != idx {
                    children_by_bunsetsu.entry(target_idx).or_default().push(idx);
                }
            }
        }
    }

    // 建立文节 -> 所属逻辑句映射
    let mut bunsetsu_to_sentence: HashMap<usize, usize> = HashMap::new();
    for (s_idx, sent) in logical_sentences.iter().enumerate() {
        for b_id in &sent.bunsetsu_ids {
            if let Some(&b_idx) = id_to_b_idx.get(b_id.as_str()) {
                bunsetsu_to_sentence.insert(b_idx, s_idx);
            }
        }
    }

    // 建立文节 -> 所属小句映射
    let mut bunsetsu_to_clause: HashMap<usize, &SyntacticClause> = HashMap::new();
    for clause in clauses {
        for b_id in &clause.member_bunsetsu_ids {
            if let Some(&b_idx) = id_to_b_idx.get(b_id.as_str()) {
                bunsetsu_to_clause.insert(b_idx, clause);
            }
        }
    }

    let mut phrases: Vec<PhraseUnit> = Vec::new();
    let mut modifications: Vec<ModificationRelation> = Vec::new();
    let mut coordinations: Vec<CoordinationLink> = Vec::new();
    let mut blocked_inversion_targets: HashSet<usize> = HashSet::new();

    // 1. 解析九类基础修饰关系与口语倒装阻断。
    // 记录每个主辞文节被哪些合法修饰文节（连体修饰）指向，用于后续递归闭合 NominalPhrase。
    let mut adnominal_modifiers_by_head: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    // 记录体言并列对（右并列主辞 -> 左并列项及并列连词列表）
    let mut nominal_coord_links: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    // 收集已处理的 (mod_b, head_b) 防止重复
    let mut seen_mod_pairs: HashSet<(usize, usize)> = HashSet::new();

    for (b_idx, mod_b) in bunsetsu_list.iter().enumerate() {
        let Some(target_id) = mod_b.dep_target_bunsetsu_id.as_deref() else {
            continue;
        };
        let Some(&head_idx) = id_to_b_idx.get(target_id) else {
            continue;
        };
        if head_idx == b_idx {
            continue;
        }
        // 不跨逻辑句建立修饰或并列关系（防止相邻对话粘连）
        if bunsetsu_to_sentence.get(&b_idx) != bunsetsu_to_sentence.get(&head_idx) {
            continue;
        }
        let dep_label = mod_b.dep_label.as_deref().unwrap_or("");
        let head_b = &bunsetsu_list[head_idx];
        // 引号层级约束：禁止外层修饰语越界指向更深层引号内部
        let mod_scope = effective_quote_scope(mod_b, quote_scopes, morphemes, token_identities)
            .map(|s| s.id.as_str());
        let head_scope = effective_quote_scope(head_b, quote_scopes, morphemes, token_identities)
            .map(|s| s.id.as_str());
        if !is_compatible_scope_target(mod_scope, head_scope, quote_scopes) {
            continue;
        }

        // 检查口语倒装与呼语阻断条件
        if matches!(dep_label, "acl" | "advcl")
            && head_b.head_identity.ud_pos.is_nominal()
            && is_colloquial_inversion_blocked(mod_b, morphemes, morphology, token_identities)
        {
            blocked_inversion_targets.insert(head_idx);
            continue;
        }

        // 检查体言并列（A --[nmod/conj]--> B 且 A 含并列助词「と」「や」等）
        if matches!(dep_label, "nmod" | "conj")
            && mod_b.head_identity.ud_pos.is_nominal()
            && head_b.head_identity.ud_pos.is_nominal()
            && has_parallel_particle(mod_b, morphemes, token_identities)
        {
            nominal_coord_links.entry(head_idx).or_default().push(b_idx);
            continue;
        }

        let head_has_wo_object = children_by_bunsetsu.get(&head_idx).is_some_and(|children| {
            children.iter().any(|&c_idx| {
                bunsetsu_list[c_idx].attachments.case_morpheme_indices.iter().any(|&m| {
                    morphemes[m].surface == "を"
                        && !token_identities[m].identity.has_subkind("compound_case_head")
                })
            })
        });

        // 分类九类基础修饰方法
        if let Some((method, marker_surface, evidence)) = classify_modification(
            mod_b,
            head_b,
            dep_label,
            morphemes,
            token_identities,
            head_has_wo_object,
        ) {
            if seen_mod_pairs.insert((b_idx, head_idx)) {
                let is_adnominal = matches!(
                    method,
                    ModificationMethod::NoAttributive
                        | ModificationMethod::CaseAttributive
                        | ModificationMethod::AdnominalClause
                        | ModificationMethod::CopulaAttributive
                        | ModificationMethod::AppositiveToiu
                        | ModificationMethod::Determiner
                );
                if is_adnominal && head_b.head_identity.ud_pos.is_nominal() {
                    adnominal_modifiers_by_head
                        .entry(head_idx)
                        .or_default()
                        .push(b_idx);
                }
                let mod_id = format!("mod{}", modifications.len());
                let constituent_ranges = expand_modifier_constituent_ranges(
                    b_idx,
                    head_idx,
                    &chars,
                    morphemes,
                    token_identities,
                    bunsetsu_list,
                    &children_by_bunsetsu,
                    &bunsetsu_to_sentence,
                );
                modifications.push(ModificationRelation {
                    id: mod_id,
                    modifier_id: mod_b.id.clone(),
                    head_id: head_b.id.clone(),
                    modifier_range: mod_b.char_range,
                    modifier_constituent_ranges: constituent_ranges,
                    head_range: head_b.head_morpheme_range,
                    method,
                    marker_surface,
                    evidence,
                    status: AnalysisStatus::Observed,
                });
            }
        }
    }

    // 检查经由 CCONJ(coordinating) 连接的体言并列（如「A および B」「A または B」「武力による威嚇又は武力の行使」）
    for (b_idx, b) in bunsetsu_list.iter().enumerate() {
        let is_coord_cc = b.head_identity.ud_pos == UdPos::Cconj
            && b.head_identity.has_subkind("coordinating");
        if !is_coord_cc || b_idx == 0 || b_idx + 1 >= bunsetsu_list.len() {
            continue;
        }
        let cc_sent = bunsetsu_to_sentence.get(&b_idx).copied();
        let cc_scope = effective_quote_scope(b, quote_scopes, morphemes, token_identities)
            .map(|s| s.id.as_str());

        // 左侧并列项主辞：跳过标点/符号回退至紧邻前项体言
        let left_idx_opt = (0..b_idx)
            .rev()
            .find(|&idx| {
                !matches!(
                    bunsetsu_list[idx].head_identity.ud_pos,
                    UdPos::Punct | UdPos::Sym
                )
            })
            .filter(|&idx| {
                bunsetsu_to_sentence.get(&idx).copied() == cc_sent
                    && bunsetsu_list[idx].head_identity.ud_pos.is_nominal()
                    && !bunsetsu_list[idx].is_predicate
                    && is_compatible_scope_target(
                        effective_quote_scope(
                            &bunsetsu_list[idx],
                            quote_scopes,
                            morphemes,
                            token_identities,
                        )
                        .map(|s| s.id.as_str()),
                        cc_scope,
                        quote_scopes,
                    )
            });
        let Some(left_idx) = left_idx_opt else {
            continue;
        };

        // 右侧并列项主辞：优先取 CCONJ 自身的句法依存目标（若为同句右侧体言），
        // 避免误配给右并列项的前置定语（如「又は 武力の 行使」「又は 国会の 定める 投票」）；
        // 若 CCONJ 目标指向谓语，则属于分句并列而非体言并列，跳过。
        let right_idx_opt = if let Some(tgt_idx) = b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_b_idx.get(id).copied())
        {
            if tgt_idx > b_idx && bunsetsu_to_sentence.get(&tgt_idx).copied() == cc_sent {
                let tgt_b = &bunsetsu_list[tgt_idx];
                let tgt_scope =
                    effective_quote_scope(tgt_b, quote_scopes, morphemes, token_identities)
                        .map(|s| s.id.as_str());
                if tgt_b.head_identity.ud_pos.is_nominal()
                    && !tgt_b.is_predicate
                    && is_compatible_scope_target(cc_scope, tgt_scope, quote_scopes)
                {
                    Some(tgt_idx)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            // 仅当 CCONJ 无显式目标时，从 b_idx + 1 沿连体修饰链向上查找同句右侧最近中心体言
            let mut cursor = b_idx + 1;
            let mut visited = BTreeSet::new();
            let mut found = None;
            while visited.insert(cursor) && bunsetsu_to_sentence.get(&cursor).copied() == cc_sent {
                let cur_b = &bunsetsu_list[cursor];
                let cur_dep = cur_b.dep_label.as_deref().unwrap_or("");
                let Some(next_idx) = cur_b
                    .dep_target_bunsetsu_id
                    .as_deref()
                    .and_then(|id| id_to_b_idx.get(id).copied())
                else {
                    if cur_b.head_identity.ud_pos.is_nominal() && !cur_b.is_predicate {
                        found = Some(cursor);
                    }
                    break;
                };
                if !matches!(
                    cur_dep,
                    "nmod" | "amod" | "det" | "nummod" | "compound" | "acl"
                ) || bunsetsu_to_sentence.get(&next_idx).copied() != cc_sent
                {
                    if cur_b.head_identity.ud_pos.is_nominal() && !cur_b.is_predicate {
                        found = Some(cursor);
                    }
                    break;
                }
                cursor = next_idx;
            }
            found
        };

        if let Some(right_idx) = right_idx_opt {
            let entry = nominal_coord_links.entry(right_idx).or_default();
            if !entry.contains(&left_idx) {
                entry.push(left_idx);
            }
            if !entry.contains(&b_idx) {
                entry.push(b_idx);
            }
        }
    }

    // 吸收顿号并列前项（如「生命、自由及び幸福追求」「戦争と、武力による威嚇又は武力の行使」中的顿号裸体言）
    let coord_heads: Vec<usize> = nominal_coord_links.keys().copied().collect();
    for head_idx in coord_heads {
        let head_sent = bunsetsu_to_sentence.get(&head_idx).copied();
        let head_id = bunsetsu_list[head_idx].id.as_str();
        let head_scope =
            effective_quote_scope(&bunsetsu_list[head_idx], quote_scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
        let existing_max_left = nominal_coord_links
            .get(&head_idx)
            .and_then(|items| items.iter().copied().max())
            .unwrap_or(0);
        let mut extra_lefts: Vec<usize> = Vec::new();
        for (b_idx, b) in bunsetsu_list.iter().enumerate() {
            if b_idx >= head_idx || b_idx >= existing_max_left {
                continue;
            }
            if bunsetsu_to_sentence.get(&b_idx).copied() != head_sent {
                continue;
            }
            if !b.head_identity.ud_pos.is_nominal()
                || b.is_predicate
                || b.head_identity.has_subkind("adverbial")
                || !b.attachments.case_morpheme_indices.is_empty()
                || b.dep_target_bunsetsu_id.as_deref() != Some(head_id)
                || !matches!(b.dep_label.as_deref(), Some("nmod" | "conj"))
            {
                continue;
            }
            let has_comma = b
                .attachments
                .punctuation_indices
                .iter()
                .any(|&m| token_identities[m].identity.has_subkind("comma"));
            if !has_comma {
                continue;
            }
            let b_scope = effective_quote_scope(b, quote_scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
            if is_compatible_scope_target(b_scope, head_scope, quote_scopes) {
                extra_lefts.push(b_idx);
            }
        }
        if !extra_lefts.is_empty() {
            let entry = nominal_coord_links.entry(head_idx).or_default();
            for b_idx in extra_lefts {
                if !entry.contains(&b_idx) {
                    entry.push(b_idx);
                }
            }
        }
    }

    // 无 GiNZA 时的基础局部连体修饰回退（处理相邻的「A の B」「A な B」「この B」「A と B」）
    if !alignment.has_ginza {
        add_local_fallback_modifications(
            morphemes,
            token_identities,
            bunsetsu_list,
            &bunsetsu_to_sentence,
            &mut seen_mod_pairs,
            &mut adnominal_modifiers_by_head,
            &mut nominal_coord_links,
            &mut modifications,
        );
    }

    // 2. 闭合基础词组单位（按自底向上顺序）。

    // 2a. CompoundNominal（映射 L7.1 推导的复合名词）
    let mut head_to_phrase_ids: HashMap<usize, Vec<String>> = HashMap::new();
    for wf in word_formations {
        if !wf.overall_identity.ud_pos.is_nominal() {
            continue;
        }
        let owner_b = bunsetsu_list
            .iter()
            .enumerate()
            .find(|(_, b)| b.char_range[0] <= wf.char_range[0] && wf.char_range[1] <= b.char_range[1]);
        let Some((b_idx, b)) = owner_b else {
            continue;
        };
        let pid = format!("ph{}", phrases.len());
        phrases.push(PhraseUnit {
            id: pid.clone(),
            kind: PhraseKind::CompoundNominal,
            overall_identity: wf.overall_identity.clone(),
            head_bunsetsu_id: b.id.clone(),
            member_bunsetsu_ids: vec![b.id.clone()],
            child_phrase_ids: Vec::new(),
            char_range: wf.char_range,
            status: wf.status,
        });
        head_to_phrase_ids.entry(b_idx).or_default().push(pid);
    }

    // 2b. AdverbialPhrase（副词/拟态语+と、形容词く形、形容动词に形）
    for (b_idx, b) in bunsetsu_list.iter().enumerate() {
        let is_adv_with_to = (b.head_identity.ud_pos == UdPos::Adv
            || (b.head_identity.ud_pos == UdPos::Noun
                && b.attachments.case_morpheme_indices.len() == 1
                && morphemes[b.attachments.case_morpheme_indices[0]].surface == "と"
                && b.dep_label.as_deref() == Some("advmod")))
            && b.attachments
                .case_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "と");
        let is_adj_continuative = b.head_identity.ud_pos == UdPos::Adj
            && !b.is_predicate
            && (b.attachments
                .auxiliary_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "に" && token_identities[m].identity.has_subkind("na_inflection"))
                || b.head_morpheme_indices
                    .last()
                    .is_some_and(|&m| morphemes[m].surface.ends_with('く')));
        if is_adv_with_to || is_adj_continuative {
            let pid = format!("ph{}", phrases.len());
            let end_char = b
                .morpheme_indices
                .iter()
                .rev()
                .find(|&&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
                .map(|&m| morphemes[m].char_range[1])
                .unwrap_or(b.char_range[1]);
            phrases.push(PhraseUnit {
                id: pid.clone(),
                kind: PhraseKind::AdverbialPhrase,
                overall_identity: GrammaticalIdentity::observed(
                    UdPos::Adv,
                    Some("general"),
                    vec!["adverbial_phrase_composition".into()],
                ),
                head_bunsetsu_id: b.id.clone(),
                member_bunsetsu_ids: vec![b.id.clone()],
                child_phrase_ids: Vec::new(),
                char_range: [b.char_range[0], end_char],
                status: AnalysisStatus::Observed,
            });
            head_to_phrase_ids.entry(b_idx).or_default().push(pid);
        }
    }

    // 2c. PredicatePhrase（含补助或句末固定表达的谓语）
    for (b_idx, b) in bunsetsu_list.iter().enumerate() {
        if !b.is_predicate {
            continue;
        }
        let has_complex_ending = !b.attachments.auxiliary_morpheme_indices.is_empty()
            && b.attachments.auxiliary_morpheme_indices.iter().any(|&m| {
                token_identities[m].identity.fixed_group.is_some()
                    || token_identities[m].identity.has_subkind("auxiliary_verb")
                    || token_identities[m].identity.has_subkind("compound_ending_head")
            });
        if has_complex_ending {
            let pid = format!("ph{}", phrases.len());
            let end_char = b
                .morpheme_indices
                .iter()
                .rev()
                .find(|&&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
                .map(|&m| morphemes[m].char_range[1])
                .unwrap_or(b.char_range[1]);
            phrases.push(PhraseUnit {
                id: pid.clone(),
                kind: PhraseKind::PredicatePhrase,
                overall_identity: b.head_identity.clone(),
                head_bunsetsu_id: b.id.clone(),
                member_bunsetsu_ids: vec![b.id.clone()],
                child_phrase_ids: Vec::new(),
                char_range: [b.char_range[0], end_char],
                status: AnalysisStatus::Observed,
            });
            head_to_phrase_ids.entry(b_idx).or_default().push(pid);
        }
    }

    // 2d. NominalizedPhrase（谓语/小句 + 准体助词「の」、形式名词「こと」或名词化「さ」）
    let mut nominalized_head_bunsetsu: HashSet<usize> = HashSet::new();
    for (b_idx, b) in bunsetsu_list.iter().enumerate() {
        let has_nominalizer_no = b
            .attachments
            .connective_morpheme_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("nominalizer"));
        let is_formal_nominalizer = b.head_identity.has_subkind("formal")
            && adnominal_modifiers_by_head.contains_key(&b_idx)
            && b.head_morpheme_indices
                .last()
                .is_some_and(|&m| matches!(morphemes[m].surface.as_str(), "こと" | "事" | "もの" | "物"));
        if has_nominalizer_no || is_formal_nominalizer {
            let mut member_set: BTreeSet<usize> = collect_nominal_closure(
                b_idx,
                &chars,
                morphemes,
                token_identities,
                bunsetsu_list,
                clauses,
                &id_to_b_idx,
                &children_by_bunsetsu,
                &bunsetsu_to_sentence,
                &adnominal_modifiers_by_head,
                &nominal_coord_links,
                None,
            )
            .into_iter()
            .collect();
            // 若以「の／ん＋が／を／は／も」构成名词化从句，吸收同一逻辑句内指向该谓语的左侧论元与修饰文节（如「スカートがめくれるの」）。
            if has_nominalizer_no
                && super::clause::has_case_marked_nominalizer(b, morphemes, token_identities)
            {
                let head_sent = bunsetsu_to_sentence.get(&b_idx).copied();
                let head_scope =
                    super::clause::effective_quote_scope(b, quote_scopes, morphemes, token_identities)
                        .map(|s| s.id.as_str());
                let mut stack = vec![b_idx];
                while let Some(cur) = stack.pop() {
                    let Some(children) = children_by_bunsetsu.get(&cur) else {
                        continue;
                    };
                    let cur_b = &bunsetsu_list[cur];
                    for &child_idx in children {
                        if child_idx >= b_idx || member_set.contains(&child_idx) {
                            continue;
                        }
                        if head_sent.is_some()
                            && bunsetsu_to_sentence.get(&child_idx).copied() != head_sent
                        {
                            continue;
                        }
                        let child_b = &bunsetsu_list[child_idx];
                        let child_scope = super::clause::effective_quote_scope(
                            child_b,
                            quote_scopes,
                            morphemes,
                            token_identities,
                        )
                        .map(|s| s.id.as_str());
                        if is_skipped_subtree_bunsetsu(child_b)
                            || !super::clause::is_compatible_scope_target(
                                child_scope,
                                head_scope,
                                quote_scopes,
                            )
                            || has_utterance_break(
                                &chars,
                                child_b.head_morpheme_range[1],
                                cur_b.char_range[0],
                            )
                        {
                            continue;
                        }
                        member_set.insert(child_idx);
                        stack.push(child_idx);
                    }
                }
            }
            let members: Vec<usize> = member_set.into_iter().collect();
            let range = content_bounding_range(&members, bunsetsu_list, morphemes, token_identities);
            let child_ids = collect_child_phrases(&members, &head_to_phrase_ids);
            let pid = format!("ph{}", phrases.len());
            phrases.push(PhraseUnit {
                id: pid.clone(),
                kind: PhraseKind::NominalizedPhrase,
                overall_identity: GrammaticalIdentity::observed(
                    UdPos::Noun,
                    Some("formal"),
                    vec!["nominalized_phrase_composition".into()],
                ),
                head_bunsetsu_id: b.id.clone(),
                member_bunsetsu_ids: members.iter().map(|&i| bunsetsu_list[i].id.clone()).collect(),
                child_phrase_ids: child_ids,
                char_range: range,
                status: AnalysisStatus::Observed,
            });
            head_to_phrase_ids.entry(b_idx).or_default().push(pid);
            nominalized_head_bunsetsu.insert(b_idx);
        }
    }

    // 2e. NominalPhrase（由连体修饰递归闭合而成的体言词组）与口语倒装 Candidate
    let mut nominal_phrase_heads: BTreeMap<usize, String> = BTreeMap::new();
    let empty_coords: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &head_idx in adnominal_modifiers_by_head.keys() {
        if nominalized_head_bunsetsu.contains(&head_idx) {
            continue;
        }
        let head_b = &bunsetsu_list[head_idx];
        let members = collect_nominal_closure(
            head_idx,
            &chars,
            morphemes,
            token_identities,
            bunsetsu_list,
            clauses,
            &id_to_b_idx,
            &children_by_bunsetsu,
            &bunsetsu_to_sentence,
            &adnominal_modifiers_by_head,
            &empty_coords,
            Some(&nominal_coord_links),
        );
        if members.len() < 2 {
            continue;
        }
        let range = content_bounding_range(&members, bunsetsu_list, morphemes, token_identities);
        let child_ids = collect_child_phrases(&members, &head_to_phrase_ids);
        let mut overall = head_b.head_identity.clone();
        overall.evidence.push("nominal_phrase_closure".into());
        let pid = format!("ph{}", phrases.len());
        phrases.push(PhraseUnit {
            id: pid.clone(),
            kind: PhraseKind::NominalPhrase,
            overall_identity: overall,
            head_bunsetsu_id: head_b.id.clone(),
            member_bunsetsu_ids: members.iter().map(|&i| bunsetsu_list[i].id.clone()).collect(),
            child_phrase_ids: child_ids,
            char_range: range,
            status: AnalysisStatus::Observed,
        });
        head_to_phrase_ids.entry(head_idx).or_default().push(pid.clone());
        nominal_phrase_heads.insert(head_idx, pid);
    }

    // 口语倒装/呼语被阻断的右侧体言输出 Candidate 词组
    for &head_idx in &blocked_inversion_targets {
        let head_b = &bunsetsu_list[head_idx];
        let mut overall = head_b.head_identity.clone();
        overall.status = AnalysisStatus::Candidate;
        overall.evidence.push("colloquial_inversion_or_vocative_blocked".into());
        let pid = format!("ph{}", phrases.len());
        phrases.push(PhraseUnit {
            id: pid.clone(),
            kind: PhraseKind::NominalPhrase,
            overall_identity: overall,
            head_bunsetsu_id: head_b.id.clone(),
            member_bunsetsu_ids: vec![head_b.id.clone()],
            child_phrase_ids: Vec::new(),
            char_range: head_b.head_morpheme_range,
            status: AnalysisStatus::Candidate,
        });
        head_to_phrase_ids.entry(head_idx).or_default().push(pid);
    }

    // 2f. CoordinationPhrase（体言并列整体归组为单一 NOUN/PROPN 词组，并产出相邻并列链接）
    let mut coord_member_to_phrase: HashMap<usize, usize> = HashMap::new();
    let mut seen_coord_pairs: HashSet<(usize, usize)> = HashSet::new();
    for (&head_idx, left_items) in &nominal_coord_links {
        if left_items.is_empty() {
            continue;
        }
        let head_b = &bunsetsu_list[head_idx];
        let members = collect_nominal_closure(
            head_idx,
            &chars,
            morphemes,
            token_identities,
            bunsetsu_list,
            clauses,
            &id_to_b_idx,
            &children_by_bunsetsu,
            &bunsetsu_to_sentence,
            &adnominal_modifiers_by_head,
            &nominal_coord_links,
            None,
        );
        if members.len() < 2 {
            continue;
        }
        let range = content_bounding_range(&members, bunsetsu_list, morphemes, token_identities);
        let child_ids = collect_child_phrases(&members, &head_to_phrase_ids);
        let all_propn = left_items
            .iter()
            .chain(std::iter::once(&head_idx))
            .filter(|&&i| bunsetsu_list[i].head_identity.ud_pos.is_nominal())
            .all(|&i| bunsetsu_list[i].head_identity.ud_pos == UdPos::Propn);
        let overall = GrammaticalIdentity::observed(
            if all_propn { UdPos::Propn } else { UdPos::Noun },
            if all_propn { None } else { Some("common") },
            vec!["nominal_coordination_closure".into()],
        );
        let pid = format!("ph{}", phrases.len());
        let phrase_idx = phrases.len();
        phrases.push(PhraseUnit {
            id: pid.clone(),
            kind: PhraseKind::CoordinationPhrase,
            overall_identity: overall,
            head_bunsetsu_id: head_b.id.clone(),
            member_bunsetsu_ids: members.iter().map(|&i| bunsetsu_list[i].id.clone()).collect(),
            child_phrase_ids: child_ids,
            char_range: range,
            status: AnalysisStatus::Observed,
        });
        head_to_phrase_ids.entry(head_idx).or_default().push(pid.clone());
        for &left in left_items {
            coord_member_to_phrase.insert(left, phrase_idx);
        }

        // 构建相邻并列箭头链（Aと、 -> B -> 又は -> C）
        let mut chain_nodes: Vec<usize> = left_items
            .iter()
            .copied()
            .filter(|&i| i < head_idx)
            .chain(std::iter::once(head_idx))
            .collect();
        chain_nodes.sort_unstable();
        chain_nodes.dedup();
        for pair in chain_nodes.windows(2) {
            let l_idx = pair[0];
            let r_idx = pair[1];
            if !seen_coord_pairs.insert((l_idx, r_idx)) {
                continue;
            }
            let left_b = &bunsetsu_list[l_idx];
            let right_b = &bunsetsu_list[r_idx];
            let marker: String = left_b
                .attachments
                .case_morpheme_indices
                .iter()
                .filter(|&&m| token_identities[m].identity.has_subkind("parallel"))
                .map(|&m| morphemes[m].surface.as_str())
                .collect();
            coordinations.push(CoordinationLink {
                id: format!("coord{}", coordinations.len()),
                left_bunsetsu_id: left_b.id.clone(),
                right_bunsetsu_id: right_b.id.clone(),
                marker_surface: (!marker.is_empty()).then_some(marker),
                phrase_id: Some(pid.clone()),
                evidence: vec!["nominal_coordination_chain".into()],
                status: AnalysisStatus::Observed,
            });
        }
    }

    // 2g. ClausalModifier（状语/接续小句作为整体从句修饰语）
    for clause in clauses {
        if clause.kind == ClauseKind::Adverbial && clause.text_ranges.len() == 1 {
            let pid = format!("ph{}", phrases.len());
            phrases.push(PhraseUnit {
                id: pid,
                kind: PhraseKind::ClausalModifier,
                overall_identity: GrammaticalIdentity::observed(
                    UdPos::Adv,
                    Some("clausal"),
                    vec!["adverbial_clause_modifier".into()],
                ),
                head_bunsetsu_id: clause.head_bunsetsu_id.clone(),
                member_bunsetsu_ids: clause.member_bunsetsu_ids.clone(),
                child_phrase_ids: Vec::new(),
                char_range: clause.text_ranges[0],
                status: clause.status,
            });
        }
    }

    // 3. 构建小句及逻辑句内基础格依存关系（为 L8 提供已闭合词组端点与校验后的谓语目标）。
    let case_relations = build_basic_case_relations(
        morphemes,
        morphology,
        token_identities,
        quote_scopes,
        logical_sentences,
        bunsetsu_list,
        &id_to_b_idx,
        &bunsetsu_to_sentence,
        &bunsetsu_to_clause,
        &phrases,
        &head_to_phrase_ids,
        &coord_member_to_phrase,
        &modifications,
    );

    // 若某对文节已建立 QuoteComplement（如「逃げなきゃ、って -> 思っちゃって」），
    // 移除同对文节上的 ClausalAdverbial 修饰边，避免 GiNZA 将口语引述标为 advcl 后同时触发条件/状语分析。
    let quote_complement_pairs: HashSet<(&str, &str)> = case_relations
        .iter()
        .filter(|cr| cr.role == crate::phrase::BasicArgumentRole::QuoteComplement)
        .filter_map(|cr| {
            cr.predicate_bunsetsu_id
                .as_deref()
                .map(|pred_id| (cr.argument_bunsetsu_id.as_str(), pred_id))
        })
        .collect();
    if !quote_complement_pairs.is_empty() {
        modifications.retain(|m| {
            !(m.method == ModificationMethod::ClausalAdverbial
                && quote_complement_pairs
                    .contains(&(m.modifier_id.as_str(), m.head_id.as_str())))
        });
    }

    (phrases, modifications, case_relations, coordinations)
}

/// 判断带单「と」的文节是否属于副词性／情态修饰用法（非格助词「と」）：
/// - `dep_label == "advmod"`、L4 `adverb_to` 算子、或主辞为 `UdPos::Adv`／`副詞`／`形状詞-タリ`；
/// - 词汇化代词副词「〜となく／〜となしに」（如「何となく」「それとなく」「どことなく」）；
/// - 训读「一(ひと)〜」送假名（如「一と月」「一と通り」「一と口」「一と息」「一としきり」）；
/// - `形状詞-一般`（如「瀟洒」「清楚」「厳粛」）及 `名詞-形状詞可能`（如「静謐」「荘重」「華麗」）
///   构成的无「を」宾语情态「〜とした／〜としている／〜として」；以及 `形状詞-一般` 修饰非引述/比较/结果谓语。
pub(super) fn is_adverbial_to_bunsetsu(
    arg_b: &NormalizedBunsetsu,
    target_b: Option<&NormalizedBunsetsu>,
    morphemes: &[MorphemeToken],
    l4_adverb_to_morphemes: Option<&HashSet<usize>>,
    target_has_wo_object: bool,
) -> bool {
    let case_ms = &arg_b.attachments.case_morpheme_indices;
    if case_ms.len() == 3
        && morphemes[case_ms[0]].surface == "と"
        && morphemes[case_ms[1]].surface == "し"
        && morphemes[case_ms[2]].surface == "て"
        && !target_has_wo_object
        && (arg_b.head_morpheme_indices.iter().any(|&hm| {
            morphemes[hm].pos[0].as_deref() == Some("形状詞")
                || (morphemes[hm].pos[0].as_deref() == Some("接尾辞")
                    && morphemes[hm].pos[1].as_deref() == Some("形状詞的"))
        }) || arg_b
            .head_morpheme_indices
            .last()
            .is_some_and(|&hm| morphemes[hm].surface == "乎"))
    {
        return true;
    }
    let [m] = case_ms.as_slice() else {
        return false;
    };
    if morphemes[*m].surface != "と" {
        return false;
    }
    let arg_head_surface: String = arg_b
        .head_morpheme_indices
        .iter()
        .map(|&hm| morphemes[hm].surface.as_str())
        .collect();
    let is_kunyomi_ato_ashi = *m > 0
        && morphemes[*m - 1].surface == "後"
        && morphemes.get(*m + 1).is_some_and(|n| {
            morphemes[*m - 1].char_range[1] == morphemes[*m].char_range[0]
                && morphemes[*m].char_range[1] == n.char_range[0]
                && n.surface == "足"
        });
    if arg_b.dep_label.as_deref() == Some("advmod")
        || l4_adverb_to_morphemes.is_some_and(|set| set.contains(m))
        || arg_b.head_identity.ud_pos == UdPos::Adv
        || is_lexicalized_pronoun_to_naku(morphemes, *m)
        || is_kunyomi_ichito_okurigana(morphemes, *m, None)
        || is_kunyomi_ato_ashi
        || matches!(
            arg_head_surface.as_str(),
            "頓" | "一段" | "頑" | "浪々" | "堂" | "つん" | "歴乎"
        )
        || arg_b.head_morpheme_indices.iter().any(|&hm| {
            morphemes[hm].pos[0].as_deref() == Some("副詞")
                || (morphemes[hm].pos[0].as_deref() == Some("形状詞")
                    && morphemes[hm].pos[1].as_deref() == Some("タリ"))
                || (morphemes[hm].pos[0].as_deref() == Some("接尾辞")
                    && morphemes[hm].pos[1].as_deref() == Some("形状詞的"))
        })
    {
        return true;
    }

    let is_general_keijoushi = arg_b.head_morpheme_indices.iter().any(|&hm| {
        morphemes[hm].pos[0].as_deref() == Some("形状詞")
            && morphemes[hm].pos[1].as_deref() == Some("一般")
    });
    let is_keijoushi_kanou = arg_b.head_morpheme_indices.iter().any(|&hm| {
        morphemes[hm].pos[0].as_deref() == Some("名詞")
            && morphemes[hm].pos[2].as_deref() == Some("形状詞可能")
    });
    if !is_general_keijoushi && !is_keijoushi_kanou {
        return false;
    }

    if let Some(tb) = target_b {
        let tb_is_suru = tb.head_morpheme_indices.iter().any(|&hm| {
            matches!(morphemes[hm].lemma.as_deref(), Some("する" | "為る"))
        });
        if tb_is_suru {
            let tb_is_stative_shita_or_shite = tb.head_morpheme_indices.iter().any(|&hm| {
                matches!(morphemes[hm].lemma.as_deref(), Some("する" | "為る"))
                    && morphemes[hm].surface == "し"
            }) && tb.morpheme_indices.iter().any(|&m_idx| {
                matches!(morphemes[m_idx].surface.as_str(), "た" | "だ" | "て" | "で")
            });
            return !target_has_wo_object && tb_is_stative_shita_or_shite;
        }
        if !is_general_keijoushi || arg_b.dep_label.as_deref() == Some("ccomp") {
            return false;
        }
        let tb_is_semantic_to_predicate = tb.head_morpheme_indices.iter().any(|&hm| {
            let lem = morphemes[hm].lemma.as_deref().unwrap_or(morphemes[hm].surface.as_str());
            QUOTE_SPEECH_PREDICATE_LEMMAS.contains(&lem)
                || matches!(
                    lem,
                    "比べる"
                        | "くらべる"
                        | "比較"
                        | "違う"
                        | "ちがう"
                        | "異なる"
                        | "ことなる"
                        | "同じ"
                        | "おなじ"
                        | "等しい"
                        | "ひとしい"
                        | "似る"
                        | "にる"
                        | "一致"
                        | "反する"
                        | "はんする"
                        | "逆"
                        | "反対"
                        | "同様"
                        | "択ぶ"
                        | "すれすれ"
                        | "大違い"
                        | "相違"
                        | "別"
                        | "なる"
                        | "成る"
                        | "変わる"
                        | "変える"
                        | "化す"
                        | "かす"
                        | "転じる"
                        | "変じる"
                        | "仮定"
                        | "みなす"
                        | "見なす"
                        | "見做す"
                        | "見立てる"
                        | "定める"
                        | "位置づける"
                        | "生まれる"
                        | "生れる"
                )
        });
        return !tb_is_semantic_to_predicate;
    }

    is_general_keijoushi && arg_b.dep_label.as_deref() != Some("ccomp")
}

