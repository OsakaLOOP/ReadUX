//! L7.1 接头辞、接尾辞与复合名词构词范围及整体词类推导。
//! 独立于词典整体收录状态，综合消费 GiNZA BasicPhrase（bunsetu_phrase_span）、
//! CONT/SEM_HEAD、Sudachi B/A 级 sub_tokens、compound 依存边与 ENE 命名实体。
use crate::{
    model::{MorphemeToken, ProviderToken},
    phrase::{
        AnalysisStatus, GrammaticalIdentity, TokenIdentity, UdPos, WordFormationKind,
        WordFormationUnit,
    },
    source_alignment::{AlignedGinzaToken, SourceAlignmentIndex},
};
use std::collections::{BTreeMap, BTreeSet};

/// 推导词级接辞构词与复合名词单元。
pub fn derive_word_formations(
    _text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    alignment: &SourceAlignmentIndex,
) -> Vec<WordFormationUnit> {
    let mut units_by_range: BTreeMap<[usize; 2], WordFormationUnit> = BTreeMap::new();

    // 1. 消费 GiNZA 长单位（1:n 正式词元）及 A/B 级 sub_tokens。
    for g_token in &alignment.tokens {
        if g_token.morpheme_indices.len() < 2
            || !g_token.exact_morpheme_coverage
            || !are_contiguous(morphemes, &g_token.morpheme_indices)
            || !all_lexical_formation_members(morphemes, token_identities, &g_token.morpheme_indices)
        {
            continue;
        }
        if !allow_verb_in_lexical_formation(
            source_tokens,
            morphemes,
            token_identities,
            &g_token.morpheme_indices,
            alignment,
        ) {
            continue;
        }
        let sub_levels = collect_sub_token_levels(&[g_token]);
        if let Some(unit) = classify_member_span(
            morphemes,
            token_identities,
            &g_token.morpheme_indices,
            sub_levels,
            vec!["ginza_formal_token".into()],
            Some(g_token),
        ) {
            insert_or_merge(&mut units_by_range, unit);
        }
    }

    // 2. 消费 GiNZA BasicPhrase（bunsetu_phrase_span），涵盖接头辞+主干（如「お墨付き」）与复合名词短语（如「自動翻訳システム」「田中さん」「居場所」）。
    for bp in &alignment.basic_phrases {
        if bp.morpheme_indices.len() < 2
            || !are_contiguous(morphemes, &bp.morpheme_indices)
            || !all_lexical_formation_members(morphemes, token_identities, &bp.morpheme_indices)
        {
            continue;
        }
        // 排除含独立动词的异常 compound 合并（例如「投げ出すわけ」），该类由 L7.2 拆分；
        // 同时放行「動詞連用形＋実名詞」复合名词（例如「居場所」「食べ物」）。
        if !allow_verb_in_lexical_formation(
            source_tokens,
            morphemes,
            token_identities,
            &bp.morpheme_indices,
            alignment,
        ) {
            continue;
        }
        let member_tokens: Vec<&AlignedGinzaToken> = bp
            .member_token_indices
            .iter()
            .filter_map(|&idx| alignment.tokens.get(idx))
            .collect();
        let head_token = bp
            .head_token_index
            .and_then(|idx| alignment.tokens.get(idx));
        let sub_levels = collect_sub_token_levels(&member_tokens);
        if let Some(unit) = classify_member_span(
            morphemes,
            token_identities,
            &bp.morpheme_indices,
            sub_levels,
            vec!["ginza_basic_phrase".into()],
            head_token,
        ) {
            insert_or_merge(&mut units_by_range, unit);
        }
    }

    // 3. 消费 GiNZA compound 依存链（补充未进入 BasicPhrase 或旧来源未输出 BasicPhrase 的场景）。
    for g_token in &alignment.tokens {
        if !g_token.incoming_deps.iter().any(|e| e.label == "compound") {
            continue;
        }
        // 仅从非 compound 子节点的顶层主辞开始收集，避免生成碎片前缀
        if g_token
            .outgoing_dep
            .as_ref()
            .is_some_and(|e| e.label == "compound")
        {
            continue;
        }
        let group_tokens = alignment.compound_group_for_head(g_token.index);
        if group_tokens.len() < 2 {
            continue;
        }
        let mut member_morphemes = BTreeSet::new();
        let mut aligned_tokens = Vec::new();
        for &t_idx in &group_tokens {
            if let Some(tok) = alignment.tokens.get(t_idx) {
                aligned_tokens.push(tok);
                for &m_idx in &tok.morpheme_indices {
                    member_morphemes.insert(m_idx);
                }
            }
        }
        let members: Vec<usize> = member_morphemes.into_iter().collect();
        if members.len() < 2
            || !are_contiguous(morphemes, &members)
            || !all_lexical_formation_members(morphemes, token_identities, &members)
        {
            continue;
        }
        // 避免把「動詞 --[compound]--> 形式名詞」（如「投げ出すわけ」）当成复合名词，放行「動詞連用形＋実名詞」（如「居場所」）。
        if !allow_verb_in_lexical_formation(
            source_tokens,
            morphemes,
            token_identities,
            &members,
            alignment,
        ) {
            continue;
        }
        let sub_levels = collect_sub_token_levels(&aligned_tokens);
        if let Some(unit) = classify_member_span(
            morphemes,
            token_identities,
            &members,
            sub_levels,
            vec!["ginza_compound_dep".into()],
            Some(g_token),
        ) {
            insert_or_merge(&mut units_by_range, unit);
        }
    }

    // 4. 消费 ENE 命名实体边界（如「自動翻訳システム(Doctrine_Method_Other)」或专名多词组合）。
    for entity in &alignment.entities {
        if entity.morpheme_indices.len() < 2
            || !are_contiguous(morphemes, &entity.morpheme_indices)
            || !all_nominal_or_affix(morphemes, token_identities, &entity.morpheme_indices)
        {
            continue;
        }
        let member_tokens: Vec<&AlignedGinzaToken> = entity
            .member_token_indices
            .iter()
            .filter_map(|&idx| alignment.tokens.get(idx))
            .collect();
        let sub_levels = collect_sub_token_levels(&member_tokens);
        let mut evidence = vec!["ginza_entity_boundary".into()];
        if let Some(label) = &entity.label {
            evidence.push(format!("entity:{label}"));
        }
        if let Some(unit) = classify_member_span(
            morphemes,
            token_identities,
            &entity.morpheme_indices,
            sub_levels,
            evidence,
            member_tokens.last().copied(),
        ) {
            insert_or_merge(&mut units_by_range, unit);
        }
    }

    // 5. UniDic 相邻接辞构词补全（确保无 GiNZA 或 GiNZA 未将「お手紙」「ご連絡」「対戦中」「基本的」归入同一 BasicPhrase 时仍完整推导）。
    let mut i = 0;
    while i < morphemes.len() {
        // 5a. 接头辞 + 右侧主干实词（例如「お墨付き」「お手紙」「ご連絡」「不自然」）
        if morphemes[i].pos[0].as_deref() == Some("接頭辞") && i + 1 < morphemes.len() {
            if morphemes[i].char_range[1] == morphemes[i + 1].char_range[0]
                && is_prefix_stem_target(&morphemes[i + 1], &token_identities[i + 1])
            {
                let mut members = vec![i, i + 1];
                // 若主干后紧跟同文节接尾辞或已构成长词（如「お墨付き」= お + 墨 + 付き），延伸覆盖同一主干。
                let mut end = i + 1;
                while end + 1 < morphemes.len()
                    && morphemes[end].char_range[1] == morphemes[end + 1].char_range[0]
                    && same_ginza_token_or_basic_phrase(alignment, end, end + 1)
                    && all_lexical_formation_members(morphemes, token_identities, &[end + 1])
                {
                    end += 1;
                    members.push(end);
                }
                let range = [
                    morphemes[*members.first().unwrap()].char_range[0],
                    morphemes[*members.last().unwrap()].char_range[1],
                ];
                if !units_by_range.contains_key(&range) {
                    if let Some(unit) = classify_member_span(
                        morphemes,
                        token_identities,
                        &members,
                        Vec::new(),
                        vec!["unidic_prefix_derivation".into()],
                        alignment.primary_token_for_morpheme(*members.last().unwrap()),
                    ) {
                        insert_or_merge(&mut units_by_range, unit);
                    }
                }
                i = end + 1;
                continue;
            }
        }

        // 5b. 实词 + 紧邻接尾辞（例如「対戦中」「基本的」「可能性」「田中さん」「専門家」）
        if i + 1 < morphemes.len()
            && morphemes[i].char_range[1] == morphemes[i + 1].char_range[0]
            && is_suffix_stem_target(&morphemes[i], &token_identities[i])
            && is_derivation_suffix(&morphemes[i + 1], &token_identities[i + 1])
        {
            let members = vec![i, i + 1];
            let range = [morphemes[i].char_range[0], morphemes[i + 1].char_range[1]];
            if !units_by_range.contains_key(&range) {
                if let Some(unit) = classify_member_span(
                    morphemes,
                    token_identities,
                    &members,
                    Vec::new(),
                    vec!["unidic_suffix_derivation".into()],
                    alignment.primary_token_for_morpheme(i + 1),
                ) {
                    insert_or_merge(&mut units_by_range, unit);
                }
            }
        }

        i += 1;
    }

    // 5c. 消费 L6.5 声明式构词合并掩码（如训读「一(ひと)＋と＋体言／连用形／副词」）
    for span in crate::phrase::shield::collect_merge_spans(morphemes, source_tokens) {
        let members: Vec<usize> = (span.start_idx..=span.end_idx).collect();
        let range = [
            morphemes[span.start_idx].char_range[0],
            morphemes[span.end_idx].char_range[1],
        ];
        if units_by_range.contains_key(&range) {
            continue;
        }
        let overall_identity = match span.word_formation_kind {
            crate::lexicon::ShieldWordFormationKind::Adverb => GrammaticalIdentity::observed(
                UdPos::Adv,
                Some("general"),
                vec![format!("shield:{}", span.rule_id)],
            ),
            crate::lexicon::ShieldWordFormationKind::VerbalNoun => GrammaticalIdentity::observed(
                UdPos::Noun,
                Some("adverbial"),
                vec![format!("shield:{}", span.rule_id)],
            ),
            crate::lexicon::ShieldWordFormationKind::CompoundNominal => {
                derive_compound_nominal_identity(
                    &morphemes[span.head_idx],
                    &token_identities[span.head_idx],
                    alignment.primary_token_for_morpheme(span.head_idx),
                )
            }
        };
        let mut evidence = vec!["shield_merge".to_string(), format!("shield:{}", span.rule_id)];
        if let Some(tag) = span.evidence_tag {
            evidence.push(tag);
        }
        evidence.push("compound_nominal".into());
        insert_or_merge(
            &mut units_by_range,
            WordFormationUnit {
                id: format!("wf:{}:{}", range[0], range[1]),
                kind: WordFormationKind::CompoundNominal,
                char_range: range,
                morpheme_indices: members,
                head_morpheme_index: span.head_idx,
                sub_token_levels: Vec::new(),
                overall_identity,
                evidence,
                status: AnalysisStatus::Observed,
            },
        );
    }

    units_by_range.into_values().collect()
}

fn classify_member_span(
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    members: &[usize],
    sub_token_levels: Vec<Vec<[usize; 2]>>,
    mut evidence: Vec<String>,
    head_ginza_token: Option<&AlignedGinzaToken>,
) -> Option<WordFormationUnit> {
    if members.len() < 2 {
        return None;
    }
    let first = *members.first()?;
    let last = *members.last()?;
    let range = [morphemes[first].char_range[0], morphemes[last].char_range[1]];

    let is_prefix = morphemes[first].pos[0].as_deref() == Some("接頭辞");
    let is_suffix = morphemes[last].pos[0].as_deref() == Some("接尾辞")
        || head_ginza_token.is_some_and(|t| {
            t.sub_tokens_a
                .last()
                .and_then(|sub| sub.tag.as_deref())
                .is_some_and(|tag| tag.starts_with("接尾辞-"))
                && members.len() == 2
        });

    let (kind, head_morpheme_index, overall_identity) = if is_prefix && !is_suffix {
        // 接头辞构词：整体词类继承右侧主干实词，绝不输出接頭辞。
        let stem_index = last;
        let mut ident = token_identities[stem_index].identity.clone();
        if ident.subkind.as_deref() == Some("prefix_component") {
            ident.ud_pos = UdPos::Noun;
            ident.subkind = Some("common".into());
        }
        ident.evidence.push("prefixed_word_inherits_stem".into());
        evidence.push("prefixed_word".into());
        (WordFormationKind::PrefixedWord, stem_index, ident)
    } else if is_suffix {
        // 接尾辞派生构词：按接尾辞功能细类映射产出整体词类，绝不输出接尾辞。
        let ident = derive_suffix_identity(&morphemes[last], &token_identities[last], head_ginza_token);
        evidence.push("suffixed_word".into());
        (WordFormationKind::SuffixedWord, last, ident)
    } else {
        // 复合名词链：继承末位主辞名词性身份，结合 tag_ 纠偏与时间副词性校验。
        let mut ident = derive_compound_nominal_identity(
            &morphemes[last],
            &token_identities[last],
            head_ginza_token,
        );
        // 若包含专名实体标签则同步保留
        if ident.entity_label.is_none() {
            ident.entity_label = members
                .iter()
                .find_map(|&m_idx| token_identities[m_idx].identity.entity_label.clone());
        }
        evidence.push("compound_nominal".into());
        (WordFormationKind::CompoundNominal, last, ident)
    };

    Some(WordFormationUnit {
        id: format!("wf:{}:{}", range[0], range[1]),
        kind,
        char_range: range,
        morpheme_indices: members.to_vec(),
        head_morpheme_index,
        sub_token_levels,
        overall_identity,
        evidence,
        status: AnalysisStatus::Observed,
    })
}

fn derive_suffix_identity(
    last_morpheme: &MorphemeToken,
    last_identity: &TokenIdentity,
    head_ginza_token: Option<&AlignedGinzaToken>,
) -> GrammaticalIdentity {
    let pos0 = last_morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = last_morpheme.pos[1].as_deref().unwrap_or("");
    let pos2 = last_morpheme.pos[2].as_deref().unwrap_or("");
    let sub_last_tag = head_ginza_token
        .and_then(|t| t.sub_tokens_a.last())
        .and_then(|sub| sub.tag.as_deref())
        .unwrap_or("");
    let ginza_tag = head_ginza_token
        .and_then(|t| t.tag.as_deref())
        .unwrap_or("");

    let (ud_pos, subkind, reason) = if pos1 == "形状詞的"
        || sub_last_tag.starts_with("接尾辞-形状詞的")
        || ginza_tag.contains("形状詞可能")
    {
        (UdPos::Adj, Some("na_adjective"), "suffix_derives_na_adjective")
    } else if pos1 == "動詞的" || sub_last_tag.starts_with("接尾辞-動詞的") {
        (UdPos::Verb, Some("main"), "suffix_derives_verb")
    } else if pos1 == "形容詞的" || sub_last_tag.starts_with("接尾辞-形容詞的") {
        (UdPos::Adj, Some("i_adjective"), "suffix_derives_i_adjective")
    } else if pos1 == "名詞的" || sub_last_tag.starts_with("接尾辞-名詞的") || pos0 == "接尾辞" {
        let is_adverbial = pos2 == "副詞可能"
            || sub_last_tag.contains("副詞可能")
            || last_identity.identity.has_subkind("adverbial");
        let sub = if is_adverbial { "adverbial" } else { "common" };
        (UdPos::Noun, Some(sub), "suffix_derives_noun")
    } else {
        (
            last_identity.identity.ud_pos,
            last_identity.identity.subkind.as_deref(),
            "suffix_inherits_identity",
        )
    };

    let mut ident = GrammaticalIdentity::observed(ud_pos, subkind, vec![reason.into()]);
    ident.entity_label = last_identity.identity.entity_label.clone();
    ident
}

fn derive_compound_nominal_identity(
    last_morpheme: &MorphemeToken,
    last_identity: &TokenIdentity,
    head_ginza_token: Option<&AlignedGinzaToken>,
) -> GrammaticalIdentity {
    let ginza_tag = head_ginza_token
        .and_then(|t| t.tag.as_deref())
        .unwrap_or("");
    // 防止单字段 pos_ 误跳为 VERB/ADJ（如「参加者数」「線状降水帯」）污染复合名词整体词类
    let (ud_pos, subkind) = if last_identity.identity.ud_pos == UdPos::Propn {
        (UdPos::Propn, None)
    } else if last_identity.identity.has_subkind("adverbial")
        || last_morpheme.pos[2].as_deref() == Some("副詞可能")
    {
        (UdPos::Noun, Some("adverbial"))
    } else if ginza_tag.starts_with("名詞-普通名詞") || last_morpheme.pos[0].as_deref() == Some("名詞") {
        (UdPos::Noun, Some("common"))
    } else {
        (
            last_identity.identity.ud_pos,
            last_identity.identity.subkind.as_deref(),
        )
    };
    let mut ident =
        GrammaticalIdentity::observed(ud_pos, subkind, vec!["compound_nominal_head".into()]);
    ident.entity_label = last_identity.identity.entity_label.clone();
    ident
}

fn insert_or_merge(
    map: &mut BTreeMap<[usize; 2], WordFormationUnit>,
    unit: WordFormationUnit,
) {
    if let Some(existing) = map.get_mut(&unit.char_range) {
        for item in unit.evidence {
            if !existing.evidence.contains(&item) {
                existing.evidence.push(item);
            }
        }
        if existing.sub_token_levels.is_empty() && !unit.sub_token_levels.is_empty() {
            existing.sub_token_levels = unit.sub_token_levels;
        }
        // 优先保留明确的接辞派生类别，避免被泛化的 CompoundNominal 覆盖
        if matches!(existing.kind, WordFormationKind::CompoundNominal)
            && !matches!(unit.kind, WordFormationKind::CompoundNominal)
        {
            existing.kind = unit.kind;
            existing.overall_identity = unit.overall_identity;
            existing.head_morpheme_index = unit.head_morpheme_index;
        }
    } else {
        map.insert(unit.char_range, unit);
    }
}

fn collect_sub_token_levels(tokens: &[&AlignedGinzaToken]) -> Vec<Vec<[usize; 2]>> {
    let mut levels = Vec::new();
    // 优先收集 B 级（中单位），其次 A 级（短单位）
    let b_ranges: Vec<[usize; 2]> = tokens
        .iter()
        .flat_map(|t| t.sub_tokens_b.iter().filter_map(|sub| sub.char_range))
        .collect();
    if b_ranges.len() >= 2 {
        levels.push(b_ranges);
    }
    let a_ranges: Vec<[usize; 2]> = tokens
        .iter()
        .flat_map(|t| t.sub_tokens_a.iter().filter_map(|sub| sub.char_range))
        .collect();
    if a_ranges.len() >= 2 {
        levels.push(a_ranges);
    }
    levels
}

fn are_contiguous(morphemes: &[MorphemeToken], indices: &[usize]) -> bool {
    indices
        .windows(2)
        .all(|pair| morphemes[pair[0]].char_range[1] == morphemes[pair[1]].char_range[0])
}

fn all_lexical_formation_members(
    morphemes: &[MorphemeToken],
    identities: &[TokenIdentity],
    indices: &[usize],
) -> bool {
    indices.iter().all(|&i| {
        let ident = &identities[i].identity;
        if ident.fixed_group.is_some()
            || matches!(
                ident.ud_pos,
                UdPos::Adp
                    | UdPos::Sconj
                    | UdPos::Cconj
                    | UdPos::Aux
                    | UdPos::Punct
                    | UdPos::Sym
                    | UdPos::Det
            )
            || ident.has_subkind("suffix_nominalizer")
        {
            return false;
        }
        ident.ud_pos == UdPos::Propn
            || matches!(
                morphemes[i].pos[0].as_deref(),
                Some("名詞" | "代名詞" | "動詞" | "形容詞" | "形状詞" | "接頭辞" | "接尾辞")
            )
    })
}

fn all_nominal_or_affix(
    morphemes: &[MorphemeToken],
    identities: &[TokenIdentity],
    indices: &[usize],
) -> bool {
    indices.iter().all(|&i| {
        let ident = &identities[i].identity;
        if ident.fixed_group.is_some()
            || matches!(
                ident.ud_pos,
                UdPos::Adp | UdPos::Sconj | UdPos::Cconj | UdPos::Aux | UdPos::Punct | UdPos::Sym
            )
        {
            return false;
        }
        ident.ud_pos == UdPos::Propn
            || matches!(
                morphemes[i].pos[0].as_deref(),
                Some("名詞" | "接頭辞" | "接尾辞" | "形状詞")
            )
    })
}

fn contains_verb_morpheme(morphemes: &[MorphemeToken], indices: &[usize]) -> bool {
    indices
        .iter()
        .any(|&i| morphemes[i].pos[0].as_deref() == Some("動詞"))
}

/// 判定含动词成员的序列是否允许构词：
/// - 若不含动词或以接頭辞开头、接尾辞结尾，直接放行；
/// - 若属于「動詞連用形＋実名詞」复合名词（如「居場所」「食べ物」），且末位非形式名词、动词成员未充当独立句法谓语，亦放行；
/// - 阻止「動詞連体形/終止形＋形式名詞」（如「投げ出すわけ」）误合并为复合名词。
fn allow_verb_in_lexical_formation(
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    members: &[usize],
    alignment: &SourceAlignmentIndex,
) -> bool {
    if !contains_verb_morpheme(morphemes, members) {
        return true;
    }
    if starts_with_prefix(morphemes, members) || ends_with_suffix(morphemes, members) {
        return true;
    }
    if members.len() < 2 {
        return false;
    }
    let Some(&last) = members.last() else {
        return false;
    };
    if morphemes[last].pos[0].as_deref() != Some("名詞")
        || token_identities[last].identity.has_subkind("formal")
    {
        return false;
    }

    members.iter().all(|&m_idx| {
        if morphemes[m_idx].pos[0].as_deref() != Some("動詞") {
            return true;
        }
        if m_idx == last {
            return false;
        }
        let is_renyoukei_unidic = source_tokens
            .iter()
            .find(|t| t.index == morphemes[m_idx].source_index)
            .and_then(|t| t.fields.iter().find(|f| f.name == "cForm"))
            .and_then(|f| f.value.as_deref())
            .is_some_and(|v| v.starts_with("連用形"));
        let ginza_tok = alignment.primary_token_for_morpheme(m_idx);
        let is_renyoukei_ginza = ginza_tok
            .and_then(|t| t.inflection.as_deref())
            .is_some_and(|v| v.contains("連用形"));
        if !is_renyoukei_unidic && !is_renyoukei_ginza {
            return false;
        }
        // 仅允许作为 compound 附着于后续词元，或同处 GiNZA 1:n 正式词元内部，拒绝独立句法谓语边
        match ginza_tok {
            Some(tok) if tok.morpheme_indices.len() > 1 => true,
            Some(tok) => tok
                .outgoing_dep
                .as_ref()
                .is_some_and(|e| e.label == "compound"),
            None => false,
        }
    })
}

fn starts_with_prefix(morphemes: &[MorphemeToken], indices: &[usize]) -> bool {
    indices
        .first()
        .is_some_and(|&i| morphemes[i].pos[0].as_deref() == Some("接頭辞"))
}

fn ends_with_suffix(morphemes: &[MorphemeToken], indices: &[usize]) -> bool {
    indices
        .last()
        .is_some_and(|&i| morphemes[i].pos[0].as_deref() == Some("接尾辞"))
}

fn is_prefix_stem_target(morpheme: &MorphemeToken, identity: &TokenIdentity) -> bool {
    identity.identity.fixed_group.is_none()
        && matches!(
            morpheme.pos[0].as_deref(),
            Some("名詞" | "形状詞" | "形容詞" | "動詞")
        )
}

fn is_suffix_stem_target(morpheme: &MorphemeToken, identity: &TokenIdentity) -> bool {
    identity.identity.fixed_group.is_none()
        && matches!(
            morpheme.pos[0].as_deref(),
            Some("名詞" | "形状詞" | "形容詞" | "動詞")
        )
}

fn is_derivation_suffix(morpheme: &MorphemeToken, identity: &TokenIdentity) -> bool {
    morpheme.pos[0].as_deref() == Some("接尾辞")
        && !identity.identity.has_subkind("suffix_nominalizer")
        && identity.identity.fixed_group.is_none()
}

fn same_ginza_token_or_basic_phrase(
    alignment: &SourceAlignmentIndex,
    left: usize,
    right: usize,
) -> bool {
    let left_t = alignment.primary_token_for_morpheme(left);
    let right_t = alignment.primary_token_for_morpheme(right);
    match (left_t, right_t) {
        (Some(a), Some(b)) => {
            a.index == b.index
                || (a.basic_phrase_index.is_some() && a.basic_phrase_index == b.basic_phrase_index)
        }
        _ => false,
    }
}
