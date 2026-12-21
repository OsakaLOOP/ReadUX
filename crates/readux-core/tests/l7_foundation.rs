//! L7 基础语言分析综合回归测试（覆盖 L7.0–L7.4 及 targets.rs 联动）。
//! 包含确定性合成 GiNZA 夹具测试与真实 UniDic 端到端分析测试。
use readux_construction::{model::UnifiedDocument, unify::unify_with_sources};
use readux_core::analysis::{AnalysisService, Request, ResourcePaths};
use readux_nlp::{
    external::{
        Endpoint, Manifest, NodeKind, RelationKind, SourceArtifact, SourceNode, SourceRelation,
    },
    model::Register,
    phrase::{
        AnalysisStatus, BasicArgumentRole, BasicCaseMarkerKind, ClauseKind, ModificationMethod,
        PhraseKind, QuoteScopeKind, UdPos, WordFormationKind,
    },
    prepare::prepare_text,
    routing::{route_text, RegisterPolicy},
    sources::UniDicProvider,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn service() -> AnalysisService {
    AnalysisService::new(ResourcePaths::development(&repo_root()))
}

fn unidic_cwj() -> UniDicProvider {
    let cwj_path = readux_nlp::sources::resolve_dev_resource(
        &repo_root(),
        Some("READUX_UNIDIC_CWJ"),
        &[
            "release-resources/nlp/cwj.dic",
            "experiments/unidic-source/unidic-cwj-202512.vibrato.dic",
        ],
    );
    UniDicProvider::open(Register::Cwj, &cwj_path).expect("无法加载 UniDic CWJ 词典")
}

fn build_ginza_artifact(
    text: &str,
    nodes: Vec<SourceNode>,
    relations: Vec<SourceRelation>,
) -> SourceArtifact {
    let char_len = text.chars().count();
    SourceArtifact {
        schema: readux_nlp::external::SCHEMA.into(),
        provider: Manifest {
            id: "ginza".into(),
            version: "5.2.1".into(),
            model: "ja_ginza".into(),
            model_version: "5.2.0".into(),
            versions: BTreeMap::new(),
            tasks: vec!["parser".into(), "ner".into()],
            capabilities: vec![
                "token".into(),
                "compound".into(),
                "bunsetsu".into(),
                "basic_phrase".into(),
                "sentence".into(),
                "clause".into(),
                "dependency".into(),
                "entity".into(),
            ],
            coordinate_system: "unicode_scalar".into(),
            resources: Vec::new(),
            resource_digest: String::new(),
            execution: BTreeMap::new(),
        },
        text_sha256: readux_nlp::external::text_digest(text),
        text_characters: char_len,
        normalized_text: text.into(),
        normalization_map: (0..char_len).map(|i| [i, i + 1]).collect(),
        deleted_ranges: Vec::new(),
        nodes,
        relations,
        diagnostics: Vec::new(),
        raw: None,
        elapsed_ms: 0.0,
    }
}

fn tok_node(text: &str, id: &str, range: [usize; 2], features: Value) -> SourceNode {
    let surface: String = text
        .chars()
        .skip(range[0])
        .take(range[1] - range[0])
        .collect();
    SourceNode {
        id: id.into(),
        kind: NodeKind::Token,
        source_ranges: vec![range],
        source_surface: surface.clone(),
        text_ranges: vec![range],
        surface,
        head: None,
        members: Vec::new(),
        features,
    }
}

fn span_node(
    text: &str,
    id: &str,
    kind: NodeKind,
    ranges: Vec<[usize; 2]>,
    head: Option<&str>,
    members: Vec<&str>,
    features: Value,
) -> SourceNode {
    let chars: Vec<char> = text.chars().collect();
    let surface: String = ranges
        .iter()
        .flat_map(|&[a, b]| chars[a..b].iter().copied())
        .collect();
    SourceNode {
        id: id.into(),
        kind,
        source_ranges: ranges.clone(),
        source_surface: surface.clone(),
        text_ranges: ranges,
        surface,
        head: head.map(ToOwned::to_owned),
        members: members.into_iter().map(ToOwned::to_owned).collect(),
        features,
    }
}

fn dep_rel(id: &str, from: &str, to: Option<&str>, label: &str) -> SourceRelation {
    SourceRelation {
        id: id.into(),
        kind: RelationKind::Dependency,
        source: Endpoint::Node { id: from.into() },
        target: match to {
            Some(target_id) => Endpoint::Node {
                id: target_id.into(),
            },
            None => Endpoint::Root,
        },
        label: label.into(),
        features: json!({}),
    }
}

fn unify_with_ginza(text: &str, ginza: SourceArtifact) -> UnifiedDocument {
    let prepared = prepare_text(text);
    let routing = route_text(&prepared.text, RegisterPolicy::Cwj);
    let provider = unidic_cwj();
    let source = provider.analyze(&prepared.text).unwrap();
    unify_with_sources(&prepared, source, routing, &[ginza]).unwrap()
}

fn analyze_unidic_only(service: &AnalysisService, text: &str) -> (String, UnifiedDocument, Value) {
    let response = service.dispatch(Request::Analyze {
        text: text.into(),
        register: Register::Cwj,
    });
    let doc_val = response.result.expect("分析结果缺失");
    let doc: UnifiedDocument = serde_json::from_value(doc_val).unwrap();
    let id = doc.id.clone();
    let targets = service
        .dispatch(Request::LookupTargets {
            analysis_id: id.clone(),
            range: [0, doc.characters],
        })
        .result
        .expect("查询目标缺失");
    (id, doc, targets)
}

#[test]
fn l7_fixes_topic_particles_discourse_conjunctions_and_prefix_suffix_words() {
    let svc = service();

    // 1. E3-1 & E3-2：「だから」「それでも」整体识别为 CCONJ(discourse) 并进入 outer_targets；名词后「は」回归 ADP(topic_focus)
    let (_, doc1, targets1) = analyze_unidic_only(&svc, "雨が降った。だから、試合は中止になった。");
    let dakara_id = doc1
        .phrase
        .token_identities
        .iter()
        .find(|ti| doc1.morphemes[ti.morpheme_index].surface == "だ")
        .expect("缺少 だ");
    assert_eq!(dakara_id.identity.ud_pos, UdPos::Cconj);
    assert_eq!(dakara_id.identity.subkind.as_deref(), Some("discourse"));
    assert_eq!(
        dakara_id
            .identity
            .fixed_group
            .as_ref()
            .map(|fg| fg.surface.as_str()),
        Some("だから")
    );
    let outer1: Vec<&str> = targets1["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer1.contains(&"だから"),
        "だから应进入可交互 outer_targets: {outer1:?}"
    );
    let wa_id = doc1
        .phrase
        .token_identities
        .iter()
        .find(|ti| doc1.morphemes[ti.morpheme_index].surface == "は")
        .expect("缺少 は");
    assert_eq!(wa_id.identity.ud_pos, UdPos::Adp);
    assert_eq!(wa_id.identity.subkind.as_deref(), Some("topic_focus"));
    assert!(
        !doc1
            .morphology
            .chains
            .iter()
            .any(|c| c.surface_form == "試合は"
                && c.operators.iter().any(|op| op.executor == "insertion")),
        "試合は中的「は」不应再被 insertion 吸收"
    );

    let (_, doc2, targets2) = analyze_unidic_only(&svc, "時間がない。それでも、やるしかない。");
    let outer2: Vec<&str> = targets2["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer2.contains(&"それでも"),
        "それでも应聚合为整体 outer_target: {outer2:?}"
    );
    let soredemo_ti = doc2
        .phrase
        .token_identities
        .iter()
        .find(|ti| {
            ti.identity
                .fixed_group
                .as_ref()
                .is_some_and(|fg| fg.surface == "それでも")
        })
        .expect("缺少 それでも fixed_group");
    assert_eq!(soredemo_ti.identity.ud_pos, UdPos::Cconj);

    // 2. E3-3：对比「本は読むが、読みはしない。」—— 名词后「は」为 ADP(topic_focus)，动词连用形后「読みはしない」保留链内 insertion
    let (_, doc3, _) = analyze_unidic_only(&svc, "本は読むが、読みはしない。");
    assert!(
        !doc3
            .morphology
            .chains
            .iter()
            .any(|c| c.surface_form == "本は"
                && c.operators.iter().any(|op| op.executor == "insertion")),
        "本は中的「は」不应归入 insertion"
    );
    if readux_pack::is_full_tier_active() {
        assert!(
            doc3.morphology
                .chains
                .iter()
                .any(|c| c.surface_form.contains("読みは")
                    && c.operators.iter().any(|op| op.executor == "insertion")),
            "読みはしない应保留链内焦点插入: morphemes={:?}, chains={:?}",
            doc3.morphemes
                .iter()
                .map(|m| (&m.surface, &m.pos))
                .collect::<Vec<_>>(),
            doc3.morphology
                .chains
                .iter()
                .map(|c| (&c.surface_form, &c.final_state))
                .collect::<Vec<_>>()
        );
    }

    // 3. E4-1：「お墨付き」「お手紙」「ご連絡」推导为 PrefixedWord / NOUN，且绝不误合并出「とご」
    let (_, doc4, targets4) = analyze_unidic_only(
        &svc,
        "専門家からお墨付きをもらった。お手紙とご連絡もいただいた。",
    );
    let outer4 = targets4["outer_targets"].as_array().unwrap();
    let surfaces4: Vec<&str> = outer4
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        !surfaces4.contains(&"とご"),
        "禁止跨界误合并 とご: {surfaces4:?}"
    );
    assert!(
        surfaces4.contains(&"お手紙"),
        "お手紙应保留整体: {surfaces4:?}"
    );
    assert!(
        surfaces4.contains(&"ご連絡"),
        "ご連絡应保留整体: {surfaces4:?}"
    );
    let osumitsuki = outer4
        .iter()
        .find(|t| t["surface"] == "お墨付き")
        .expect("缺少 お墨付き");
    assert_eq!(
        osumitsuki["pos_evidence"][0].as_str(),
        Some("名詞"),
        "お墨付き词性应为名詞而非接頭辞: {osumitsuki:?}"
    );
    assert!(
        doc4.phrase.word_formations.iter().any(|wf| {
            wf.kind == WordFormationKind::PrefixedWord && wf.overall_identity.ud_pos == UdPos::Noun
        }),
        "应推导出 PrefixedWord / NOUN"
    );

    // 4. E4-2：「対戦中」推导为 NOUN(adverbial)，「基本的」推导为 ADJ(na_adjective) 并与「な」在 L4 正常成链
    let (_, doc5, targets5) = analyze_unidic_only(&svc, "今は対戦中なので、基本的な説明だけ行う。");
    let outer5 = targets5["outer_targets"].as_array().unwrap();
    let surfaces5: Vec<&str> = outer5
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        surfaces5.contains(&"対戦中"),
        "対戦中应保留整体 outer_target: {surfaces5:?}"
    );
    let taisenchuu_target = outer5.iter().find(|t| t["surface"] == "対戦中").unwrap();
    assert_eq!(taisenchuu_target["pos_evidence"][0].as_str(), Some("名詞"));

    let kihonteki_wf = doc5
        .phrase
        .word_formations
        .iter()
        .find(|wf| {
            let s: String = doc5
                .text
                .chars()
                .skip(wf.char_range[0])
                .take(wf.char_range[1] - wf.char_range[0])
                .collect();
            s == "基本的"
        })
        .expect("缺少 基本的 构词推导");
    assert_eq!(kihonteki_wf.kind, WordFormationKind::SuffixedWord);
    assert_eq!(kihonteki_wf.overall_identity.ud_pos, UdPos::Adj);
    assert_eq!(
        kihonteki_wf.overall_identity.subkind.as_deref(),
        Some("na_adjective")
    );
    assert!(
        doc5.morphology.chains.iter().any(|chain| {
            chain.surface_form.ends_with("的な")
                && chain.operators.iter().any(|op| op.kind == "attributive_na")
        }),
        "「基本的 + な」应在 L4 正常连成 attributive_na 链: {:?}",
        doc5.morphology
            .chains
            .iter()
            .map(|c| (&c.surface_form, &c.final_state))
            .collect::<Vec<_>>()
    );
}

#[test]
fn l7_arbitrates_ginza_pos_tag_crosscheck_subtokens_symbols_and_bunsetsu_fixes() {
    // 构造包含多项 GiNZA 实测误标的综合夹具：
    // 1) 「線状降水帯」pos=ADJ 但 tag=名詞-普通名詞-一般，附带 B/A 级 sub_tokens
    // 2) 「……」(省略号) 被小模型误标为 AUX + SEM_HEAD
    // 3) 「ふけっていようと、また」跨逗号并入下句连词且 dep 回指
    let text = "……線状降水帯は、また発生する。";
    let ginza = build_ginza_artifact(
        text,
        vec![
            tok_node(
                text,
                "t0",
                [0, 2],
                json!({"pos": "AUX", "tag": "補助記号-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t1",
                [2, 7],
                json!({
                    "pos": "ADJ",
                    "tag": "名詞-普通名詞-一般",
                    "lemma": "線状降水帯",
                    "norm": "線状降水帯",
                    "bunsetu_position": "SEM_HEAD",
                    "bunsetu_bi_label": "B",
                    "sub_tokens": [
                        [
                            {"surface": "線状", "lemma": "線状", "reading": "センジョウ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "線状"},
                            {"surface": "降水", "lemma": "降水", "reading": "コウスイ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "降水"},
                            {"surface": "帯", "lemma": "帯", "reading": "タイ", "tag": "接尾辞-名詞的-一般", "inf": "", "norm": "帯"}
                        ],
                        [
                            {"surface": "線状", "lemma": "線状", "reading": "センジョウ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "線状"},
                            {"surface": "降水帯", "lemma": "降水帯", "reading": "コウスイタイ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "降水帯"}
                        ]
                    ]
                }),
            ),
            tok_node(
                text,
                "t2",
                [7, 8],
                json!({"pos": "ADP", "tag": "助詞-係助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t3",
                [8, 9],
                json!({"pos": "PUNCT", "tag": "補助記号-読点", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t4",
                [9, 11],
                json!({"pos": "CCONJ", "tag": "接続詞", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t5",
                [11, 13],
                json!({"pos": "VERB", "tag": "名詞-普通名詞-サ変可能", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t6",
                [13, 15],
                json!({"pos": "AUX", "tag": "動詞-非自立可能", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t7",
                [15, 16],
                json!({"pos": "PUNCT", "tag": "補助記号-句点", "bunsetu_position": "NO_HEAD"}),
            ),
            span_node(
                text,
                "bp0",
                NodeKind::BasicPhrase,
                vec![[2, 7]],
                Some("t1"),
                vec!["t1"],
                json!({}),
            ),
            span_node(
                text,
                "b0",
                NodeKind::Bunsetsu,
                vec![[0, 2]],
                Some("t0"),
                vec!["t0"],
                json!({}),
            ),
            // 故意将「線状降水帯は、また」合并为跨逗号文节（复现 s03 错误）
            span_node(
                text,
                "b1",
                NodeKind::Bunsetsu,
                vec![[2, 11]],
                Some("t1"),
                vec!["t1", "t2", "t3", "t4"],
                json!({}),
            ),
            span_node(
                text,
                "b2",
                NodeKind::Bunsetsu,
                vec![[11, 16]],
                Some("t5"),
                vec!["t5", "t6", "t7"],
                json!({}),
            ),
            span_node(
                text,
                "s0",
                NodeKind::Sentence,
                vec![[0, 16]],
                Some("t5"),
                vec!["t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7"],
                json!({}),
            ),
        ],
        vec![
            dep_rel("r0", "t0", Some("t1"), "aux"),
            dep_rel("r1", "t1", Some("t5"), "nsubj"),
            dep_rel("r2", "t2", Some("t1"), "case"),
            dep_rel("r3", "t3", Some("t1"), "punct"),
            dep_rel("r4", "t4", Some("t1"), "dep"),
            dep_rel("r5", "t5", None, "ROOT"),
            dep_rel("r6", "t6", Some("t5"), "aux"),
            dep_rel("r7", "t7", Some("t5"), "punct"),
        ],
    );

    let doc = unify_with_ginza(text, ginza);

    // 符号前置固定：省略号固定为 PUNCT 且清除 SEM_HEAD
    let ellipsis_ti = &doc.phrase.token_identities[0];
    assert_eq!(ellipsis_ti.identity.ud_pos, UdPos::Punct);
    assert_eq!(ellipsis_ti.bunsetu_position, None);

    // 双层 pos_/tag_ 交叉校验与三级 sub_tokens：「線状降水帯」纠偏为 NOUN 且保留 B/A 级子词范围
    let wf = doc
        .phrase
        .word_formations
        .iter()
        .find(|wf| wf.char_range == [2, 7])
        .expect("缺少 線状降水帯 构词单元");
    assert_eq!(wf.overall_identity.ud_pos, UdPos::Noun);
    assert_eq!(
        wf.sub_token_levels.len(),
        2,
        "应同时保留 B 级与 A 级子词层级"
    );
    assert_eq!(wf.sub_token_levels[0], vec![[2, 4], [4, 7]]);
    assert_eq!(wf.sub_token_levels[1], vec![[2, 4], [4, 6], [6, 7]]);

    // 文节标点切分规则：「線状降水帯は、」与「また」被拆分为两个文节，且「また」回指左侧的 dep 被屏蔽
    let split_lhs = doc
        .phrase
        .bunsetsu
        .iter()
        .find(|b| b.char_range == [2, 9])
        .expect("应在逗号处切分出「線状降水帯は、」");
    assert!(split_lhs
        .adjustments
        .iter()
        .any(|a| a == "split_after_punctuation"));
    let split_rhs = doc
        .phrase
        .bunsetsu
        .iter()
        .find(|b| b.char_range == [9, 11])
        .expect("应切出右侧连词「また」");
    assert_eq!(split_rhs.head_identity.ud_pos, UdPos::Cconj);
    assert_eq!(
        split_rhs.dep_target_bunsetsu_id, None,
        "标点切分后回指左侧的 dep 边应无效"
    );
}

#[test]
fn l7_reconstructs_quote_scopes_logical_sentences_clauses_and_quote_scope_case_check() {
    // 1. 引号内句号（p06 类）与外层主语挂入引号内（s05 类）修正 + 相邻对话拆分（novel-12 类）
    let text = "女性は「初めてだ。おいしい」と話した。「帰るよ」「気をつけて」";
    let ginza = build_ginza_artifact(
        text,
        vec![
            tok_node(
                text,
                "t0",
                [0, 2],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t1",
                [2, 3],
                json!({"pos": "ADP", "tag": "助詞-係助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t2",
                [3, 4],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧開", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t3",
                [4, 7],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t4",
                [7, 8],
                json!({"pos": "AUX", "tag": "助動詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t5",
                [8, 9],
                json!({"pos": "PUNCT", "tag": "補助記号-句点", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t6",
                [9, 13],
                json!({"pos": "ADJ", "tag": "形容詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t7",
                [13, 14],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧閉", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t8",
                [14, 15],
                json!({"pos": "ADP", "tag": "助詞-格助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t9",
                [15, 17],
                json!({"pos": "VERB", "tag": "動詞-一般", "lemma": "話す", "bunsetu_position": "ROOT"}),
            ),
            tok_node(
                text,
                "t10",
                [17, 18],
                json!({"pos": "AUX", "tag": "助動詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t11",
                [18, 19],
                json!({"pos": "PUNCT", "tag": "補助記号-句点", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t12",
                [19, 20],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧開", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t13",
                [20, 22],
                json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t14",
                [22, 23],
                json!({"pos": "PART", "tag": "助詞-終助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t15",
                [23, 24],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧閉", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t16",
                [24, 25],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧開", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                text,
                "t17",
                [25, 26],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t18",
                [26, 27],
                json!({"pos": "ADP", "tag": "助詞-格助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t19",
                [27, 29],
                json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "ROOT"}),
            ),
            tok_node(
                text,
                "t20",
                [29, 30],
                json!({"pos": "SCONJ", "tag": "助詞-接続助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t21",
                [30, 31],
                json!({"pos": "PUNCT", "tag": "補助記号-括弧閉", "bunsetu_position": "NO_HEAD"}),
            ),
            span_node(
                text,
                "b0",
                NodeKind::Bunsetsu,
                vec![[0, 3]],
                Some("t0"),
                vec!["t0", "t1"],
                json!({}),
            ),
            span_node(
                text,
                "b1",
                NodeKind::Bunsetsu,
                vec![[3, 9]],
                Some("t3"),
                vec!["t2", "t3", "t4", "t5"],
                json!({}),
            ),
            span_node(
                text,
                "b2",
                NodeKind::Bunsetsu,
                vec![[9, 15]],
                Some("t6"),
                vec!["t6", "t7", "t8"],
                json!({}),
            ),
            span_node(
                text,
                "b3",
                NodeKind::Bunsetsu,
                vec![[15, 19]],
                Some("t9"),
                vec!["t9", "t10", "t11"],
                json!({}),
            ),
            span_node(
                text,
                "b4",
                NodeKind::Bunsetsu,
                vec![[19, 24]],
                Some("t13"),
                vec!["t12", "t13", "t14", "t15"],
                json!({}),
            ),
            span_node(
                text,
                "b5",
                NodeKind::Bunsetsu,
                vec![[24, 27]],
                Some("t17"),
                vec!["t16", "t17", "t18"],
                json!({}),
            ),
            span_node(
                text,
                "b6",
                NodeKind::Bunsetsu,
                vec![[27, 31]],
                Some("t19"),
                vec!["t19", "t20", "t21"],
                json!({}),
            ),
            // 复现 p06 截断：引号内句号把外层句切为 s0、s1；复现 novel-12：两个相邻对话被合成一个 s2
            span_node(
                text,
                "s0",
                NodeKind::Sentence,
                vec![[0, 9]],
                Some("t3"),
                vec!["t0", "t1", "t2", "t3", "t4", "t5"],
                json!({}),
            ),
            span_node(
                text,
                "s1",
                NodeKind::Sentence,
                vec![[9, 19]],
                Some("t9"),
                vec!["t6", "t7", "t8", "t9", "t10", "t11"],
                json!({}),
            ),
            span_node(
                text,
                "s2",
                NodeKind::Sentence,
                vec![[19, 31]],
                Some("t19"),
                vec![
                    "t12", "t13", "t14", "t15", "t16", "t17", "t18", "t19", "t20", "t21",
                ],
                json!({}),
            ),
        ],
        vec![
            // 复现 s05 错误：外层「女性は」错误挂入引号内「初めてだ」
            dep_rel("r0", "t0", Some("t3"), "nsubj"),
            dep_rel("r1", "t1", Some("t0"), "case"),
            dep_rel("r2", "t2", Some("t3"), "punct"),
            dep_rel("r3", "t3", None, "ROOT"),
            dep_rel("r4", "t4", Some("t3"), "cop"),
            dep_rel("r5", "t5", Some("t3"), "punct"),
            dep_rel("r6", "t6", Some("t9"), "advcl"),
            dep_rel("r7", "t7", Some("t6"), "punct"),
            dep_rel("r8", "t8", Some("t6"), "case"),
            dep_rel("r9", "t9", None, "ROOT"),
            dep_rel("r10", "t10", Some("t9"), "aux"),
            dep_rel("r11", "t11", Some("t9"), "punct"),
            dep_rel("r12", "t12", Some("t13"), "punct"),
            // 复现 novel-12 错误：前句对话谓语以 advcl 跨入下句对话
            dep_rel("r13", "t13", Some("t19"), "advcl"),
            dep_rel("r14", "t14", Some("t13"), "mark"),
            dep_rel("r15", "t15", Some("t13"), "punct"),
            dep_rel("r16", "t16", Some("t17"), "punct"),
            dep_rel("r17", "t17", Some("t19"), "obj"),
            dep_rel("r18", "t18", Some("t17"), "case"),
            dep_rel("r19", "t19", None, "ROOT"),
            dep_rel("r20", "t20", Some("t19"), "mark"),
            dep_rel("r21", "t21", Some("t19"), "punct"),
        ],
    );

    let doc = unify_with_ginza(text, ginza);

    // 应识别 3 个 QuoteScope
    assert_eq!(doc.phrase.quote_scopes.len(), 3);
    assert!(doc
        .phrase
        .quote_scopes
        .iter()
        .all(|s| s.kind == QuoteScopeKind::Quote));

    // 逻辑句重整：外层句合并为 1 句（[0, 19]），相邻对话切分为 2 句（[19, 24] 与 [24, 31]），共 3 个逻辑句
    assert_eq!(
        doc.phrase.logical_sentences.len(),
        3,
        "{:?}",
        doc.phrase.logical_sentences
    );
    assert_eq!(doc.phrase.logical_sentences[0].char_range, [0, 19]);
    assert!(doc.phrase.logical_sentences[0].reconstructed);
    assert_eq!(doc.phrase.logical_sentences[1].char_range, [19, 24]);
    assert_eq!(doc.phrase.logical_sentences[2].char_range, [24, 31]);

    // 主句非连续多段保留：外层主句含「女性は」([0, 3]) 与「話した。」([15, 19])，中间被引号隔开
    let main_clause = doc
        .phrase
        .clauses
        .iter()
        .find(|c| c.logical_sentence_id.as_deref() == Some("ls0") && c.kind == ClauseKind::Main)
        .expect("缺少第一逻辑句主句");
    assert_eq!(main_clause.text_ranges, vec![[0, 3], [15, 19]]);

    // 引号范围约束修正：外层「女性は」重挂至外层谓语「話した。」而非引号内「初めてだ」
    let josei_case = doc
        .phrase
        .case_relations
        .iter()
        .find(|cr| cr.argument_char_range == [0, 2])
        .expect("缺少 女性は 格关系");
    let hanashita_b = doc
        .phrase
        .bunsetsu
        .iter()
        .find(|b| b.char_range == [15, 19])
        .unwrap();
    assert_eq!(
        josei_case.predicate_bunsetsu_id.as_deref(),
        Some(hanashita_b.id.as_str())
    );
    assert!(josei_case
        .evidence
        .iter()
        .any(|e| e == "repaired_by:quote_scope_check"));

    // 引用「と」归并为 QuoteComplement
    let quote_case = doc
        .phrase
        .case_relations
        .iter()
        .find(|cr| cr.marker_surface == "と")
        .expect("缺少引用「と」格关系");
    assert_eq!(quote_case.role, BasicArgumentRole::QuoteComplement);
}

#[test]
fn l7_derives_modifications_coordination_compound_case_override_and_inversion_block() {
    // 1. 「基本的な知識と豊富な経験を通じて広がる。」：
    //    CopulaAttributive(な) + CoordinationPhrase(NOUN) + CompoundCase(を通じて -> CompoundOblique 覆写 obj)
    let text = "基本的な知識と豊富な経験を通じて広がる。";
    let ginza = build_ginza_artifact(
        text,
        vec![
            tok_node(
                text,
                "t0",
                [0, 3],
                json!({"pos": "ADJ", "tag": "名詞-普通名詞-形状詞可能", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t1",
                [3, 4],
                json!({"pos": "AUX", "tag": "助動詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t2",
                [4, 6],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t3",
                [6, 7],
                json!({"pos": "ADP", "tag": "助詞-格助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t4",
                [7, 9],
                json!({"pos": "ADJ", "tag": "形状詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t5",
                [9, 10],
                json!({"pos": "AUX", "tag": "助動詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t6",
                [10, 12],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                text,
                "t7",
                [12, 13],
                json!({"pos": "ADP", "tag": "助詞-格助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t8",
                [13, 15],
                json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "CONT"}),
            ),
            tok_node(
                text,
                "t9",
                [15, 16],
                json!({"pos": "SCONJ", "tag": "助詞-接続助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                text,
                "t10",
                [16, 19],
                json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "ROOT"}),
            ),
            tok_node(
                text,
                "t11",
                [19, 20],
                json!({"pos": "PUNCT", "tag": "補助記号-句点", "bunsetu_position": "NO_HEAD"}),
            ),
            span_node(
                text,
                "b0",
                NodeKind::Bunsetsu,
                vec![[0, 4]],
                Some("t0"),
                vec!["t0", "t1"],
                json!({}),
            ),
            span_node(
                text,
                "b1",
                NodeKind::Bunsetsu,
                vec![[4, 7]],
                Some("t2"),
                vec!["t2", "t3"],
                json!({}),
            ),
            span_node(
                text,
                "b2",
                NodeKind::Bunsetsu,
                vec![[7, 10]],
                Some("t4"),
                vec!["t4", "t5"],
                json!({}),
            ),
            span_node(
                text,
                "b3",
                NodeKind::Bunsetsu,
                vec![[10, 16]],
                Some("t6"),
                vec!["t6", "t7", "t8", "t9"],
                json!({}),
            ),
            span_node(
                text,
                "b4",
                NodeKind::Bunsetsu,
                vec![[16, 20]],
                Some("t10"),
                vec!["t10", "t11"],
                json!({}),
            ),
            span_node(
                text,
                "s0",
                NodeKind::Sentence,
                vec![[0, 20]],
                Some("t10"),
                vec![
                    "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10", "t11",
                ],
                json!({}),
            ),
        ],
        vec![
            dep_rel("r0", "t0", Some("t2"), "acl"),
            dep_rel("r1", "t1", Some("t0"), "aux"),
            dep_rel("r2", "t2", Some("t6"), "nmod"),
            dep_rel("r3", "t3", Some("t2"), "case"),
            dep_rel("r4", "t4", Some("t6"), "acl"),
            dep_rel("r5", "t5", Some("t4"), "aux"),
            // 复现 c01 误标：GiNZA 将「経験を通じて」标为 obj
            dep_rel("r6", "t6", Some("t10"), "obj"),
            dep_rel("r7", "t7", Some("t6"), "case"),
            dep_rel("r8", "t8", Some("t7"), "fixed"),
            dep_rel("r9", "t9", Some("t7"), "fixed"),
            dep_rel("r10", "t10", None, "ROOT"),
            dep_rel("r11", "t11", Some("t10"), "punct"),
        ],
    );

    let doc = unify_with_ginza(text, ginza);

    // 两处 CopulaAttributive 修饰关系
    let copula_mods: Vec<_> = doc
        .phrase
        .modifications
        .iter()
        .filter(|m| m.method == ModificationMethod::CopulaAttributive)
        .collect();
    assert_eq!(copula_mods.len(), 2, "{:?}", doc.phrase.modifications);

    // 整体并列体言词组「基本的な知識と豊富な経験」([0, 12]) -> NOUN
    let coord = doc
        .phrase
        .phrases
        .iter()
        .find(|p| p.kind == PhraseKind::CoordinationPhrase)
        .expect("缺少并列体言词组");
    assert_eq!(coord.char_range, [0, 12]);
    assert_eq!(coord.overall_identity.ud_pos, UdPos::Noun);

    // 复合助词「を通じて」角色由 obj 覆写为 CompoundOblique，且论元范围绑定到整个并列体言词组 [0, 12]
    let comp_case = doc
        .phrase
        .case_relations
        .iter()
        .find(|cr| cr.marker_kind == BasicCaseMarkerKind::CompoundCase)
        .expect("缺少复合助词格关系");
    assert_eq!(comp_case.marker_surface, "を通じて");
    assert_eq!(comp_case.role, BasicArgumentRole::CompoundOblique);
    assert_eq!(comp_case.argument_char_range, [0, 12]);
    assert!(comp_case
        .evidence
        .iter()
        .any(|e| e == "override_compound_case_obj"));

    // 2. 口语倒装与呼语阻断（「いいねえ、凍らせる系。」中前项带终助词+顿号，禁止闭合为连体 NominalPhrase）
    let inv_text = "いいねえ、凍らせる系。";
    let inv_ginza = build_ginza_artifact(
        inv_text,
        vec![
            tok_node(
                inv_text,
                "t0",
                [0, 2],
                json!({"pos": "ADJ", "tag": "形容詞-非自立可能", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                inv_text,
                "t1",
                [2, 4],
                json!({"pos": "PART", "tag": "助詞-終助詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                inv_text,
                "t2",
                [4, 5],
                json!({"pos": "PUNCT", "tag": "補助記号-読点", "bunsetu_position": "NO_HEAD"}),
            ),
            tok_node(
                inv_text,
                "t3",
                [5, 8],
                json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "SEM_HEAD"}),
            ),
            tok_node(
                inv_text,
                "t4",
                [8, 9],
                json!({"pos": "AUX", "tag": "助動詞", "bunsetu_position": "SYN_HEAD"}),
            ),
            tok_node(
                inv_text,
                "t5",
                [9, 10],
                json!({"pos": "NOUN", "tag": "名詞-普通名詞-一般", "bunsetu_position": "ROOT"}),
            ),
            tok_node(
                inv_text,
                "t6",
                [10, 11],
                json!({"pos": "PUNCT", "tag": "補助記号-句点", "bunsetu_position": "NO_HEAD"}),
            ),
            span_node(
                inv_text,
                "b0",
                NodeKind::Bunsetsu,
                vec![[0, 5]],
                Some("t0"),
                vec!["t0", "t1", "t2"],
                json!({}),
            ),
            span_node(
                inv_text,
                "b1",
                NodeKind::Bunsetsu,
                vec![[5, 9]],
                Some("t3"),
                vec!["t3", "t4"],
                json!({}),
            ),
            span_node(
                inv_text,
                "b2",
                NodeKind::Bunsetsu,
                vec![[9, 11]],
                Some("t5"),
                vec!["t5", "t6"],
                json!({}),
            ),
            span_node(
                inv_text,
                "s0",
                NodeKind::Sentence,
                vec![[0, 11]],
                Some("t5"),
                vec!["t0", "t1", "t2", "t3", "t4", "t5", "t6"],
                json!({}),
            ),
        ],
        vec![
            // 复现 novel-23 错误：いい以 acl 挂向右侧体言 系
            dep_rel("r0", "t0", Some("t5"), "acl"),
            dep_rel("r1", "t1", Some("t0"), "mark"),
            dep_rel("r2", "t2", Some("t0"), "punct"),
            dep_rel("r3", "t3", Some("t5"), "acl"),
            dep_rel("r4", "t4", Some("t3"), "aux"),
            dep_rel("r5", "t5", None, "ROOT"),
            dep_rel("r6", "t6", Some("t5"), "punct"),
        ],
    );
    let inv_doc = unify_with_ginza(inv_text, inv_ginza);
    assert!(
        !inv_doc
            .phrase
            .modifications
            .iter()
            .any(|m| m.modifier_range == [0, 5] && m.head_range == [9, 10]),
        "终助词+顿号后的口语倒装不得建立连体修饰关系"
    );
    assert!(
        inv_doc
            .phrase
            .phrases
            .iter()
            .any(|p| p.char_range == [9, 10] && p.status == AnalysisStatus::Candidate),
        "右侧体言应标记为 Candidate 候选"
    );
}

#[test]
fn l7_live_ginza_end_to_end_verification() {
    let python = readux_nlp::sources::resolve_dev_resource(
        &repo_root(),
        Some("READUX_GINZA_PYTHON"),
        &[
            "experiments/ginza311/Scripts/python.exe",
            "experiments/ginza311/bin/python",
        ],
    );
    if !python.is_file() {
        return;
    }
    let svc = service();

    let enrich_and_targets = |text: &str| -> (UnifiedDocument, Value) {
        let base = svc.dispatch(Request::Analyze {
            text: text.into(),
            register: Register::Cwj,
        });
        let base_doc = base.result.expect("基础分析失败");
        let id = base_doc["id"].as_str().unwrap().to_owned();
        let enriched = svc.dispatch(Request::Enrich { analysis_id: id });
        let payload = enriched.result.expect("GiNZA Enrich 失败");
        let doc: UnifiedDocument = serde_json::from_value(payload["document"].clone()).unwrap();
        let targets = svc
            .dispatch(Request::LookupTargets {
                analysis_id: doc.id.clone(),
                range: [0, doc.characters],
            })
            .result
            .expect("LookupTargets 失败");
        (doc, targets)
    };

    // 1. 接头辞构词 + BasicPhrase + 阻断「とご」
    let (doc1, targets1) =
        enrich_and_targets("専門家からお墨付きをもらった。お手紙とご連絡もいただいた。");
    assert!(
        doc1.external_sources
            .iter()
            .any(|s| s.provider.id == "ginza"
                && s.nodes.iter().any(|n| n.kind == NodeKind::BasicPhrase)),
        "真实 GiNZA 适配器应输出 BasicPhrase 节点"
    );
    let outer1 = targets1["outer_targets"].as_array().unwrap();
    let surfaces1: Vec<&str> = outer1
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        !surfaces1.contains(&"とご"),
        "禁止跨界拼接 とご: {surfaces1:?}"
    );
    let osumitsuki = outer1.iter().find(|t| t["surface"] == "お墨付き").unwrap();
    assert_eq!(osumitsuki["pos_evidence"][0].as_str(), Some("名詞"));

    // 2. 双层 pos_/tag_ 交叉纠偏 + 接尾辞派生（「対戦中」「基本的」）
    let (doc2, targets2) = enrich_and_targets("今は対戦中なので、基本的な説明だけ行う。");
    let taisenchuu_wf = doc2
        .phrase
        .word_formations
        .iter()
        .find(|wf| {
            doc2.text
                .chars()
                .skip(wf.char_range[0])
                .take(wf.char_range[1] - wf.char_range[0])
                .collect::<String>()
                == "対戦中"
        })
        .expect("真实 GiNZA 下应推导出 対戦中");
    assert_eq!(taisenchuu_wf.overall_identity.ud_pos, UdPos::Noun);
    assert_eq!(
        taisenchuu_wf.overall_identity.subkind.as_deref(),
        Some("adverbial")
    );
    let outer2: Vec<&str> = targets2["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer2.contains(&"対戦中"),
        "対戦中应保持整体查词目标: {outer2:?}"
    );
    assert!(
        doc2.morphology
            .chains
            .iter()
            .any(|c| c.surface_form == "基本的な"
                && c.operators.iter().any(|op| op.kind == "attributive_na")),
        "真实 GiNZA 下「基本的な」应在 L4 连成完整链"
    );

    // 3. 话语接续词「だから」与提示助词「試合は」
    let (doc3, targets3) = enrich_and_targets("雨が降った。だから、試合は中止になった。");
    let outer3: Vec<&str> = targets3["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer3.contains(&"だから"),
        "真实 GiNZA 下 だから 应进入 outer_targets: {outer3:?}"
    );
    assert!(doc3.phrase.token_identities.iter().any(|ti| {
        doc3.morphemes[ti.morpheme_index].surface == "は"
            && ti.identity.ud_pos == UdPos::Adp
            && ti.identity.subkind.as_deref() == Some("topic_focus")
    }));

    // 4. 复合助词「を通じて」角色覆写为 CompoundOblique
    let (doc4, _) = enrich_and_targets("彼にとっては、その経験を通じて視野が広がった。");
    let tsuujite = doc4
        .phrase
        .case_relations
        .iter()
        .find(|cr| cr.marker_surface == "を通じて")
        .expect("真实 GiNZA 下缺少 を通じて 格关系");
    assert_eq!(tsuujite.marker_kind, BasicCaseMarkerKind::CompoundCase);
    assert_eq!(tsuujite.role, BasicArgumentRole::CompoundOblique);

    // 5. 三级 sub_tokens 与复合名词（「線状降水帯」「自動翻訳システム」）
    let (doc5, targets5) =
        enrich_and_targets("開発チームは線状降水帯と自動翻訳システムを確認する。");
    let senjou_wf = doc5
        .phrase
        .word_formations
        .iter()
        .find(|wf| {
            doc5.text
                .chars()
                .skip(wf.char_range[0])
                .take(wf.char_range[1] - wf.char_range[0])
                .collect::<String>()
                == "線状降水帯"
        })
        .expect("缺少 線状降水帯 构词单元");
    assert_eq!(senjou_wf.overall_identity.ud_pos, UdPos::Noun);
    assert!(
        senjou_wf.sub_token_levels.len() >= 2,
        "線状降水帯应保留 B/A 两级子词范围: {:?}",
        senjou_wf.sub_token_levels
    );
    let inner5: Vec<&str> = targets5["inner_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        inner5.contains(&"降水帯"),
        "B 级子词「降水帯」应作为内部查词目标暴露: {inner5:?}"
    );

    // 6. 含动词 compound 审查拆分（「投げ出すわけにはいかないが、」）
    let (doc6, _) = enrich_and_targets(
        "引き受けた以上、途中で投げ出すわけにはいかないが、必ず成功するとは限らない。",
    );
    assert!(
        doc6.phrase.bunsetsu.iter().any(|b| {
            b.adjustments
                .iter()
                .any(|a| a == "split_verb_compound_formal_noun")
        }),
        "真实 GiNZA 下「投げ出すわけにはいかないが、」应触发含动词 compound 拆分: {:?}",
        doc6.phrase
            .bunsetsu
            .iter()
            .map(|b| (
                doc6.text
                    .chars()
                    .skip(b.char_range[0])
                    .take(b.char_range[1] - b.char_range[0])
                    .collect::<String>(),
                &b.adjustments
            ))
            .collect::<Vec<_>>()
    );

    // 7. 口语「って」（UniDic 助動詞/つう 纠偏 -> appositive_tte / AppositiveToiu / QuoteComplement）
    let (doc7a, targets7a) = enrich_and_targets("てか、史上最強の顔面って感じだけど。");
    assert!(
        doc7a.phrase.token_identities.iter().any(|ti| {
            doc7a.morphemes[ti.morpheme_index].surface == "って"
                && ti.identity.ud_pos == UdPos::Adp
                && ti.identity.subkind.as_deref() == Some("appositive_tte")
        }),
        "「顔面って感じ」中的「って」应识别为 Adp(appositive_tte): {:?}",
        doc7a
            .phrase
            .token_identities
            .iter()
            .map(|ti| (&doc7a.morphemes[ti.morpheme_index].surface, &ti.identity))
            .collect::<Vec<_>>()
    );
    assert!(
        doc7a
            .phrase
            .modifications
            .iter()
            .any(|m| m.method == ModificationMethod::AppositiveToiu),
        "「顔面って感じ」应建立 AppositiveToiu 同位修饰: {:?}",
        doc7a.phrase.modifications
    );
    let outer7a: Vec<&str> = targets7a["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    if readux_pack::is_full_tier_active() {
        assert!(
            outer7a.contains(&"てか") && outer7a.contains(&"って"),
            "「てか」「って」应进入 outer_targets: {outer7a:?}"
        );
    } else {
        assert!(
            outer7a.contains(&"って"),
            "「って」应进入 outer_targets: {outer7a:?}"
        );
    }

    let (doc7b, _) = enrich_and_targets("「友達になろう」って言ってくれた。");
    assert!(
        doc7b.phrase.case_relations.iter().any(|cr| {
            cr.marker_surface == "って" && cr.role == BasicArgumentRole::QuoteComplement
        }),
        "「〜って言ってくれた」应识别 QuoteComplement 引用补语: {:?}",
        doc7b.phrase.case_relations
    );

    // 8. 口语话语接续词不得被 L4 活用链或 fixed 分组误吞
    let discourse_cases: &[(&str, &str)] = if readux_pack::is_full_tier_active() {
        &[
            ("だってこのままじゃだめだ。", "だって"),
            ("だったら仕方ない。", "だったら"),
            ("だけどさ、そうかもだけど。", "だけどさ"),
            ("だが、こう思うときもある。", "だが"),
            ("なのに、真唯は意外そうだった。", "なのに"),
            ("なので、きょうは紗月さんに任せる。", "なので"),
        ]
    } else {
        &[
            ("だが、こう思うときもある。", "だが"),
            ("なので、きょうは紗月さんに任せる。", "なので"),
        ]
    };
    for &(sent, marker) in discourse_cases {
        let (_, tgts) = enrich_and_targets(sent);
        let outer: Vec<&str> = tgts["outer_targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["surface"].as_str())
            .collect();
        assert!(
            outer.contains(&marker),
            "句首话语接续「{marker}」应进入 outer_targets: {outer:?}"
        );
    }

    // 9. 复合敬语链、缩约 ていく/てしまう 及口语 じゃない
    let (doc9a, targets9a) = enrich_and_targets("付き合いさせていただいております。");
    assert!(
        doc9a.morphology.chains.iter().any(|c| {
            c.surface_form == "付き合いさせて"
                && c.operators.iter().any(|op| op.kind == "causative")
                && c.operators.iter().any(|op| op.kind == "te_connection")
        }),
        "「付き合いさせて」应从 連用形-一般 接续使役与 て 形: {:?}",
        doc9a
            .morphology
            .chains
            .iter()
            .map(|c| (&c.surface_form, &c.role))
            .collect::<Vec<_>>()
    );
    let outer9a: Vec<&str> = targets9a["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    if readux_pack::is_full_tier_active() {
        assert_eq!(outer9a, vec!["付き合い"]);

        let (doc9b, targets9b) = enrich_and_targets("漂白されてっちゃう。");
        assert!(
            doc9b
                .morphology
                .chains
                .iter()
                .any(|c| c.operators.iter().any(|op| op.kind == "contracted_te_iku")),
            "「漂白されてっちゃう」应识别 contracted_te_iku 算子"
        );
        assert!(
            doc9b.morphology.chains.iter().any(|c| c
                .operators
                .iter()
                .any(|op| op.kind == "contracted_te_shimau")),
            "「漂白されてっちゃう」应串联 contracted_te_shimau 算子"
        );
        let outer9b: Vec<&str> = targets9b["outer_targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["surface"].as_str())
            .collect();
        assert_eq!(outer9b, vec!["漂白さ"]);
    }

    let (doc9c, _) = enrich_and_targets("わたし、やばじゃない？");
    assert!(
        doc9c.morphology.chains.iter().any(|c| {
            c.surface_form == "やばじゃない" && c.operators.iter().any(|op| op.kind == "negative")
        }),
        "口语「やばじゃない」应在 L4 合并为否定链"
    );

    // 10. 孤立功能链（无词汇父链）不得整体落入 excluded_ranges（依赖 insertion 算子，属全量包）
    if readux_pack::is_full_tier_active() {
        let (_, targets10a) = enrich_and_targets("月からでも肉眼で見つけられる。");
        let outer10a: Vec<&str> = targets10a["outer_targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["surface"].as_str())
            .collect();
        assert!(
            outer10a.contains(&"でも"),
            "孤立「でも」应保留为 outer_target: {outer10a:?}"
        );

        let (_, targets10b) = enrich_and_targets("怒るでもなく、泣くでもなく。");
        let outer10b: Vec<&str> = targets10b["outer_targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["surface"].as_str())
            .collect();
        assert!(
            outer10b.contains(&"でもなく"),
            "孤立「でもなく」应保留为 outer_target: {outer10b:?}"
        );

        let (_, targets10c) = enrich_and_targets("『親友』だったんだな。");
        let outer10c: Vec<&str> = targets10c["outer_targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["surface"].as_str())
            .collect();
        assert!(
            outer10c.contains(&"だっ") && outer10c.contains(&"た") && outer10c.contains(&"んだ"),
            "引号后的孤立「だったんだ」不应被排除成死区: {outer10c:?}"
        );
    }

    // 11. 動詞連用形＋名詞 复合名词（居場所、買い物/食べ物）与形容词连用中止「なく、」
    let (doc11, targets11) = enrich_and_targets(
        "友達付き合いでやらかしちゃったせいで、学校に居場所がなく、ぼっちまっしぐら。",
    );
    let slice_chars = |range: [usize; 2]| -> String {
        doc11
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    let wf_surfaces11: Vec<String> = doc11
        .phrase
        .word_formations
        .iter()
        .map(|wf| slice_chars(wf.char_range))
        .collect();
    assert!(
        wf_surfaces11.iter().any(|s| s == "居場所"),
        "「居場所」应保留为复合名词 WordFormationUnit: {wf_surfaces11:?}"
    );
    assert!(
        wf_surfaces11.iter().any(|s| s == "ぼっちまっしぐら"),
        "「ぼっちまっしぐら」应保留为复合名词 WordFormationUnit: {wf_surfaces11:?}"
    );

    let naku_b = doc11
        .phrase
        .bunsetsu
        .iter()
        .find(|b| slice_chars(b.char_range) == "なく、")
        .expect("缺少「なく、」文节");
    assert!(naku_b.is_predicate, "连用中止「なく、」应判为谓语");
    assert_eq!(
        naku_b.dep_label.as_deref(),
        Some("advcl"),
        "连用中止「なく、」依存标签应修正为 advcl: {:?}",
        naku_b
    );

    let ibasho_b = doc11
        .phrase
        .bunsetsu
        .iter()
        .find(|b| slice_chars(b.char_range) == "居場所が")
        .expect("「居場所が」应合并为单一文节");
    assert_eq!(slice_chars(ibasho_b.head_morpheme_range), "居場所");

    assert!(
        doc11.phrase.clauses.iter().all(|c| !c
            .text_ranges
            .iter()
            .any(|&r| slice_chars(r).ends_with("学校に居"))),
        "不应再切出畸形小句「せいで、学校に居」: {:?}",
        doc11.phrase.clauses
    );

    for (arg_surface, expected_role) in [
        ("友達付き合い", BasicArgumentRole::Oblique),
        ("学校", BasicArgumentRole::IndirectTarget),
        ("居場所", BasicArgumentRole::Subject),
    ] {
        let cr = doc11
            .phrase
            .case_relations
            .iter()
            .find(|cr| slice_chars(cr.argument_char_range).contains(arg_surface))
            .unwrap_or_else(|| {
                panic!(
                    "缺少「{arg_surface}」格关系: {:?}",
                    doc11.phrase.case_relations
                )
            });
        assert_eq!(cr.role, expected_role);
        if arg_surface != "友達付き合い" {
            assert_eq!(
                cr.predicate_bunsetsu_id.as_deref(),
                Some(naku_b.id.as_str()),
                "「{arg_surface}」的谓语应指向「なく、」"
            );
        }
    }

    let outer11: Vec<&str> = targets11["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer11.contains(&"居場所"),
        "查词外层目标应包含完整「居場所」: {outer11:?}"
    );

    // 12. L4 补助用言子链（「進んで + ゆく。」）并回主谓语文节并继承 ROOT（te_yuku 属全量包）
    if readux_pack::is_full_tier_active() {
        let (doc12, _) = enrich_and_targets("廊下を早歩きで進んでゆく。");
        let slice12 = |range: [usize; 2]| -> String {
            doc12
                .text
                .chars()
                .skip(range[0])
                .take(range[1] - range[0])
                .collect()
        };
        let susunde_yuku = doc12
            .phrase
            .bunsetsu
            .iter()
            .find(|b| slice12(b.char_range) == "進んでゆく。")
            .expect("「進んで」与「ゆく。」应合并为单一文节「進んでゆく。」");
        assert_eq!(slice12(susunde_yuku.head_morpheme_range), "進ん");
        assert!(
            susunde_yuku.is_predicate,
            "合并后的「進んでゆく。」应判为谓语"
        );
        assert_eq!(
            susunde_yuku.dep_label.as_deref(),
            Some("ROOT"),
            "合并后的「進んでゆく。」应从补助用言继承 ROOT: {:?}",
            susunde_yuku
        );
        assert!(
            !doc12
                .phrase
                .modifications
                .iter()
                .any(|m| slice12(m.modifier_range) == "進んで"),
            "不应再保留「進んで -> ゆく」的修饰箭头: {:?}",
            doc12.phrase.modifications
        );
    }

    // 13. 名词化论元/主题从句（「スカートがめくれるのも構わず」）不重复切出双层状语从句，并扩展完整 NominalizedPhrase
    let (doc13, _) =
        enrich_and_targets("スカートがめくれるのも構わず駆け足で階段を一足飛びに昇った。");
    let slice13 = |range: [usize; 2]| -> String {
        doc13
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    let adv_clauses13: Vec<Vec<String>> = doc13
        .phrase
        .clauses
        .iter()
        .filter(|c| c.kind == ClauseKind::Adverbial)
        .map(|c| c.text_ranges.iter().map(|&r| slice13(r)).collect())
        .collect();
    assert_eq!(
        adv_clauses13,
        vec![vec!["スカートがめくれるのも構わず".to_string()]],
        "「めくれるのも」应并入「構わず」，只保留单一状语从句: {:?}",
        adv_clauses13
    );
    let nom_phrase13 = doc13
        .phrase
        .phrases
        .iter()
        .find(|p| p.kind == PhraseKind::NominalizedPhrase)
        .expect("应生成完整 NominalizedPhrase");
    assert_eq!(slice13(nom_phrase13.char_range), "スカートがめくれるの");

    // 14. 复合专名（如「王塚真唯」）含 UniDic 误标副词/接续词用字时，仍整合为 PROPN WordFormationUnit 与单一 outer_target，子字归入 inner_targets
    let (doc14, targets14) = enrich_and_targets(
        "その中のひとり、我が校のトップスターである王《オウ》塚《ヅカ》真《マ》唯《イ》とだけは決して目を合わせないようにして、手を上げる。",
    );
    let slice14 = |range: [usize; 2]| -> String {
        doc14
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    let name_wf14 = doc14
        .phrase
        .word_formations
        .iter()
        .find(|wf| slice14(wf.char_range) == "王塚真唯")
        .expect("「王塚真唯」应产出完整 WordFormationUnit");
    assert_eq!(name_wf14.overall_identity.ud_pos, UdPos::Propn);

    let name_b14 = doc14
        .phrase
        .bunsetsu
        .iter()
        .find(|b| slice14(b.head_morpheme_range) == "王塚真唯")
        .expect("「王塚真唯とだけは」主辞范围应覆盖王塚真唯");
    assert_eq!(name_b14.head_identity.ud_pos, UdPos::Propn);

    let outer14: Vec<&str> = targets14["outer_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        outer14.contains(&"王塚真唯"),
        "查词外层目标应整合为完整「王塚真唯」: {outer14:?}"
    );
    assert!(
        !outer14.contains(&"真") && !outer14.contains(&"唯"),
        "「真」「唯」不应再作为独立 outer_target 拆出: {outer14:?}"
    );
    let inner14: Vec<&str> = targets14["inner_targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["surface"].as_str())
        .collect();
    assert!(
        inner14.contains(&"真") && inner14.contains(&"唯"),
        "「真」「唯」应归入 inner_targets 作为内部组分: {inner14:?}"
    );

    // 15–19：宪法文言与全量复合助词/正字法词表回归，在全量包回归中完整执行
    if !readux_pack::is_full_tier_active() {
        return;
    }

    // 15. 第九条：连体复合助词「による」、句首「第九条」不掉入连体从句、「と/又は」邻近并列链及完整并列词组闭合
    let (doc15, _) = enrich_and_targets(
        "第九条　日本国民は、正義と秩序を基調とする国際平和を誠実に希求し、国権の発動たる戦争と、武力による威嚇又は武力の行使は、国際紛争を解決する手段としては、永久にこれを放棄する。",
    );
    let slice15 = |range: [usize; 2]| -> String {
        doc15
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    assert!(
        !doc15
            .phrase
            .case_relations
            .iter()
            .any(|cr| cr.marker_surface == "による"),
        "「武力による」不应被挂入 BasicCaseRelation: {:?}",
        doc15.phrase.case_relations
    );
    let mod_niyoru = doc15
        .phrase
        .modifications
        .iter()
        .find(|m| m.marker_surface.as_deref() == Some("による"))
        .expect("「武力による」应生成 CaseAttributive 修饰关系");
    assert_eq!(mod_niyoru.method, ModificationMethod::CaseAttributive);
    assert_eq!(slice15(mod_niyoru.head_range), "威嚇");
    assert!(
        !doc15
            .phrase
            .clauses
            .iter()
            .filter(|c| c.kind == ClauseKind::Adnominal)
            .any(|c| c.text_ranges.iter().any(|&r| slice15(r).contains("第九条"))),
        "句首「第九条」不应被吸收进连体从句: {:?}",
        doc15.phrase.clauses
    );
    let coord_ph15 = doc15
        .phrase
        .phrases
        .iter()
        .filter(|p| p.kind == PhraseKind::CoordinationPhrase)
        .map(|p| slice15(p.char_range))
        .collect::<Vec<_>>();
    assert!(
        coord_ph15.iter().any(|s| s == "正義と秩序"),
        "「正義と秩序」应形成并列词组: {coord_ph15:?}"
    );
    assert!(
        coord_ph15
            .iter()
            .any(|s| s == "国権の発動たる戦争と、武力による威嚇又は武力の行使"),
        "「国権の発動たる戦争と、武力による威嚇又は武力の行使」应完整闭合无断口: {coord_ph15:?}"
    );
    let coord_edges15: Vec<(String, String, Option<String>)> = doc15
        .phrase
        .coordinations
        .iter()
        .map(|c| {
            let l = doc15
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.id == c.left_bunsetsu_id)
                .unwrap();
            let r = doc15
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.id == c.right_bunsetsu_id)
                .unwrap();
            (
                slice15(l.char_range),
                slice15(r.char_range),
                c.marker_surface.clone(),
            )
        })
        .collect();
    assert!(
        coord_edges15
            .iter()
            .any(|(l, r, m)| l == "正義と" && r == "秩序を" && m.as_deref() == Some("と")),
        "「正義と -> 秩序を」应产出邻近并列链接: {coord_edges15:?}"
    );
    assert!(
        coord_edges15
            .iter()
            .any(|(l, r, m)| l == "戦争と、" && r == "威嚇" && m.as_deref() == Some("と"))
            && coord_edges15
                .iter()
                .any(|(l, r, _)| l == "威嚇" && r == "又は")
            && coord_edges15
                .iter()
                .any(|(l, r, _)| l == "又は" && r == "行使は、"),
        "「戦争と、-> 威嚇 -> 又は -> 行使は、」应产出相邻并列链接: {coord_edges15:?}"
    );

    // 16. 前文：「諸国民との」「協和による」与「わが国全土にわたつて自由のもたらす恵沢」
    let (doc16, _) = enrich_and_targets(
        "諸国民との協和による成果と、わが国全土にわたつて自由のもたらす恵沢を確保し、政府の行為によつて再び戦争の惨禍が起ることのないやうにすることを決意し、ここに主権が国民に存することを宣言し、この憲法を確定する。",
    );
    let slice16 = |range: [usize; 2]| -> String {
        doc16
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    assert!(
        doc16.phrase.modifications.iter().any(|m| {
            m.method == ModificationMethod::CaseAttributive
                && m.marker_surface.as_deref() == Some("との")
                && slice16(m.head_range) == "協和"
        }),
        "「諸国民との」应跨 token 对齐并产出 CaseAttributive(との -> 協和): {:?}",
        doc16.phrase.modifications
    );
    assert!(
        doc16.phrase.modifications.iter().any(|m| {
            m.method == ModificationMethod::CaseAttributive
                && m.marker_surface.as_deref() == Some("による")
                && slice16(m.head_range) == "成果"
        }),
        "「協和による」应产出 CaseAttributive(による -> 成果): {:?}",
        doc16.phrase.modifications
    );
    assert!(
        !doc16
            .phrase
            .case_relations
            .iter()
            .any(|cr| matches!(cr.marker_surface.as_str(), "との" | "による")),
        "「との」「による」不应降级为 BasicCaseRelation: {:?}",
        doc16.phrase.case_relations
    );
    let keitaku_phrases: Vec<String> = doc16
        .phrase
        .phrases
        .iter()
        .filter(|p| slice16(p.char_range).contains("恵沢"))
        .map(|p| slice16(p.char_range))
        .collect();
    assert!(
        keitaku_phrases
            .iter()
            .any(|s| s.contains("わが国全土にわたつて自由のもたらす恵沢")),
        "「恵沢」词组闭合应包含「わが国全土にわたつて」子从句: {keitaku_phrases:?}"
    );

    // 17. 前文二：连体从句不越过顿号状语分句「維持し、」回溯至句首
    let (doc17, _) = enrich_and_targets(
        "平和を維持し、専制と隷従、圧迫と偏狭を地上から永遠に除去しようと努めてゐる国際社会において、名誉ある地位を占めたいと思ふ。",
    );
    let slice17 = |range: [usize; 2]| -> String {
        doc17
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    let tsutometeiru_mod = doc17
        .phrase
        .modifications
        .iter()
        .find(|m| {
            m.method == ModificationMethod::AdnominalClause
                && slice17(m.modifier_range).contains("努めてゐる")
        })
        .expect("应存在「努めてゐる -> 国際社会」连体修饰");
    let tsutome_full: String = tsutometeiru_mod
        .modifier_constituent_ranges
        .iter()
        .map(|&r| slice17(r))
        .collect();
    assert!(
        !tsutome_full.contains("平和を維持し"),
        "连体修饰展开不应越过顿号吞并「平和を維持し、」: {tsutome_full}"
    );

    // 18. 前文「であり、」纠偏为 advcl，且第十三条外层主题「権利については、」从 acl 迁往外层宿主谓语
    let (doc18, _) = enrich_and_targets(
        "これは人類普遍の原理であり、この憲法は、かかる原理に基くものである。すべて国民は、個人として尊重される。生命、自由及び幸福追求に対する国民の権利については、公共の福祉に反しない限り、立法その他の国政の上で、最大の尊重を必要とする。",
    );
    let slice18 = |range: [usize; 2]| -> String {
        doc18
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    assert!(
        !doc18
            .phrase
            .clauses
            .iter()
            .filter(|c| c.kind == ClauseKind::Adnominal)
            .any(|c| c.text_ranges.iter().any(|&r| {
                let s = slice18(r);
                s.contains("これは") || s.contains("権利については")
            })),
        "「これは」与「権利については、」不应被归入连体修饰从句: {:?}",
        doc18.phrase.clauses
    );
    assert!(
        doc18.phrase.modifications.iter().any(|m| {
            m.method == ModificationMethod::CaseAttributive
                && m.marker_surface.as_deref() == Some("に対する")
                && slice18(m.head_range) == "権利"
        }),
        "「幸福追求に対する」应为 CaseAttributive(に対する -> 権利): {:?}",
        doc18.phrase.modifications
    );
    let kenri_topic = doc18
        .phrase
        .case_relations
        .iter()
        .find(|cr| slice18(cr.argument_char_range).contains("権利"))
        .expect("「権利については、」应保留为论元格关系");
    assert_eq!(kenri_topic.role, BasicArgumentRole::CompoundOblique);
    assert_eq!(kenri_topic.marker_surface, "については");
    let kenri_pred = kenri_topic
        .predicate_bunsetsu_id
        .as_deref()
        .and_then(|id| doc18.phrase.bunsetsu.iter().find(|b| b.id == id))
        .map(|b| slice18(b.char_range))
        .unwrap_or_default();
    assert!(
        kenri_topic
            .evidence
            .iter()
            .any(|e| e == "repaired_by:topic_out_of_acl")
            && kenri_pred.contains("する"),
        "「権利については、」目标谓语应外迁至「必要とする」而非「反しない」: {kenri_topic:?} -> {kenri_pred}"
    );

    // 19. 第九十六条：「特別の」不判为伪谓语，且「又は」正确连接至右并列中心「投票」
    let (doc19, _) = enrich_and_targets(
        "国民が承認するには、特別の国民投票又は国会の定める選挙の際に行われる投票において、その過半数の賛成を必要とする。",
    );
    let slice19 = |range: [usize; 2]| -> String {
        doc19
            .text
            .chars()
            .skip(range[0])
            .take(range[1] - range[0])
            .collect()
    };
    let tokubetsu_b = doc19
        .phrase
        .bunsetsu
        .iter()
        .find(|b| slice19(b.char_range) == "特別の")
        .expect("应存在「特別の」文节");
    assert!(!tokubetsu_b.is_predicate, "「特別の」不应被判为谓语");
    let coord_phrases19: Vec<String> = doc19
        .phrase
        .phrases
        .iter()
        .filter(|p| p.kind == PhraseKind::CoordinationPhrase)
        .map(|p| slice19(p.char_range))
        .collect();
    assert!(
        !coord_phrases19.is_empty()
            && !coord_phrases19.iter().any(|s| s == "特別の国民投票又は国会")
            && coord_phrases19.iter().any(|s| {
                s == "特別の国民投票又は国会の定める選挙"
                    || s == "特別の国民投票又は国会の定める選挙の際に行われる投票"
            }),
        "第九十六条并列词组不应截断在「国会」，应延伸至右并列中心「選挙」或「投票」: {coord_phrases19:?}"
    );
    assert!(
        doc19.phrase.coordinations.iter().any(|c| {
            let l = doc19
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.id == c.left_bunsetsu_id)
                .unwrap();
            let r = doc19
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.id == c.right_bunsetsu_id)
                .unwrap();
            slice19(l.char_range) == "国民投票" && slice19(r.char_range) == "又は"
        }),
        "第九十六条应产出「国民投票 -> 又は」相邻并列链接: {:?}",
        doc19.phrase.coordinations
    );
}
