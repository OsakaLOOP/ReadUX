use crate::common::*;
use readux_nlp::morphology::MorphologyRole;

#[test]
fn synthetic_reconstruction_covers_thirty_contract_cases() {
    let ordinary = [
        (
            "読んだ",
            vec![
                verb("読ん", "連用形-撥音便"),
                Part {
                    surface: "だ",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タ",
                    cform: "基本形",
                    lemma: "だ",
                    orth_base: "だ",
                },
            ],
            "past",
        ),
        (
            "読まない",
            vec![
                verb("読ま", "未然形-一般"),
                Part {
                    surface: "ない",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ナイ",
                    cform: "基本形",
                    lemma: "ない",
                    orth_base: "ない",
                },
            ],
            "negative",
        ),
        (
            "読ませる",
            vec![
                verb("読ま", "未然形-一般"),
                Part {
                    surface: "せる",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-セル",
                    cform: "基本形",
                    lemma: "せる",
                    orth_base: "せる",
                },
            ],
            "causative",
        ),
        (
            "読まれる",
            vec![
                verb("読ま", "未然形-一般"),
                Part {
                    surface: "れる",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-レル",
                    cform: "基本形",
                    lemma: "れる",
                    orth_base: "れる",
                },
            ],
            "passive_potential",
        ),
        (
            "読みます",
            vec![
                verb("読み", "連用形-一般"),
                Part {
                    surface: "ます",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-マス",
                    cform: "基本形",
                    lemma: "ます",
                    orth_base: "ます",
                },
            ],
            "politeness_masu",
        ),
        (
            "読みたい",
            vec![
                verb("読み", "連用形-一般"),
                Part {
                    surface: "たい",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タイ",
                    cform: "基本形",
                    lemma: "たい",
                    orth_base: "たい",
                },
            ],
            "desire",
        ),
        (
            "読めば",
            vec![
                verb("読め", "仮定形-一般"),
                Part {
                    surface: "ば",
                    pos: "助詞",
                    sub: "接続助詞",
                    ctype: "",
                    cform: "",
                    lemma: "ば",
                    orth_base: "ば",
                },
            ],
            "ba_connection",
        ),
        ("読もう", vec![verb("読もう", "意志推量形")], "volitional"),
        ("読め", vec![verb("読め", "命令形")], "imperative"),
        (
            "行くな",
            vec![
                Part {
                    surface: "行く",
                    pos: "動詞",
                    sub: "自立",
                    ctype: "五段-カ行促音便",
                    cform: "終止形-一般",
                    lemma: "行く",
                    orth_base: "行く",
                },
                Part {
                    surface: "な",
                    pos: "助詞",
                    sub: "終助詞",
                    ctype: "",
                    cform: "",
                    lemma: "な",
                    orth_base: "な",
                },
            ],
            "prohibitive",
        ),
    ];
    for (text, specs, kind) in ordinary {
        let artifact = run(text, &specs, &[]);
        assert!(
            artifact
                .chains
                .iter()
                .any(|chain| chain.operators.iter().any(|operator| operator.kind == kind)),
            "{text}: {kind}"
        );
    }

    let adjective_chains = [
        (
            "読みたくない",
            vec![
                verb("読み", "連用形-一般"),
                Part {
                    surface: "たく",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タイ",
                    cform: "連用形-一般",
                    lemma: "たい",
                    orth_base: "たい",
                },
                Part {
                    surface: "ない",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ナイ",
                    cform: "基本形",
                    lemma: "ない",
                    orth_base: "ない",
                },
            ],
        ),
        (
            "読みたかった",
            vec![
                verb("読み", "連用形-一般"),
                Part {
                    surface: "たかっ",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タイ",
                    cform: "連用形-促音便",
                    lemma: "たい",
                    orth_base: "たい",
                },
                Part {
                    surface: "た",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タ",
                    cform: "基本形",
                    lemma: "た",
                    orth_base: "た",
                },
            ],
        ),
        (
            "読まなかった",
            vec![
                verb("読ま", "未然形-一般"),
                Part {
                    surface: "なかっ",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ナイ",
                    cform: "連用形-促音便",
                    lemma: "ない",
                    orth_base: "ない",
                },
                Part {
                    surface: "た",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タ",
                    cform: "基本形",
                    lemma: "た",
                    orth_base: "た",
                },
            ],
        ),
    ];
    for (text, specs) in adjective_chains {
        let artifact = run(text, &specs, &[]);
        let chain = artifact
            .chains
            .iter()
            .find(|chain| chain.surface_form == text)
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
        assert!(
            chain
                .operators
                .iter()
                .any(|operator| operator.kind == "negative" || operator.kind == "desire"),
            "{text}"
        );
        assert_eq!(chain.final_state.category, "形容詞", "{text}");
        assert_eq!(chain.final_state.entity_class, "イ形容词转换类", "{text}");
        let conversion = chain
            .operators
            .iter()
            .find(|operator| operator.kind == "desire" || operator.kind == "negative")
            .unwrap();
        assert_eq!(conversion.state_after.category, "形容詞", "{text}");
        assert_eq!(
            conversion.state_after.entity_class, "イ形容词转换类",
            "{text}"
        );
        if text == "読みたくない" || text == "読まなかった" {
            assert!(chain
                .operators
                .iter()
                .any(|operator| operator.kind == "negative"));
        }
        if text == "読みたかった" || text == "読まなかった" {
            assert!(chain
                .operators
                .iter()
                .any(|operator| operator.kind == "past"));
        }
    }

    let compounds = [
        ("読みすぎる", "すぎる", "excessive"),
        ("読み始める", "始める", "inceptive"),
        ("読み続ける", "続ける", "continuative_aspect"),
        ("読み終わる", "終わる", "terminative"),
        ("読みまくる", "まくる", "iterative_aspect"),
        ("読み出す", "出す", "inchoative"),
        ("読み直す", "直す", "corrective"),
        ("読みかける", "かける", "incomplete"),
        ("読み切る", "切る", "completion"),
        ("読みかねる", "かねる", "reluctance"),
        ("読み損なう", "損なう", "failure"),
        ("読みそびれる", "そびれる", "missed_opportunity"),
    ];
    for (text, surface, kind) in compounds {
        let specs = [
            verb("読み", "連用形-一般"),
            Part {
                surface,
                pos: "助動詞",
                sub: "非自立可能",
                ctype: "",
                cform: "基本形",
                lemma: surface,
                orth_base: surface,
            },
        ];
        let artifact = run(text, &specs, &[]);
        assert!(
            artifact
                .chains
                .iter()
                .any(|chain| chain.role == MorphologyRole::Functional
                    && chain.operators.iter().any(|operator| operator.kind == kind)),
            "{text}: {kind}"
        );
    }

    let auxiliaries = [
        ("読んでおく", "おく", "置く", "te_oku"),
        ("読んでいる", "いる", "居る", "te_iru"),
        ("読んでしまう", "しまう", "仕舞う", "te_shimau"),
        ("読んでみる", "みる", "見る", "te_miru"),
        ("読んでくださる", "くださる", "下さる", "te_kudasaru"),
    ];
    for (text, surface, lemma, kind) in auxiliaries {
        let specs = [
            verb("読ん", "連用形-撥音便"),
            te(),
            aux(surface, lemma, lemma),
        ];
        let artifact = run(text, &specs, &[]);
        let chain = artifact
            .chains
            .iter()
            .find(|chain| chain.role == MorphologyRole::Functional)
            .unwrap();
        assert!(
            chain.operators.iter().any(|operator| operator.kind == kind),
            "{text}: {:?} {:?}",
            chain.surface_form,
            chain
                .operators
                .iter()
                .map(|operator| &operator.kind)
                .collect::<Vec<_>>()
        );
        let occurrence = artifact
            .occurrences
            .iter()
            .find(|occurrence| occurrence.kind == kind)
            .unwrap();
        assert_eq!(occurrence.hit_ranges.len(), 2);
        assert_eq!(occurrence.char_range[0], 2);
    }

    let inserted = [
        ("読んではおく", "は", 2usize, "おく", "置く", "te_oku"),
        ("読んでもおく", "も", 2, "おく", "置く", "te_oku"),
        ("読んでさえおく", "さえ", 2, "おく", "置く", "te_oku"),
        ("読んではいる", "は", 2, "いる", "居る", "te_iru"),
        ("読んでもみる", "も", 2, "みる", "見る", "te_miru"),
    ];
    for (text, particle, _, surface, lemma, kind) in inserted {
        let particle = Part {
            surface: particle,
            pos: "助詞",
            sub: if particle == "さえ" {
                "副助詞"
            } else {
                "係助詞"
            },
            ctype: "",
            cform: "",
            lemma: particle,
            orth_base: particle,
        };
        let specs = [
            verb("読ん", "連用形-撥音便"),
            te(),
            particle,
            aux(surface, lemma, lemma),
        ];
        let artifact = run(text, &specs, &[2]);
        let chain = artifact
            .chains
            .iter()
            .find(|chain| {
                chain.role == MorphologyRole::Functional && chain.parent_chain_id.is_some()
            })
            .unwrap();
        assert_eq!(
            chain.status, "resolved",
            "{text} should use the verified GiNZA bridge: {:?}",
            artifact.diagnostics
        );
        assert!(
            chain.operators.iter().any(|operator| operator.kind == kind),
            "{text}: {} {:?} {:?}",
            chain.status,
            chain.surface_form,
            chain
                .operators
                .iter()
                .map(|operator| &operator.kind)
                .collect::<Vec<_>>()
        );
        assert!(
            chain
                .evidence
                .iter()
                .any(|item| item == "connector_rule:te_connection"),
            "{text}: {:?}",
            chain.evidence
        );
    }

    let lemma_mappings = [
        ("読んで置く", "置く", "te_oku"),
        ("読んで居る", "居る", "te_iru"),
        ("読んで仕舞う", "仕舞う", "te_shimau"),
        ("読んで見る", "見る", "te_miru"),
        ("読んで下さる", "下さる", "te_kudasaru"),
    ];
    for (text, lemma, kind) in lemma_mappings {
        let specs = [
            verb("読ん", "連用形-撥音便"),
            te(),
            aux(lemma, lemma, lemma),
        ];
        let artifact = run(text, &specs, &[]);
        let chain = artifact
            .chains
            .iter()
            .find(|chain| {
                chain.role == MorphologyRole::Functional && chain.parent_chain_id.is_some()
            })
            .unwrap();
        assert_eq!(chain.lookup_form, lemma, "{text}");
        assert!(
            chain.operators.iter().any(|operator| operator.kind == kind),
            "{text}"
        );
    }
}

#[test]
fn auxiliary_support_owns_inflection_recursion_and_depth_diagnostics() {
    let cases = [
        (
            "読んでいない",
            vec![
                verb("読ん", "連用形-撥音便"),
                te(),
                aux_form("い", "居る", "居る", "未然形-一般"),
                Part {
                    surface: "ない",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ナイ",
                    cform: "基本形",
                    lemma: "ない",
                    orth_base: "ない",
                },
            ],
            &["te_iru", "negative"][..],
            false,
        ),
        (
            "読んでいなかった",
            vec![
                verb("読ん", "連用形-撥音便"),
                te(),
                aux_form("い", "居る", "居る", "未然形-一般"),
                Part {
                    surface: "なかっ",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-ナイ",
                    cform: "連用形-促音便",
                    lemma: "ない",
                    orth_base: "ない",
                },
                Part {
                    surface: "た",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タ",
                    cform: "基本形",
                    lemma: "た",
                    orth_base: "た",
                },
            ],
            &["te_iru", "negative", "past"][..],
            true,
        ),
        (
            "読んでいました",
            vec![
                verb("読ん", "連用形-撥音便"),
                te(),
                aux_form("い", "居る", "居る", "連用形-一般"),
                Part {
                    surface: "まし",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-マス",
                    cform: "連用形-一般",
                    lemma: "ます",
                    orth_base: "ます",
                },
                Part {
                    surface: "た",
                    pos: "助動詞",
                    sub: "",
                    ctype: "助動詞-タ",
                    cform: "基本形",
                    lemma: "た",
                    orth_base: "た",
                },
            ],
            &["te_iru", "politeness_masu", "past"][..],
            true,
        ),
    ];

    for (text, specs, expected_kinds, terminal) in cases {
        let artifact = run_with_support_edges(text, &specs, &[(2, 0)]);
        let child = artifact
            .chains
            .iter()
            .find(|chain| {
                chain
                    .operators
                    .iter()
                    .any(|operator| operator.kind == "te_iru")
            })
            .unwrap_or_else(|| panic!("{text}: {:?}", artifact.diagnostics));
        assert_eq!(
            child.parent_chain_id.as_deref(),
            Some("morphology:m0"),
            "{text}"
        );
        assert_eq!(child.lookup_form, "居る", "{text}");
        assert_eq!(
            child.status, "resolved",
            "{text}: {:?}",
            artifact.diagnostics
        );
        assert_eq!(child.terminal, terminal, "{text}");
        for kind in expected_kinds {
            assert!(
                child
                    .operators
                    .iter()
                    .any(|operator| operator.kind == *kind),
                "{text}: {kind} not in {:?}",
                child
                    .operators
                    .iter()
                    .map(|operator| &operator.kind)
                    .collect::<Vec<_>>()
            );
        }
        assert!(
            child
                .evidence
                .iter()
                .any(|item| item == "connector_rule:te_connection"),
            "{text}: {:?}",
            child.evidence
        );
        let occurrence = artifact
            .occurrences
            .iter()
            .find(|occurrence| occurrence.kind == "te_iru")
            .unwrap();
        assert_eq!(occurrence.hit_ranges, vec![[2, 3], [3, 4]], "{text}");
        assert_eq!(occurrence.char_range, [2, 4], "{text}");
    }

    let tari_specs = [
        verb("読ん", "連用形-撥音便"),
        Part {
            surface: "だり",
            pos: "助動詞",
            sub: "",
            ctype: "助動詞-タ",
            cform: "連用形-一般",
            lemma: "たり",
            orth_base: "たり",
        },
        Part {
            surface: "する",
            pos: "動詞",
            sub: "自立",
            ctype: "サ行変格",
            cform: "終止形-一般",
            lemma: "する",
            orth_base: "する",
        },
    ];
    let tari = run_with_support_edges("読んだりする", &tari_specs, &[(2, 0)]);
    let tari_child = tari
        .chains
        .iter()
        .find(|chain| {
            chain
                .operators
                .iter()
                .any(|operator| operator.kind == "tari_suru")
        })
        .unwrap_or_else(|| panic!("{:?}", tari.diagnostics));
    assert_eq!(tari_child.parent_chain_id.as_deref(), Some("morphology:m0"));
    assert_eq!(tari_child.lookup_form, "する");
    assert_eq!(tari_child.status, "resolved", "{:?}", tari.diagnostics);
    assert!(tari_child
        .evidence
        .iter()
        .any(|item| item == "connector_rule:enumerative"));

    let invalid_specs = [
        Part {
            surface: "高く",
            pos: "形容詞",
            sub: "一般",
            ctype: "形容詞",
            cform: "連用形-一般",
            lemma: "高い",
            orth_base: "高い",
        },
        te_token("て"),
        aux("いる", "居る", "居る"),
    ];
    let invalid = run_with_support_edges("高くている", &invalid_specs, &[(2, 0)]);
    let invalid_child = invalid
        .chains
        .iter()
        .find(|chain| {
            chain
                .operators
                .iter()
                .any(|operator| operator.kind == "te_iru")
        })
        .unwrap();
    assert_eq!(invalid_child.status, "candidate");
    assert!(invalid
        .diagnostics
        .iter()
        .any(|item| item.starts_with("auxiliary_input_category:")));

    let mut recursive_specs = vec![verb("読ん", "連用形-撥音便"), te()];
    let mut recursive_text = String::from("読んで");
    let mut support_edges = Vec::new();
    let mut parent_index = 0;
    for layer in 0..9 {
        let support_index = recursive_specs.len();
        recursive_specs.push(aux_form("い", "居る", "居る", "連用形-一般"));
        recursive_text.push('い');
        support_edges.push((support_index, parent_index));
        parent_index = support_index;
        if layer < 8 {
            recursive_specs.push(te_token("て"));
            recursive_text.push('て');
        }
    }
    let recursive = run_with_support_edges(&recursive_text, &recursive_specs, &support_edges);
    let support_chains = recursive
        .chains
        .iter()
        .filter(|chain| {
            chain
                .operators
                .iter()
                .any(|operator| operator.kind == "te_iru")
        })
        .collect::<Vec<_>>();
    assert_eq!(support_chains.len(), 9);
    for (index, chain) in support_chains.iter().enumerate() {
        let expected = if index < 8 { "resolved" } else { "candidate" };
        assert_eq!(chain.status, expected, "depth {}", index + 1);
    }
    assert!(recursive
        .diagnostics
        .iter()
        .any(|item| item.starts_with("auxiliary_depth_limit:")));
}
