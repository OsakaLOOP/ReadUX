//! L7.1 词元级基础语法身份确定。
//! 按照“符号前置固定 -> L4 活用已确认项 -> GiNZA fixed/cc 与补充词表 -> 双层词性与 ENE 实体交叉校验”
//! 的确定性顺序，为每个统一形态素产出本句 GrammaticalIdentity。
use crate::{
    model::{MorphemeToken, ProviderToken},
    morphology::{ConnectionForm, MorphologyArtifact, MorphologyRole},
    phrase::{AnalysisStatus, FixedGroupRef, GrammaticalIdentity, TokenIdentity, UdPos},
    source_alignment::{AlignedGinzaToken, SourceAlignmentIndex},
};
use std::collections::{HashMap, HashSet};

const FORMAL_NOUNS: &[&str] = &[
    "こと", "事", "もの", "物", "ため", "為", "以上", "結果", "矢先", "わけ", "訳", "はず", "筈",
    "つもり", "積もり", "せい", "所為", "わり", "割", "うえ", "上", "とおり", "通り", "まま",
    "ほう", "方", "ところ", "所", "たび", "度", "うち", "内", "限り", "かぎり", "恐れ", "おそれ",
];

const DISCOURSE_CONJUNCTION_SEQUENCES: &[&[&str]] = &[
    &["だ", "から"],
    &["だ", "って"],
    &["だっ", "たら"],
    &["だ", "けど"],
    &["だ", "が"],
    &["な", "の", "に"],
    &["な", "の", "で"],
    &["て", "か"],
    &["って", "か"],
    &["それ", "で", "も"],
    &["それ", "で", "は"],
    &["なぜ", "なら"],
    &["何", "故", "なら"],
    &["その", "うえ"],
    &["その", "上"],
    &["しかし", "ながら"],
    &["したがっ", "て"],
    &["従っ", "て"],
    &["ところ", "が"],
    &["それ", "に"],
    &["それ", "で"],
    &["しかる", "に"],
    &["然る", "に"],
    &["その", "癖", "に"],
    &["その", "くせ", "に"],
];

const DISCOURSE_SINGLE_CONJUNCTIONS: &[&str] = &[
    "しかし",
    "しかしながら",
    "したがって",
    "従って",
    "もっとも",
    "尤も",
    "だから",
    "だって",
    "だったら",
    "だけど",
    "だが",
    "なのに",
    "なので",
    "てか",
    "ってか",
    "それでも",
    "それでは",
    "なぜなら",
    "ところが",
    "そして",
    "すると",
    "ただし",
    "但し",
    "なお",
    "尚",
    "また",
    "又",
    "つまり",
    "すなわち",
    "即ち",
    "さらに",
    "更に",
    "あるいは",
    "もしくは",
];

const COORDINATING_CONJUNCTION_SEQUENCES: &[&[&str]] = &[
    &["また", "は"],
    &["又", "は"],
    &["ならび", "に"],
    &["並び", "に"],
];

const COORDINATING_SINGLE_CONJUNCTIONS: &[&str] = &[
    "および",
    "及び",
    "または",
    "又は",
    "あるいは",
    "或いは",
    "ならびに",
    "並びに",
    "かつ",
    "且つ",
    "しかも",
    "而も",
];

const COMPOUND_CASE_SEQUENCES: &[&[&str]] = &[
    &["に", "とっ", "て", "の"],
    &["に", "つい", "て", "の"],
    &["に", "対し", "て", "の"],
    &["に", "たいし", "て", "の"],
    &["を", "通じ", "て", "の"],
    &["を", "通し", "て", "の"],
    &["に", "あたっ", "て", "の"],
    &["に", "当たっ", "て", "の"],
    &["に", "おい", "て", "の"],
    &["に", "よっ", "て", "の"],
    &["を", "めぐっ", "て", "の"],
    &["を", "巡っ", "て", "の"],
    &["に", "わたっ", "て", "の"],
    &["と", "し", "て", "の"],
    &["に", "とっ", "て"],
    &["に", "つい", "て"],
    &["に", "対し", "て"],
    &["に", "たいし", "て"],
    &["に", "対する"],
    &["に", "たいする"],
    &["に", "対", "する"],
    &["に", "関する"],
    &["に", "かんする"],
    &["に", "関", "する"],
    &["を", "通じ", "て"],
    &["を", "通じ", "た"],
    &["を", "通し", "て"],
    &["を", "通し", "た"],
    &["に", "あたっ", "て"],
    &["に", "当たっ", "て"],
    &["に", "よっ", "て"],
    &["に", "より"],
    &["に", "よる"],
    &["に", "おい", "て"],
    &["に", "おける"],
    &["を", "めぐっ", "て"],
    &["を", "巡っ", "て"],
    &["を", "めぐる"],
    &["を", "巡る"],
    &["を", "もと", "に"],
    &["を", "基", "に"],
    &["を", "はじめ"],
    &["を", "始め"],
    &["に", "かけ", "て"],
    &["と", "いっ", "た"],
    &["と", "いう"],
    &["と", "云っ", "た"],
    &["と", "云う"],
    &["と", "言っ", "た"],
    &["と", "言う"],
    &["と", "謂っ", "た"],
    &["と", "謂う"],
];

const COMPOUND_CONNECTIVE_SEQUENCES: &[&[&str]] = &[
    &["に", "つれ", "て"],
    &["に", "連れ", "て"],
    &["に", "したがい"],
    &["に", "従っ", "て"],
    &["に", "かかわら", "ず"],
    &["に", "関わら", "ず"],
    &["だけ", "で", "なく"],
    &["もの", "の"],
    &["わり", "に"],
    &["割", "に"],
    &["に", "せよ"],
    &["に", "しろ"],
    &["どころ", "か"],
];

const PROPN_ENTITY_PREFIXES: &[&str] = &[
    "Person",
    "Province",
    "City",
    "Island",
    "Country",
    "Location",
    "GPE",
    "Organization",
    "Company",
    "School",
    "Facility",
    "Station",
    "River",
    "Mountain",
    "Lake",
    "Sea",
    "Bay",
    "Continent",
    "International_Organization",
    "Political_Organization",
];

const TEMPORAL_ENTITY_PREFIXES: &[&str] = &[
    "Date",
    "Time",
    "Period_Time",
    "Period_Day",
    "Period_Week",
    "Period_Month",
    "Period_Year",
    "Day_Of_Week",
    "Era",
];

const DETERMINER_LEMMAS: &[&str] = &[
    "この", "その", "あの", "どの", "こんな", "そんな", "あんな", "どんな", "わが", "我が",
    "ある", "或る", "あらゆる", "いかなる", "いわゆる", "所謂", "かの", "例の", "件の",
];

const TOPIC_FOCUS_PARTICLES: &[&str] = &[
    "は", "も", "しか", "だけ", "ほど", "こそ", "さえ", "まで", "すら", "なんて", "など", "ばかり",
    "のみ", "きり",
];

const PARALLEL_PARTICLES: &[&str] = &["や", "やら", "なり", "だの", "とか"];

const FINAL_PARTICLES: &[&str] = &["よ", "ね", "ねえ", "ねぇ", "な", "わ", "ぞ", "ぜ", "さ", "か", "かな", "かしら"];

/// 为文档中全部形态素确定本句基础语法身份。
pub fn resolve_token_identities(
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    alignment: &SourceAlignmentIndex,
) -> Vec<TokenIdentity> {
    let l4_info = collect_morphology_signals(morphemes, morphology);
    let fixed_map = collect_fixed_groups(morphemes, alignment);

    let mut results = Vec::with_capacity(morphemes.len());
    for (idx, morpheme) in morphemes.iter().enumerate() {
        let source_token = source_tokens.get(idx);
        let ginza_token = alignment.primary_token_for_morpheme(idx);
        let entities = alignment.entities_for_morpheme(idx);
        let entity_label = entities
            .iter()
            .find_map(|entity| entity.label.clone());

        let mut identity = arbitrate_single_morpheme(
            idx,
            morpheme,
            source_token,
            morphemes,
            ginza_token,
            entity_label.as_deref(),
            &l4_info,
            &fixed_map,
            alignment,
        );
        identity.entity_label = entity_label;

        let is_symbol_or_space = matches!(identity.ud_pos, UdPos::Punct | UdPos::Sym);
        results.push(TokenIdentity {
            morpheme_index: idx,
            ginza_token_id: ginza_token.map(|t| t.id.clone()),
            char_range: morpheme.char_range,
            bunsetu_position: if is_symbol_or_space {
                None
            } else {
                ginza_token.and_then(|t| t.bunsetu_position.clone())
            },
            bunsetu_bi_label: if is_symbol_or_space {
                None
            } else {
                ginza_token.and_then(|t| t.bunsetu_bi_label.clone())
            },
            norm_form: ginza_token.and_then(|t| t.norm.clone()),
            identity,
        });
    }
    results
}

#[derive(Default)]
struct MorphologySignals {
    na_inflection_indices: HashSet<usize>,
    copula_indices: HashSet<usize>,
    sahen_verb_indices: HashSet<usize>,
    auxiliary_verb_indices: HashSet<usize>,
    nominalizer_sa_indices: HashSet<usize>,
    nominalizer_no_indices: HashSet<usize>,
    inflected_verb_indices: HashSet<usize>,
    predicate_attributive_end_indices: HashSet<usize>,
}

fn collect_morphology_signals(
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
) -> MorphologySignals {
    let mut signals = MorphologySignals::default();
    for chain in &morphology.chains {
        // サ变动词识别
        if chain.role == MorphologyRole::Lexical
            && chain.lookup_form.ends_with("する")
            && chain
                .core_morpheme_indices
                .first()
                .and_then(|&i| morphemes.get(i))
                .is_some_and(|m| m.pos[0].as_deref() == Some("名詞"))
        {
            for &m_idx in &chain.core_morpheme_indices {
                signals.sahen_verb_indices.insert(m_idx);
            }
        }
        // 补助动词识别
        if chain.role == MorphologyRole::Functional && chain.parent_chain_id.is_some() {
            for &m_idx in &chain.core_morpheme_indices {
                if morphemes
                    .get(m_idx)
                    .is_some_and(|m| matches!(m.pos[0].as_deref(), Some("動詞" | "形容詞")))
                {
                    signals.auxiliary_verb_indices.insert(m_idx);
                }
            }
        }
        // 动词活用形确认
        if chain.final_state.category == "動詞"
            || chain
                .operators
                .iter()
                .any(|op| op.kind == "conjugation" && op.state_after.category == "動詞")
        {
            for &m_idx in &chain.core_morpheme_indices {
                if morphemes
                    .get(m_idx)
                    .is_some_and(|m| m.pos[0].as_deref() == Some("動詞"))
                {
                    signals.inflected_verb_indices.insert(m_idx);
                }
            }
        }
        // 记录连体形/终止形结尾位置，用于识别后续准体助词「の」或形式名词
        if matches!(
            chain.final_state.form,
            ConnectionForm::Attributive | ConnectionForm::Terminal
        ) && matches!(
            chain.final_state.category.as_str(),
            "動詞" | "形容詞" | "助動詞" | "形状詞" | "文語用言"
        ) {
            if let Some(&last) = chain.morpheme_indices.last() {
                signals.predicate_attributive_end_indices.insert(last);
            }
        }
        for op in &chain.operators {
            for m_idx in op.source_morpheme_range[0]..op.source_morpheme_range[1] {
                let surface = morphemes.get(m_idx).map(|m| m.surface.as_str());
                match op.kind.as_str() {
                    "attributive_na" | "adverbial_ni" | "copula_de" | "te_de_copula" => {
                        if matches!(surface, Some("な" | "に" | "で")) {
                            signals.na_inflection_indices.insert(m_idx);
                        }
                    }
                    "copula" | "copula_polite" | "copula_past" | "copula_negative"
                    | "copula_volitional" | "dearu" | "copula_te" => {
                        if matches!(surface, Some("な" | "に" | "で")) && op.executor == "na_adjective_judgement" {
                            signals.na_inflection_indices.insert(m_idx);
                        } else {
                            signals.copula_indices.insert(m_idx);
                        }
                    }
                    "nominalization" => {
                        if surface == Some("さ") {
                            signals.nominalizer_sa_indices.insert(m_idx);
                        } else if surface == Some("の") || surface == Some("ん") {
                            signals.nominalizer_no_indices.insert(m_idx);
                        }
                    }
                    _ => {
                        if op.executor == "na_adjective_judgement"
                            && matches!(surface, Some("な" | "に" | "で"))
                        {
                            signals.na_inflection_indices.insert(m_idx);
                        }
                    }
                }
            }
        }
    }
    signals
}

#[derive(Debug, Clone)]
struct FixedAssignment {
    head_morpheme_index: usize,
    member_morpheme_indices: Vec<usize>,
    surface: String,
    group_kind: String,
    head_pos: UdPos,
    head_subkind: String,
    evidence: String,
}

fn collect_fixed_groups(
    morphemes: &[MorphemeToken],
    alignment: &SourceAlignmentIndex,
) -> HashMap<usize, FixedAssignment> {
    let mut assignments: HashMap<usize, FixedAssignment> = HashMap::new();

    // 1. 消费 GiNZA 原生 fixed 群组。
    for token in &alignment.tokens {
        if token.fixed_member_indices.len() < 2 || token.fixed_head_index != Some(token.index) {
            continue;
        }
        let mut member_morphemes = Vec::new();
        for &t_idx in &token.fixed_member_indices {
            if let Some(member_token) = alignment.tokens.get(t_idx) {
                for &m_idx in &member_token.morpheme_indices {
                    if !member_morphemes.contains(&m_idx) {
                        member_morphemes.push(m_idx);
                    }
                }
            }
        }
        member_morphemes.sort_unstable();
        if member_morphemes.len() < 2 {
            continue;
        }
        let head_m = member_morphemes[0];
        let surface: String = member_morphemes
            .iter()
            .map(|&i| morphemes[i].surface.as_str())
            .collect();
        let dep_label = token
            .outgoing_dep
            .as_ref()
            .map(|e| e.label.as_str())
            .unwrap_or("");
        let pos_str = token.pos.as_deref().unwrap_or("");

        let is_clause_start_discourse = is_clause_start_position(morphemes, head_m)
            && DISCOURSE_CONJUNCTION_SEQUENCES.iter().any(|pattern| {
                pattern.len() <= member_morphemes.len()
                    && pattern
                        .iter()
                        .enumerate()
                        .all(|(i, expected)| morphemes[member_morphemes[i]].surface == *expected)
            });

        let (group_kind, head_pos, head_subkind) = if dep_label == "cc"
            || pos_str == "CCONJ"
            || is_clause_start_discourse
        {
            let sub = if COORDINATING_SINGLE_CONJUNCTIONS.contains(&surface.as_str()) {
                "coordinating"
            } else {
                "discourse"
            };
            ("discourse_conjunction", UdPos::Cconj, sub)
        } else if dep_label == "case" || pos_str == "ADP" {
            ("compound_case", UdPos::Adp, "compound_case_head")
        } else if dep_label == "mark" || pos_str == "SCONJ" {
            (
                "compound_connective",
                UdPos::Sconj,
                "compound_connective_head",
            )
        } else if dep_label == "aux" || pos_str == "AUX" {
            ("compound_ending", UdPos::Aux, "compound_ending_head")
        } else {
            continue;
        };

        let assignment = FixedAssignment {
            head_morpheme_index: head_m,
            member_morpheme_indices: member_morphemes.clone(),
            surface,
            group_kind: group_kind.into(),
            head_pos,
            head_subkind: head_subkind.into(),
            evidence: "ginza_fixed".into(),
        };
        for &m_idx in &member_morphemes {
            assignments.insert(m_idx, assignment.clone());
        }
    }

    // 2. 补充词表匹配（覆盖 GiNZA 未生成 fixed 或无 GiNZA 场景）。
    let mut cursor = 0;
    while cursor < morphemes.len() {
        if assignments.contains_key(&cursor) {
            cursor += 1;
            continue;
        }
        // 仅在句首或标点/空白后匹配话语接续词序列，避免误伤「そうだから」等有宿主的判断接续。
        let at_clause_start = is_clause_start_position(morphemes, cursor);
        if at_clause_start {
            // 句首「そこで、」有明确停顿。无停顿时保留地点回指的可能。
            let sokode = match_contiguous_sequence(morphemes, cursor, &[&["そこ", "で"]])
                .filter(|_| morphemes.get(cursor + 2).is_some_and(|t| t.surface == "、"));
            if let Some(len) = sokode.or_else(|| {
                match_contiguous_sequence(morphemes, cursor, DISCOURSE_CONJUNCTION_SEQUENCES)
            }) {
                let members: Vec<usize> = (cursor..cursor + len).collect();
                let surface: String = members.iter().map(|&i| morphemes[i].surface.as_str()).collect();
                let assignment = FixedAssignment {
                    head_morpheme_index: cursor,
                    member_morpheme_indices: members.clone(),
                    surface,
                    group_kind: "discourse_conjunction".into(),
                    head_pos: UdPos::Cconj,
                    head_subkind: "discourse".into(),
                    evidence: "supplement_discourse_conjunction".into(),
                };
                for &m_idx in &members {
                    assignments.entry(m_idx).or_insert_with(|| assignment.clone());
                }
                cursor += len;
                continue;
            }
        }
        if let Some(len) = match_contiguous_sequence(morphemes, cursor, COORDINATING_CONJUNCTION_SEQUENCES) {
            let members: Vec<usize> = (cursor..cursor + len).collect();
            let surface: String = members.iter().map(|&i| morphemes[i].surface.as_str()).collect();
            let assignment = FixedAssignment {
                head_morpheme_index: cursor,
                member_morpheme_indices: members.clone(),
                surface,
                group_kind: "coordinating_conjunction".into(),
                head_pos: UdPos::Cconj,
                head_subkind: "coordinating".into(),
                evidence: "supplement_coordinating_conjunction".into(),
            };
            for &m_idx in &members {
                assignments.entry(m_idx).or_insert_with(|| assignment.clone());
            }
            cursor += len;
            continue;
        }
        // 复合助词补充匹配（需前接非标点词元）
        if cursor > 0 && !is_punct_or_space(&morphemes[cursor - 1]) {
            if let Some(len) = match_contiguous_sequence(morphemes, cursor, COMPOUND_CASE_SEQUENCES) {
                let members: Vec<usize> = (cursor..cursor + len).collect();
                let surface: String = members.iter().map(|&i| morphemes[i].surface.as_str()).collect();
                let assignment = FixedAssignment {
                    head_morpheme_index: cursor,
                    member_morpheme_indices: members.clone(),
                    surface,
                    group_kind: "compound_case".into(),
                    head_pos: UdPos::Adp,
                    head_subkind: "compound_case_head".into(),
                    evidence: "supplement_compound_case".into(),
                };
                for &m_idx in &members {
                    assignments.entry(m_idx).or_insert_with(|| assignment.clone());
                }
                cursor += len;
                continue;
            }
            // 接续「上に」要求前接分句。「机の上に」保留方位名词和格助词。
            let prev = &morphemes[cursor - 1];
            let additive = matches!(prev.pos[0].as_deref(), Some("動詞" | "形容詞" | "助動詞"))
                && matches!(morphemes[cursor].surface.as_str(), "上" | "うえ")
                && morphemes.get(cursor + 1).is_some_and(|t| t.surface == "に");
            if let Some(len) = additive.then_some(2).or_else(|| {
                match_contiguous_sequence(morphemes, cursor, COMPOUND_CONNECTIVE_SEQUENCES)
            }) {
                let members: Vec<usize> = (cursor..cursor + len).collect();
                let surface: String = members.iter().map(|&i| morphemes[i].surface.as_str()).collect();
                let assignment = FixedAssignment {
                    head_morpheme_index: cursor,
                    member_morpheme_indices: members.clone(),
                    surface,
                    group_kind: "compound_connective".into(),
                    head_pos: UdPos::Sconj,
                    head_subkind: "compound_connective_head".into(),
                    evidence: "supplement_compound_connective".into(),
                };
                for &m_idx in &members {
                    assignments.entry(m_idx).or_insert_with(|| assignment.clone());
                }
                cursor += len;
                continue;
            }
        }
        cursor += 1;
    }

    assignments
}

fn match_contiguous_sequence(
    morphemes: &[MorphemeToken],
    start: usize,
    patterns: &[&[&str]],
) -> Option<usize> {
    for pattern in patterns {
        let len = pattern.len();
        if start + len > morphemes.len() {
            continue;
        }
        let contiguous = (start..start + len - 1)
            .all(|i| morphemes[i].char_range[1] == morphemes[i + 1].char_range[0]);
        if !contiguous {
            continue;
        }
        if pattern
            .iter()
            .enumerate()
            .all(|(offset, expected)| morphemes[start + offset].surface == *expected)
        {
            return Some(len);
        }
    }
    None
}

fn is_clause_start_position(morphemes: &[MorphemeToken], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let prev = &morphemes[index - 1];
    if prev.char_range[1] < morphemes[index].char_range[0] {
        return true;
    }
    is_punct_or_space(prev)
}

#[allow(clippy::too_many_arguments)]
fn arbitrate_single_morpheme(
    index: usize,
    morpheme: &MorphemeToken,
    source_token: Option<&ProviderToken>,
    morphemes: &[MorphemeToken],
    ginza_token: Option<&AlignedGinzaToken>,
    entity_label: Option<&str>,
    l4: &MorphologySignals,
    fixed_map: &HashMap<usize, FixedAssignment>,
    alignment: &SourceAlignmentIndex,
) -> GrammaticalIdentity {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    let pos2 = morpheme.pos[2].as_deref().unwrap_or("");
    let surface = morpheme.surface.as_str();
    let lemma = morpheme.lemma.as_deref().unwrap_or(surface);

    // 第 0 步：符号与空白前置固定，忽略 GiNZA 词性与主辞输出。
    if let Some(punct_identity) = classify_punct_or_symbol(morpheme) {
        return punct_identity;
    }

    // 文语存在句「庭に木あり」中的「あり」可被切成名词「有り」。
    if surface == "あり"
        && pos0 == "名詞"
        && index > 0
        && matches!(morphemes[index - 1].pos[0].as_deref(), Some("名詞" | "接頭辞"))
        && morphemes.get(index + 1).is_none_or(|t| matches!(t.surface.as_str(), "。" | "！" | "」"))
        && morphemes[..index - 1].iter().rev().take_while(|t| !is_punct_or_space(t))
            .any(|t| t.surface == "に" && t.pos[0].as_deref() == Some("助詞"))
    {
        return GrammaticalIdentity::observed(
            UdPos::Verb,
            Some("main"),
            vec!["classical_existential_ari".into()],
        );
    }

    // 第 1 步：L4 活用状态机已确认项优先（若成员已归入固定接续/功能群组则交由第 2 步统一判定）。
    if l4.na_inflection_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Aux,
            Some("na_inflection"),
            vec!["l4_na_inflection".into()],
        );
    }
    if l4.nominalizer_sa_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Part,
            Some("suffix_nominalizer"),
            vec!["l4_nominalizer_sa".into()],
        );
    }
    if l4.nominalizer_no_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Sconj,
            Some("nominalizer"),
            vec!["l4_nominalizer_no".into()],
        );
    }
    if l4.sahen_verb_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Verb,
            Some("sahen"),
            vec!["l4_sahen_verb".into()],
        );
    }
    if l4.auxiliary_verb_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Verb,
            Some("auxiliary_verb"),
            vec!["l4_auxiliary_verb".into()],
        );
    }
    if l4.copula_indices.contains(&index) && !fixed_map.contains_key(&index) {
        return GrammaticalIdentity::observed(
            UdPos::Aux,
            Some("copula"),
            vec!["l4_copula".into()],
        );
    }

    // 第 2 步：GiNZA fixed 与 cc 聚合及补充词表。
    if let Some(fixed) = fixed_map.get(&index) {
        let fixed_ref = FixedGroupRef {
            head_morpheme_index: fixed.head_morpheme_index,
            member_morpheme_indices: fixed.member_morpheme_indices.clone(),
            surface: fixed.surface.clone(),
            group_kind: fixed.group_kind.clone(),
        };
        let mut ident = if index == fixed.head_morpheme_index {
            GrammaticalIdentity::observed(
                fixed.head_pos,
                Some(fixed.head_subkind.as_str()),
                vec![fixed.evidence.clone()],
            )
        } else {
            let member_pos = map_unidic_fallback_pos(morpheme).0;
            GrammaticalIdentity::observed(
                member_pos,
                Some("fixed_member"),
                vec![fixed.evidence.clone()],
            )
        };
        ident.fixed_group = Some(fixed_ref);
        return ident;
    }

    // 单词话语接续词与并列连词（GiNZA cc 或词表）
    let ginza_dep = ginza_token
        .and_then(|t| t.outgoing_dep.as_ref())
        .map(|e| e.label.as_str());
    let ginza_pos = ginza_token.and_then(|t| t.pos.as_deref());
    let ginza_tag = ginza_token.and_then(|t| t.tag.as_deref()).unwrap_or("");
    // 若 GiNZA 已将覆盖词元判为 PROPN（结合专名实体或多语素专名长词），不按 UniDic 单字接续词误判
    let block_katakana_propn = should_block_katakana_propn_override(morpheme, ginza_token, ginza_tag);
    let is_ginza_propn_override = !block_katakana_propn
        && ginza_pos == Some("PROPN")
        && !matches!(pos0, "動詞" | "形容詞" | "助詞" | "助動詞" | "接頭辞" | "接尾辞")
        && (entity_label.is_some_and(is_propn_entity)
            || ginza_token.is_some_and(|t| t.morpheme_indices.len() > 1));

    if !is_ginza_propn_override
        && (ginza_pos == Some("CCONJ")
            || ginza_dep == Some("cc")
            || pos0 == "接続詞"
            || (is_clause_start_position(morphemes, index)
                && DISCOURSE_SINGLE_CONJUNCTIONS.contains(&surface))
            || COORDINATING_SINGLE_CONJUNCTIONS.contains(&surface))
    {
        let sub = if COORDINATING_SINGLE_CONJUNCTIONS.contains(&surface)
            || (ginza_dep == Some("cc") && !is_clause_start_position(morphemes, index))
        {
            "coordinating"
        } else {
            "discourse"
        };
        let evidence = if ginza_pos == Some("CCONJ") || ginza_dep == Some("cc") {
            "ginza_cc"
        } else {
            "lexical_conjunction"
        };
        return GrammaticalIdentity::observed(UdPos::Cconj, Some(sub), vec![evidence.into()]);
    }

    // 动词一般 + L4 动词活用形覆盖 GiNZA 误标 ADJ（例如「移り変わる」）
    if (pos0 == "動詞" && pos1 == "一般" || l4.inflected_verb_indices.contains(&index))
        && ginza_pos == Some("ADJ")
    {
        return GrammaticalIdentity::observed(
            UdPos::Verb,
            Some("main"),
            vec!["l4_unidic_verb_override_ginza_adj".into()],
        );
    }

    // 第 3 步：双层 pos_/tag_ 交叉校验、ENE 实体与同形助词判定。

    // 3a. 同 token pos_ 误标为 ADP，但 tag_ 为助動詞（例如「とろとろで」中的「で」）
    if ginza_pos == Some("ADP") && ginza_tag.starts_with("助動詞") {
        let sub = if matches!(surface, "な" | "に" | "で") {
            "na_inflection"
        } else {
            "copula"
        };
        return GrammaticalIdentity::observed(
            UdPos::Aux,
            Some(sub),
            vec!["ginza_tag_crosscheck_aux".into()],
        );
    }

    // 3b. 形容动词 / 形状词后紧接「に」「で」且 UniDic 为助動詞（无 GiNZA 或 GiNZA 标 ADP 时同样纠偏）
    if matches!(surface, "な" | "に" | "で")
        && (pos0 == "助動詞"
            || (index > 0
                && morphemes[index - 1].char_range[1] == morpheme.char_range[0]
                && (morphemes[index - 1].pos[0].as_deref() == Some("形状詞")
                    || morphemes[index - 1].pos[2].as_deref() == Some("形状詞可能")
                    || (morphemes[index - 1].pos[0].as_deref() == Some("接尾辞")
                        && morphemes[index - 1].pos[1].as_deref() == Some("形状詞的")))))
    {
        return GrammaticalIdentity::observed(
            UdPos::Aux,
            Some("na_inflection"),
            vec!["unidic_na_inflection".into()],
        );
    }

    // 3c. 终助词判定（修正「地軸か、お前は」中句末/顿号前「か」被小模型标为 ADP/case）
    if (pos0 == "助詞" && pos1 == "終助詞")
        || (FINAL_PARTICLES.contains(&surface)
            && pos0 == "助詞"
            && is_followed_by_pause_or_end(morphemes, index))
    {
        return GrammaticalIdentity::observed(
            UdPos::Part,
            Some("final"),
            vec!["unidic_final_particle".into()],
        );
    }

    // 3d. 同形助词「と」「に」「の」「は」「も」「って」等细类判定（含 UniDic 误标为 助動詞/つう 的口语引用「って」）
    if pos0 == "助詞" || (surface == "って" && pos0 == "助動詞" && lemma == "つう") {
        return classify_particle(index, morpheme, morphemes, ginza_token, l4, alignment);
    }

    // 3e. 助動詞
    if pos0 == "助動詞" {
        let sub = if matches!(lemma, "だ" | "です" | "である") {
            "copula"
        } else {
            "tense_modal"
        };
        return GrammaticalIdentity::observed(
            UdPos::Aux,
            Some(sub),
            vec!["unidic_aux".into()],
        );
    }

    // 3f. 接尾辞词元级身份（避免停留在非 UD 类别）
    if pos0 == "接尾辞" {
        return classify_suffix_morpheme(morpheme, ginza_token);
    }

    // 3g. 接头辞词元级身份（词级构词在 word_formation 中推导整体词类；单语素保持词法证据）
    if pos0 == "接頭辞" {
        return GrammaticalIdentity::observed(
            UdPos::Noun,
            Some("prefix_component"),
            vec!["unidic_prefix_component".into()],
        );
    }

    // 3h. 同 token pos_/tag_ 交叉纠偏：GiNZA pos_ 误跳 ADJ/VERB，但 tag_ 与 UniDic 指向名詞-普通名詞
    // （修正「対戦中」「線状降水帯」「参加者数」等）
    if matches!(ginza_pos, Some("ADJ" | "VERB"))
        && ginza_tag.starts_with("名詞-普通名詞")
        && pos0 == "名詞"
    {
        let is_adverbial = pos2 == "副詞可能"
            || entity_label.is_some_and(is_temporal_entity)
            || ginza_token.is_some_and(|t| {
                t.sub_tokens_a
                    .last()
                    .and_then(|sub| sub.tag.as_deref())
                    .is_some_and(|tag| tag.contains("副詞可能"))
            });
        let sub = if is_adverbial { "adverbial" } else { "common" };
        return GrammaticalIdentity::observed(
            UdPos::Noun,
            Some(sub),
            vec!["ginza_tag_crosscheck_noun".into()],
        );
    }

    // 3i. NUM 校验：仅 UniDic 为数词时采用 NUM，否则回退 NOUN（修正「路次」）
    if ginza_pos == Some("NUM") || (pos0 == "名詞" && pos1 == "数詞") {
        if pos1 == "数詞" || is_numeric_surface(surface) {
            return GrammaticalIdentity::observed(
                UdPos::Num,
                None,
                vec!["unidic_num_verified".into()],
            );
        }
        return GrammaticalIdentity::observed(
            UdPos::Noun,
            Some("common"),
            vec!["num_rejected_fallback_noun".into()],
        );
    }

    // 3j. ENE 命名实体与 GiNZA 多语素专名支撑 PROPN 与时间 NOUN(Adverbial)
    if let Some(label) = entity_label {
        if is_propn_entity(label) && !block_katakana_propn && (pos0 == "名詞" || is_ginza_propn_override) {
            return GrammaticalIdentity::observed(
                UdPos::Propn,
                None,
                vec![format!("ginza_entity:{label}")],
            );
        }
        if is_temporal_entity(label) && pos0 == "名詞" {
            return GrammaticalIdentity::observed(
                UdPos::Noun,
                Some("adverbial"),
                vec![format!("ginza_entity:{label}")],
            );
        }
    }
    if is_ginza_propn_override {
        return GrammaticalIdentity::observed(
            UdPos::Propn,
            None,
            vec!["ginza_propn_token".into()],
        );
    }

    // 3k. 形式名词判定（前接 acl 或连体形谓语）
    if pos0 == "名詞"
        && FORMAL_NOUNS.contains(&surface)
        && is_formal_noun_context(index, morphemes, ginza_token, l4, alignment)
    {
        return GrammaticalIdentity::observed(
            UdPos::Noun,
            Some("formal"),
            vec!["formal_noun_context".into()],
        );
    }

    // 3l. 形状词可能名词在句中作形容动词使用（例如「必要だ」「重要な」「明確に」）
    if pos0 == "名詞" && pos2 == "形状詞可能" {
        let followed_by_na_copula = morphemes
            .get(index + 1)
            .filter(|next| morpheme.char_range[1] == next.char_range[0])
            .is_some_and(|next| {
                matches!(
                    next.surface.as_str(),
                    "な" | "に" | "だ" | "です" | "で" | "じゃ" | "だっ" | "でし" | "なら" | "だろ" | "でしょ" | "や" | "やっ" | "やろ"
                )
                    && matches!(next.pos[0].as_deref(), Some("助動詞" | "助詞"))
            });
        if followed_by_na_copula || ginza_pos == Some("ADJ") {
            return GrammaticalIdentity::observed(
                UdPos::Adj,
                Some("na_adjective"),
                vec!["contextual_na_adjective".into()],
            );
        }
    }

    // 3m. 常规词类映射（结合 GiNZA UPOS 与 UniDic）
    if let Some(ud_pos) = ginza_pos.and_then(UdPos::from_str_tag) {
        if !(block_katakana_propn && ud_pos == UdPos::Propn)
            && is_consistent_with_unidic(ud_pos, morpheme, source_token)
        {
            let subkind = default_subkind(ud_pos, morpheme);
            return GrammaticalIdentity::observed(
                ud_pos,
                subkind,
                vec!["ginza_unidic_agreed".into()],
            );
        }
    }

    // 回退至 UniDic 静态映射；若与 GiNZA 存在无法确定性消解的分歧，则保留候选。
    let (fallback_pos, fallback_sub) = map_unidic_fallback_pos(morpheme);
    let mut identity =
        GrammaticalIdentity::observed(fallback_pos, fallback_sub, vec!["unidic_primary".into()]);
    if let Some(g_pos) = ginza_pos.and_then(UdPos::from_str_tag) {
        if g_pos != fallback_pos && !(block_katakana_propn && g_pos == UdPos::Propn) {
            identity.candidate_identities.push((g_pos, None));
            // 仅在实词核心分歧上标记为 Candidate 交由后续消歧
            if !matches!(g_pos, UdPos::Punct | UdPos::Sym) {
                identity.status = AnalysisStatus::Candidate;
                identity.evidence.push(format!("ginza_diff:{g_pos:?}"));
            }
        }
    }
    identity
}

fn classify_punct_or_symbol(morpheme: &MorphemeToken) -> Option<GrammaticalIdentity> {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let surface = morpheme.surface.as_str();
    let is_ellipsis = !surface.is_empty()
        && surface
            .chars()
            .all(|c| matches!(c, '…' | '⋯' | '・' | '.'));
    let is_dash = !surface.is_empty()
        && surface
            .chars()
            .all(|c| matches!(c, '―' | '─' | '—' | '−' | 'ー'))
        && !surface.chars().all(|c| c == 'ー');
    let is_whitespace = !surface.is_empty() && surface.chars().all(char::is_whitespace);

    if pos0 == "補助記号" || pos0 == "空白" || is_ellipsis || is_dash || is_whitespace {
        let subkind = match surface {
            "。" | "！" | "？" | "!" | "?" => "period",
            "、" | "，" | "," => "comma",
            "「" | "『" => "quote_open",
            "」" | "』" => "quote_close",
            "（" | "(" | "【" | "[" => "paren_open",
            "）" | ")" | "】" | "]" => "paren_close",
            _ => "other",
        };
        let ud_pos = if is_whitespace { UdPos::Sym } else { UdPos::Punct };
        return Some(GrammaticalIdentity::observed(
            ud_pos,
            Some(subkind),
            vec!["symbol_pre_fixed".into()],
        ));
    }
    if pos0 == "記号" {
        return Some(GrammaticalIdentity::observed(
            UdPos::Sym,
            None,
            vec!["symbol_pre_fixed".into()],
        ));
    }
    None
}

fn classify_particle(
    index: usize,
    morpheme: &MorphemeToken,
    morphemes: &[MorphemeToken],
    ginza_token: Option<&AlignedGinzaToken>,
    l4: &MorphologySignals,
    alignment: &SourceAlignmentIndex,
) -> GrammaticalIdentity {
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    let surface = morpheme.surface.as_str();
    let ginza_dep = ginza_token
        .and_then(|t| t.outgoing_dep.as_ref())
        .map(|e| e.label.as_str());

    // 1. 提示助词与副助词（は/も/しか/だけ/ほど/こそ/さえ/まで 等）
    if pos1 == "係助詞"
        || (pos1 == "副助詞" && TOPIC_FOCUS_PARTICLES.contains(&surface))
        || matches!(surface, "は" | "も")
    {
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("topic_focus"),
            vec!["particle_topic_focus".into()],
        );
    }

    // 2. 明确并列助词（や/やら/なり/だの/とか）
    if pos1 == "並立助詞" || PARALLEL_PARTICLES.contains(&surface) {
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("parallel"),
            vec!["particle_parallel".into()],
        );
    }

    // 2.5 口语引用／同位／话题助词「って」（含 UniDic 标为 助動詞/つう 的「〜って感じ／わけ／話」）
    if surface == "って" {
        let host_token = ginza_token
            .and_then(|t| t.outgoing_dep.as_ref())
            .and_then(|edge| edge.head_index)
            .and_then(|h_idx| alignment.tokens.get(h_idx));
        let host_is_nmod = host_token
            .is_some_and(|host| host.outgoing_dep.as_ref().is_some_and(|e| e.label == "nmod"));
        let host_targets_nominal = host_token.is_some_and(|host| {
            host.outgoing_dep
                .as_ref()
                .and_then(|dep| dep.head_index)
                .and_then(|target_idx| alignment.tokens.get(target_idx))
                .is_some_and(|target| matches!(target.pos.as_deref(), Some("NOUN" | "PROPN" | "PRON")))
        });
        let followed_by_nominal = morphemes
            .get(index + 1)
            .filter(|next| morpheme.char_range[1] == next.char_range[0])
            .is_some_and(|next| matches!(next.pos[0].as_deref(), Some("名詞" | "代名詞")));
        if (ginza_dep == Some("case") || morpheme.lemma.as_deref() == Some("つう"))
            && (host_is_nmod || followed_by_nominal || host_targets_nominal)
        {
            return GrammaticalIdentity::observed(
                UdPos::Adp,
                Some("appositive_tte"),
                vec!["colloquial_appositive_tte".into()],
            );
        }
        if matches!(
            ginza_token.and_then(|t| t.tag.as_deref()),
            Some(tag) if tag.contains("係助詞")
        ) {
            return GrammaticalIdentity::observed(
                UdPos::Adp,
                Some("topic_focus"),
                vec!["tte_topic_focus".into()],
            );
        }
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("case"),
            vec!["tte_quotative_case".into()],
        );
    }

    // 3. 同形助词「と」
    if surface == "と" {
        if ginza_dep == Some("mark") || pos1 == "接続助詞" {
            return GrammaticalIdentity::observed(
                UdPos::Sconj,
                Some("connective"),
                vec!["to_connective".into()],
            );
        }
        // 前接体言且宿主依存为 nmod（例如「知識と経験」「伊豆諸島と静岡県」），排除后接「の/は/も」的复合助词（如「諸国民との協和」）
        // 以及词汇化代词副词「なんとなしに」中的「なんと＋なし」
        let is_pron_to_naku = crate::phrase::is_lexicalized_pronoun_to_naku(morphemes, index);
        let followed_by_case_or_topic = morphemes
            .get(index + 1)
            .filter(|next| morpheme.char_range[1] == next.char_range[0])
            .is_some_and(|next| matches!(next.surface.as_str(), "の" | "は" | "も"));
        let host_is_nmod_nominal = !followed_by_case_or_topic
            && !is_pron_to_naku
            && ginza_token
                .and_then(|t| t.outgoing_dep.as_ref())
                .and_then(|edge| edge.head_index)
                .and_then(|h_idx| alignment.tokens.get(h_idx))
                .is_some_and(|host| {
                    matches!(host.pos.as_deref(), Some("NOUN" | "PROPN" | "PRON"))
                        && host
                            .outgoing_dep
                            .as_ref()
                            .is_some_and(|e| e.label == "nmod")
                });
        if host_is_nmod_nominal {
            return GrammaticalIdentity::observed(
                UdPos::Adp,
                Some("parallel"),
                vec!["to_nmod_parallel".into()],
            );
        }
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("case"),
            vec!["to_case".into()],
        );
    }

    // 4. 同形助词「の／ん」：区分准体名词化与连体格助词
    let is_nominalizer_n = surface == "ん"
        && morpheme.lemma.as_deref() == Some("の")
        && pos1 == "準体助詞";
    if surface == "の" || is_nominalizer_n {
        let preceded_by_predicate = index > 0
            && (l4.predicate_attributive_end_indices.contains(&(index - 1))
                || matches!(
                    morphemes[index - 1].pos[0].as_deref(),
                    Some("動詞" | "形容詞" | "助動詞")
                ));
        if pos1 == "準体助詞" || (ginza_dep == Some("mark") && preceded_by_predicate) {
            return GrammaticalIdentity::observed(
                UdPos::Sconj,
                Some("nominalizer"),
                vec!["no_nominalizer".into()],
            );
        }
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("case"),
            vec!["no_case".into()],
        );
    }

    // 5. 同形助词「に」：前接体言且 UniDic 为格助词，即使 GiNZA 误标 AUX 也恢复为 ADP(case)
    if surface == "に" && pos1 == "格助詞" {
        let evidence = if ginza_token.and_then(|t| t.pos.as_deref()) == Some("AUX") {
            "ni_case_override_ginza_aux"
        } else {
            "unidic_case_particle"
        };
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("case"),
            vec![evidence.into()],
        );
    }

    // 6. 接续助词（て/が/ば/から/ので/のに/ながら/つつ 等）
    if pos1 == "接続助詞" || ginza_dep == Some("mark") {
        return GrammaticalIdentity::observed(
            UdPos::Sconj,
            Some("connective"),
            vec!["particle_connective".into()],
        );
    }

    // 7. 常规格助词（が/を/で/から/まで/へ/より 等）
    if pos1 == "格助詞" || ginza_dep == Some("case") {
        return GrammaticalIdentity::observed(
            UdPos::Adp,
            Some("case"),
            vec!["unidic_case_particle".into()],
        );
    }

    // 8. 终助词或其他助词
    if pos1 == "終助詞" {
        return GrammaticalIdentity::observed(
            UdPos::Part,
            Some("final"),
            vec!["unidic_final_particle".into()],
        );
    }

    GrammaticalIdentity::observed(UdPos::Adp, Some("topic_focus"), vec!["particle_other".into()])
}

fn classify_suffix_morpheme(
    morpheme: &MorphemeToken,
    ginza_token: Option<&AlignedGinzaToken>,
) -> GrammaticalIdentity {
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    let pos2 = morpheme.pos[2].as_deref().unwrap_or("");
    match pos1 {
        "形状詞的" => GrammaticalIdentity::observed(
            UdPos::Adj,
            Some("na_adjective"),
            vec!["suffix_na_adjective".into()],
        ),
        "動詞的" => GrammaticalIdentity::observed(
            UdPos::Verb,
            Some("main"),
            vec!["suffix_verb".into()],
        ),
        "形容詞的" => GrammaticalIdentity::observed(
            UdPos::Adj,
            Some("i_adjective"),
            vec!["suffix_i_adjective".into()],
        ),
        "名詞的" => {
            let sub = if pos2 == "副詞可能"
                || ginza_token.is_some_and(|t| {
                    t.sub_tokens_a
                        .last()
                        .and_then(|s| s.tag.as_deref())
                        .is_some_and(|tag| tag.contains("副詞可能"))
                }) {
                "adverbial"
            } else {
                "common"
            };
            GrammaticalIdentity::observed(UdPos::Noun, Some(sub), vec!["suffix_noun".into()])
        }
        _ => GrammaticalIdentity::observed(
            UdPos::Part,
            Some("suffix_other"),
            vec!["suffix_other".into()],
        ),
    }
}

fn is_formal_noun_context(
    index: usize,
    morphemes: &[MorphemeToken],
    ginza_token: Option<&AlignedGinzaToken>,
    l4: &MorphologySignals,
    alignment: &SourceAlignmentIndex,
) -> bool {
    if let Some(token) = ginza_token {
        if token
            .incoming_deps
            .iter()
            .any(|edge| matches!(edge.label.as_str(), "acl" | "ccomp" | "advcl"))
        {
            return true;
        }
        // 检查是否为 compound 接收非连用形动词的异常合并（如「投げ出すわけ」）；排除「連用形＋名詞」复合名词（如「買い物」「食べ物」）。
        if token.incoming_deps.iter().any(|edge| {
            edge.label == "compound"
                && alignment
                    .tokens
                    .get(edge.dependent_index)
                    .is_some_and(|dep| {
                        dep.pos.as_deref() == Some("VERB")
                            && !dep
                                .inflection
                                .as_deref()
                                .is_some_and(|inf| inf.contains("連用形"))
                    })
        }) {
            return true;
        }
    }
    // 若当前名词与前一个词元同属 GiNZA 单个 1:n 正式词元（如「食べ物」「飲み物」），属词汇复合名词而非形式名词结构。
    if let Some(token) = ginza_token {
        if index > 0
            && token.morpheme_indices.len() > 1
            && token.morpheme_indices.contains(&(index - 1))
        {
            return false;
        }
    }
    if index > 0 && l4.predicate_attributive_end_indices.contains(&(index - 1)) {
        return true;
    }
    index > 0
        && matches!(
            morphemes[index - 1].pos[0].as_deref(),
            Some("形容詞" | "助動詞")
        )
}

fn is_followed_by_pause_or_end(morphemes: &[MorphemeToken], index: usize) -> bool {
    match morphemes.get(index + 1) {
        None => true,
        Some(next) => is_punct_or_space(next),
    }
}

fn is_punct_or_space(morpheme: &MorphemeToken) -> bool {
    matches!(
        morpheme.pos[0].as_deref(),
        Some("補助記号" | "空白" | "記号")
    ) || morpheme.surface.chars().all(char::is_whitespace)
}

fn is_propn_entity(label: &str) -> bool {
    PROPN_ENTITY_PREFIXES
        .iter()
        .any(|prefix| label == *prefix || label.starts_with(&format!("{prefix}_")))
}

fn is_temporal_entity(label: &str) -> bool {
    TEMPORAL_ENTITY_PREFIXES
        .iter()
        .any(|prefix| label == *prefix || label.starts_with(&format!("{prefix}_")))
}

fn is_numeric_surface(surface: &str) -> bool {
    !surface.is_empty()
        && surface.chars().all(|c| {
            c.is_ascii_digit()
                || matches!(
                    c,
                    '０'..='９'
                        | '〇'
                        | '一'
                        | '二'
                        | '三'
                        | '四'
                        | '五'
                        | '六'
                        | '七'
                        | '八'
                        | '九'
                        | '十'
                        | '百'
                        | '千'
                        | '万'
                        | '億'
                        | '兆'
                        | '．'
                        | '.'
                )
        })
}

fn is_consistent_with_unidic(
    ud_pos: UdPos,
    morpheme: &MorphemeToken,
    _source_token: Option<&ProviderToken>,
) -> bool {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    match pos0 {
        "名詞" => matches!(ud_pos, UdPos::Noun | UdPos::Propn | UdPos::Num),
        "代名詞" => ud_pos == UdPos::Pron,
        "動詞" => ud_pos == UdPos::Verb,
        "形容詞" => ud_pos == UdPos::Adj,
        "形状詞" => ud_pos == UdPos::Adj,
        "副詞" => ud_pos == UdPos::Adv,
        "連体詞" => matches!(ud_pos, UdPos::Det | UdPos::Adj),
        "接続詞" => ud_pos == UdPos::Cconj,
        "感動詞" => ud_pos == UdPos::Intj,
        "助詞" => matches!(ud_pos, UdPos::Adp | UdPos::Sconj | UdPos::Part),
        "助動詞" => ud_pos == UdPos::Aux,
        "記号" | "補助記号" | "空白" => matches!(ud_pos, UdPos::Punct | UdPos::Sym),
        _ => pos1 == "固有名詞" && ud_pos == UdPos::Propn,
    }
}

fn default_subkind(ud_pos: UdPos, morpheme: &MorphemeToken) -> Option<&'static str> {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    let pos2 = morpheme.pos[2].as_deref().unwrap_or("");
    let lemma = morpheme.lemma.as_deref().unwrap_or(&morpheme.surface);
    match ud_pos {
        UdPos::Noun => {
            if pos2 == "副詞可能" {
                Some("adverbial")
            } else {
                Some("common")
            }
        }
        UdPos::Verb => Some("main"),
        UdPos::Adj => {
            if pos0 == "形状詞" || pos2 == "形状詞可能" {
                Some("na_adjective")
            } else if pos0 == "連体詞" {
                Some("adnominal")
            } else {
                Some("i_adjective")
            }
        }
        UdPos::Adv => Some("general"),
        UdPos::Adp => Some("case"),
        UdPos::Sconj => Some("connective"),
        UdPos::Cconj => Some("discourse"),
        UdPos::Intj if pos1 == "フィラー" => Some("filler"),
        UdPos::Aux => Some("tense_modal"),
        UdPos::Part => {
            if pos1 == "終助詞" {
                Some("final")
            } else {
                Some("suffix_other")
            }
        }
        UdPos::Det if !DETERMINER_LEMMAS.contains(&lemma) && pos0 == "連体詞" => None,
        _ => None,
    }
}

fn map_unidic_fallback_pos(morpheme: &MorphemeToken) -> (UdPos, Option<&'static str>) {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    let pos2 = morpheme.pos[2].as_deref().unwrap_or("");
    let lemma = morpheme.lemma.as_deref().unwrap_or(&morpheme.surface);
    match pos0 {
        "名詞" => {
            if pos1 == "固有名詞" {
                (UdPos::Propn, None)
            } else if pos1 == "数詞" {
                (UdPos::Num, None)
            } else if pos2 == "副詞可能" {
                (UdPos::Noun, Some("adverbial"))
            } else {
                (UdPos::Noun, Some("common"))
            }
        }
        "代名詞" => (UdPos::Pron, None),
        "動詞" => (UdPos::Verb, Some("main")),
        "形容詞" => (UdPos::Adj, Some("i_adjective")),
        "形状詞" => (UdPos::Adj, Some("na_adjective")),
        "副詞" => (UdPos::Adv, Some("general")),
        "連体詞" => {
            if DETERMINER_LEMMAS.contains(&lemma) {
                (UdPos::Det, None)
            } else {
                (UdPos::Adj, Some("adnominal"))
            }
        }
        "接続詞" => (UdPos::Cconj, Some("discourse")),
        "感動詞" => (UdPos::Intj, (pos1 == "フィラー").then_some("filler")),
        "助動詞" => (UdPos::Aux, Some("tense_modal")),
        "助詞" => match pos1 {
            "接続助詞" => (UdPos::Sconj, Some("connective")),
            "終助詞" => (UdPos::Part, Some("final")),
            "係助詞" | "副助詞" => (UdPos::Adp, Some("topic_focus")),
            "並立助詞" => (UdPos::Adp, Some("parallel")),
            _ => (UdPos::Adp, Some("case")),
        },
        "補助記号" => (UdPos::Punct, Some("other")),
        "記号" | "空白" => (UdPos::Sym, None),
        _ => (UdPos::Noun, Some("common")),
    }
}

/// 判断表记是否由纯片假名及长音/迭代符构成，用于识别片假名书写的普通名词。
fn is_pure_katakana_surface(surface: &str) -> bool {
    let mut has_katakana = false;
    for ch in surface.chars() {
        if ('ァ'..='ヶ').contains(&ch) || matches!(ch, 'ー' | 'ヽ' | 'ヾ') {
            has_katakana = true;
        } else {
            return false;
        }
    }
    has_katakana
}

/// 阻断 GiNZA 宽松 NER/PROPN 将 UniDic 普通名词（尤其片假名拼写的和语/常见名词）误覆写为 `UdPos::Propn`。
fn should_block_katakana_propn_override(
    morpheme: &MorphemeToken,
    ginza_token: Option<&AlignedGinzaToken>,
    ginza_tag: &str,
) -> bool {
    let pos0 = morpheme.pos[0].as_deref().unwrap_or("");
    let pos1 = morpheme.pos[1].as_deref().unwrap_or("");
    if pos0 != "名詞" || pos1 != "普通名詞" || !is_pure_katakana_surface(&morpheme.surface) {
        return false;
    }
    if !ginza_token.is_none_or(|t| t.morpheme_indices.len() <= 1) {
        return false;
    }
    let lemma_has_non_katakana = morpheme.lemma.as_deref().is_some_and(|l| {
        l.chars().any(|c| {
            ('\u{3041}'..='\u{3096}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)
        })
    });
    lemma_has_non_katakana || !ginza_tag.contains("固有名詞")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_morpheme(surface: &str, pos1: &str, lemma: Option<&str>) -> MorphemeToken {
        MorphemeToken {
            id: "m0".into(),
            source_index: 0,
            surface: surface.into(),
            char_range: [0, surface.chars().count()],
            pos: [
                Some("名詞".into()),
                Some(pos1.into()),
                Some("一般".into()),
                None,
            ],
            lemma: lemma.map(Into::into),
            reading: Some(surface.into()),
            query_forms: Vec::new(),
        }
    }

    fn mk_ginza(surface: &str, pos: &str, tag: &str) -> AlignedGinzaToken {
        AlignedGinzaToken {
            index: 0,
            id: "g0".into(),
            surface: surface.into(),
            char_range: [0, surface.chars().count()],
            text_ranges: vec![[0, surface.chars().count()]],
            pos: Some(pos.into()),
            tag: Some(tag.into()),
            lemma: Some(surface.into()),
            norm: None,
            reading_form: None,
            inflection: None,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            clause_head_id: None,
            sub_tokens_a: Vec::new(),
            sub_tokens_b: Vec::new(),
            morpheme_indices: vec![0],
            exact_morpheme_coverage: true,
            bunsetsu_index: Some(0),
            basic_phrase_index: Some(0),
            entity_indices: Vec::new(),
            outgoing_dep: None,
            incoming_deps: Vec::new(),
            fixed_head_index: None,
            fixed_member_indices: Vec::new(),
        }
    }

    #[test]
    fn katakana_common_nouns_resist_ginza_propn_and_loose_gpe_override() {
        let l4 = MorphologySignals::default();
        let fixed = HashMap::new();
        let align = SourceAlignmentIndex::default();

        let yukata = mk_morpheme("ユカタ", "普通名詞", Some("浴衣"));
        let g_yukata = mk_ginza("ユカタ", "PROPN", "名詞-普通名詞-一般");
        let id_yukata = arbitrate_single_morpheme(
            0,
            &yukata,
            None,
            std::slice::from_ref(&yukata),
            Some(&g_yukata),
            Some("GPE_Other"),
            &l4,
            &fixed,
            &align,
        );
        assert_eq!(id_yukata.ud_pos, UdPos::Noun);
        assert_eq!(id_yukata.status, AnalysisStatus::Observed);

        let miiri = mk_morpheme("ミイリ", "普通名詞", None);
        let g_miiri = mk_ginza("ミイリ", "PROPN", "名詞-普通名詞-一般");
        let id_miiri = arbitrate_single_morpheme(
            0,
            &miiri,
            None,
            std::slice::from_ref(&miiri),
            Some(&g_miiri),
            Some("Location_Other"),
            &l4,
            &fixed,
            &align,
        );
        assert_eq!(id_miiri.ud_pos, UdPos::Noun);

        let london = mk_morpheme("ロンドン", "固有名詞", Some("ロンドン"));
        let g_london = mk_ginza("ロンドン", "PROPN", "名詞-固有名詞-地名-一般");
        let id_london = arbitrate_single_morpheme(
            0,
            &london,
            None,
            std::slice::from_ref(&london),
            Some(&g_london),
            Some("City"),
            &l4,
            &fixed,
            &align,
        );
        assert_eq!(id_london.ud_pos, UdPos::Propn);
    }
}
