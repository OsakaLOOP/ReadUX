use super::*;
use crate::model::{FeatureField, FIELD_LABELS, FIELD_NAMES};
use crate::morphology::{MorphologyChain, MorphologyOperator, MorphologyRole, MorphologyState};
use crate::phrase::{AnalysisStatus, BasicCaseRelation, BunsetsuAttachments, GrammaticalIdentity, ModificationRelation, TokenIdentity, UdPos};

fn tok(idx: usize, surface: &str, start: usize, pos0: &str, pos1: &str, lemma: &str) -> (ProviderToken, MorphemeToken) {
    let end = start + surface.chars().count();
    let mut fields: Vec<FeatureField> = (0..29)
        .map(|i| FeatureField {
            index: i,
            name: FIELD_NAMES[i].into(),
            label: FIELD_LABELS[i].into(),
            raw: None,
            value: None,
        })
        .collect();
    fields[0].value = Some(pos0.into());
    fields[1].value = Some(pos1.into());
    fields[7].value = Some(lemma.into());
    let pt = ProviderToken {
        index: idx,
        surface: surface.into(),
        char_range: [start, end],
        byte_range: [0, 0],
        lexicon_type: "test".into(),
        left_id: 0,
        right_id: 0,
        word_cost: 0,
        total_cost: 0,
        raw_feature: String::new(),
        fields,
    };
    let mt = MorphemeToken {
        id: format!("m{idx}"),
        source_index: idx,
        surface: surface.into(),
        char_range: [start, end],
        pos: [Some(pos0.into()), Some(pos1.into()), None, None],
        lemma: Some(lemma.into()),
        reading: None,
        query_forms: Vec::new(),
    };
    (pt, mt)
}

#[test]
fn decomposes_multi_layer_particle_stack_and_classifies_case_ni_and_de() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    // 句例：「彼とだけは七時に電車で部屋にいる」的合成结构检验
    let text = "彼とだけは七時に電車でいる";
    let specs = [
        ("彼", "代名詞", "一般", "彼", UdPos::Pron),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("だけ", "助詞", "副助詞", "だけ", UdPos::Adp),
        ("は", "助詞", "係助詞", "は", UdPos::Adp),
        ("七時", "名詞", "普通名詞", "七時", UdPos::Noun),
        ("に", "助詞", "格助詞", "に", UdPos::Adp),
        ("電車", "名詞", "普通名詞", "電車", UdPos::Noun),
        ("で", "助詞", "格助詞", "で", UdPos::Adp),
        ("いる", "動詞", "非自立可能", "いる", UdPos::Verb),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }

    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 5],
        morpheme_indices: vec![0, 1, 2, 3],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 1],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Pron, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1, 2, 3],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [5, 8],
        morpheme_indices: vec![4, 5],
        ginza_token_ids: vec![],
        head_morpheme_range: [5, 7],
        head_morpheme_indices: vec![4],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![5],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b2 = NormalizedBunsetsu {
        id: "b2".into(),
        char_range: [8, 11],
        morpheme_indices: vec![6, 7],
        ginza_token_ids: vec![],
        head_morpheme_range: [8, 10],
        head_morpheme_indices: vec![6],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![7],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b3 = NormalizedBunsetsu {
        id: "b3".into(),
        char_range: [11, 13],
        morpheme_indices: vec![8],
        ginza_token_ids: vec![],
        head_morpheme_range: [11, 13],
        head_morpheme_indices: vec![8],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };

    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu: vec![b0, b1, b2, b3],
        case_relations: vec![
            BasicCaseRelation {
                id: "case:0".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 1],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "とだけは".into(),
                marker_morpheme_indices: vec![1, 2, 3],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b3".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            BasicCaseRelation {
                id: "case:1".into(),
                argument_bunsetsu_id: "b1".into(),
                argument_phrase_id: None,
                argument_char_range: [5, 7],
                marker_kind: BasicCaseMarkerKind::SimpleCase,
                marker_surface: "に".into(),
                marker_morpheme_indices: vec![5],
                role: BasicArgumentRole::IndirectTarget,
                predicate_bunsetsu_id: Some("b3".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            BasicCaseRelation {
                id: "case:2".into(),
                argument_bunsetsu_id: "b2".into(),
                argument_phrase_id: None,
                argument_char_range: [8, 10],
                marker_kind: BasicCaseMarkerKind::SimpleCase,
                marker_surface: "で".into(),
                marker_morpheme_indices: vec![7],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b3".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 3);

    // とだけは -> 专属词条 3 层助词叠加栈
    assert_eq!(rels[0].entry_id, "relation.stack.to_dake_ha");
    assert_eq!(
        rels[0].resolved_sense_id.as_deref(),
        Some("exclusive_comitative_topic")
    );
    assert_eq!(rels[0].particle_stack.len(), 3);
    assert_eq!(rels[0].particle_stack[0].role, "case");
    assert_eq!(rels[0].particle_stack[1].role, "limitative");
    assert_eq!(rels[0].particle_stack[2].role, "topic_contrast");

    // 七時に -> 时间点
    assert_eq!(rels[1].entry_id, "relation.case.ni");
    assert_eq!(rels[1].short_label, "时间");
    assert_eq!(rels[1].resolved_sense_id.as_deref(), Some("time_point"));

    // 「電車で」的手段义由上下文裁决。
    assert_eq!(rels[2].entry_id, "relation.case.de");
    assert_eq!(rels[2].status, AnalysisStatus::Candidate);
    assert!(rels[2].candidate_sense_ids.iter().any(|s| s == "means_tool"));
}

#[test]
fn bridges_te_clausal_adverbial_with_l4_operator_without_shadowing() {
    let text = "食べて寝る";
    let (pt0, mt0) = tok(0, "食べ", 0, "動詞", "一般", "食べる");
    let (pt1, mt1) = tok(1, "て", 2, "助詞", "接続助詞", "て");
    let (pt2, mt2) = tok(2, "寝る", 3, "動詞", "一般", "寝る");
    let pts = vec![pt0, pt1, pt2];
    let mts = vec![mt0, mt1, mt2];
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![MorphologyChain {
            adverb_capabilities: None,
            chain_id: "c0".into(),
            anchor_morpheme: 0,
            anchor_range: [0, 2],
            morpheme_range: [0, 2],
            char_range: [0, 3],
            role: MorphologyRole::Lexical,
            base_lexeme: "食べる".into(),
            surface_form: "食べて".into(),
            dictionary_form: "食べる".into(),
            lemma_form: "食べる".into(),
            lookup_form: "食べる".into(),
            display_form: "食べる".into(),
            parent_chain_id: None,
            source_ranges: vec![[0, 3]],
            operators: vec![MorphologyOperator {
                operator_id: "c0:op1".into(),
                kind: "te_connection".into(),
                source_morpheme_range: [1, 2],
                char_range: [2, 3],
                output_state: String::new(),
                input_state: String::new(),
                concept_id: "te_connection".into(),
                confidence: 1.0,
                evidence: vec![],
                candidates: vec![],
                label: "て形".into(),
                description: String::new(),
                state_before: MorphologyState::default(),
                state_after: MorphologyState::default(),
                normalized_form: None,
                stage: String::new(),
                executor: String::new(),
                rule_group: String::new(),
                input_category: String::new(),
                output_category: String::new(),
                terminal_mode: String::new(),
                order_rank: 0,
                connection: None,
                resolution_kind: None,
                resolved_sense_id: None,
                sense_scores: Vec::new(),
            }],
            connection_forms: vec![],
            evidence: vec![],
            morpheme_indices: vec![0, 1],
            final_state: MorphologyState::default(),
            core_morpheme_indices: vec![0],
            query_forms: vec![],
            source_evidence: vec![],
            status: "observed".into(),
            terminal: false,
        }],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 3],
                morpheme_indices: vec![0, 1],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0],
                head_chain_id: Some("c0".into()),
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    connective_morpheme_indices: vec![1],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("advcl".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [3, 5],
                morpheme_indices: vec![2],
                ginza_token_ids: vec![],
                head_morpheme_range: [3, 5],
                head_morpheme_indices: vec![2],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments::default(),
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        modifications: vec![ModificationRelation {
            id: "mod:0".into(),
            modifier_id: "b0".into(),
            head_id: "b1".into(),
            modifier_range: [0, 3],
            modifier_constituent_ranges: vec![[0, 3]],
            head_range: [3, 5],
            method: ModificationMethod::ClausalAdverbial,
            marker_surface: Some("て".into()),
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0].entry_id, "relation.mod.te_clause");
    assert_eq!(rels[0].short_label, "继起");
    assert_eq!(rels[0].related_l4_operator_ids, vec!["c0:op1".to_string()]);
}

#[test]
fn classifies_manner_ni_and_dedicated_stacks_via_declarative_rules() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    let text = "後ろ手に閉めた。金曜までには届く。経験からこそ学ぶ。";
    let specs = [
        ("後ろ手", "名詞", "普通名詞", "後ろ手", UdPos::Noun),
        ("に", "助詞", "格助詞", "に", UdPos::Adp),
        ("閉めた", "動詞", "一般", "閉める", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("金曜", "名詞", "普通名詞", "金曜", UdPos::Noun),
        ("まで", "助詞", "副助詞", "まで", UdPos::Adp),
        ("に", "助詞", "格助詞", "に", UdPos::Adp),
        ("は", "助詞", "係助詞", "は", UdPos::Adp),
        ("届く", "動詞", "一般", "届く", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("経験", "名詞", "普通名詞", "経験", UdPos::Noun),
        ("から", "助詞", "格助詞", "から", UdPos::Adp),
        ("こそ", "助詞", "係助詞", "こそ", UdPos::Adp),
        ("学ぶ", "動詞", "一般", "学ぶ", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }

    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 4],
        morpheme_indices: vec![0, 1],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 3],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [4, 7],
        morpheme_indices: vec![2],
        ginza_token_ids: vec![],
        head_morpheme_range: [4, 7],
        head_morpheme_indices: vec![2],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b2 = NormalizedBunsetsu {
        id: "b2".into(),
        char_range: [8, 14],
        morpheme_indices: vec![4, 5, 6, 7],
        ginza_token_ids: vec![],
        head_morpheme_range: [8, 10],
        head_morpheme_indices: vec![4],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![5, 6, 7],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b3 = NormalizedBunsetsu {
        id: "b3".into(),
        char_range: [14, 16],
        morpheme_indices: vec![8],
        ginza_token_ids: vec![],
        head_morpheme_range: [14, 16],
        head_morpheme_indices: vec![8],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b4 = NormalizedBunsetsu {
        id: "b4".into(),
        char_range: [17, 23],
        morpheme_indices: vec![10, 11, 12],
        ginza_token_ids: vec![],
        head_morpheme_range: [17, 19],
        head_morpheme_indices: vec![10],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![11, 12],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b5".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b5 = NormalizedBunsetsu {
        id: "b5".into(),
        char_range: [23, 25],
        morpheme_indices: vec![13],
        ginza_token_ids: vec![],
        head_morpheme_range: [23, 25],
        head_morpheme_indices: vec![13],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };

    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu: vec![b0, b1, b2, b3, b4, b5],
        case_relations: vec![
            BasicCaseRelation {
                id: "c0".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 3],
                marker_kind: BasicCaseMarkerKind::SimpleCase,
                marker_surface: "に".into(),
                marker_morpheme_indices: vec![1],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b1".into()),
                clause_id: None,
                entity_label: Some("Animal_Part".into()),
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            BasicCaseRelation {
                id: "c1".into(),
                argument_bunsetsu_id: "b2".into(),
                argument_phrase_id: None,
                argument_char_range: [8, 10],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "までには".into(),
                marker_morpheme_indices: vec![5, 6, 7],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b3".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            BasicCaseRelation {
                id: "c2".into(),
                argument_bunsetsu_id: "b4".into(),
                argument_phrase_id: None,
                argument_char_range: [17, 19],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "からこそ".into(),
                marker_morpheme_indices: vec![11, 12],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b5".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 3);
    assert_eq!(rels[0].entry_id, "relation.case.ni");
    assert_eq!(rels[0].status, AnalysisStatus::Candidate);
    assert_eq!(rels[0].short_label, "方式");
    assert_eq!(rels[0].resolved_sense_id.as_deref(), Some("manner_state"));

    assert_eq!(rels[1].entry_id, "relation.stack.made_ni_ha");
    assert_eq!(
        rels[1].resolved_sense_id.as_deref(),
        Some("deadline_topic_contrast")
    );

    assert_eq!(rels[2].entry_id, "relation.stack.kara_koso");
    assert_eq!(
        rels[2].resolved_sense_id.as_deref(),
        Some("emphatic_reason_origin")
    );
}

#[test]
fn splits_adverbial_direct_with_explicit_to_and_matches_adverbial_to() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    let text = "のたのたと到達";
    let (pt0, mt0) = tok(0, "のたのた", 0, "副詞", "一般", "のたのた");
    let (pt1, mt1) = tok(1, "と", 4, "助詞", "格助詞", "と");
    let (pt2, mt2) = tok(2, "到達", 5, "名詞", "サ変可能", "到達");
    let pts = vec![pt0, pt1, pt2];
    let mts = vec![mt0, mt1, mt2];
    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 5],
        morpheme_indices: vec![0, 1],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 4],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Adv, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("advmod".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [5, 7],
        morpheme_indices: vec![2],
        ginza_token_ids: vec![],
        head_morpheme_range: [5, 7],
        head_morpheme_indices: vec![2],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![b0, b1],
        modifications: vec![ModificationRelation {
            id: "mod:0".into(),
            modifier_id: "b0".into(),
            head_id: "b1".into(),
            modifier_range: [0, 5],
            modifier_constituent_ranges: vec![[0, 5]],
            head_range: [5, 7],
            method: ModificationMethod::AdverbialDirect,
            marker_surface: Some("と".into()),
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0].entry_id, "relation.mod.adverbial_to");
    assert_eq!(rels[0].source_surface, "のたのた");
    assert_eq!(rels[0].source_range, [0, 4]);
    assert_eq!(rels[0].representative_surface, "と");
    assert_eq!(rels[0].representative_range, [4, 5]);
    assert_eq!(rels[0].target_surface, "到達");
}

#[test]
fn expands_adnominal_clause_and_trims_trailing_markers_without_duplication() {
    // 1. 酸素を取り込んだわたしの細胞（AdnominalClause + NoAttributive）
    let text = "酸素を取り込んだわたしの細胞";
    let specs = [
        ("酸素", "名詞", "普通名詞", "酸素", UdPos::Noun),
        ("を", "助詞", "格助詞", "を", UdPos::Adp),
        ("取り込ん", "動詞", "一般", "取り込む", UdPos::Verb),
        ("だ", "助動詞", "*", "だ", UdPos::Aux),
        ("わたし", "代名詞", "*", "私", UdPos::Pron),
        ("の", "助詞", "格助詞", "の", UdPos::Adp),
        ("細胞", "名詞", "普通名詞", "細胞", UdPos::Noun),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }

    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 3],
        morpheme_indices: vec![0, 1],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 2],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("obj".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [3, 8],
        morpheme_indices: vec![2, 3],
        ginza_token_ids: vec![],
        head_morpheme_range: [3, 7],
        head_morpheme_indices: vec![2],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![3],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("acl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b2 = NormalizedBunsetsu {
        id: "b2".into(),
        char_range: [8, 12],
        morpheme_indices: vec![4, 5],
        ginza_token_ids: vec![],
        head_morpheme_range: [8, 11],
        head_morpheme_indices: vec![4],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Pron, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![5],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b3".into()),
        dep_label: Some("nmod".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b3 = NormalizedBunsetsu {
        id: "b3".into(),
        char_range: [12, 14],
        morpheme_indices: vec![6],
        ginza_token_ids: vec![],
        head_morpheme_range: [12, 14],
        head_morpheme_indices: vec![6],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: false,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };

    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu: vec![b0, b1, b2, b3],
        modifications: vec![
            ModificationRelation {
                id: "mod:0".into(),
                modifier_id: "b1".into(),
                head_id: "b3".into(),
                modifier_range: [3, 8],
                modifier_constituent_ranges: vec![[0, 8]],
                head_range: [12, 14],
                method: ModificationMethod::AdnominalClause,
                marker_surface: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            ModificationRelation {
                id: "mod:1".into(),
                modifier_id: "b2".into(),
                head_id: "b3".into(),
                modifier_range: [8, 12],
                modifier_constituent_ranges: vec![[8, 12]],
                head_range: [12, 14],
                method: ModificationMethod::NoAttributive,
                marker_surface: Some("の".into()),
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    let mod0 = rels
        .iter()
        .find(|r| r.l7_ref_id == "mod:0")
        .expect("应产出 mod:0");
    // AdnominalClause：完整从句作 source，完整谓词作 representative
    assert_eq!(mod0.source_surface, "酸素を取り込んだ");
    assert_eq!(mod0.source_range, [0, 8]);
    assert_eq!(mod0.representative_surface, "取り込んだ");
    assert_eq!(mod0.representative_range, [3, 8]);
    assert_eq!(mod0.target_surface, "細胞");

    let mod1 = rels
        .iter()
        .find(|r| r.l7_ref_id == "mod:1")
        .expect("应产出 mod:1");
    // NoAttributive：source 剥离尾部「の」，避免 [わたしの] + [の] 重复
    assert_eq!(mod1.source_surface, "わたし");
    assert_eq!(mod1.source_range, [8, 11]);
    assert_eq!(mod1.representative_surface, "の");
    assert_eq!(mod1.representative_range, [11, 12]);
    assert_eq!(mod1.target_surface, "細胞");

    // 2. CopulaAttributive（静かな夜）：な 处于 auxiliary_morpheme_indices，marker 范围落于 [2, 3] 而非 [0, 2]
    let text2 = "静かな夜";
    let (pt2_0, mt2_0) = tok(0, "静か", 0, "形状詞", "一般", "静か");
    let (pt2_1, mt2_1) = tok(1, "な", 2, "助動詞", "*", "だ");
    let (pt2_2, mt2_2) = tok(2, "夜", 3, "名詞", "普通名詞", "夜");
    let phrase2 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 3],
                morpheme_indices: vec![0, 1],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Adj, None, vec![]),
                attachments: BunsetsuAttachments {
                    auxiliary_morpheme_indices: vec![1],
                    ..Default::default()
                },
                is_predicate: false,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("acl".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [3, 4],
                morpheme_indices: vec![2],
                ginza_token_ids: vec![],
                head_morpheme_range: [3, 4],
                head_morpheme_indices: vec![2],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
                attachments: BunsetsuAttachments::default(),
                is_predicate: false,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        modifications: vec![ModificationRelation {
            id: "mod:0".into(),
            modifier_id: "b0".into(),
            head_id: "b1".into(),
            modifier_range: [0, 3],
            modifier_constituent_ranges: vec![[0, 3]],
            head_range: [3, 4],
            method: ModificationMethod::CopulaAttributive,
            marker_surface: Some("な".into()),
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let rels2 = build_relation_explanations(
        text2,
        &[pt2_0, pt2_1, pt2_2],
        &[mt2_0, mt2_1, mt2_2],
        &morph,
        &phrase2,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels2.len(), 1);
    assert_eq!(rels2[0].source_surface, "静か");
    assert_eq!(rels2[0].source_range, [0, 2]);
    assert_eq!(rels2[0].representative_surface, "な");
    assert_eq!(rels2[0].representative_range, [2, 3]);
}

#[test]
fn does_not_classify_modal_auxiliary_or_quote_to_as_case_relation() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    // 1. 「……としか思わない」：QuoteComplement + としか 应归入引述限定，と 为 quotative（非格关系）
    let text1 = "ピカピカしているなあ……としか思わない";
    let specs1 = [
        ("ピカピカ", "副詞", "*", "ぴかぴか", UdPos::Adv),
        ("し", "動詞", "非自立可能", "為る", UdPos::Verb),
        ("て", "助詞", "接続助詞", "て", UdPos::Sconj),
        ("いる", "動詞", "非自立可能", "居る", UdPos::Verb),
        ("なあ", "助詞", "終助詞", "な", UdPos::Part),
        ("……", "補助記号", "一般", "…", UdPos::Punct),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("しか", "助詞", "副助詞", "しか", UdPos::Adp),
        ("思わ", "動詞", "一般", "思う", UdPos::Verb),
        ("ない", "助動詞", "*", "ない", UdPos::Aux),
    ];
    let mut pts1 = Vec::new();
    let mut mts1 = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, _)) in specs1.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        c = mt.char_range[1];
        pts1.push(pt);
        mts1.push(mt);
    }
    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 18],
        morpheme_indices: (0..8).collect(),
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 5],
        head_morpheme_indices: vec![0, 1],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![6, 7],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [18, 23],
        morpheme_indices: vec![8, 9],
        ginza_token_ids: vec![],
        head_morpheme_range: [18, 20],
        head_morpheme_indices: vec![8],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![9],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("ROOT".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let phrase1 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![b0, b1],
        case_relations: vec![BasicCaseRelation {
            id: "cr0".into(),
            argument_bunsetsu_id: "b0".into(),
            argument_phrase_id: None,
            argument_char_range: [0, 12],
            marker_kind: BasicCaseMarkerKind::TopicFocus,
            marker_surface: "としか".into(),
            marker_morpheme_indices: vec![6, 7],
            role: BasicArgumentRole::QuoteComplement,
            predicate_bunsetsu_id: Some("b1".into()),
            clause_id: None,
            entity_label: None,
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let rels1 = build_relation_explanations(
        text1,
        &pts1,
        &mts1,
        &morph,
        &phrase1,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels1.len(), 1);
    assert_eq!(rels1[0].entry_id, "relation.stack.quote_focus");
    assert_eq!(rels1[0].particle_stack[0].role, "quotative");
    assert_eq!(rels1[0].particle_stack[0].role_label, "引述标记");

    // 2. 「やってんだろ……」：助動詞「だろ」绝不归入「格关系」，且不误触发「连用中顿」
    let text2 = "やってんだろ……ドン引きしてる";
    let specs2 = [
        ("やっ", "動詞", "一般", "やる"),
        ("て", "助動詞", "*", "てる"),
        ("ん", "助詞", "準体助詞", "の"),
        ("だろ", "助動詞", "*", "だ"),
        ("……", "補助記号", "一般", "…"),
        ("ドン引き", "名詞", "普通名詞", "どん引き"),
        ("し", "動詞", "非自立可能", "為る"),
        ("てる", "助動詞", "*", "てる"),
    ];
    let mut pts2 = Vec::new();
    let mut mts2 = Vec::new();
    let mut c2 = 0usize;
    for (i, (surf, p0, p1, lem)) in specs2.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c2, p0, p1, lem);
        c2 = mt.char_range[1];
        pts2.push(pt);
        mts2.push(mt);
    }
    let phrase2 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 8],
                morpheme_indices: vec![0, 1, 2, 3, 4],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    connective_morpheme_indices: vec![2, 3],
                    auxiliary_morpheme_indices: vec![1, 3],
                    punctuation_indices: vec![4],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("advcl".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [8, 15],
                morpheme_indices: vec![5, 6, 7],
                ginza_token_ids: vec![],
                head_morpheme_range: [8, 13],
                head_morpheme_indices: vec![5, 6],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    auxiliary_morpheme_indices: vec![7],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("ROOT".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        modifications: vec![ModificationRelation {
            id: "mod:0".into(),
            modifier_id: "b0".into(),
            head_id: "b1".into(),
            modifier_range: [0, 8],
            modifier_constituent_ranges: vec![[0, 8]],
            head_range: [8, 15],
            method: ModificationMethod::ClausalAdverbial,
            marker_surface: Some("んだろ".into()),
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let rels2 = build_relation_explanations(
        text2,
        &pts2,
        &mts2,
        &morph,
        &phrase2,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert!(
        rels2.iter().all(|r| r.entry_id != "relation.mod.continuative_mod"
            && !r.particle_stack.iter().any(|l| l.surface == "だろ")),
        "不得把助动词「だろ」归为格关系或误判为连用中顿: {rels2:?}"
    );
}

#[test]
fn excludes_ambiguous_particle_stacks_and_refines_quote_focus_and_no_case() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    let rules = crate::construction::builtin_relation_rules();
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    // 1. 「本をさえ買えない」与「誰かとだけは話したい」：未建档的多层助词组合不得落入泛化兜底，保留 L7 边
    let text1 = "本をさえ買えない。";
    let specs1 = [
        ("本", "名詞", "普通名詞", "本", UdPos::Noun),
        ("を", "助詞", "格助詞", "を", UdPos::Adp),
        ("さえ", "助詞", "副助詞", "さえ", UdPos::Adp),
        ("買え", "動詞", "一般", "買う", UdPos::Verb),
        ("ない", "助動詞", "*", "ない", UdPos::Aux),
    ];
    let mut pts1 = Vec::new();
    let mut mts1 = Vec::new();
    let mut c1 = 0usize;
    for (i, (surf, p0, p1, lem, _)) in specs1.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c1, p0, p1, lem);
        c1 = mt.char_range[1];
        pts1.push(pt);
        mts1.push(mt);
    }
    let phrase1 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 4],
                morpheme_indices: vec![0, 1, 2],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 1],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
                attachments: BunsetsuAttachments {
                    case_morpheme_indices: vec![1, 2],
                    ..Default::default()
                },
                is_predicate: false,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("obj".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [4, 8],
                morpheme_indices: vec![3, 4],
                ginza_token_ids: vec![],
                head_morpheme_range: [4, 6],
                head_morpheme_indices: vec![3],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    auxiliary_morpheme_indices: vec![4],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        case_relations: vec![BasicCaseRelation {
            id: "cr0".into(),
            argument_bunsetsu_id: "b0".into(),
            argument_phrase_id: None,
            argument_char_range: [0, 1],
            marker_kind: BasicCaseMarkerKind::TopicFocus,
            marker_surface: "をさえ".into(),
            marker_morpheme_indices: vec![1, 2],
            role: BasicArgumentRole::Topic,
            predicate_bunsetsu_id: Some("b1".into()),
            clause_id: None,
            entity_label: None,
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let rels1 = build_relation_explanations(text1, &pts1, &mts1, &morph, &phrase1, &[], rules);
    assert!(
        rels1.is_empty(),
        "未建档多层助词组合「をさえ」应返回 None 保留 L7 原边：{rels1:?}"
    );

    // 2. 「そうとね言った」：外层为终助词「ね」，不应误触发 r1.stack.quote_focus
    let text2 = "そうとね言った";
    let specs2 = [
        ("そう", "副詞", "*", "そう", UdPos::Adv),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("ね", "助詞", "終助詞", "ね", UdPos::Part),
        ("言っ", "動詞", "一般", "言う", UdPos::Verb),
        ("た", "助動詞", "*", "た", UdPos::Aux),
    ];
    let mut pts2 = Vec::new();
    let mut mts2 = Vec::new();
    let mut c2 = 0usize;
    for (i, (surf, p0, p1, lem, _)) in specs2.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c2, p0, p1, lem);
        c2 = mt.char_range[1];
        pts2.push(pt);
        mts2.push(mt);
    }
    let phrase2 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 4],
                morpheme_indices: vec![0, 1, 2],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Adv, None, vec![]),
                attachments: BunsetsuAttachments {
                    case_morpheme_indices: vec![1, 2],
                    ..Default::default()
                },
                is_predicate: false,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("obl".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [4, 7],
                morpheme_indices: vec![3, 4],
                ginza_token_ids: vec![],
                head_morpheme_range: [4, 6],
                head_morpheme_indices: vec![3],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    auxiliary_morpheme_indices: vec![4],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        case_relations: vec![BasicCaseRelation {
            id: "cr0".into(),
            argument_bunsetsu_id: "b0".into(),
            argument_phrase_id: None,
            argument_char_range: [0, 2],
            marker_kind: BasicCaseMarkerKind::TopicFocus,
            marker_surface: "とね".into(),
            marker_morpheme_indices: vec![1, 2],
            role: BasicArgumentRole::QuoteComplement,
            predicate_bunsetsu_id: Some("b1".into()),
            clause_id: None,
            entity_label: None,
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let rels2 = build_relation_explanations(text2, &pts2, &mts2, &morph, &phrase2, &[], rules);
    assert!(
        rels2.is_empty(),
        "引述外层为终助词「ね」时不应命中 quote_focus：{rels2:?}"
    );

    // 3. 「描くのが好きだ」：「のが」命中 r1.stack.no_case 且准确分流到 nominalized_subject / 主语
    let text3 = "描くのが好きだ";
    let specs3 = [
        ("描く", "動詞", "一般", "描く", UdPos::Verb),
        ("の", "助詞", "準体助詞", "の", UdPos::Sconj),
        ("が", "助詞", "格助詞", "が", UdPos::Adp),
        ("好き", "形状詞", "一般", "好き", UdPos::Adj),
        ("だ", "助動詞", "*", "だ", UdPos::Aux),
    ];
    let mut pts3 = Vec::new();
    let mut mts3 = Vec::new();
    let mut c3 = 0usize;
    for (i, (surf, p0, p1, lem, _)) in specs3.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c3, p0, p1, lem);
        c3 = mt.char_range[1];
        pts3.push(pt);
        mts3.push(mt);
    }
    let phrase3 = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![
            NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 4],
                morpheme_indices: vec![0, 1, 2],
                ginza_token_ids: vec![],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                attachments: BunsetsuAttachments {
                    case_morpheme_indices: vec![1, 2],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: Some("b1".into()),
                dep_label: Some("csubj".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "b1".into(),
                char_range: [4, 7],
                morpheme_indices: vec![3, 4],
                ginza_token_ids: vec![],
                head_morpheme_range: [4, 6],
                head_morpheme_indices: vec![3],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Adj, None, vec![]),
                attachments: BunsetsuAttachments {
                    auxiliary_morpheme_indices: vec![4],
                    ..Default::default()
                },
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        case_relations: vec![BasicCaseRelation {
            id: "cr0".into(),
            argument_bunsetsu_id: "b0".into(),
            argument_phrase_id: None,
            argument_char_range: [0, 2],
            marker_kind: BasicCaseMarkerKind::SimpleCase,
            marker_surface: "のが".into(),
            marker_morpheme_indices: vec![1, 2],
            role: BasicArgumentRole::Subject,
            predicate_bunsetsu_id: Some("b1".into()),
            clause_id: None,
            entity_label: None,
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let rels3 = build_relation_explanations(text3, &pts3, &mts3, &morph, &phrase3, &[], rules);
    assert_eq!(rels3.len(), 1);
    assert_eq!(rels3[0].entry_id, "relation.stack.no_case");
    assert_eq!(rels3[0].short_label, "主语");
    assert_eq!(
        rels3[0].resolved_sense_id.as_deref(),
        Some("nominalized_subject")
    );
}

#[test]
fn quotative_tte_prevents_conditional_rule_override_on_negative_ba() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    // 即使 L7 修饰边携带「って」且前项谓语含有 L4 negative_ba（「なきゃ」），
    // L9 也必须命中 r2.mod.tte_quote（引用），不得被 r2.mod.conditional_clause 抢占。
    let text = "逃げなきゃって思った";
    let specs = [
        ("逃げ", "動詞", "一般", "逃げる"),
        ("なきゃ", "助動詞", "*", "ない"),
        ("って", "助詞", "副助詞", "って"),
        ("思っ", "動詞", "一般", "思う"),
        ("た", "助動詞", "*", "た"),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }
    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 7],
        morpheme_indices: vec![0, 1, 2],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 2],
        head_morpheme_indices: vec![0],
        head_chain_id: Some("c0".into()),
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![1],
            connective_morpheme_indices: vec![2],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("advcl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [7, 10],
        morpheme_indices: vec![3, 4],
        ginza_token_ids: vec![],
        head_morpheme_range: [7, 9],
        head_morpheme_indices: vec![3],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![4],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("ROOT".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![b0, b1],
        modifications: vec![ModificationRelation {
            id: "mod0".into(),
            modifier_id: "b0".into(),
            head_id: "b1".into(),
            modifier_range: [0, 7],
            modifier_constituent_ranges: vec![[0, 7]],
            head_range: [7, 9],
            method: ModificationMethod::ClausalAdverbial,
            marker_surface: Some("って".into()),
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![MorphologyChain {
            adverb_capabilities: None,
            chain_id: "c0".into(),
            anchor_morpheme: 0,
            anchor_range: [0, 2],
            morpheme_range: [0, 2],
            char_range: [0, 5],
            role: MorphologyRole::Lexical,
            base_lexeme: "逃げる".into(),
            surface_form: "逃げなきゃ".into(),
            dictionary_form: "逃げる".into(),
            lemma_form: "逃げる".into(),
            lookup_form: "逃げる".into(),
            display_form: "逃げる".into(),
            parent_chain_id: None,
            source_ranges: vec![[0, 5]],
            operators: vec![MorphologyOperator {
                operator_id: "op0".into(),
                kind: "negative_ba".into(),
                source_morpheme_range: [1, 2],
                char_range: [2, 5],
                output_state: String::new(),
                input_state: String::new(),
                concept_id: "grammar.conditional.negative_ba".into(),
                confidence: 1.0,
                evidence: vec![],
                candidates: vec![],
                label: "否定条件".into(),
                description: String::new(),
                state_before: MorphologyState::default(),
                state_after: MorphologyState::default(),
                normalized_form: Some("なければ".into()),
                stage: String::new(),
                executor: String::new(),
                rule_group: String::new(),
                input_category: String::new(),
                output_category: String::new(),
                terminal_mode: String::new(),
                order_rank: 0,
                connection: None,
                resolution_kind: None,
                resolved_sense_id: None,
                sense_scores: Vec::new(),
            }],
            connection_forms: vec![],
            evidence: vec![],
            morpheme_indices: vec![0, 1],
            final_state: MorphologyState::default(),
            core_morpheme_indices: vec![0],
            query_forms: vec![],
            source_evidence: vec![],
            status: "observed".into(),
            terminal: false,
        }],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0].entry_id, "relation.mod.tte_quote");
    assert_eq!(rels[0].short_label, "引用");
}

#[test]
fn l9_constructions_exclude_internal_and_correlative_advmod_and_govern_g2_compound_case() {
    use crate::construction::{
        BoundSlot, ConstructionCategory, ConstructionOccurrence, ExtractionPass,
    };

    // 1. 「きっと綺麗だろう」：G4 推量呼应接管「きっと → 綺麗」的 L7 副修边，排除 副修 RelationExplanation
    // 2. 「同性だというのに…やらしい」：G2 强烈逆接接管 compound_case 边，不得退回 格叠加
    // 3. 「わけには → いかない」：G3 骨架内部碎片 L7 边应予排除
    let text = "同性だというのにきっと綺麗だろうわけにはいかない";
    let specs = [
        ("同性", "名詞", "普通名詞", "同性", UdPos::Noun),
        ("だ", "助動詞", "*", "だ", UdPos::Aux),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("いう", "動詞", "一般", "言う", UdPos::Verb),
        ("のに", "助詞", "接続助詞", "のに", UdPos::Sconj),
        ("きっと", "副詞", "*", "急度", UdPos::Adv),
        ("綺麗", "形状詞", "一般", "綺麗", UdPos::Adj),
        ("だろう", "助動詞", "*", "だ", UdPos::Aux),
        ("わけ", "名詞", "普通名詞", "訳", UdPos::Noun),
        ("に", "助詞", "格助詞", "に", UdPos::Adp),
        ("は", "助詞", "係助詞", "は", UdPos::Adp),
        ("いか", "動詞", "非自立可能", "行く", UdPos::Verb),
        ("ない", "助動詞", "*", "ない", UdPos::Aux),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, _)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }

    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 8],
        morpheme_indices: vec![0, 1, 2, 3, 4],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 2],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![2, 3, 4],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b2".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [8, 11],
        morpheme_indices: vec![5],
        ginza_token_ids: vec![],
        head_morpheme_range: [8, 11],
        head_morpheme_indices: vec![5],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Adv, None, vec![]),
        attachments: BunsetsuAttachments::default(),
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b2".into()),
        dep_label: Some("advmod".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b2 = NormalizedBunsetsu {
        id: "b2".into(),
        char_range: [11, 16],
        morpheme_indices: vec![6, 7],
        ginza_token_ids: vec![],
        head_morpheme_range: [11, 13],
        head_morpheme_indices: vec![6],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Adj, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![7],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("ROOT".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b3 = NormalizedBunsetsu {
        id: "b3".into(),
        char_range: [16, 20],
        morpheme_indices: vec![8, 9, 10],
        ginza_token_ids: vec![],
        head_morpheme_range: [16, 18],
        head_morpheme_indices: vec![8],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![9, 10],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b4".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b4 = NormalizedBunsetsu {
        id: "b4".into(),
        char_range: [20, 25],
        morpheme_indices: vec![11, 12],
        ginza_token_ids: vec![],
        head_morpheme_range: [20, 23],
        head_morpheme_indices: vec![11],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![12],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };

    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        bunsetsu: vec![b0, b1, b2, b3, b4],
        case_relations: vec![
            BasicCaseRelation {
                id: "cr0".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 3],
                marker_kind: BasicCaseMarkerKind::CompoundCase,
                marker_surface: "というのに".into(),
                marker_morpheme_indices: vec![2, 3, 4],
                role: BasicArgumentRole::CompoundOblique,
                predicate_bunsetsu_id: Some("b2".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
            BasicCaseRelation {
                id: "cr1".into(),
                argument_bunsetsu_id: "b3".into(),
                argument_phrase_id: None,
                argument_char_range: [16, 18],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "には".into(),
                marker_morpheme_indices: vec![9, 10],
                role: BasicArgumentRole::Topic,
                predicate_bunsetsu_id: Some("b4".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            },
        ],
        modifications: vec![ModificationRelation {
            id: "mod0".into(),
            modifier_id: "b1".into(),
            head_id: "b2".into(),
            modifier_range: [8, 11],
            modifier_constituent_ranges: vec![[8, 11]],
            head_range: [11, 13],
            method: ModificationMethod::AdverbialDirect,
            marker_surface: None,
            evidence: vec![],
            status: AnalysisStatus::Observed,
        }],
        ..PhraseArtifact::default()
    };

    let occurrences = vec![
        ConstructionOccurrence {
            id: "const:g2.toiu_noni:3:8".into(),
            rule_id: "g2.toiu_noni".into(),
            entry_id: "construction.toiu_noni".into(),
            pass: ExtractionPass::Pass1LocalCore,
            category: ConstructionCategory::ClausalConnective,
            status: AnalysisStatus::Observed,
            actual_surface: "というのに".into(),
            skeleton_ranges: vec![[3, 8]],
            full_span_range: [0, 8],
            morpheme_indices: vec![2, 3, 4],
            constituents: vec![],
            slots: vec![BoundSlot {
                name: "antecedent".into(),
                role: "argument".into(),
                surface: "同性だ".into(),
                char_range: [0, 3],
                morpheme_indices: vec![0, 1],
                grammatical_form: None,
            }],
            variant_ids: vec![],
            tail_inflection: None,
            inflection: None,
            matched_connection_id: None,
            resolved_sense_id: None,
            candidate_sense_ids: vec![],
            resolution_kind: Default::default(),
            confidence: None,
            sense_scores: vec![],
            related_occurrence_ids: vec![],
            supersedes_occurrence_ids: vec![],
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: vec![],
            clause_folding_hint: None,
            refined_role: Some("强烈逆接".into()),
            clause_relation_kind: None,
            evidence: vec![],
        },
        ConstructionOccurrence {
            id: "const:g4.tabun_conjecture:8:16".into(),
            rule_id: "g4.tabun_conjecture".into(),
            entry_id: "construction.tabun_conjecture".into(),
            pass: ExtractionPass::Pass3CorrelativeFrame,
            category: ConstructionCategory::CorrelativeFrame,
            status: AnalysisStatus::Observed,
            actual_surface: "きっと … 綺麗だろう".into(),
            skeleton_ranges: vec![[8, 11], [11, 16]],
            full_span_range: [8, 16],
            morpheme_indices: vec![5, 6, 7],
            constituents: vec![],
            slots: vec![],
            variant_ids: vec![],
            tail_inflection: None,
            inflection: None,
            matched_connection_id: None,
            resolved_sense_id: None,
            candidate_sense_ids: vec![],
            resolution_kind: Default::default(),
            confidence: None,
            sense_scores: vec![],
            related_occurrence_ids: vec![],
            supersedes_occurrence_ids: vec![],
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: vec![],
            clause_folding_hint: None,
            refined_role: Some("推量呼应".into()),
            clause_relation_kind: None,
            evidence: vec![],
        },
        ConstructionOccurrence {
            id: "const:g3.wake_niwa_ikanai:16:25".into(),
            rule_id: "g3.wake_niwa_ikanai".into(),
            entry_id: "construction.wake_niwa_ikanai".into(),
            pass: ExtractionPass::Pass1LocalCore,
            category: ConstructionCategory::FunctionalPredicate,
            status: AnalysisStatus::Observed,
            actual_surface: "わけにはいかない".into(),
            skeleton_ranges: vec![[16, 25]],
            full_span_range: [16, 25],
            morpheme_indices: vec![8, 9, 10, 11, 12],
            constituents: vec![],
            slots: vec![],
            variant_ids: vec![],
            tail_inflection: None,
            inflection: None,
            matched_connection_id: None,
            resolved_sense_id: None,
            candidate_sense_ids: vec![],
            resolution_kind: Default::default(),
            confidence: None,
            sense_scores: vec![],
            related_occurrence_ids: vec![],
            supersedes_occurrence_ids: vec![],
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: vec![],
            clause_folding_hint: None,
            refined_role: Some("情理不可".into()),
            clause_relation_kind: None,
            evidence: vec![],
        },
    ];
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &occurrences,
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 1, "仅应保留由 G2 主导的 cr0：{rels:?}");
    assert_eq!(rels[0].l7_ref_id, "cr0");
    assert_eq!(rels[0].entry_id, "construction.toiu_noni");
    assert_eq!(rels[0].short_label, "强烈逆接");
    assert_eq!(
        rels[0].related_occurrence_id.as_deref(),
        Some("const:g2.toiu_noni:3:8")
    );
}

#[test]
fn classifies_to_five_senses_and_skips_adverbial_to_and_suru_intervening_wo() {
    let text = "友達と話す。去年と違う。高さとする。一月とたたない。鼻と喧嘩をした。";
    let specs = [
        ("友達", "名詞", "普通名詞", "友達", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("話す", "動詞", "一般", "話す", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("去年", "名詞", "普通名詞", "去年", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("違う", "動詞", "一般", "違う", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("高さ", "名詞", "普通名詞", "高さ", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("する", "動詞", "非自立可能", "する", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("一月", "名詞", "数詞", "一月", UdPos::Num),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("たた", "動詞", "一般", "経つ", UdPos::Verb),
        ("ない", "助動詞", "助動詞", "ない", UdPos::Aux),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("鼻", "名詞", "普通名詞", "鼻", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("喧嘩", "名詞", "普通名詞", "喧嘩", UdPos::Noun),
        ("を", "助詞", "格助詞", "を", UdPos::Adp),
        ("した", "動詞", "非自立可能", "する", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }

    let b = |id: &str, range: [usize; 2], ms: Vec<usize>, h_range: [usize; 2], h_ms: Vec<usize>, ud: UdPos, case_ms: Vec<usize>, is_pred: bool, target: Option<&str>, dep: &str| {
        NormalizedBunsetsu {
            id: id.into(),
            char_range: range,
            morpheme_indices: ms,
            ginza_token_ids: vec![],
            head_morpheme_range: h_range,
            head_morpheme_indices: h_ms,
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(ud, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: case_ms,
                ..Default::default()
            },
            is_predicate: is_pred,
            dep_target_bunsetsu_id: target.map(str::to_string),
            dep_label: Some(dep.into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        }
    };

    let bunsetsu = vec![
        b("b0", mts[0].char_range.map(|_| mts[0].char_range[0]).into(), vec![0, 1], mts[0].char_range, vec![0], UdPos::Noun, vec![1], false, Some("b1"), "obl"),
        b("b1", [mts[2].char_range[0], mts[3].char_range[1]], vec![2, 3], mts[2].char_range, vec![2], UdPos::Verb, vec![], true, None, "root"),
        b("b2", [mts[4].char_range[0], mts[5].char_range[1]], vec![4, 5], mts[4].char_range, vec![4], UdPos::Noun, vec![5], false, Some("b3"), "obl"),
        b("b3", [mts[6].char_range[0], mts[7].char_range[1]], vec![6, 7], mts[6].char_range, vec![6], UdPos::Verb, vec![], true, None, "root"),
        b("b4", [mts[8].char_range[0], mts[9].char_range[1]], vec![8, 9], mts[8].char_range, vec![8], UdPos::Noun, vec![9], false, Some("b5"), "obl"),
        b("b5", [mts[10].char_range[0], mts[11].char_range[1]], vec![10, 11], mts[10].char_range, vec![10], UdPos::Verb, vec![], true, None, "root"),
        b("b6", [mts[12].char_range[0], mts[13].char_range[1]], vec![12, 13], mts[12].char_range, vec![12], UdPos::Num, vec![13], false, Some("b7"), "obl"),
        b("b7", [mts[14].char_range[0], mts[16].char_range[1]], vec![14, 15, 16], mts[14].char_range, vec![14], UdPos::Verb, vec![], true, None, "root"),
        b("b8", [mts[17].char_range[0], mts[18].char_range[1]], vec![17, 18], mts[17].char_range, vec![17], UdPos::Noun, vec![18], false, Some("b10"), "obl"),
        b("b9", [mts[19].char_range[0], mts[20].char_range[1]], vec![19, 20], mts[19].char_range, vec![19], UdPos::Noun, vec![20], false, Some("b10"), "obj"),
        b("b10", [mts[21].char_range[0], mts[22].char_range[1]], vec![21, 22], mts[21].char_range, vec![21], UdPos::Verb, vec![], true, None, "root"),
    ];
    let mut bunsetsu = bunsetsu;
    bunsetsu[0].char_range = [mts[0].char_range[0], mts[1].char_range[1]];

    let cr = |id: &str, arg: &str, range: [usize; 2], m_idx: usize, pred: &str| BasicCaseRelation {
        id: id.into(),
        argument_bunsetsu_id: arg.into(),
        argument_phrase_id: None,
        argument_char_range: range,
        marker_kind: BasicCaseMarkerKind::SimpleCase,
        marker_surface: "と".into(),
        marker_morpheme_indices: vec![m_idx],
        role: BasicArgumentRole::Oblique,
        predicate_bunsetsu_id: Some(pred.into()),
        clause_id: None,
        entity_label: None,
        evidence: vec![],
        status: AnalysisStatus::Observed,
    };

    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu,
        case_relations: vec![
            cr("cr0", "b0", mts[0].char_range, 1, "b1"),
            cr("cr1", "b2", mts[4].char_range, 5, "b3"),
            cr("cr2", "b4", mts[8].char_range, 9, "b5"),
            cr("cr3", "b6", mts[12].char_range, 13, "b7"),
            cr("cr4", "b8", mts[17].char_range, 18, "b10"),
        ],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    let sense_of = |id: &str| {
        rels.iter()
            .find(|r| r.l7_ref_id == id)
            .and_then(|r| r.resolved_sense_id.as_deref())
    };
    assert_eq!(sense_of("cr0"), Some("comitative"));
    assert_eq!(sense_of("cr1"), Some("comparison_base"));
    assert_eq!(sense_of("cr2"), Some("result_change"));
    assert_eq!(sense_of("cr3"), Some("extent_limit"));
    assert_eq!(sense_of("cr4"), Some("comitative"));
}

#[test]
fn sentence_final_toiu_compound_case_resolves_to_quote_content_without_candidates() {
    let text = "彼は来ないという。夢と云う。";
    let specs = [
        ("来", "動詞", "非自立可能", "来る", UdPos::Verb),
        ("ない", "助動詞", "助動詞", "ない", UdPos::Aux),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("いう", "動詞", "一般", "言う", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
        ("夢", "名詞", "普通名詞", "夢", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("云う", "動詞", "一般", "言う", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }
    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [mts[0].char_range[0], mts[4].char_range[1]],
        morpheme_indices: vec![0, 1, 2, 3, 4],
        ginza_token_ids: vec![],
        head_morpheme_range: mts[0].char_range,
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![1],
            case_morpheme_indices: vec![2, 3],
            punctuation_indices: vec![4],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: None,
        dep_label: Some("ROOT".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [mts[5].char_range[0], mts[8].char_range[1]],
        morpheme_indices: vec![5, 6, 7, 8],
        ginza_token_ids: vec![],
        head_morpheme_range: mts[5].char_range,
        head_morpheme_indices: vec![5],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![6, 7],
            punctuation_indices: vec![8],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: None,
        dep_label: None,
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let cr0 = BasicCaseRelation {
        id: "cr0".into(),
        argument_bunsetsu_id: "b0".into(),
        argument_phrase_id: None,
        argument_char_range: mts[0].char_range,
        marker_kind: BasicCaseMarkerKind::CompoundCase,
        marker_surface: "という".into(),
        marker_morpheme_indices: vec![2, 3],
        role: BasicArgumentRole::CompoundOblique,
        predicate_bunsetsu_id: None,
        clause_id: None,
        entity_label: None,
        evidence: vec![],
        status: AnalysisStatus::Observed,
    };
    let cr1 = BasicCaseRelation {
        id: "cr1".into(),
        argument_bunsetsu_id: "b1".into(),
        argument_phrase_id: None,
        argument_char_range: mts[5].char_range,
        marker_kind: BasicCaseMarkerKind::CompoundCase,
        marker_surface: "と云う".into(),
        marker_morpheme_indices: vec![6, 7],
        role: BasicArgumentRole::CompoundOblique,
        predicate_bunsetsu_id: None,
        clause_id: None,
        entity_label: None,
        evidence: vec![],
        status: AnalysisStatus::Observed,
    };
    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu: vec![b0, b1],
        case_relations: vec![cr0, cr1],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };
    let rels = build_relation_explanations(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        crate::construction::builtin_relation_rules(),
    );
    assert_eq!(rels.len(), 2);
    for rel in &rels {
        assert_eq!(rel.entry_id, "relation.case.to");
        assert_eq!(rel.resolved_sense_id.as_deref(), Some("quote_content"));
        assert!(
            rel.evidence.iter().any(|e| e == "branch:quote_content"),
            "句末 CompoundCase 应命中 pred_quote_to 分支：{rel:?}"
        );
    }
}

#[test]
fn suppressions_and_compiled_expr_primitives_work_end_to_end() {
    let text = "猫と歩く。";
    let specs: &[(&str, &str, &str, &str, UdPos)] = &[
        ("猫", "名詞", "普通名詞", "猫", UdPos::Noun),
        ("と", "助詞", "格助詞", "と", UdPos::Adp),
        ("歩く", "動詞", "一般", "歩く", UdPos::Verb),
        ("。", "補助記号", "句点", "。", UdPos::Punct),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }
    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 2],
        morpheme_indices: vec![0, 1],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 1],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let b1 = NormalizedBunsetsu {
        id: "b1".into(),
        char_range: [2, 5],
        morpheme_indices: vec![2, 3],
        ginza_token_ids: vec![],
        head_morpheme_range: [2, 4],
        head_morpheme_indices: vec![2],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
        attachments: BunsetsuAttachments {
            punctuation_indices: vec![3],
            ..Default::default()
        },
        is_predicate: true,
        dep_target_bunsetsu_id: None,
        dep_label: Some("root".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let cr = BasicCaseRelation {
        id: "cr_test_sup".into(),
        argument_bunsetsu_id: "b0".into(),
        argument_phrase_id: None,
        argument_char_range: [0, 1],
        marker_surface: "と".into(),
        marker_morpheme_indices: vec![1],
        marker_kind: BasicCaseMarkerKind::SimpleCase,
        role: BasicArgumentRole::Oblique,
        predicate_bunsetsu_id: Some("b1".into()),
        clause_id: None,
        entity_label: None,
        evidence: vec![],
        status: AnalysisStatus::Observed,
    };
    let phrase = PhraseArtifact {
        schema: crate::phrase::SCHEMA.into(),
        token_identities: tis,
        bunsetsu: vec![b0, b1],
        case_relations: vec![cr],
        ..PhraseArtifact::default()
    };
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![],
        occurrences: vec![],
        diagnostics: vec![],
    };

    // 克隆 r1.case.to 并挂载基于 CompiledExpr 原语的 suppression 规则，验证拦截与诊断输出
    let mut custom_rule = crate::construction::builtin_relation_rules()
        .iter()
        .find(|r| r.id == "r1.case.to")
        .cloned()
        .unwrap();
    let sup_expr =
        "arg.pos in ['名詞'] & pred.lemma in @lexicon:wo_traversal & !(pred.lemma in @lexicon:quote_predicate_to)";
    custom_rule.suppressions.push(crate::construction::RelationSuppressionSpec {
        expose_internal: false,
        id: "suppress.test.walk_with_cat".into(),
        when: sup_expr.into(),
        divert_to: Some("modification.adverbial_direct".into()),
        compiled_when: Some(crate::construction::expr::compile_expr(sup_expr).unwrap()),
    });

    let (rels, _dormant, suppressed, _) = build_relation_explanations_with_dormant(
        text,
        &pts,
        &mts,
        &morph,
        &phrase,
        &[],
        &[custom_rule],
        &Default::default(),
    );
    assert!(
        rels.is_empty(),
        "命中 Stage 1 suppression 后不得输出格关系解释：{rels:?}"
    );
    assert_eq!(suppressed.len(), 1);
    assert_eq!(suppressed[0].suppressed_by, "suppress.test.walk_with_cat");
    assert_eq!(
        suppressed[0].divert_to.as_deref(),
        Some("modification.adverbial_direct")
    );
}

#[test]
fn collects_aux_and_connective_chain_l4_ops_for_pred_has_op() {
    let text = "君に守ってもらう";
    let specs: &[(&str, &str, &str, &str, UdPos)] = &[
        ("君", "代名詞", "一般", "君", UdPos::Pron),
        ("に", "助詞", "格助詞", "に", UdPos::Adp),
        ("守っ", "動詞", "一般", "守る", UdPos::Verb),
        ("て", "助詞", "接続助詞", "て", UdPos::Sconj),
        ("もらう", "動詞", "非自立可能", "貰う", UdPos::Verb),
    ];
    let mut pts = Vec::new();
    let mut mts = Vec::new();
    let mut tis = Vec::new();
    let mut c = 0usize;
    for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
        let (pt, mt) = tok(i, surf, c, p0, p1, lem);
        tis.push(TokenIdentity {
            morpheme_index: i,
            ginza_token_id: None,
            char_range: mt.char_range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(*ud, None, vec![]),
        });
        c = mt.char_range[1];
        pts.push(pt);
        mts.push(mt);
    }
    let morph = MorphologyArtifact {
        schema: crate::morphology::SCHEMA.into(),
        chains: vec![MorphologyChain {
            adverb_capabilities: None,
            chain_id: "c_aux".into(),
            anchor_morpheme: 4,
            anchor_range: [5, 8],
            morpheme_range: [4, 5],
            char_range: [5, 8],
            role: MorphologyRole::Lexical,
            base_lexeme: "もらう".into(),
            surface_form: "もらう".into(),
            dictionary_form: "もらう".into(),
            lemma_form: "貰う".into(),
            lookup_form: "もらう".into(),
            display_form: "もらう".into(),
            parent_chain_id: None,
            source_ranges: vec![[5, 8]],
            operators: vec![MorphologyOperator {
                operator_id: "c_aux:op1".into(),
                kind: "te_morau".into(),
                source_morpheme_range: [4, 5],
                char_range: [5, 8],
                output_state: String::new(),
                input_state: String::new(),
                concept_id: "te_morau".into(),
                confidence: 1.0,
                evidence: vec![],
                candidates: vec![],
                label: "てもらう".into(),
                description: String::new(),
                state_before: MorphologyState::default(),
                state_after: MorphologyState::default(),
                normalized_form: None,
                stage: String::new(),
                executor: String::new(),
                rule_group: String::new(),
                input_category: String::new(),
                output_category: String::new(),
                terminal_mode: String::new(),
                order_rank: 0,
                connection: None,
                resolution_kind: None,
                resolved_sense_id: None,
                sense_scores: Vec::new(),
            }],
            connection_forms: vec![],
            evidence: vec![],
            morpheme_indices: vec![4],
            final_state: MorphologyState::default(),
            core_morpheme_indices: vec![4],
            query_forms: vec![],
            source_evidence: vec![],
            status: "observed".into(),
            terminal: false,
        }],
        occurrences: vec![],
        diagnostics: vec![],
    };

    let b0 = NormalizedBunsetsu {
        id: "b0".into(),
        char_range: [0, 2],
        morpheme_indices: vec![0, 1],
        ginza_token_ids: vec![],
        head_morpheme_range: [0, 1],
        head_morpheme_indices: vec![0],
        head_chain_id: None,
        head_identity: GrammaticalIdentity::observed(UdPos::Pron, None, vec![]),
        attachments: BunsetsuAttachments {
            case_morpheme_indices: vec![1],
            ..Default::default()
        },
        is_predicate: false,
        dep_target_bunsetsu_id: Some("b1".into()),
        dep_label: Some("obl".into()),
        adjustments: vec![],
        status: AnalysisStatus::Observed,
    };
    let cr = BasicCaseRelation {
        id: "cr_te_morau".into(),
        argument_bunsetsu_id: "b0".into(),
        argument_phrase_id: None,
        argument_char_range: [0, 1],
        marker_surface: "に".into(),
        marker_morpheme_indices: vec![1],
        marker_kind: BasicCaseMarkerKind::SimpleCase,
        role: BasicArgumentRole::IndirectTarget,
        predicate_bunsetsu_id: Some("b1".into()),
        clause_id: None,
        entity_label: None,
        evidence: vec![],
        status: AnalysisStatus::Observed,
    };

    // 分别验证「てもらう」位于 auxiliary_morpheme_indices 与 connective_morpheme_indices 时均可命中 agent_passive
    for (aux_idx, conn_idx) in [(vec![4], vec![3]), (vec![], vec![3, 4])] {
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [2, 8],
            morpheme_indices: vec![2, 3, 4],
            ginza_token_ids: vec![],
            head_morpheme_range: [2, 4],
            head_morpheme_indices: vec![2],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments {
                auxiliary_morpheme_indices: aux_idx,
                connective_morpheme_indices: conn_idx,
                ..Default::default()
            },
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis.clone(),
            bunsetsu: vec![b0.clone(), b1],
            case_relations: vec![cr.clone()],
            ..PhraseArtifact::default()
        };
        let mut custom_ni = crate::construction::builtin_relation_rules()
            .iter()
            .find(|r| r.id == "r1.case.ni")
            .cloned()
            .unwrap();
        let expr = "pred.l4_has_op in ['te_morau', 'te_itadaku'] & arg.pos == 'PRON'";
        let mut branch = custom_ni.sense_branches[0].clone();
        branch.id = Some("b.ni.test_te_morau".into());
        branch.when = Some(expr.into());
        branch.compiled_when = Some(crate::construction::expr::compile_expr(expr).unwrap());
        branch.sense_id = Some("agent_passive".into());
        branch.short_label = Some("主体".into());
        custom_ni.sense_branches.insert(0, branch);
        let rels = build_relation_explanations(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            &[custom_ni],
        );
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].short_label, "主体");
        assert!(rels[0].evidence.iter().any(|e| e == "branch:agent_passive"));
    }
}
