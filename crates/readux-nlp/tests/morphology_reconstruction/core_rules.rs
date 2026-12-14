use crate::common::*;

#[test]
fn enumerative_toka_accepts_single_and_split_tokens_without_changing_state() {
    for inserted in [
        vec![focus_particle("とか", "副助詞")],
        vec![
            focus_particle("と", "格助詞"),
            focus_particle("か", "副助詞"),
        ],
    ] {
        let mut specs = vec![
            verb("読ん", "連用形-撥音便"),
            focus_particle("だり", "副助詞"),
        ];
        specs.extend(inserted);
        specs.push(Part {
            surface: "し",
            pos: "動詞",
            sub: "非自立可能",
            ctype: "サ行変格",
            cform: "未然形-一般",
            lemma: "為る",
            orth_base: "する",
        });
        specs.push(Part {
            surface: "ない",
            pos: "助動詞",
            sub: "",
            ctype: "助動詞-ナイ",
            cform: "終止形-一般",
            lemma: "ない",
            orth_base: "ない",
        });
        let text: String = specs.iter().map(|part| part.surface).collect();
        let artifact = run(&text, &specs, &[]);
        assert!(
            artifact.diagnostics.is_empty(),
            "{:?}",
            artifact.diagnostics
        );
        assert_eq!(artifact.chains.len(), 2);
        assert!(artifact
            .chains
            .iter()
            .all(|chain| chain.status == "resolved"));
        let insertion = artifact.chains[0]
            .operators
            .iter()
            .find(|op| op.kind == "exemplification")
            .unwrap();
        assert_eq!(insertion.state_before, insertion.state_after);
        assert_eq!(artifact.chains[0].surface_form, "読んだりとか");
        assert_eq!(
            artifact.chains[1].parent_chain_id.as_deref(),
            Some("morphology:m0")
        );
        let occurrence = artifact
            .occurrences
            .iter()
            .find(|op| op.kind == "tari_suru")
            .unwrap();
        assert_eq!(occurrence.hit_ranges, vec![[2, 4], [4, 6], [6, 7]]);
        assert_eq!(occurrence.context_range, [0, 9]);
    }
}

#[test]
fn local_input_constraints_reject_invalid_reinflection_with_source_edges() {
    for (tail, lemma, ctype, kind) in [
        ("たい", "たい", "助動詞-タイ", "desire"),
        ("ます", "ます", "助動詞-マス", "politeness_masu"),
        ("せる", "せる", "助動詞-セル", "causative"),
    ] {
        let polite = Part {
            surface: if kind == "causative" {
                "ませ"
            } else {
                "まし"
            },
            pos: "助動詞",
            sub: "",
            ctype: "助動詞-マス",
            cform: if kind == "causative" {
                "未然形-一般"
            } else {
                "連用形-一般"
            },
            lemma: "ます",
            orth_base: "ます",
        };
        let specs = [
            verb("読み", "連用形-一般"),
            polite,
            Part {
                surface: tail,
                pos: "助動詞",
                sub: "",
                ctype,
                cform: "終止形-一般",
                lemma,
                orth_base: lemma,
            },
        ];
        let text: String = specs.iter().map(|part| part.surface).collect();
        let artifact = run_with_support_edges(&text, &specs, &[(2, 0)]);
        let owner = artifact
            .chains
            .iter()
            .find(|chain| chain.operators.iter().any(|op| op.kind == kind))
            .unwrap();
        assert_eq!(
            owner.status, "candidate",
            "{text}: {:?}",
            artifact.diagnostics
        );
        assert!(
            artifact
                .diagnostics
                .iter()
                .any(|item| item.contains("input_category")),
            "{text}: {:?}",
            artifact.diagnostics
        );
    }
}


#[test]
fn explanatory_no_joins_the_predicate_chain() {
    for (surface, sub) in [("ん", "準体助詞"), ("の", "準体助詞"), ("ん", "終助詞")] {
        let specs = [
            Part {
                surface: "し",
                pos: "動詞",
                sub: "非自立可能",
                ctype: "サ行変格",
                cform: "連用形-一般",
                lemma: "為る",
                orth_base: "する",
            },
            Part {
                surface: "た",
                pos: "助動詞",
                sub: "",
                ctype: "助動詞-タ",
                cform: "連体形-一般",
                lemma: "た",
                orth_base: "た",
            },
            Part {
                surface,
                pos: "助詞",
                sub,
                ctype: "",
                cform: "",
                lemma: "の",
                orth_base: surface,
            },
            Part {
                surface: "だ",
                pos: "助動詞",
                sub: "",
                ctype: "助動詞-ダ",
                cform: "終止形-一般",
                lemma: "だ",
                orth_base: "だ",
            },
        ];
        let text = format!("した{surface}だ");
        let artifact = run(&text, &specs, &[]);
        assert_eq!(artifact.chains.len(), 1, "{text}");
        let chain = &artifact.chains[0];
        assert_eq!(chain.surface_form, text);
        assert_eq!(chain.lookup_form, "する");
        assert_eq!(chain.core_morpheme_indices, vec![0]);
        assert!(chain
            .operators
            .iter()
            .any(|operator| operator.kind == "nominalization"));
    }
    let specs = [
        verb("読む", "連体形-一般"),
        Part {
            surface: "の",
            pos: "助詞",
            sub: "格助詞",
            ctype: "",
            cform: "",
            lemma: "の",
            orth_base: "の",
        },
    ];
    assert_eq!(run("読むの", &specs, &[]).chains.len(), 2);
}

#[test]
fn final_no_stays_separate_even_when_tagged_as_a_nominalizer() {
    for sub in ["準体助詞", "終助詞"] {
        let specs = [
            verb("読む", "連体形-一般"),
            Part {
                surface: "の",
                pos: "助詞",
                sub,
                ctype: "",
                cform: "",
                lemma: "の",
                orth_base: "の",
            },
        ];
        let artifact = run("読むの", &specs, &[]);
        assert_eq!(artifact.chains.len(), 2);
        assert_eq!(artifact.chains[0].surface_form, "読む");
        assert!(artifact.chains[1].operators.is_empty());
    }
}

#[test]
fn nominalizing_sa_joins_the_negative_auxiliary_stem() {
    let specs = [
        Part {
            surface: "底",
            pos: "名詞",
            sub: "普通名詞",
            ctype: "",
            cform: "",
            lemma: "底",
            orth_base: "底",
        },
        Part {
            surface: "知れ",
            pos: "動詞",
            sub: "一般",
            ctype: "下一段-ラ行",
            cform: "未然形-一般",
            lemma: "知れる",
            orth_base: "知れる",
        },
        Part {
            surface: "な",
            pos: "助動詞",
            sub: "",
            ctype: "助動詞-ナイ",
            cform: "語幹-一般",
            lemma: "ない",
            orth_base: "ない",
        },
        Part {
            surface: "さ",
            pos: "接尾辞",
            sub: "名詞的",
            ctype: "",
            cform: "",
            lemma: "さ",
            orth_base: "さ",
        },
    ];
    let artifact = run("底知れなさ", &specs, &[]);
    let chain = artifact
        .chains
        .iter()
        .find(|chain| chain.core_morpheme_indices.contains(&1))
        .unwrap();
    assert_eq!(chain.surface_form, "知れなさ");
    assert_eq!(chain.morpheme_indices, vec![1, 2, 3]);
    assert_eq!(chain.core_morpheme_indices, vec![1]);
    assert_eq!(chain.lookup_form, "知れる");
    assert_eq!(chain.final_state.category, "名詞");
    assert!(chain.operators.iter().any(|op| op.kind == "negative"));
    let occurrence = artifact
        .occurrences
        .iter()
        .find(|occurrence| occurrence.kind == "nominalization")
        .unwrap();
    assert_eq!(occurrence.chain_id, chain.chain_id);
    assert_eq!(occurrence.hit_ranges, vec![[4, 5]]);
    assert_eq!(occurrence.context_range, [1, 5]);
}

#[test]
fn deshou_is_conjectural_after_predicates_and_nominals() {
    for prefix in [
        verb("読む", "終止形-一般"),
        Part {
            surface: "明日",
            pos: "名詞",
            sub: "普通名詞",
            ctype: "",
            cform: "",
            lemma: "明日",
            orth_base: "明日",
        },
        Part {
            surface: "高い",
            pos: "形容詞",
            sub: "一般",
            ctype: "形容詞",
            cform: "終止形-一般",
            lemma: "高い",
            orth_base: "高い",
        },
    ] {
        for surface in ["でしょう", "でしょ"] {
            let text = format!("{}{surface}", prefix.surface);
            let specs = [
                prefix.clone(),
                Part {
                    surface,
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-デス",
                    cform: "意志推量形",
                    lemma: "です",
                    orth_base: "です",
                },
            ];
            let artifact = run(&text, &specs, &[]);
            assert_eq!(artifact.chains.len(), 1, "{text}");
            let operators = artifact.chains[0]
                .operators
                .iter()
                .filter(|op| op.source_morpheme_range == [1, 2])
                .collect::<Vec<_>>();
            assert_eq!(operators.len(), 1, "{text}");
            assert_eq!(operators[0].kind, "deshou_modality");
            assert_eq!(operators[0].normalized_form.as_deref(), Some("でしょう"));
            assert_eq!(operators[0].concept_id, "grammar.modality.deshou");
        }
    }
}

#[test]
fn classical_rules_keep_their_own_entities_and_concepts() {
    let cases = [
        (
            "行かずに",
            vec![
                Part {
                    surface: "行か",
                    pos: "動詞",
                    sub: "自立",
                    ctype: "五段-カ行",
                    cform: "未然形-一般",
                    lemma: "行く",
                    orth_base: "行く",
                },
                Part {
                    surface: "ず",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ヌ",
                    cform: "連用形-一般",
                    lemma: "ず",
                    orth_base: "ず",
                },
                Part {
                    surface: "に",
                    pos: "助詞",
                    sub: "格助詞",
                    ctype: "",
                    cform: "",
                    lemma: "に",
                    orth_base: "に",
                },
            ],
            "negative_zuni",
            "grammar.classical.zu",
        ),
        (
            "夢のごとし",
            vec![
                Part {
                    surface: "夢",
                    pos: "名詞",
                    sub: "普通名詞",
                    ctype: "",
                    cform: "",
                    lemma: "夢",
                    orth_base: "夢",
                },
                Part {
                    surface: "の",
                    pos: "助詞",
                    sub: "格助詞",
                    ctype: "",
                    cform: "",
                    lemma: "の",
                    orth_base: "の",
                },
                Part {
                    surface: "ごとし",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ゴトシ",
                    cform: "終止形-一般",
                    lemma: "ごとし",
                    orth_base: "ごとし",
                },
            ],
            "classical_gotoshi",
            "grammar.classical.gotoshi",
        ),
        (
            "行くべし",
            vec![
                Part {
                    surface: "行く",
                    pos: "動詞",
                    sub: "自立",
                    ctype: "五段-カ行",
                    cform: "終止形-一般",
                    lemma: "行く",
                    orth_base: "行く",
                },
                Part {
                    surface: "べし",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ベシ",
                    cform: "終止形-一般",
                    lemma: "べし",
                    orth_base: "べし",
                },
            ],
            "classical_beshi",
            "grammar.classical.beshi",
        ),
    ];
    for (text, specs, kind, concept) in cases {
        let artifact = run(text, &specs, &[]);
        let chain = artifact
            .chains
            .iter()
            .find(|chain| chain.operators.iter().any(|operator| operator.kind == kind))
            .unwrap_or_else(|| {
                panic!(
                    "{text}: {:?}",
                    artifact
                        .chains
                        .iter()
                        .map(|chain| (&chain.surface_form, &chain.final_state, &chain.operators))
                        .collect::<Vec<_>>()
                )
            });
        let operator = chain
            .operators
            .iter()
            .find(|operator| operator.kind == kind)
            .unwrap();
        assert_eq!(operator.concept_id, concept, "{text}");
        assert_eq!(operator.executor, "classical_conjugation", "{text}");
        assert_eq!(chain.final_state.entity_class, "文言活用类", "{text}");
        if kind == "negative_zuni" {
            assert_eq!(operator.normalized_form.as_deref(), Some("ず"), "{text}");
            assert_eq!(operator.char_range[1] - operator.char_range[0], 1, "{text}");
            assert!(chain.surface_form.ends_with("ず"), "{}", chain.surface_form);
        }
    }

    let modern = run(
        "夢のようだ",
        &[
            Part {
                surface: "夢",
                pos: "名詞",
                sub: "普通名詞",
                ctype: "",
                cform: "",
                lemma: "夢",
                orth_base: "夢",
            },
            Part {
                surface: "の",
                pos: "助詞",
                sub: "格助詞",
                ctype: "",
                cform: "",
                lemma: "の",
                orth_base: "の",
            },
            Part {
                surface: "よう",
                pos: "名詞",
                sub: "非自立",
                ctype: "",
                cform: "",
                lemma: "よう",
                orth_base: "よう",
            },
            Part {
                surface: "だ",
                pos: "助動詞",
                sub: "",
                ctype: "助動詞-ダ",
                cform: "終止形-一般",
                lemma: "だ",
                orth_base: "だ",
            },
        ],
        &[],
    );
    assert!(modern
        .chains
        .iter()
        .flat_map(|chain| &chain.operators)
        .any(|operator| operator.kind == "copula"));
    assert!(!modern
        .chains
        .iter()
        .flat_map(|chain| &chain.operators)
        .any(|operator| operator.executor == "classical_conjugation"));
}

