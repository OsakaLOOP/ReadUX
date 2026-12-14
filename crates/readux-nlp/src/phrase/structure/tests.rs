use super::*;
use crate::phrase::{BasicArgumentRole, BasicCaseMarkerKind, BunsetsuAttachments};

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
    let empty_morph = crate::morphology::MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let relations = build_basic_case_relations(
        &morphs, &empty_morph, &tis, &scopes, &ls, &bunsetsu, &id_to_b_idx, &b_to_sent,
        &HashMap::new(), &[], &HashMap::new(), &HashMap::new(), &[],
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
    let empty_morph = crate::morphology::MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let relations = build_basic_case_relations(
        &morphs, &empty_morph, &tis, &scopes, &ls, &bunsetsu, &id_to_b_idx, &b_to_sent,
        &HashMap::new(), &[], &HashMap::new(), &HashMap::new(), &[],
    );
    assert_eq!(relations.len(), 2);
    assert_eq!(relations[0].marker_kind, BasicCaseMarkerKind::ZeroMarked);
    assert_eq!(relations[0].role, BasicArgumentRole::Subject);
    assert_eq!(relations[0].status, AnalysisStatus::Candidate);
    assert_eq!(relations[1].marker_kind, BasicCaseMarkerKind::ZeroMarked);
    assert_eq!(relations[1].role, BasicArgumentRole::Oblique);
}

#[test]
fn quote_complement_tte_suppresses_clausal_adverbial_modification() {
    // 「逃げなきゃ、って思っちゃって」：即便 GiNZA 将「逃げ」标为 advcl，
    // 产出 QuoteComplement 后应抑制同对文节上的 ClausalAdverbial，避免跨「って」误出「条件」边。
    let text = "逃げなきゃ、って思っちゃって";
    let morphs = vec![
        MorphemeToken {
            id: "m0".into(), source_index: 0, surface: "逃げ".into(), char_range: [0, 2],
            pos: [Some("動詞".into()), Some("一般".into()), None, None], lemma: Some("逃げる".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m1".into(), source_index: 1, surface: "なきゃ".into(), char_range: [2, 5],
            pos: [Some("助動詞".into()), None, None, None], lemma: Some("ない".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m2".into(), source_index: 2, surface: "、".into(), char_range: [5, 6],
            pos: [Some("補助記号".into()), Some("読点".into()), None, None], lemma: Some("、".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m3".into(), source_index: 3, surface: "って".into(), char_range: [6, 8],
            pos: [Some("助詞".into()), Some("副助詞".into()), None, None], lemma: Some("って".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m4".into(), source_index: 4, surface: "思っ".into(), char_range: [8, 10],
            pos: [Some("動詞".into()), Some("一般".into()), None, None], lemma: Some("思う".into()), reading: None, query_forms: Vec::new(),
        },
    ];
    let tis = vec![
        TokenIdentity { morpheme_index: 0, ginza_token_id: None, char_range: [0, 2], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("main"), Vec::new()) },
        TokenIdentity { morpheme_index: 1, ginza_token_id: None, char_range: [2, 5], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Aux, Some("tense_modal"), Vec::new()) },
        TokenIdentity { morpheme_index: 2, ginza_token_id: None, char_range: [5, 6], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("comma"), Vec::new()) },
        TokenIdentity { morpheme_index: 3, ginza_token_id: None, char_range: [6, 8], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("case"), Vec::new()) },
        TokenIdentity { morpheme_index: 4, ginza_token_id: None, char_range: [8, 10], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("main"), Vec::new()) },
    ];
    let mut b0 = mock_bunsetsu("nb0", [0, 8], [0, 2], UdPos::Verb, true, Some("nb1"), Some("advcl"));
    b0.head_morpheme_indices = vec![0];
    b0.attachments.auxiliary_morpheme_indices = vec![1];
    b0.attachments.punctuation_indices = vec![2];
    b0.attachments.case_morpheme_indices = vec![3];
    let mut b1 = mock_bunsetsu("nb1", [8, 14], [8, 10], UdPos::Verb, true, None, Some("ROOT"));
    b1.head_morpheme_indices = vec![4];
    let bunsetsu = vec![b0, b1];
    let ls = vec![LogicalSentence {
        id: "ls0".into(), char_range: [0, 14], text_ranges: vec![[0, 14]],
        bunsetsu_ids: vec!["nb0".into(), "nb1".into()],
        root_bunsetsu_id: Some("nb1".into()), reconstructed: false, diagnostics: Vec::new(),
    }];
    let (_phrases, modifications, case_relations, _coords) = build_phrases_and_relations(
        text,
        &morphs,
        &MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        },
        &tis,
        &[],
        &[],
        &ls,
        &bunsetsu,
        &[],
        &SourceAlignmentIndex::default(),
    );
    assert_eq!(case_relations.len(), 1);
    assert_eq!(case_relations[0].role, BasicArgumentRole::QuoteComplement);
    assert_eq!(case_relations[0].marker_surface, "って");
    assert!(
        modifications.is_empty(),
        "QuoteComplement 同对文节不应残留 ClausalAdverbial: {modifications:?}"
    );
}

#[test]
fn compound_case_before_quotative_tte_yields_quote_complement() {
    // 「高いとはいえ……って、そう思える」：内部复合表达与末尾引述「って」并存时，
    // 必须识别外层 QuoteComplement（「って」），不得由 CompoundOblique 吞没引述并残留 ClausalAdverbial。
    let text = "高いとはいえ……って、思える";
    let morphs = vec![
        MorphemeToken {
            id: "m0".into(), source_index: 0, surface: "高い".into(), char_range: [0, 2],
            pos: [Some("形容詞".into()), Some("一般".into()), None, None], lemma: Some("高い".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m1".into(), source_index: 1, surface: "と".into(), char_range: [2, 3],
            pos: [Some("助詞".into()), Some("格助詞".into()), None, None], lemma: Some("と".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m2".into(), source_index: 2, surface: "は".into(), char_range: [3, 4],
            pos: [Some("助詞".into()), Some("係助詞".into()), None, None], lemma: Some("は".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m3".into(), source_index: 3, surface: "いえ".into(), char_range: [4, 6],
            pos: [Some("動詞".into()), Some("一般".into()), None, None], lemma: Some("言う".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m4".into(), source_index: 4, surface: "…".into(), char_range: [6, 7],
            pos: [Some("補助記号".into()), Some("一般".into()), None, None], lemma: Some("…".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m5".into(), source_index: 5, surface: "…".into(), char_range: [7, 8],
            pos: [Some("補助記号".into()), Some("一般".into()), None, None], lemma: Some("…".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m6".into(), source_index: 6, surface: "って".into(), char_range: [8, 10],
            pos: [Some("助詞".into()), Some("副助詞".into()), None, None], lemma: Some("って".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m7".into(), source_index: 7, surface: "、".into(), char_range: [10, 11],
            pos: [Some("補助記号".into()), Some("読点".into()), None, None], lemma: Some("、".into()), reading: None, query_forms: Vec::new(),
        },
        MorphemeToken {
            id: "m8".into(), source_index: 8, surface: "思える".into(), char_range: [11, 14],
            pos: [Some("動詞".into()), Some("一般".into()), None, None], lemma: Some("思う".into()), reading: None, query_forms: Vec::new(),
        },
    ];
    let tis = vec![
        TokenIdentity { morpheme_index: 0, ginza_token_id: None, char_range: [0, 2], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adj, Some("i_adjective"), Vec::new()) },
        TokenIdentity { morpheme_index: 1, ginza_token_id: None, char_range: [2, 3], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("compound_case_head"), Vec::new()) },
        TokenIdentity { morpheme_index: 2, ginza_token_id: None, char_range: [3, 4], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("topic_focus"), Vec::new()) },
        TokenIdentity { morpheme_index: 3, ginza_token_id: None, char_range: [4, 6], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("fixed_member"), Vec::new()) },
        TokenIdentity { morpheme_index: 4, ginza_token_id: None, char_range: [6, 7], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("general"), Vec::new()) },
        TokenIdentity { morpheme_index: 5, ginza_token_id: None, char_range: [7, 8], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("general"), Vec::new()) },
        TokenIdentity { morpheme_index: 6, ginza_token_id: None, char_range: [8, 10], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Adp, Some("case"), Vec::new()) },
        TokenIdentity { morpheme_index: 7, ginza_token_id: None, char_range: [10, 11], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Punct, Some("comma"), Vec::new()) },
        TokenIdentity { morpheme_index: 8, ginza_token_id: None, char_range: [11, 14], bunsetu_position: None, bunsetu_bi_label: None, norm_form: None, identity: GrammaticalIdentity::observed(UdPos::Verb, Some("main"), Vec::new()) },
    ];
    let mut b0 = mock_bunsetsu("nb0", [0, 11], [0, 2], UdPos::Adj, true, Some("nb1"), Some("advcl"));
    b0.head_morpheme_indices = vec![0];
    b0.morpheme_indices = vec![0, 1, 2, 3, 4, 5, 6, 7];
    b0.attachments.case_morpheme_indices = vec![1, 2, 3, 6];
    b0.attachments.punctuation_indices = vec![4, 5, 7];
    let mut b1 = mock_bunsetsu("nb1", [11, 14], [11, 14], UdPos::Verb, true, None, Some("ROOT"));
    b1.head_morpheme_indices = vec![8];
    b1.morpheme_indices = vec![8];
    let bunsetsu = vec![b0, b1];
    let ls = vec![LogicalSentence {
        id: "ls0".into(), char_range: [0, 14], text_ranges: vec![[0, 14]],
        bunsetsu_ids: vec!["nb0".into(), "nb1".into()],
        root_bunsetsu_id: Some("nb1".into()), reconstructed: false, diagnostics: Vec::new(),
    }];
    let (_phrases, modifications, case_relations, _coords) = build_phrases_and_relations(
        text,
        &morphs,
        &MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        },
        &tis,
        &[],
        &[],
        &ls,
        &bunsetsu,
        &[],
        &SourceAlignmentIndex::default(),
    );
    assert_eq!(case_relations.len(), 1);
    assert_eq!(case_relations[0].role, BasicArgumentRole::QuoteComplement);
    assert_eq!(case_relations[0].marker_surface, "って");
    assert!(
        modifications.is_empty(),
        "QuoteComplement 同对文节不应残留 ClausalAdverbial: {modifications:?}"
    );
}
