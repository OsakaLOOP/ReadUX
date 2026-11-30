//! L7.4 词组范围闭合、整体身份推导、八类基础修饰关系、并列归组、口语倒装阻断及基础格依存关系。
use crate::{
    model::MorphemeToken,
    morphology::{ConnectionForm, MorphologyArtifact},
    phrase::{
        clause::{effective_quote_scope, is_compatible_scope_target},
        is_adnominal_compound_case_surface, AnalysisStatus, BasicArgumentRole,
        BasicCaseMarkerKind, BasicCaseRelation, ClauseKind, CoordinationLink, GrammaticalIdentity,
        LogicalSentence, ModificationMethod, ModificationRelation, NormalizedBunsetsu, PhraseKind,
        PhraseUnit, QuoteScope, QuoteScopeKind, SyntacticClause, TokenIdentity, UdPos,
        WordFormationUnit, QUOTE_SPEECH_PREDICATE_LEMMAS,
    },
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

        // 分类九类基础修饰方法
        if let Some((method, marker_surface, evidence)) = classify_modification(
            mod_b,
            head_b,
            dep_label,
            morphemes,
            token_identities,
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
    );

    (phrases, modifications, case_relations, coordinations)
}

fn is_colloquial_inversion_blocked(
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

fn has_parallel_particle(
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

fn is_adnominal_case_combination(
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

fn classify_modification(
    mod_b: &NormalizedBunsetsu,
    head_b: &NormalizedBunsetsu,
    dep_label: &str,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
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
            if case_surface == "という" || case_surface == "といった" {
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

    // 2. 连用修饰：advmod / 形容词く形・形容动词に形 advcl / 状语小句 advcl
    if dep_label == "advmod" {
        let marker = if case_surface == "と" {
            Some("と".into())
        } else {
            None
        };
        return Some((
            ModificationMethod::AdverbialDirect,
            marker,
            vec!["ginza_advmod".into()],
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
fn add_local_fallback_modifications(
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
        if !right.head_identity.ud_pos.is_nominal() {
            continue;
        }
        if left.head_identity.ud_pos == UdPos::Det
            || left.head_identity.has_subkind("adnominal")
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
                    method: ModificationMethod::NoAttributive,
                    marker_surface: Some("の".into()),
                    evidence: vec!["local_fallback_no".into()],
                    status: AnalysisStatus::Observed,
                });
            }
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

fn is_skipped_subtree_bunsetsu(b: &NormalizedBunsetsu) -> bool {
    b.head_identity.ud_pos == UdPos::Intj
        || matches!(
            b.dep_label.as_deref(),
            Some("discourse" | "dep" | "punct" | "dislocated")
        )
}

fn has_utterance_break(chars: &[char], start: usize, end: usize) -> bool {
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

fn is_comma_separated_coordinating_advcl(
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
fn collect_modifier_subtree_bunsetsu(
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
fn expand_modifier_constituent_ranges(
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
fn collect_nominal_closure(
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
fn content_bounding_range(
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

fn collect_child_phrases(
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

#[allow(clippy::too_many_arguments)]
fn build_basic_case_relations(
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    quote_scopes: &[QuoteScope],
    logical_sentences: &[LogicalSentence],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    bunsetsu_to_clause: &HashMap<usize, &SyntacticClause>,
    phrases: &[PhraseUnit],
    head_to_phrase_ids: &HashMap<usize, Vec<String>>,
    coord_member_to_phrase: &HashMap<usize, usize>,
) -> Vec<BasicCaseRelation> {
    let mut relations = Vec::new();

    // 预统计每个谓语文节是否已有显式「が」主语、「を」宾语与「は」主题，供区分 Subject / DirectObject / Topic 及裸体言推断。
    let mut predicates_with_ga_subject: HashSet<usize> = HashSet::new();
    let mut predicates_with_wo_object: HashSet<usize> = HashSet::new();
    let mut predicates_with_topic_wa: HashSet<usize> = HashSet::new();
    for b in bunsetsu_list {
        let Some(&target_idx) = b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_b_idx.get(id))
        else {
            continue;
        };
        if b.dep_label.as_deref() == Some("nsubj")
            && b.attachments
                .case_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "が")
        {
            predicates_with_ga_subject.insert(target_idx);
        }
        if (b.dep_label.as_deref() == Some("obj")
            || b.attachments
                .case_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "を"))
            && !b.attachments.case_morpheme_indices.iter().any(|&m| {
                token_identities[m].identity.has_subkind("compound_case_head")
            })
        {
            predicates_with_wo_object.insert(target_idx);
        }
        if b.attachments
            .case_morpheme_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("topic_focus"))
        {
            predicates_with_topic_wa.insert(target_idx);
        }
    }

    for (b_idx, arg_b) in bunsetsu_list.iter().enumerate() {
        // 已被吸收为体言并列左侧成员的文节不单独作为重复论元，改由并列右主辞整体承载格关系
        if coord_member_to_phrase.contains_key(&b_idx) {
            continue;
        }
        // 跳过纯连体修饰项（「の」/「という」/「って」/「における・による・に対する・に関する・との・への」等连体复合助词与并列助词，归 ModificationRelation 或 Coordination 处理）
        let case_surf: String = arg_b
            .attachments
            .case_morpheme_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();
        let target_is_nominal = arg_b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_b_idx.get(id))
            .is_some_and(|&idx| bunsetsu_list[idx].head_identity.ud_pos.is_nominal());
        let is_adnominal_case_skip = !arg_b.attachments.case_morpheme_indices.is_empty()
            && ((arg_b.dep_label.as_deref() == Some("nmod")
                && (is_adnominal_case_combination(arg_b, &case_surf, token_identities)
                    || arg_b.attachments.case_morpheme_indices.iter().all(|&m| {
                        matches!(
                            morphemes[m].surface.as_str(),
                            "の" | "と" | "いっ" | "いう" | "た"
                        ) || token_identities[m].identity.has_subkind("parallel")
                            || token_identities[m].identity.has_subkind("appositive_tte")
                    })))
                || (target_is_nominal
                    && matches!(
                        arg_b.dep_label.as_deref(),
                        Some("nmod" | "amod" | "obl" | "acl")
                    )
                    && (is_adnominal_case_combination(arg_b, &case_surf, token_identities)
                        || case_surf == "の"
                        || arg_b
                            .attachments
                            .case_morpheme_indices
                            .iter()
                            .all(|&m| token_identities[m].identity.has_subkind("appositive_tte")))));
        let is_root_adnominal_compound_case = arg_b.dep_label.as_deref() == Some("ROOT")
            && is_adnominal_compound_case_surface(&case_surf);
        if is_adnominal_case_skip || is_root_adnominal_compound_case {
            continue;
        }
        // 跳过副词性「〜と」（advmod）
        if arg_b.dep_label.as_deref() == Some("advmod")
            && arg_b.attachments.case_morpheme_indices.len() == 1
            && morphemes[arg_b.attachments.case_morpheme_indices[0]].surface == "と"
        {
            continue;
        }

        let has_case_markers = !arg_b.attachments.case_morpheme_indices.is_empty();
        let is_zero_marked_adverbial = !has_case_markers
            && arg_b.head_identity.has_subkind("adverbial")
            && arg_b.dep_label.as_deref() == Some("obl");
        let is_zero_marked_bare_nominal = !has_case_markers
            && !is_zero_marked_adverbial
            && arg_b.head_identity.ud_pos.is_nominal()
            && !arg_b.is_predicate
            && arg_b.attachments.connective_morpheme_indices.is_empty()
            && arg_b.attachments.auxiliary_morpheme_indices.is_empty()
            && arg_b.attachments.final_particle_indices.is_empty()
            && (matches!(
                arg_b.dep_label.as_deref(),
                Some("nsubj" | "csubj" | "obj" | "dislocated" | "obl")
            ) || (arg_b.dep_label.as_deref() == Some("dep")
                && arg_b.dep_target_bunsetsu_id.is_some()));
        if !has_case_markers && !is_zero_marked_adverbial && !is_zero_marked_bare_nominal {
            continue;
        }

        let marker_indices = arg_b.attachments.case_morpheme_indices.clone();
        let marker_surface: String = marker_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();

        let marker_kind = if is_zero_marked_adverbial || is_zero_marked_bare_nominal {
            BasicCaseMarkerKind::ZeroMarked
        } else if marker_indices.iter().any(|&m| {
            token_identities[m].identity.has_subkind("compound_case_head")
                || token_identities[m]
                    .identity
                    .fixed_group
                    .as_ref()
                    .is_some_and(|fg| fg.group_kind == "compound_case")
        }) {
            BasicCaseMarkerKind::CompoundCase
        } else if marker_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("topic_focus"))
        {
            BasicCaseMarkerKind::TopicFocus
        } else {
            BasicCaseMarkerKind::SimpleCase
        };

        // 确定最外层闭合论元词组（优先 CoordinationPhrase > NominalizedPhrase > NominalPhrase > CompoundNominal）
        let best_phrase = head_to_phrase_ids.get(&b_idx).and_then(|ids| {
            ids.iter()
                .filter_map(|id| phrases.iter().find(|p| &p.id == id))
                .filter(|p| {
                    matches!(
                        p.kind,
                        PhraseKind::CoordinationPhrase
                            | PhraseKind::NominalizedPhrase
                            | PhraseKind::NominalPhrase
                            | PhraseKind::CompoundNominal
                    )
                })
                .max_by_key(|p| p.char_range[1] - p.char_range[0])
        });
        let argument_phrase_id = best_phrase.map(|p| p.id.clone());
        let argument_char_range = best_phrase
            .map(|p| p.char_range)
            .unwrap_or(arg_b.head_morpheme_range);

        // 确定目标谓语并执行引号范围约束校验
        let mut evidence = Vec::new();
        let (predicate_idx, repaired_by_scope) = resolve_case_target_predicate(
            b_idx,
            arg_b,
            morphemes,
            token_identities,
            bunsetsu_list,
            id_to_b_idx,
            bunsetsu_to_sentence,
            logical_sentences,
            quote_scopes,
        );
        if is_zero_marked_bare_nominal && predicate_idx.is_none() {
            continue;
        }
        if repaired_by_scope
            || arg_b
                .adjustments
                .iter()
                .any(|a| a == "repaired_by:quote_scope_dep")
        {
            evidence.push("repaired_by:quote_scope_check".into());
        } else if arg_b
            .adjustments
            .iter()
            .any(|a| a == "reattach_topic_out_of_acl")
        {
            evidence.push("repaired_by:topic_out_of_acl".into());
        } else if arg_b.dep_target_bunsetsu_id.is_some() {
            evidence.push("ginza_dep".into());
        }

        let target_is_speech = predicate_idx.is_some_and(|p_idx| {
            bunsetsu_list[p_idx].head_morpheme_indices.iter().any(|&m| {
                let lemma = morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface);
                QUOTE_SPEECH_PREDICATE_LEMMAS.contains(&lemma)
            })
        });
        let target_is_only_hanasu = predicate_idx.is_some_and(|p_idx| {
            bunsetsu_list[p_idx].head_morpheme_indices.iter().all(|&m| {
                (morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface)) == "話す"
            })
        });

        // 若「と/とは/って」位于或紧贴闭合引号，提取所属 QuoteScope，供 QuoteComplement 判定与完整引文范围使用
        let matching_quote_scope = matches!(marker_surface.as_str(), "と" | "とは" | "って")
            .then(|| {
                quote_scopes
                    .iter()
                    .filter(|qs| {
                        matches!(qs.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote)
                    })
                    .filter(|qs| {
                        (qs.char_range[0] <= arg_b.head_morpheme_range[0]
                            && arg_b.head_morpheme_range[1] <= qs.char_range[1]
                            && arg_b.char_range[1] >= qs.char_range[1])
                            || (arg_b.head_morpheme_range[0] >= qs.char_range[1]
                                && arg_b.char_range[0] <= qs.char_range[1])
                    })
                    .max_by_key(|qs| qs.char_range[1] - qs.char_range[0])
            })
            .flatten();

        let speech_trigger = target_is_speech
            && (!target_is_only_hanasu
                || !arg_b.head_identity.ud_pos.is_nominal()
                || matches!(marker_surface.as_str(), "とは" | "って"));

        let dep_label = arg_b.dep_label.as_deref().unwrap_or("");
        let mut status = AnalysisStatus::Observed;
        let role = if marker_kind == BasicCaseMarkerKind::CompoundCase {
            // 复合助词角色覆写（例如「経験を通じて」即使原始边为 obj 也覆写为 CompoundOblique）
            if dep_label == "obj" {
                evidence.push("override_compound_case_obj".into());
            }
            BasicArgumentRole::CompoundOblique
        } else if matches!(marker_surface.as_str(), "と" | "とは" | "って")
            && (speech_trigger
                || dep_label == "ccomp"
                || arg_b.is_predicate
                || matching_quote_scope.is_some())
        {
            // 引用「と」/「って」归并（统一 ccomp、advcl 与带引号引语）
            evidence.push("normalized_quote_complement".into());
            BasicArgumentRole::QuoteComplement
        } else if is_zero_marked_bare_nominal {
            let ent = arg_b.head_identity.entity_label.as_deref().unwrap_or("");
            let is_temporal_ent = ent == "Date"
                || ent == "Time"
                || ent == "Era"
                || ent == "Age"
                || ent.starts_with("Period_")
                || ent.starts_with("Timex_");
            let is_quantifier = arg_b.head_identity.ud_pos == UdPos::Num
                || ent.starts_with("N_")
                || ent.starts_with("Numex")
                || matches!(ent, "Frequency" | "Ordinal_Number" | "Rank" | "Percent" | "Money");
            let is_location_ent = matches!(
                ent,
                "Location" | "Location_Other" | "City" | "Province" | "Country"
                    | "Domestic_Region" | "GPE_Other" | "Facility" | "Facility_Part"
                    | "Station" | "GOE_Other"
            );
            let is_animate = arg_b.head_identity.ud_pos == UdPos::Pron
                || matches!(ent, "Person" | "God" | "Organization" | "Company" | "School" | "Animal");

            if matches!(dep_label, "nsubj" | "csubj") {
                evidence.push("zero_marked_nsubj".into());
                BasicArgumentRole::Subject
            } else if dep_label == "obj" {
                evidence.push("zero_marked_obj".into());
                BasicArgumentRole::DirectObject
            } else if dep_label == "dislocated" {
                evidence.push("zero_marked_dislocated".into());
                BasicArgumentRole::Topic
            } else if is_temporal_ent || is_quantifier {
                evidence.push(if is_quantifier {
                    "zero_marked_quantifier".into()
                } else {
                    "zero_marked_adverbial".into()
                });
                BasicArgumentRole::Oblique
            } else if is_location_ent {
                evidence.push("zero_marked_bare_nominal_oblique".into());
                status = AnalysisStatus::Candidate;
                BasicArgumentRole::Oblique
            } else if is_animate {
                status = AnalysisStatus::Candidate;
                if predicate_idx.is_some_and(|p| !predicates_with_ga_subject.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_subject".into());
                    BasicArgumentRole::Subject
                } else if predicate_idx.is_some_and(|p| !predicates_with_topic_wa.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_topic".into());
                    BasicArgumentRole::Topic
                } else {
                    evidence.push("zero_marked_bare_nominal_target".into());
                    BasicArgumentRole::IndirectTarget
                }
            } else {
                status = AnalysisStatus::Candidate;
                if predicate_idx.is_some_and(|p| {
                    predicates_with_ga_subject.contains(&p) && !predicates_with_wo_object.contains(&p)
                }) {
                    evidence.push("zero_marked_bare_nominal_obj".into());
                    BasicArgumentRole::DirectObject
                } else if predicate_idx.is_some_and(|p| {
                    !predicates_with_ga_subject.contains(&p) && predicates_with_wo_object.contains(&p)
                }) {
                    evidence.push("zero_marked_bare_nominal_subject".into());
                    BasicArgumentRole::Subject
                } else if predicate_idx.is_some_and(|p| !predicates_with_topic_wa.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_topic".into());
                    BasicArgumentRole::Topic
                } else {
                    evidence.push("zero_marked_bare_nominal_oblique".into());
                    BasicArgumentRole::Oblique
                }
            }
        } else if matches!(dep_label, "nsubj" | "csubj") {
            if marker_kind == BasicCaseMarkerKind::TopicFocus
                && predicate_idx.is_some_and(|p| predicates_with_ga_subject.contains(&p))
            {
                BasicArgumentRole::Topic
            } else {
                BasicArgumentRole::Subject
            }
        } else if dep_label == "obj" || marker_surface == "を" {
            BasicArgumentRole::DirectObject
        } else if marker_kind == BasicCaseMarkerKind::TopicFocus {
            BasicArgumentRole::Topic
        } else if matches!(marker_surface.as_str(), "に" | "へ") {
            BasicArgumentRole::IndirectTarget
        } else if marker_surface == "が" {
            BasicArgumentRole::Subject
        } else {
            BasicArgumentRole::Oblique
        };

        let argument_char_range = if role == BasicArgumentRole::QuoteComplement {
            matching_quote_scope
                .map(|qs| qs.char_range)
                .unwrap_or(argument_char_range)
        } else {
            argument_char_range
        };

        let clause_id = predicate_idx
            .and_then(|p_idx| bunsetsu_to_clause.get(&p_idx))
            .or_else(|| bunsetsu_to_clause.get(&b_idx))
            .map(|c| c.id.clone());

        relations.push(BasicCaseRelation {
            id: format!("cr{}", relations.len()),
            argument_bunsetsu_id: arg_b.id.clone(),
            argument_phrase_id,
            argument_char_range,
            marker_kind,
            marker_surface,
            marker_morpheme_indices: marker_indices,
            role,
            predicate_bunsetsu_id: predicate_idx.map(|p| bunsetsu_list[p].id.clone()),
            clause_id,
            entity_label: arg_b.head_identity.entity_label.clone(),
            evidence,
            status,
        });
    }

    relations
}

#[allow(clippy::too_many_arguments)]
fn resolve_case_target_predicate(
    arg_b_idx: usize,
    arg_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    logical_sentences: &[LogicalSentence],
    quote_scopes: &[QuoteScope],
) -> (Option<usize>, bool) {
    let arg_scope = effective_quote_scope(arg_b, quote_scopes, morphemes, token_identities);
    let sent_idx = bunsetsu_to_sentence.get(&arg_b_idx).copied();

    // 1. 尝试沿 GiNZA 依存目标定位合法谓语
    if let Some(target_id) = arg_b.dep_target_bunsetsu_id.as_deref() {
        if let Some(&target_idx) = id_to_b_idx.get(target_id) {
            let same_sentence = bunsetsu_to_sentence.get(&target_idx).copied() == sent_idx;
            let target_scope = effective_quote_scope(
                &bunsetsu_list[target_idx],
                quote_scopes,
                morphemes,
                token_identities,
            );
            // 禁止外层成分挂入更深层引号内谓语（修正 s05「女性は」挂入引号内「初めて」）
            let violates_quote_scope = !is_compatible_scope_target(
                arg_scope.map(|s| s.id.as_str()),
                target_scope.map(|s| s.id.as_str()),
                quote_scopes,
            );
            if same_sentence && !violates_quote_scope {
                if bunsetsu_list[target_idx].is_predicate {
                    return (Some(target_idx), false);
                }
                // 目标是体言时（例如受文节拆分或名词短语影响），继续向上一级寻找谓语
                if let Some(upper_id) = bunsetsu_list[target_idx].dep_target_bunsetsu_id.as_deref() {
                    if let Some(&upper_idx) = id_to_b_idx.get(upper_id) {
                        let upper_scope = effective_quote_scope(
                            &bunsetsu_list[upper_idx],
                            quote_scopes,
                            morphemes,
                            token_identities,
                        );
                        if bunsetsu_to_sentence.get(&upper_idx).copied() == sent_idx
                            && is_compatible_scope_target(
                                arg_scope.map(|s| s.id.as_str()),
                                upper_scope.map(|s| s.id.as_str()),
                                quote_scopes,
                            )
                            && bunsetsu_list[upper_idx].is_predicate
                        {
                            return (Some(upper_idx), false);
                        }
                    }
                }
            } else if violates_quote_scope || !same_sentence {
                // 触发引号/逻辑句范围约束修正：在同逻辑句内向右查找同范围层级最近的合法谓语
                if let Some(repaired) = find_next_predicate_in_scope(
                    arg_b_idx,
                    arg_scope.map(|s| s.id.as_str()),
                    sent_idx,
                    morphemes,
                    token_identities,
                    logical_sentences,
                    bunsetsu_list,
                    id_to_b_idx,
                    quote_scopes,
                ) {
                    return (Some(repaired), true);
                }
            }
        }
    }

    // 2. 悬空外层主语（如 p06/p08 逻辑句重整后）向右检索同层级合法谓语
    if let Some(repaired) = find_next_predicate_in_scope(
        arg_b_idx,
        arg_scope.map(|s| s.id.as_str()),
        sent_idx,
        morphemes,
        token_identities,
        logical_sentences,
        bunsetsu_list,
        id_to_b_idx,
        quote_scopes,
    ) {
        return (Some(repaired), arg_b.dep_target_bunsetsu_id.is_some());
    }

    (None, false)
}

#[allow(clippy::too_many_arguments)]
fn find_next_predicate_in_scope(
    from_b_idx: usize,
    expected_scope_id: Option<&str>,
    sent_idx: Option<usize>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    logical_sentences: &[LogicalSentence],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    quote_scopes: &[QuoteScope],
) -> Option<usize> {
    let sent = logical_sentences.get(sent_idx?)?;
    sent.bunsetsu_ids
        .iter()
        .filter_map(|id| id_to_b_idx.get(id.as_str()).copied())
        .find(|&candidate_idx| {
            candidate_idx > from_b_idx
                && bunsetsu_list[candidate_idx].is_predicate
                && effective_quote_scope(
                    &bunsetsu_list[candidate_idx],
                    quote_scopes,
                    morphemes,
                    token_identities,
                )
                .map(|s| s.id.as_str())
                    == expected_scope_id
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phrase::BunsetsuAttachments;

    fn mock_bunsetsu(
        id: &str,
        range: [usize; 2],
        head_range: [usize; 2],
        ud_pos: UdPos,
        is_predicate: bool,
        dep_target: Option<&str>,
        dep_label: Option<&str>,
    ) -> NormalizedBunsetsu {
        NormalizedBunsetsu {
            id: id.into(),
            char_range: range,
            morpheme_indices: Vec::new(),
            ginza_token_ids: Vec::new(),
            head_morpheme_range: head_range,
            head_morpheme_indices: Vec::new(),
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(ud_pos, None, Vec::new()),
            attachments: BunsetsuAttachments::default(),
            is_predicate,
            dep_target_bunsetsu_id: dep_target.map(ToOwned::to_owned),
            dep_label: dep_label.map(ToOwned::to_owned),
            adjustments: Vec::new(),
            status: AnalysisStatus::Observed,
        }
    }

    #[test]
    fn expands_adnominal_modifier_constituent_and_blocks_utterance_break() {
        // 0..3 人気の | 3..5 ない | 5..8 踊り場
        let text = "人気のない踊り場";
        let chars: Vec<char> = text.chars().collect();
        let bunsetsu = vec![
            mock_bunsetsu("nb0", [0, 3], [0, 2], UdPos::Noun, false, Some("nb1"), Some("nsubj")),
            mock_bunsetsu("nb1", [3, 5], [3, 5], UdPos::Adj, true, Some("nb2"), Some("acl")),
            mock_bunsetsu("nb2", [5, 8], [5, 8], UdPos::Noun, false, None, Some("ROOT")),
        ];
        let mut children = HashMap::new();
        children.insert(1usize, vec![0usize]);
        children.insert(2usize, vec![1usize]);
        let mut sent = HashMap::new();
        sent.insert(0usize, 0usize);
        sent.insert(1usize, 0usize);
        sent.insert(2usize, 0usize);

        let ranges = expand_modifier_constituent_ranges(
            1,
            2,
            &chars,
            &[],
            &[],
            &bunsetsu,
            &children,
            &sent,
        );
        assert_eq!(ranges, vec![[0, 5]]);

        // 省略号断隔与感叹词不进入体言闭合
        let broken_text = "ごめん！急な用事";
        let broken_chars: Vec<char> = broken_text.chars().collect();
        assert!(has_utterance_break(&broken_chars, 0, 4));
        assert!(!has_utterance_break(&broken_chars, 4, 8));
    }

    #[test]
    fn nominal_closure_excludes_intj_and_right_side_members() {
        let text = "あああ、急な用事。";
        let chars: Vec<char> = text.chars().collect();
        let bunsetsu = vec![
            mock_bunsetsu("nb0", [0, 4], [0, 3], UdPos::Intj, false, Some("nb1"), Some("discourse")),
            mock_bunsetsu("nb1", [4, 6], [4, 5], UdPos::Adj, true, Some("nb2"), Some("acl")),
            mock_bunsetsu("nb2", [6, 9], [6, 8], UdPos::Noun, false, None, Some("ROOT")),
        ];
        let clauses = vec![SyntacticClause {
            id: "sc0".into(),
            kind: ClauseKind::Adnominal,
            logical_sentence_id: Some("ls0".into()),
            quote_scope_id: None,
            parent_clause_id: None,
            head_bunsetsu_id: "nb1".into(),
            member_bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into()],
            text_ranges: vec![[0, 9]],
            connective_surface: None,
            status: AnalysisStatus::Observed,
        }];
        let id_to_b_idx: HashMap<&str, usize> = bunsetsu
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let mut mods = BTreeMap::new();
        mods.insert(2usize, vec![1usize]);

        let members = collect_nominal_closure(
            2,
            &chars,
            &[],
            &[],
            &bunsetsu,
            &clauses,
            &id_to_b_idx,
            &HashMap::new(),
            &HashMap::new(),
            &mods,
            &BTreeMap::new(),
            None,
        );
        assert_eq!(members, vec![1, 2]);
    }

    #[test]
    fn quote_complement_spans_full_quote_and_comitative_to_hanasu_stays_oblique() {
        // 1) 「『いい話』と話す」-> QuoteComplement 覆盖整个引号域 [0, 5]
        // 2) 「人と話す」-> 普通体言 + と + 話す 保留 Oblique，不误归为 QuoteComplement
        let text = "『いい話』と人と話す。";
        let morphs = vec![
            MorphemeToken {
                id: "m0".into(), source_index: 0, surface: "『".into(), char_range: [0, 1],
                pos: [Some("補助記号".into()), None, None, None], lemma: Some("『".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m1".into(), source_index: 1, surface: "いい話".into(), char_range: [1, 4],
                pos: [Some("名詞".into()), None, None, None], lemma: Some("いい話".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m2".into(), source_index: 2, surface: "』".into(), char_range: [4, 5],
                pos: [Some("補助記号".into()), None, None, None], lemma: Some("』".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m3".into(), source_index: 3, surface: "と".into(), char_range: [5, 6],
                pos: [Some("助詞".into()), None, None, None], lemma: Some("と".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m4".into(), source_index: 4, surface: "人".into(), char_range: [6, 7],
                pos: [Some("名詞".into()), None, None, None], lemma: Some("人".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m5".into(), source_index: 5, surface: "と".into(), char_range: [7, 8],
                pos: [Some("助詞".into()), None, None, None], lemma: Some("と".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m6".into(), source_index: 6, surface: "話す".into(), char_range: [8, 10],
                pos: [Some("動詞".into()), None, None, None], lemma: Some("話す".into()), reading: None, query_forms: Vec::new(),
            },
        ];
        let tis = vec![
            TokenIdentity { morpheme_index: 0, ginza_token_id: None, char_range: [0, 1], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("quote_open"), Vec::new()) },
            TokenIdentity { morpheme_index: 1, ginza_token_id: None, char_range: [1, 4], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Noun, Some("common"), Vec::new()) },
            TokenIdentity { morpheme_index: 2, ginza_token_id: None, char_range: [4, 5], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("quote_close"), Vec::new()) },
            TokenIdentity { morpheme_index: 3, ginza_token_id: None, char_range: [5, 6], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("case"), Vec::new()) },
            TokenIdentity { morpheme_index: 4, ginza_token_id: None, char_range: [6, 7], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Noun, Some("common"), Vec::new()) },
            TokenIdentity { morpheme_index: 5, ginza_token_id: None, char_range: [7, 8], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("case"), Vec::new()) },
            TokenIdentity { morpheme_index: 6, ginza_token_id: None, char_range: [8, 10], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("main"), Vec::new()) },
        ];
        let mut b0 = mock_bunsetsu("nb0", [0, 6], [1, 4], UdPos::Noun, false, Some("nb2"), Some("obl"));
        b0.attachments.case_morpheme_indices = vec![3];
        let mut b1 = mock_bunsetsu("nb1", [6, 8], [6, 7], UdPos::Noun, false, Some("nb2"), Some("obl"));
        b1.attachments.case_morpheme_indices = vec![5];
        let mut b2 = mock_bunsetsu("nb2", [8, 11], [8, 10], UdPos::Verb, true, None, Some("ROOT"));
        b2.head_morpheme_indices = vec![6];
        let bunsetsu = vec![b0, b1, b2];
        let scopes = crate::phrase::clause::build_quote_scopes(text);
        let ls = vec![LogicalSentence {
            id: "ls0".into(), char_range: [0, 11], text_ranges: vec![[0, 11]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into()],
            root_bunsetsu_id: Some("nb2".into()), reconstructed: false, diagnostics: Vec::new(),
        }];
        let id_to_b_idx: HashMap<&str, usize> = bunsetsu.iter().enumerate().map(|(i, b)| (b.id.as_str(), i)).collect();
        let mut b_to_sent = HashMap::new();
        b_to_sent.insert(0usize, 0usize);
        b_to_sent.insert(1usize, 0usize);
        b_to_sent.insert(2usize, 0usize);
        let relations = build_basic_case_relations(
            &morphs, &tis, &scopes, &ls, &bunsetsu, &id_to_b_idx, &b_to_sent,
            &HashMap::new(), &[], &HashMap::new(), &HashMap::new(),
        );
        assert_eq!(relations.len(), 2);
        assert_eq!(relations[0].role, BasicArgumentRole::QuoteComplement);
        assert_eq!(relations[0].argument_char_range, [0, 5]);
        assert_eq!(relations[1].role, BasicArgumentRole::Oblique);
    }

    #[test]
    fn zero_marked_bare_nominals_and_repaired_dep_connective_clauses() {
        // 「わたし、一羽食べてて！」：
        // 1) 「わたし、」(PRON, obl -> 食べてて！) 纳入 ZeroMarked + Subject(Candidate)
        // 2) 「一羽」(NUM/N_Animal, obl -> 食べてて！) 保持 ZeroMarked + Oblique，不误标为主/宾语
        let _text = "わたし、一羽食べてて！";
        let morphs = vec![
            MorphemeToken {
                id: "m0".into(), source_index: 0, surface: "わたし".into(), char_range: [0, 3],
                pos: [Some("代名詞".into()), None, None, None], lemma: Some("私".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m1".into(), source_index: 1, surface: "、".into(), char_range: [3, 4],
                pos: [Some("補助記号".into()), None, None, None], lemma: Some("、".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m2".into(), source_index: 2, surface: "一羽".into(), char_range: [4, 6],
                pos: [Some("名詞".into()), Some("数詞".into()), None, None], lemma: Some("一羽".into()), reading: None, query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m3".into(), source_index: 3, surface: "食べ".into(), char_range: [6, 8],
                pos: [Some("動詞".into()), None, None, None], lemma: Some("食べる".into()), reading: None, query_forms: Vec::new(),
            },
        ];
        let tis = vec![
            TokenIdentity { morpheme_index: 0, ginza_token_id: None, char_range: [0, 3], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Pron, None, Vec::new()) },
            TokenIdentity { morpheme_index: 1, ginza_token_id: None, char_range: [3, 4], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("comma"), Vec::new()) },
            TokenIdentity { morpheme_index: 2, ginza_token_id: None, char_range: [4, 6], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Num, None, Vec::new()) },
            TokenIdentity { morpheme_index: 3, ginza_token_id: None, char_range: [6, 8], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("main"), Vec::new()) },
        ];
        let mut b0 = mock_bunsetsu("nb0", [0, 4], [0, 3], UdPos::Pron, false, Some("nb2"), Some("obl"));
        b0.head_morpheme_indices = vec![0];
        let mut b1 = mock_bunsetsu("nb1", [4, 6], [4, 6], UdPos::Num, false, Some("nb2"), Some("obl"));
        b1.head_morpheme_indices = vec![2];
        let mut b2 = mock_bunsetsu("nb2", [6, 11], [6, 8], UdPos::Verb, true, None, Some("ROOT"));
        b2.head_morpheme_indices = vec![3];
        let bunsetsu = vec![b0, b1, b2];
        let scopes = Vec::new();
        let ls = vec![LogicalSentence {
            id: "ls0".into(), char_range: [0, 11], text_ranges: vec![[0, 11]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into()],
            root_bunsetsu_id: Some("nb2".into()), reconstructed: false, diagnostics: Vec::new(),
        }];
        let id_to_b_idx: HashMap<&str, usize> = bunsetsu.iter().enumerate().map(|(i, b)| (b.id.as_str(), i)).collect();
        let mut b_to_sent = HashMap::new();
        b_to_sent.insert(0usize, 0usize);
        b_to_sent.insert(1usize, 0usize);
        b_to_sent.insert(2usize, 0usize);
        let relations = build_basic_case_relations(
            &morphs, &tis, &scopes, &ls, &bunsetsu, &id_to_b_idx, &b_to_sent,
            &HashMap::new(), &[], &HashMap::new(), &HashMap::new(),
        );
        assert_eq!(relations.len(), 2);
        assert_eq!(relations[0].marker_kind, BasicCaseMarkerKind::ZeroMarked);
        assert_eq!(relations[0].role, BasicArgumentRole::Subject);
        assert_eq!(relations[0].status, AnalysisStatus::Candidate);
        assert_eq!(relations[1].marker_kind, BasicCaseMarkerKind::ZeroMarked);
        assert_eq!(relations[1].role, BasicArgumentRole::Oblique);
    }
}
