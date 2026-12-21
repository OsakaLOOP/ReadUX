use super::*;
use crate::{
    model::Register,
    sources::{resolve_dev_resource, UniDicProvider},
};
use std::path::PathBuf;

#[test]
fn real_unidic_adverb_connections_and_boundaries() {
    if !readux_pack::is_full_tier_active() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cwj_path = resolve_dev_resource(
        &root,
        Some("READUX_UNIDIC_CWJ"),
        &[
            "experiments/unidic-source/unidic-cwj-202512.vibrato.dic",
            "release-resources/nlp/cwj.dic",
        ],
    );
    let provider = UniDicProvider::open(Register::Cwj, &cwj_path).unwrap();
    let cases: &[(&str, Option<u8>, &[&str])] = &[
        ("ふわふわしていて。", Some(Capabilities::SURU | Capabilities::NA_DA), &["adverb_suru", "te_connection", "te_iru"]),
        ("はっきりしなかった。", Some(Capabilities::SURU | Capabilities::TO_SURU), &["adverb_suru", "negative", "past"]),
        ("堂々としている。", Some(Capabilities::TARI | Capabilities::TO_SURU), &["adverb_to", "adverb_to_suru", "te_iru"]),
        ("堂々と歩く。", Some(Capabilities::TARI | Capabilities::TO_SURU), &["adverb_to"]),
        ("堂々たる態度。", None, &["classical_tari_copula"]),
        ("そうでないと困る。", None, &["copula_de", "negative"]),
        ("そうなんだから。", None, &["attributive_na", "nominalization", "copula", "kara_connection"]),
        ("そうなのだ。", None, &["attributive_na", "nominalization", "copula"]),
        ("そうだった。", None, &["copula_past"]),
        ("そうです。", None, &["politeness_desu"]),
        ("そうだ。", None, &["copula"]),
        ("そうだから。", None, &["copula", "kara_connection"]),
        ("そうでしたから。", None, &["copula_past", "kara_connection"]),
        ("そうな人。", None, &["attributive_na"]),
        ("そうでなかったのだ。", None, &["copula_de", "negative", "past", "nominalization", "copula"]),
        ("静かでもない。", None, &["copula_de", "insertion", "negative"]),
        ("そうでなくていいのだ。", None, &["copula_de", "negative", "te_ii", "nominalization", "copula"]),
        ("そうである。", None, &["copula_de", "copula_aru"]),
        ("そうであったのだ。", None, &["copula_de", "copula_aru", "past", "nominalization", "copula"]),
        ("そうだろう。", None, &["darou_modality"]),
        ("そうでしょう。", None, &["deshou_modality"]),
        ("そうなら困る。", None, &["nara_condition"]),
        ("いろいろになる。", Some(Capabilities::NA_DA), &["adverbial_ni", "ni_naru"]),
        ("いろいろになっている。", Some(Capabilities::NA_DA), &["adverbial_ni", "ni_naru", "te_iru"]),
        ("ふわふわ浮かぶ。", Some(Capabilities::SURU | Capabilities::NA_DA), &[]),
        ("まだしていない。", Some(Capabilities::NONE), &[]),
        ("すぐする。", Some(Capabilities::NONE), &[]),
        ("もっとする。", Some(Capabilities::NONE), &[]),
        ("必ずする。", Some(Capabilities::NONE), &[]),
        ("とてもしない。", Some(Capabilities::NONE), &[]),
        ("とてもではない。", Some(Capabilities::NONE), &[]),
        ("とてもだ。", Some(Capabilities::NONE), &["copula"]),
        ("はっきりしている。", None, &["adverb_suru", "te_iru"]),
        ("はっきりしている。", Some(Capabilities::NONE), &[]),
    ];
    let mut reports = Vec::new();
    for &(text, flags, required) in cases {
        let source = provider.analyze(text).unwrap();
        let morphemes: Vec<_> = source.tokens.iter().map(|token| MorphemeToken {
            id: format!("m{}", token.index), source_index: token.index, surface: token.surface.clone(),
            char_range: token.char_range,
            pos: std::array::from_fn(|i| token.fields[i].value.clone()),
            lemma: token.fields[7].value.clone(), reading: token.fields[20].value.clone(),
            query_forms: vec![QueryForm { kind: "base".into(), form: field(token, 10).into(),
                reading: token.fields[21].value.clone(), reading_field: Some("kanaBase".into()) }],
        }).collect();
        let mut atoms = crate::morphology::collect_atoms(&source.tokens, &morphemes).unwrap();
        if let Some(flags) = flags {
            atoms[0].adverb_capabilities = Some(Capabilities(flags));
        }
        let artifact = compose(atoms, &source.tokens, &morphemes, &[]);
        assert!(artifact.diagnostics.is_empty(), "{text}: {:?}", artifact.diagnostics);
        for &kind in required {
            let op = artifact.chains.iter().flat_map(|c| &c.operators).find(|op| op.kind == kind)
                .unwrap_or_else(|| panic!("{text}: 缺少 {kind}"));
            let connection = op.connection.as_ref().unwrap();
            assert_eq!(connection.matched_paths.len(), 1, "{text}: {kind}");
            assert!(connection.diagnostics.is_empty());
            if op.state_before.category == "副詞" && op.executor == "na_adjective_judgement" {
                assert_eq!(connection.path.as_deref(), Some(if flags == Some(Capabilities::NONE) {
                    "adverb_context"
                } else { "adverb" }), "{text}: {kind} 的副词前接分支");
                assert_ne!(op.state_after.category, "副詞", "{text}: {kind} 的整体状态");
            }
        }
        if required.is_empty() {
            assert_eq!(artifact.chains[0].morpheme_indices, vec![0], "{text}: 前链范围");
            assert!(artifact.chains.get(1).is_some_and(|c| c.parent_chain_id.is_none()), "{text}");
        }
        if text == "堂々と歩く。" {
            assert!(artifact.chains.iter().any(|c| c.surface_form == "歩く" && c.parent_chain_id.is_none()));
        }
        if text == "とてもではない。" {
            assert_eq!(artifact.chains[0].adverb_capabilities, Some(Capabilities(Capabilities::NONE)));
        }
        reports.push(serde_json::json!({"text": text, "source": source, "morphemes": morphemes,
            "morphology": artifact}));
    }
    // 同一词元的副词分支采用受控标注，检查に与タリ的词性入口。
    for (text, flag, kind) in [
        ("いろいろになっている。", Capabilities::NA_DA, "adverbial_ni"),
        ("堂々たる態度。", Capabilities::TARI | Capabilities::TO_SURU, "classical_tari_copula"),
    ] {
        let observed = reports.iter().find(|report| report["text"] == text).unwrap();
        let mut source: crate::model::SourceAnalysis = serde_json::from_value(observed["source"].clone()).unwrap();
        let mut morphemes: Vec<MorphemeToken> = serde_json::from_value(observed["morphemes"].clone()).unwrap();
        source.tokens[0].fields[0].value = Some("副詞".into());
        morphemes[0].pos[0] = Some("副詞".into());
        let mut atoms = crate::morphology::collect_atoms(&source.tokens, &morphemes).unwrap();
        atoms[0].adverb_capabilities = Some(Capabilities(flag));
        atoms[0].final_state.entity_class = "ナ形容词判断类".into();
        let artifact = compose(atoms, &source.tokens, &morphemes, &[]);
        assert!(artifact.diagnostics.is_empty(), "{text}: {:?}", artifact.diagnostics);
        let op = artifact.chains.iter().flat_map(|chain| &chain.operators).find(|op| op.kind == kind).unwrap();
        assert_eq!(op.state_before.category, "副詞");
        assert_eq!(op.connection.as_ref().unwrap().path.as_deref(), Some(
            if kind == "adverbial_ni" { "adverb" } else { "input0_adverb" }));
        reports.push(serde_json::json!({"text": text, "source": source, "morphemes": morphemes,
            "morphology": artifact, "controlled_pos": true}));
    }
    // 「脈はなさそうでもない。」应合并为单链「なさそうでもない」；「静かでも構わない。」不得吞入让步「も」
    for (text, expect_insertion) in [("脈はなさそうでもない。", true), ("静かでも構わない。", false)] {
        let source = provider.analyze(text).unwrap();
        let morphemes: Vec<_> = source.tokens.iter().map(|token| MorphemeToken {
            id: format!("m{}", token.index), source_index: token.index, surface: token.surface.clone(),
            char_range: token.char_range,
            pos: std::array::from_fn(|i| token.fields[i].value.clone()),
            lemma: token.fields[7].value.clone(), reading: token.fields[20].value.clone(),
            query_forms: vec![QueryForm { kind: "base".into(), form: field(token, 10).into(),
                reading: token.fields[21].value.clone(), reading_field: Some("kanaBase".into()) }],
        }).collect();
        let atoms = crate::morphology::collect_atoms(&source.tokens, &morphemes).unwrap();
        let artifact = compose(atoms, &source.tokens, &morphemes, &[]);
        assert!(artifact.diagnostics.is_empty(), "{text}: {:?}", artifact.diagnostics);
        if expect_insertion {
            let chain = artifact.chains.iter().find(|c| c.surface_form == "なさそうでもない")
                .unwrap_or_else(|| panic!("{text}: 缺少単链 なさそうでもない"));
            let kinds: Vec<&str> = chain.operators.iter().map(|op| op.kind.as_str()).collect();
            assert!(kinds.contains(&"copula_de") && kinds.contains(&"insertion") && kinds.contains(&"negative"),
                "{text}: {kinds:?}");
        } else {
            assert!(!artifact.chains[0].operators.iter().any(|op| op.kind == "insertion"),
                "{text} 不得将让步「も」吞入 L4 插入：{:?}", artifact.chains[0].operators);
        }
    }
    if let Some(path) = std::env::var_os("READUX_ADVERB_ACCEPTANCE_REPORT") {
        std::fs::write(path, serde_json::to_vec(&reports).unwrap()).unwrap();
    }
}
