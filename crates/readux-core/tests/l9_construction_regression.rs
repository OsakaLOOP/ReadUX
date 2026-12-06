//! L9 构式识别与统一复句关系层真实 UniDic 端到端回归测试。
use readux_core::analysis::{AnalysisService, Request, ResourcePaths};
use readux_nlp::{
    construction::ClauseRelationKind,
    model::{Register, UnifiedDocument},
};
use std::{collections::HashSet, path::PathBuf};

fn analyze(service: &AnalysisService, text: &str) -> UnifiedDocument {
    let response = service.dispatch(Request::Analyze {
        text: text.into(),
        register: Register::Cwj,
    });
    assert!(response.error.is_none(), "{:?}", response.error);
    serde_json::from_value(response.result.unwrap()).unwrap()
}

#[test]
fn l9_quotation_wake_and_formal_noun_semantics_end_to_end() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 「というわけではない」一体化吸收，不得拆分为「という」+「わけではない」
    let doc_wake = analyze(&service, "失敗したというわけではないが、まだ改善の余地がある。");
    let wake_hit = doc_wake
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g3.wake_dewa_nai")
        .expect("应命中 g3.wake_dewa_nai");
    assert!(
        wake_hit.variant_ids.iter().any(|v| v == "quotative_toiu"),
        "というわけではない 应携带 quotative_toiu 变体标识：{:?}",
        wake_hit.variant_ids
    );
    assert!(
        !doc_wake
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g5.toiu_adnominal" && o.superseded_by_occurrence_id.is_none()),
        "というわけではない 不得产生碎片 g5.toiu_adnominal"
    );

    // 2. 成对引号域前接：「…」という / 「…」とのことだ
    let doc_quote = analyze(&service, "「明日出発する」という連絡があり、「準備は整った」とのことだ。");
    let toiu_hit = doc_quote
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g5.toiu_adnominal")
        .expect("应命中带引号的 g5.toiu_adnominal");
    let ant = toiu_hit
        .slots
        .iter()
        .find(|s| s.name == "antecedent")
        .expect("应绑定引号域 antecedent");
    assert_eq!(ant.surface, "「明日出発する」");
    assert!(
        doc_quote
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g3.tono_koto_da"),
        "应命中带引号的 g3.tono_koto_da"
    );

    // 3. 「ところだ」三体貌分义（辞书形 / ている / た形）
    let doc_tokoro = analyze(
        &service,
        "今から出かけるところだ。今報告書を書いているところだ。ちょうど食べ終えたところだ。",
    );
    let senses: HashSet<&str> = doc_tokoro
        .construction
        .occurrences
        .iter()
        .filter(|o| o.rule_id == "g3.tokoro_da")
        .filter_map(|o| o.resolved_sense_id.as_deref())
        .collect();
    assert!(senses.contains("about_to"), "应识别正要开始义：{senses:?}");
    assert!(senses.contains("in_progress"), "应识别正在进行义：{senses:?}");
    assert!(senses.contains("just_finished"), "应识别刚刚完成义：{senses:?}");
}

#[test]
fn l9_all_regression_cases_on_real_unidic() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../configs/unidic-nlp/constructions/source/regression/cases.json"
    ))
    .unwrap();
    let cases = raw["cases"].as_array().unwrap();

    let mut failures = Vec::new();
    for case in cases {
        let cid = case["id"].as_str().unwrap();
        let text = case["text"].as_str().unwrap();
        // 仅跳过强依赖 GiNZA 长距依存的旧复杂句子集标记（无 GiNZA 时本地文节无跨句依存）
        let doc = analyze(&service, text);
        let active_rules: HashSet<&str> = doc
            .construction
            .occurrences
            .iter()
            .filter(|o| o.superseded_by_occurrence_id.is_none())
            .map(|o| o.rule_id.as_str())
            .collect();
        let all_rules: HashSet<&str> = doc
            .construction
            .occurrences
            .iter()
            .map(|o| o.rule_id.as_str())
            .collect();

        let expect: Vec<&str> = case["expect_rules"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        let forbid: Vec<&str> = case["forbid_rules"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();

        let missing: Vec<&str> = expect
            .iter()
            .copied()
            .filter(|r| !all_rules.contains(r))
            .collect();
        let hit_forbid: Vec<&str> = forbid
            .iter()
            .copied()
            .filter(|r| active_rules.contains(r))
            .collect();
        if !missing.is_empty() || !hit_forbid.is_empty() {
            failures.push(format!(
                "[{cid}] {text}\n  missing={missing:?} forbid_hit={hit_forbid:?}\n  active={active_rules:?}\n  all={all_rules:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "L9 回归失败 {} / {} 项：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn l9_clause_relations_cover_constructions_and_l4_connectives() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    let doc = analyze(&service, "昨日はよく眠れなかったせいで頭が重い。雨が降ったにもかかわらず出かけた。");
    let kinds: HashSet<ClauseRelationKind> = doc
        .construction
        .clause_relations
        .iter()
        .map(|r| r.kind)
        .collect();
    assert!(kinds.contains(&ClauseRelationKind::Causal), "应包含因果理由：{kinds:?}");
    assert!(kinds.contains(&ClauseRelationKind::Concessive), "应包含逆接让步：{kinds:?}");
}

#[test]
fn l9_v3_unified_relations_morphology_groups_and_grammar_index() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    let doc = analyze(
        &service,
        "昨日は静かな日だった。雨が降っていたし、外には出なかった。",
    );
    assert_eq!(doc.construction.schema, readux_nlp::construction::SCHEMA);

    // 1. 子域 C：连续活用整行分组应识别「だった」「ていた」「なかった」且绝不屏蔽 L4 算子
    let mg_rules: HashSet<&str> = doc
        .construction
        .morphology_groups
        .iter()
        .map(|g| g.rule_id.as_str())
        .collect();
    assert!(
        mg_rules.contains("e1.copula_past") || mg_rules.contains("e1.te_ita") || mg_rules.contains("e1.negative_past"),
        "应识别高频连续活用组合：{mg_rules:?}"
    );
    let shadowed: HashSet<&str> = doc
        .construction
        .shadowed_l4_operator_ids
        .iter()
        .map(|s| s.as_str())
        .collect();
    for mg in &doc.construction.morphology_groups {
        assert!(!mg.encloses_operator_ids.is_empty());
        for op_id in &mg.encloses_operator_ids {
            assert!(
                !shadowed.contains(op_id.as_str()),
                "连续活用分组 {} 不得屏蔽内部 L4 算子 {op_id}",
                mg.rule_id
            );
        }
    }

    // 2. 子域 B & 统一索引：应产出句法关系解释并写入 grammar_index
    assert!(
        !doc.construction.relation_explanations.is_empty(),
        "应为句中有效句法边产出 RelationExplanation"
    );
    assert!(
        !doc.construction.grammar_index.is_empty(),
        "应构建统一词元级三角色 grammar_index"
    );
}
