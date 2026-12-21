use readux_core::{
    analysis::{AnalysisService, Request, ResourcePaths},
    document_plan::DocumentPlan,
    frozen_sources::SourcePolicy,
    library::ReaderLibrary,
    reader_markdown::compile_analysis_text,
};
use readux_nlp::{
    external::{
        Endpoint, Manifest, NodeKind, RelationKind, SourceArtifact, SourceNode, SourceRelation,
    },
    model::{FeatureField, ProviderMetadata, ProviderToken, SourceAnalysis, SourceRun},
    routing::RegisterPolicy,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn temp_dir(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("readux-test-{name}-{nonce}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn minimal_unidic_token(index: usize, surface: &str, start: usize, end: usize) -> ProviderToken {
    let fields = (0..29)
        .map(|idx| {
            let val = match idx {
                0 => Some("名詞".into()),
                1 => Some("普通名詞".into()),
                2 => Some("一般".into()),
                7 | 8 | 10 => Some(surface.into()),
                6 | 9 | 11 | 20 | 21 => Some("ホン".into()),
                _ => None,
            };
            FeatureField {
                index: idx,
                name: readux_nlp::model::FIELD_NAMES[idx].into(),
                label: readux_nlp::model::FIELD_LABELS[idx].into(),
                raw: val.clone().or_else(|| Some("*".into())),
                value: val,
            }
        })
        .collect();
    ProviderToken {
        index,
        surface: surface.into(),
        char_range: [start, end],
        byte_range: [0, surface.len()],
        lexicon_type: "system".into(),
        left_id: 1,
        right_id: 1,
        word_cost: 0,
        total_cost: 0,
        raw_feature: String::new(),
        fields,
    }
}

fn minimal_ginza_artifact(text: &str) -> SourceArtifact {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    SourceArtifact {
        schema: readux_nlp::external::SCHEMA.into(),
        provider: Manifest {
            id: "ginza".into(),
            version: "5.3.0".into(),
            model: "ja_ginza_bert_large".into(),
            model_version: "5.3.0".into(),
            versions: BTreeMap::new(),
            tasks: vec!["transformer".into(), "parser".into(), "ner".into()],
            capabilities: vec![
                "token".into(),
                "bunsetsu".into(),
                "basic_phrase".into(),
                "sentence".into(),
                "dependency".into(),
            ],
            coordinate_system: "unicode_scalar".into(),
            resources: Vec::new(),
            resource_digest: "colab-bert-large-digest".into(),
            execution: BTreeMap::new(),
        },
        text_sha256: readux_nlp::external::text_digest(text),
        text_characters: n,
        normalized_text: text.into(),
        normalization_map: (0..n).map(|i| [i, i + 1]).collect(),
        deleted_ranges: Vec::new(),
        nodes: vec![
            SourceNode {
                id: "t0".into(),
                kind: NodeKind::Token,
                source_ranges: vec![[0, n]],
                source_surface: text.into(),
                text_ranges: vec![[0, n]],
                surface: text.into(),
                head: None,
                members: Vec::new(),
                features: serde_json::json!({"pos": "NOUN", "lemma": text}),
            },
            SourceNode {
                id: "b0".into(),
                kind: NodeKind::Bunsetsu,
                source_ranges: vec![[0, n]],
                source_surface: text.into(),
                text_ranges: vec![[0, n]],
                surface: text.into(),
                head: Some("t0".into()),
                members: vec!["t0".into()],
                features: serde_json::json!({}),
            },
            SourceNode {
                id: "s0".into(),
                kind: NodeKind::Sentence,
                source_ranges: vec![[0, n]],
                source_surface: text.into(),
                text_ranges: vec![[0, n]],
                surface: text.into(),
                head: Some("t0".into()),
                members: vec!["t0".into()],
                features: serde_json::json!({}),
            },
        ],
        relations: vec![SourceRelation {
            id: "r0".into(),
            kind: RelationKind::Dependency,
            source: Endpoint::Node { id: "t0".into() },
            target: Endpoint::Root,
            label: "ROOT".into(),
            features: serde_json::json!({}),
        }],
        diagnostics: Vec::new(),
        raw: None,
        elapsed_ms: 1.0,
    }
}

#[test]
fn frozen_only_in_app_analysis_works_without_unidic_or_python() {
    let dir = temp_dir("frozen-only");
    let lib_dir = dir.join("library");
    let data_dir = dir.join("data");
    fs::create_dir_all(data_dir.join("dict-sources")).unwrap();
    fs::create_dir_all(data_dir.join("dicts")).unwrap();

    let md_path = dir.join("aozora_sample.md");
    fs::write(
        &md_path,
        "---\ntitle: \"吾輩は猫である\"\nauthor: \"夏目漱石\"\nlanguage: \"ja\"\n---\n\n## 第一章\n\n本。\n",
    )
    .unwrap();

    let library = ReaderLibrary::open(&lib_dir).unwrap();
    let book = library
        .import_markdown(&md_path, None, None, &["青空文庫".into()])
        .unwrap();
    assert_eq!(book.summary.title, "吾輩は猫である");
    assert_eq!(book.chapter_titles, vec!["第一章"]);

    let analysis_text = compile_analysis_text(&book.markdown);
    let plan = DocumentPlan::new(
        Some(book.summary.id.clone()),
        &analysis_text,
        RegisterPolicy::Auto,
    );
    assert_eq!(plan.units.len(), 1);
    let (prepared, routing) = plan.unit_input(0);

    // 构造一个不存在任何 UniDic 词典文件与 Python 解释器的 ResourcePaths
    let mut paths = ResourcePaths::development(&dir);
    paths.cwj = dir.join("missing-cwj.dic");
    paths.csj = dir.join("missing-csj.dic");
    paths.dictionary_sources = data_dir.join("dict-sources");
    paths.dictionaries = data_dir.join("dicts");
    paths.provider_config = data_dir.join("providers.local.json");
    paths.frozen_store = data_dir.join("frozen-sources.sqlite");
    paths.provider_defaults.ginza.python = dir.join("missing-python.exe");
    paths.provider_defaults.source_policy = SourcePolicy::FrozenOnly;

    let service = AnalysisService::new(paths);
    let engine = service.engine();

    // 冻结 UniDic 与 GiNZA-BERT 产物
    let source = SourceAnalysis {
        runs: vec![SourceRun {
            provider: ProviderMetadata {
                id: "unidic-cwj-202512".into(),
                version: "2025.12".into(),
                dictionary_sha256: "frozen-cwj-sha".into(),
                field_schema: "unidic-node-29.v1".into(),
                max_grouping_length: 10,
                ignore_space: true,
            },
            char_range: [0, prepared.text.chars().count()],
            token_range: [0, 1],
        }],
        tokens: vec![minimal_unidic_token(
            0,
            &prepared.text,
            0,
            prepared.text.chars().count(),
        )],
    };
    engine
        .frozen
        .put_unidic(&prepared, &routing, &source, Some("test-pack"))
        .unwrap();
    let artifact = minimal_ginza_artifact(&prepared.text);
    engine
        .frozen
        .put_external(&artifact, Some("test-pack"))
        .unwrap();

    // 在没有 UniDic 词典和 Python 的情况下执行纯应用内分析
    let unit = &plan.units[0];
    let range = [
        unit.anchor.char_range[0] - unit.context_range[0],
        unit.anchor.char_range[1] - unit.context_range[0],
    ];
    let (doc, _lookup, providers, _timing, cache_hit) = engine
        .analyze_complete_with_policy(&prepared, routing, range, 0, SourcePolicy::FrozenOnly)
        .unwrap();
    assert!(!cache_hit);
    assert_eq!(providers[0]["frozen"], true);
    assert_eq!(providers[0]["model"], "ja_ginza_bert_large");
    assert_eq!(
        doc.external_sources[0].provider.model,
        "ja_ginza_bert_large"
    );
    assert!(doc.stage_timings.iter().any(|s| s.stage == "unidic.frozen"));
    assert!(doc.stage_timings.iter().any(|s| s.stage == "ginza.frozen"));

    // 第二次命中 CompleteUnit 缓存
    let (_prepared2, routing2) = plan.unit_input(0);
    let (_doc2, _lookup2, _providers2, _timing2, cache_hit2) = engine
        .analyze_complete_with_policy(&_prepared2, routing2, range, 0, SourcePolicy::FrozenOnly)
        .unwrap();
    assert!(cache_hit2);

    // 验证 status() 中包含 frozen 统计
    let status = service.dispatch(Request::FrozenStatus).result.unwrap();
    assert_eq!(status["external_count"], 1);
    assert_eq!(status["unidic_count"], 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extra_frozen_store_serves_book_even_after_primary_autofreeze() {
    let dir = temp_dir("frozen-overlay-book");
    let data_dir = dir.join("appdata");
    let extra_dir = dir.join("workspace-data");
    fs::create_dir_all(data_dir.join("dict-sources")).unwrap();
    fs::create_dir_all(data_dir.join("dicts")).unwrap();
    fs::create_dir_all(&extra_dir).unwrap();

    let text = "本。";
    let plan = DocumentPlan::new(Some("book:test".into()), text, RegisterPolicy::Auto);
    let (prepared, routing) = plan.unit_input(0);

    let source = SourceAnalysis {
        runs: vec![SourceRun {
            provider: ProviderMetadata {
                id: "unidic-cwj-202512".into(),
                version: "2025.12".into(),
                dictionary_sha256: "frozen-cwj-sha".into(),
                field_schema: "unidic-node-29.v1".into(),
                max_grouping_length: 10,
                ignore_space: true,
            },
            char_range: [0, prepared.text.chars().count()],
            token_range: [0, 1],
        }],
        tokens: vec![minimal_unidic_token(
            0,
            &prepared.text,
            0,
            prepared.text.chars().count(),
        )],
    };

    let primary_path = data_dir.join("frozen-sources.sqlite");
    let extra_path = extra_dir.join("frozen-sources.sqlite");
    // 主库模拟便携版已自动冻结 UniDic 但不含 GiNZA
    {
        let primary = readux_core::frozen_sources::FrozenSourceStore::open(&primary_path);
        primary
            .put_unidic(&prepared, &routing, &source, None)
            .unwrap();
    }
    // 附加只读库模拟工作区 data/frozen-sources.sqlite 含有 ja_ginza_bert_large
    {
        let extra = readux_core::frozen_sources::FrozenSourceStore::open(&extra_path);
        extra
            .put_external(&minimal_ginza_artifact(&prepared.text), Some("colab-pack"))
            .unwrap();
    }

    let mut paths = ResourcePaths::development(&dir);
    paths.cwj = dir.join("missing-cwj.dic");
    paths.csj = dir.join("missing-csj.dic");
    paths.dictionary_sources = data_dir.join("dict-sources");
    paths.dictionaries = data_dir.join("dicts");
    paths.provider_config = data_dir.join("providers.local.json");
    paths.frozen_store = primary_path;
    paths.extra_frozen_stores = vec![extra_path];
    paths.provider_defaults.ginza.python = dir.join("missing-python.exe");
    paths.provider_defaults.source_policy = SourcePolicy::PreferFrozen;

    let service = AnalysisService::new(paths);
    let unit = &plan.units[0];
    let range = [
        unit.anchor.char_range[0] - unit.context_range[0],
        unit.anchor.char_range[1] - unit.context_range[0],
    ];
    let (doc, _lookup, providers, _timing, cache_hit) = service
        .engine()
        .analyze_complete_with_policy(&prepared, routing, range, 0, SourcePolicy::PreferFrozen)
        .unwrap();
    assert!(!cache_hit);
    assert_eq!(providers[0]["frozen"], true);
    assert_eq!(providers[0]["model"], "ja_ginza_bert_large");
    assert_eq!(
        doc.external_sources[0].provider.model,
        "ja_ginza_bert_large"
    );

    let _ = fs::remove_dir_all(&dir);
}
