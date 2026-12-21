//! 桌面端（SQLite DictionaryEngine + 文件系统）与 WASM 核心（KdictEngine + 内存流）一致性测试。

use readux_construction::unify;
use readux_core::{
    dictionary::{
        bundle, kdict::KdictEngine, lookup::DictionaryEngine,
        target_source::DictionaryTargetSource, targets,
    },
    document_plan::DocumentPlan,
    fingerprint::{
        compute_paragraph_fingerprints, hamming_distance, normalize_paragraph_for_fingerprint,
        para_sha256, para_simhash,
    },
    output,
    reader_markdown::compile_analysis_text,
};
use readux_nlp::{
    model::{ProviderMetadata, ProviderToken, QueryForm, SourceAnalysis, SourceRun},
    prepare::prepare_text,
    routing::{route_text, RegisterPolicy},
    sources::parse_fields,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn build_token(
    index: usize,
    surface: &str,
    char_range: [usize; 2],
    byte_range: [usize; 2],
    raw: &str,
) -> ProviderToken {
    ProviderToken {
        index,
        surface: surface.into(),
        char_range,
        byte_range,
        lexicon_type: "User".into(),
        left_id: 0,
        right_id: 0,
        word_cost: 0,
        total_cost: 0,
        raw_feature: raw.into(),
        fields: parse_fields(raw, false).unwrap(),
    }
}

fn synthetic_source_for_starter() -> SourceAnalysis {
    let tokens = vec![
        build_token(
            0,
            "本",
            [0, 1],
            [0, 3],
            "名詞,普通名詞,一般,*,*,*,ホン,本,本,ホン,本,ホン,漢,*,*,*,*,*,*,体,ホン,ホン,ホン,ホン,1,*,*,*,*",
        ),
        build_token(
            1,
            "を",
            [1, 2],
            [3, 6],
            "助詞,格助詞,*,*,*,*,ヲ,を,を,オ,を,オ,和,*,*,*,*,*,*,格,ヲ,ヲ,ヲ,ヲ,*,*,*,*,*",
        ),
        build_token(
            2,
            "読む",
            [2, 4],
            [6, 12],
            "動詞,一般,*,*,五段-マ行,終止形-一般,ヨム,読む,読む,ヨム,読む,ヨム,和,*,*,*,*,*,*,用,ヨム,ヨム,ヨム,ヨム,1,*,*,*,*",
        ),
        build_token(
            3,
            "。",
            [4, 5],
            [12, 15],
            "補助記号,句点,*,*,*,*,*,。,。,*,。,*,記号,*,*,*,*,*,*,補助,*,*,*,*,*,*,*,*,*",
        ),
    ];
    SourceAnalysis {
        runs: vec![SourceRun {
            provider: ProviderMetadata {
                id: "unidic-cwj-202512".into(),
                version: "2025.12".into(),
                dictionary_sha256: "test".into(),
                field_schema: "unidic-node-29.v1".into(),
                max_grouping_length: 10,
                ignore_space: true,
            },
            char_range: [0, 5],
            token_range: [0, tokens.len()],
        }],
        tokens,
    }
}

#[test]
fn starter_kdict_engine_matches_desktop_sqlite_engine() {
    let starter = workspace_root().join("data/dict-sources/starter.kdict");
    if !starter.is_file() {
        panic!("缺少测试词典 {}", starter.display());
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir = std::env::temp_dir().join(format!("readux-wasm-parity-{nonce}"));
    let src_dir = temp_dir.join("sources");
    let db_dir = temp_dir.join("dicts");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::copy(&starter, src_dir.join("starter.kdict")).unwrap();

    bundle::prepare_dictionary_sources(&src_dir, &db_dir).unwrap();
    let desktop = DictionaryEngine::new(&db_dir).unwrap();

    let kdict_bytes = std::fs::read(&starter).unwrap();
    let wasm_kdict = KdictEngine::from_bytes_bundles(vec![(kdict_bytes, None)]).unwrap();

    assert_eq!(desktop.names(), wasm_kdict.names());

    let probe_words: HashSet<String> = ["読む", "静か", "本", "存在しない単語"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        DictionaryTargetSource::contains_exact_batch(&desktop, &probe_words),
        wasm_kdict.contains_exact_batch(&probe_words)
    );

    let desktop_meta = DictionaryTargetSource::lookup_target_metadata_batch(&desktop, &probe_words);
    let wasm_meta = wasm_kdict.lookup_target_metadata_batch(&probe_words);
    for word in &probe_words {
        let d_list = desktop_meta.get(word).map(|v| v.len()).unwrap_or(0);
        let w_list = wasm_meta.get(word).map(|v| v.len()).unwrap_or(0);
        assert_eq!(d_list, w_list, "metadata len mismatch for {word}");
    }

    for q in ["読む", "静か", "よむ"] {
        let d_lookup = DictionaryTargetSource::lookup_matrix_profiled(
            &desktop,
            q,
            Some(q),
            None,
            None,
            None,
            &[],
        );
        let w_lookup = wasm_kdict.lookup_matrix_profiled(q, Some(q), None, None, None, &[]);
        assert_eq!(
            d_lookup.selected_form_id, w_lookup.selected_form_id,
            "form id {q}"
        );
        assert_eq!(d_lookup.forms.len(), w_lookup.forms.len(), "forms len {q}");
        assert_eq!(
            d_lookup.entries.len(),
            w_lookup.entries.len(),
            "entries len {q}"
        );
        for (de, we) in d_lookup.entries.iter().zip(&w_lookup.entries) {
            assert_eq!(de.headword, we.headword);
            assert_eq!(de.reading, we.reading);
            assert_eq!(de.definition_html, we.definition_html);
            assert_eq!(de.senses.len(), we.senses.len());
        }
    }

    let sample_text = "本を読む。";
    let prepared = prepare_text(sample_text);
    let routing = route_text(&prepared.text, RegisterPolicy::default());
    let source = synthetic_source_for_starter();
    let doc = unify::unify(&prepared, source, routing).unwrap();

    let (d_group, _) =
        targets::build_profiled(&desktop, &doc.pre_l9_view(), [0, doc.characters], &[]).unwrap();
    let (w_group, _) =
        targets::build_profiled(&wasm_kdict, &doc.pre_l9_view(), [0, doc.characters], &[]).unwrap();
    assert_eq!(d_group.outer_targets.len(), w_group.outer_targets.len());
    for (dt, wt) in d_group.outer_targets.iter().zip(&w_group.outer_targets) {
        assert_eq!(dt.char_range, wt.char_range);
        assert_eq!(dt.decision, wt.decision);
        assert_eq!(dt.reason, wt.reason);
        if let (Some(dr), Some(wr)) = (&dt.matrix_request, &wt.matrix_request) {
            let dq = targets::query(&desktop, dr, None);
            let wq = targets::query(&wasm_kdict, wr, None);
            assert_eq!(dq.entries.len(), wq.entries.len());
        }
    }

    let form = QueryForm {
        kind: "search".into(),
        form: "読む".into(),
        reading: None,
        reading_field: None,
    };
    let d_out = output::query(&desktop, None, None, std::slice::from_ref(&form), None);
    let w_out = output::query(&wasm_kdict, None, None, std::slice::from_ref(&form), None);
    assert_eq!(d_out.groups[0].entries.len(), w_out.groups[0].entries.len());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn paragraph_fingerprint_and_plan_consistency() {
    let md_a = "# 第1章\n\n　｜王塚真唯《おうつかまい》とだけは　目を合わせない。\n";
    let md_b = "# 第1章\n\n王塚真唯《おうつかまい》とだけは目を合わせない。\n";
    let text_a = compile_analysis_text(md_a);
    let text_b = compile_analysis_text(md_b);
    let fps_a = compute_paragraph_fingerprints(&text_a);
    let fps_b = compute_paragraph_fingerprints(&text_b);
    assert_eq!(fps_a.len(), fps_b.len());
    for (a, b) in fps_a.iter().zip(&fps_b) {
        assert_eq!(a.para_sha256, b.para_sha256);
        assert_eq!(a.para_simhash, b.para_simhash);
    }

    let raw_html = "<p>　<ruby>王塚真唯<rt>おうつかまい</rt></ruby>とだけは　目を合わせない。</p>";
    assert_eq!(
        para_sha256(&normalize_paragraph_for_fingerprint(raw_html)),
        fps_b[1].para_sha256
    );

    let plan_a = DocumentPlan::new(Some("book".into()), &text_a, RegisterPolicy::default());
    let plan_b = DocumentPlan::new(Some("book".into()), &text_b, RegisterPolicy::default());
    assert_eq!(plan_a.units.len(), plan_b.units.len());

    let n1 = normalize_paragraph_for_fingerprint(
        "放課後の廊下で彼女は窓の外を見つめながら、校庭で走る部員たちの姿を静かに追いかけていた。",
    );
    let n2 = normalize_paragraph_for_fingerprint(
        "放課後の廊下で彼女は窓の外を見つめながら、校庭で走る部員たちの姿をじっと追いかけていた。",
    );
    let n3 = normalize_paragraph_for_fingerprint(
        "翌朝の天気予報によると、関東地方では午後から強い北風が吹く見込みだという。",
    );
    assert_ne!(para_sha256(&n1), para_sha256(&n2));
    let dist_similar = hamming_distance(para_simhash(&n1), para_simhash(&n2));
    let dist_unrelated = hamming_distance(para_simhash(&n1), para_simhash(&n3));
    assert!(
        dist_similar <= 12,
        "expected similar hamming distance <= 12, got {dist_similar}"
    );
    assert!(
        dist_unrelated >= 20,
        "expected unrelated hamming distance >= 20, got {dist_unrelated}"
    );
}
