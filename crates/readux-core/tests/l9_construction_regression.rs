//! L9 构式识别与统一复句关系层真实 UniDic 端到端回归测试。
use readux_construction::{
    construction::{self, ClauseRelationKind},
    model::UnifiedDocument,
};
use readux_core::analysis::{AnalysisService, Request, ResourcePaths};
use readux_nlp::model::Register;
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
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier L9 构式用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 「というわけではない」一体化吸收，不得拆分为「という」+「わけではない」
    let doc_wake = analyze(
        &service,
        "失敗したというわけではないが、まだ改善の余地がある。",
    );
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
    let doc_quote = analyze(
        &service,
        "「明日出発する」という連絡があり、「準備は整った」とのことだ。",
    );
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
    assert!(
        senses.contains("in_progress"),
        "应识别正在进行义：{senses:?}"
    );
    assert!(
        senses.contains("just_finished"),
        "应识别刚刚完成义：{senses:?}"
    );
}

#[test]
fn l9_all_regression_cases_on_real_unidic() {
    let Some(studio_dir) = std::env::var_os("READUX_STUDIO_DIR") else {
        eprintln!("跳过全量 L9 语料回归：未设置 READUX_STUDIO_DIR（请在私有仓回归 CI 中配合 READUX_KNOWLEDGE_PACK=dist/full.rkpack 运行）");
        return;
    };
    let cases_path = PathBuf::from(studio_dir)
        .join("knowledge/unidic-nlp/constructions/source/regression/cases.json");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));
    let raw: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&cases_path)
            .unwrap_or_else(|e| panic!("无法读取私有回归用例 {}: {e}", cases_path.display())),
    )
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
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier L9 复句关系用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    let doc = analyze(
        &service,
        "昨日はよく眠れなかったせいで頭が重い。雨が降ったにもかかわらず出かけた。",
    );
    let kinds: HashSet<ClauseRelationKind> = doc
        .construction
        .clause_relations
        .iter()
        .map(|r| r.kind)
        .collect();
    assert!(
        kinds.contains(&ClauseRelationKind::Causal),
        "应包含因果理由：{kinds:?}"
    );
    assert!(
        kinds.contains(&ClauseRelationKind::Concessive),
        "应包含逆接让步：{kinds:?}"
    );
}

#[test]
fn l9_v3_unified_relations_morphology_groups_and_grammar_index() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    let doc = analyze(
        &service,
        "昨日は静かな日だった。雨が降っていたし、外には出なかった。",
    );
    assert_eq!(doc.construction.schema, construction::SCHEMA);

    // 1. 子域 C：连续活用整行分组应识别「だった」「ていた」「なかった」且绝不屏蔽 L4 算子
    let mg_rules: HashSet<&str> = doc
        .construction
        .morphology_groups
        .iter()
        .map(|g| g.rule_id.as_str())
        .collect();
    assert!(
        mg_rules.contains("e1.copula_past")
            || mg_rules.contains("e1.te_ita")
            || mg_rules.contains("e1.negative_past"),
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

#[test]
fn l9_covers_eight_regression_cases_and_boundary_fixes() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier L9 回归用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 句尾被动过去：受け止められた。 -> e1.passive_past（禁止误标为被动连接）
    let doc1 = analyze(
        &service,
        "牽制のつもりで放ったはずのジャブは、見事に受け止められた。",
    );
    assert!(
        doc1.construction
            .morphology_groups
            .iter()
            .any(|g| g.rule_id == "e1.passive_past" && g.row_label == "被动过去"),
        "句尾 受け止められた 应命中 e1.passive_past：{:?}",
        doc1.construction.morphology_groups
    );
    assert!(
        !doc1
            .construction
            .morphology_groups
            .iter()
            .any(|g| g.rule_id == "e1.passive_te"),
        "句尾 受け止められた 不得命中 e1.passive_te"
    );

    // 2. 句末省略「で」：しかも昨日のきょうで。 -> 不落入 location_action，不出现空目标模板
    let doc2 = analyze(&service, "しかも昨日のきょうで。");
    let de_rel = doc2
        .construction
        .relation_explanations
        .iter()
        .find(|r| r.entry_id == "relation.case.de")
        .expect("应命中 relation.case.de");
    assert_eq!(
        de_rel.resolved_sense_id.as_deref(),
        Some("temporal_or_ellipsis")
    );
    assert_eq!(de_rel.target_surface, "");

    // 3. 比况「ように」：金髪の一房を薔薇のように咥えて -> g2.you_ni_simile 命中，排除 g2.you_ni_purpose
    let doc3 = analyze(
        &service,
        "風に吹かれ、金髪の一房を薔薇のように咥えて不敵に微笑む真唯に、",
    );
    let you_simile = doc3
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g2.you_ni_simile" && o.superseded_by_occurrence_id.is_none())
        .expect("应命中 g2.you_ni_simile");
    assert!(
        !doc3
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g2.you_ni_purpose" && o.superseded_by_occurrence_id.is_none()),
        "比况「薔薇のように咥えて」不得命中 g2.you_ni_purpose"
    );
    let ant3 = you_simile
        .slots
        .iter()
        .find(|s| s.name == "antecedent")
        .expect("应绑定 antecedent");
    assert_eq!(ant3.surface, "薔薇の");

    // 4. 疑问小句接「はともかくとして」
    let doc4 = analyze(
        &service,
        "いや、わたし自身が好きかどうかはともかくとしてね？",
    );
    let tomokaku = doc4
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g1.wa_tomokaku" && o.superseded_by_occurrence_id.is_none())
        .expect("应命中 g1.wa_tomokaku");
    assert_eq!(tomokaku.actual_surface, "はともかくとして");
    assert!(!tomokaku.shadowed_l4_operator_ids.is_empty());

    // 5. 名词后「だって」让步提示（拦截 g1.tte_topic）
    let doc5 = analyze(
        &service,
        "長身ハーフのモデルである真唯が相手なら、女同士だって構わないって思う子は少なからずいると思う。",
    );
    let datte = doc5
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g1.datte" && o.superseded_by_occurrence_id.is_none())
        .expect("应命中 g1.datte");
    let ant5 = datte
        .slots
        .iter()
        .find(|s| s.name == "antecedent")
        .expect("应绑定 女同士");
    assert_eq!(ant5.surface, "女同士");
    assert!(
        !doc5
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g1.tte_topic" && o.superseded_by_occurrence_id.is_none()),
        "女同士だって 不得误判为 g1.tte_topic"
    );

    // 6. 「脈はなさそうでもないな」：L4 单链含 copula_de + insertion(も) + negative，触发 e1.copula_negative，不产出空目标 rel:cr1
    let doc6 = analyze(&service, "脈はなさそうでもないな");
    let chain6 = doc6
        .morphology
        .chains
        .iter()
        .find(|c| c.surface_form == "なさそうでもない")
        .expect("なさそうでもない 应形成单一 L4 活用链");
    let kinds6: Vec<&str> = chain6.operators.iter().map(|op| op.kind.as_str()).collect();
    assert!(
        kinds6.contains(&"copula_de")
            && kinds6.contains(&"insertion")
            && kinds6.contains(&"negative"),
        "L4 链应包含 copula_de + insertion + negative：{kinds6:?}"
    );
    assert!(
        doc6.construction
            .morphology_groups
            .iter()
            .any(|g| g.rule_id == "e1.copula_negative"),
        "应命中 e1.copula_negative"
    );
    assert!(
        !doc6
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.representative_surface == "も"),
        "链内插入「も」不应产出孤立空目标格关系：{:?}",
        doc6.construction.relation_explanations
    );

    // 7. 「〜ほど〜ない」：g4.hodo_nai 与 r1.case.hodo 关联
    let doc8 = analyze(&service, "あんたほどわたしは自分に自信をもってないよ！");
    let hodo_occ = doc8
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g4.hodo_nai" && o.superseded_by_occurrence_id.is_none())
        .expect("应命中 g4.hodo_nai");
    let hodo_rel = doc8
        .construction
        .relation_explanations
        .iter()
        .find(|r| r.entry_id == "relation.case.hodo")
        .expect("应命中 relation.case.hodo");
    assert_eq!(
        hodo_rel.related_occurrence_id.as_deref(),
        Some(hodo_occ.id.as_str())
    );
}

#[test]
fn l9_inflection_reuse_covers_e1_and_g3_g4_g7() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier E1/G3-G7 复用用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. E1 みたいだ 多种活用形：みたいで / みたいな / みたいに / みたいじゃない / みたいなら / みたいだ
    let doc_mitai = analyze(
        &service,
        "校内の喧騒は遠くから聞こえてくるみたいで、夢みたいじゃない。夢みたいなら教えて。夢みたいな話だ。別人みたいになる。雨が降っているみたいだ。",
    );
    let mitai_forms: HashSet<&str> = doc_mitai
        .construction
        .morphology_groups
        .iter()
        .filter(|g| g.rule_id == "e1.mitai_modality_form")
        .filter_map(|g| g.inflection.as_ref().map(|inf| inf.form_key.as_str()))
        .collect();
    for expected in [
        "te_continuative",
        "negative",
        "conditional",
        "attributive_na",
        "adverbial_ni",
        "terminal",
    ] {
        assert!(
            mitai_forms.contains(expected),
            "e1.mitai_modality_form 应覆盖 {expected}：{mitai_forms:?}"
        );
    }
    let terminal_mitai = doc_mitai
        .construction
        .morphology_groups
        .iter()
        .find(|g| {
            g.rule_id == "e1.mitai_modality_form"
                && g.inflection
                    .as_ref()
                    .is_some_and(|i| i.form_key == "terminal")
        })
        .expect("应识别终结形 みたいだ");
    assert_eq!(terminal_mitai.inflection.as_ref().unwrap().pos, "na_adj");

    // 2. G3 かのようだ（かのようで -> te_continuative）、わけだ（わけだった -> past，排除字面「そのわけを」）、わけではない（わけではなかった -> past）
    let doc_g3 = analyze(
        &service,
        "夢かのようで不思議だ。そういうわけだったのか。そのわけを聞いた。嫌いだったわけではなかった。",
    );
    let ka_no_you = doc_g3
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g3.ka_no_you_da")
        .expect("应命中 かのようで");
    let ka_inf = ka_no_you.inflection.as_ref().expect("应携带活用档案");
    assert_eq!(ka_inf.pos, "na_adj");
    assert_eq!(ka_inf.form_key, "te_continuative");
    assert!(ka_inf.is_inflected);
    assert_eq!(ka_no_you.matched_connection_id.as_deref(), Some("te"));

    let wakes: Vec<_> = doc_g3
        .construction
        .occurrences
        .iter()
        .filter(|o| o.rule_id == "g3.wake_da")
        .collect();
    assert_eq!(wakes.len(), 1, "字面「そのわけを」不应误命中 g3.wake_da");
    assert_eq!(
        wakes[0].inflection.as_ref().map(|i| i.form_key.as_str()),
        Some("past")
    );

    let wake_neg = doc_g3
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g3.wake_dewa_nai")
        .expect("应命中 わけではなかった");
    assert_eq!(
        wake_neg.inflection.as_ref().map(|i| i.form_key.as_str()),
        Some("past")
    );

    // 3. G7 気になる -> 気になっている (verb, progressive)
    let doc_g7 = analyze(&service, "誰々クンが気になっているとか。");
    let ki = doc_g7
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g7.ki_ni_naru")
        .expect("应命中 気になっている");
    let ki_inf = ki.inflection.as_ref().expect("G7 应携带动词活用档案");
    assert_eq!(ki_inf.pos, "verb");
    assert_eq!(ki_inf.form_key, "progressive");
    assert_eq!(ki_inf.inflected_surface, "気になっている");
    assert!(ki_inf.is_inflected);

    // 4. G4 まるで〜ようだ／みたいだ -> まるで夢かのように
    let doc_g4 = analyze(&service, "まるで夢かのように美しい。");
    let marude = doc_g4
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g4.marude_youda")
        .expect("应命中 g4.marude_youda");
    assert_eq!(
        marude.inflection.as_ref().map(|i| i.form_key.as_str()),
        Some("adverbial_ni")
    );
    assert_eq!(marude.matched_connection_id.as_deref(), Some("adv"));

    // 5. 「同性だというのに…きっと真唯が綺麗すぎるからなのだろう……。」
    // G2 强烈逆接应主导 cr0（不得误退回 格叠加），G4 推量呼应应命中且不产生 副修
    let doc_kitto = analyze(
        &service,
        "同性だというのに、その言葉がやらしい意味に聞こえてしまうのは、きっと真唯が綺麗すぎるからなのだろう……。",
    );
    let toiu_noni = doc_kitto
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g2.toiu_noni" && o.superseded_by_occurrence_id.is_none())
        .expect("应命中 g2.toiu_noni");
    let cr0_rel = doc_kitto
        .construction
        .relation_explanations
        .iter()
        .find(|r| r.l7_ref_id == "cr0")
        .expect("cr0 应有 RelationExplanation");
    assert_eq!(cr0_rel.entry_id, "construction.toiu_noni");
    assert_eq!(cr0_rel.short_label, "强烈逆接");
    assert_eq!(
        cr0_rel.related_occurrence_id.as_deref(),
        Some(toiu_noni.id.as_str())
    );
    assert!(
        doc_kitto
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g4.tabun_conjecture" && o.superseded_by_occurrence_id.is_none()),
        "应命中 g4.tabun_conjecture"
    );
    assert!(
        !doc_kitto
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.adverbial_direct"),
        "G4 推量呼应接管后不得再输出 きっと 的 副修 关系解释"
    );
}

#[test]
fn l9_excludes_generalized_particle_stack_and_refines_quote_focus_end_to_end() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier 叠词引用聚焦用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 「本をさえ買えない」「彼女にこそ話したい」「誰かとだけは話したい」「私のだけは残った」
    //    不再落入任何泛化规则（如 relation.stack.general 或误入 relation.stack.no_case）
    for text in [
        "本をさえ買えない。",
        "彼女にこそ話したい。",
        "誰かとだけは話したい。",
        "私のだけは残った。",
    ] {
        let doc = analyze(&service, text);
        assert!(
            doc.construction.relation_explanations.is_empty(),
            "「{text}」不应产出泛化或误匹配的 RelationExplanation：{:?}",
            doc.construction.relation_explanations
        );
    }

    // 2. 引述叠焦：「そうとさえ思っていた。」命中 r1.stack.quote_focus 的 quote_emphatic_focus 分支
    let doc_quote = analyze(&service, "そうとさえ思っていた。");
    let quote_rel = doc_quote
        .construction
        .relation_explanations
        .iter()
        .find(|r| r.entry_id == "relation.stack.quote_focus")
        .expect("「そうとさえ思っていた。」应命中 relation.stack.quote_focus");
    assert_eq!(quote_rel.short_label, "强调");
    assert_eq!(
        quote_rel.resolved_sense_id.as_deref(),
        Some("quote_emphatic_focus")
    );
}

#[test]
fn l9_quotative_tte_interrupts_cross_boundary_constructions_and_preserves_open_negative_to() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier 引用中断用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 开放结构「がんばらないと……って、そう素直に思えるし……」：
    //    不得误出条件 relation.mod.to_tara_clause 或跨边界 ClauseRelationRef，应保留「引用って」
    let doc_open = analyze(
        &service,
        "だからわたしももっとがんばらないと……って、そう素直に思えるし……",
    );
    assert!(
        !doc_open
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.to_tara_clause"),
        "「がんばらないと……って」不得误报条件关系：{:?}",
        doc_open.construction.relation_explanations
    );
    assert!(
        doc_open
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.tte_quote" && r.short_label == "引用"),
        "「がんばらないと……って」应保留引用关系：{:?}",
        doc_open.construction.relation_explanations
    );
    assert!(
        doc_open.construction.clause_relations.is_empty(),
        "开放引述「がんばらないと……って」不得生成跨界复句关系：{:?}",
        doc_open.construction.clause_relations
    );

    // 2. 跨「って」的 G4 呼应与 G2 宿主打断
    let doc_corr1 = analyze(&service, "食べてからでないと……って、彼は食べない。");
    assert!(
        !doc_corr1
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g4.te_kara_de_naito_nai"),
        "「食べてからでないと……って、彼は食べない。」不得跨「って」误配 g4.te_kara_de_naito_nai：{:?}",
        doc_corr1.construction.occurrences
    );

    let doc_corr2 = analyze(&service, "彼女ほど……って、誰も知らない。");
    assert!(
        !doc_corr2
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g4.hodo_nai"),
        "「彼女ほど……って、誰も知らない。」不得跨「って」误配 g4.hodo_nai：{:?}",
        doc_corr2.construction.occurrences
    );

    let doc_g2 = analyze(&service, "高いとはいえ……って、そう思える。");
    assert!(
        doc_g2
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g2.towa_ie" && !o.slots.iter().any(|s| s.role == "host_clause")),
        "「高いとはいえ……って、そう思える。」中的 g2.towa_ie 不得绑定外层 host_clause：{:?}",
        doc_g2.construction.occurrences
    );
    assert!(
        doc_g2.construction.clause_relations.is_empty(),
        "「高いとはいえ……って、そう思える。」不得产出跨「って」的 ClauseRelationRef：{:?}",
        doc_g2.construction.clause_relations
    );

    // 3. 反例保护：体言话题「決してねこって悪くないよ。」不打断合法 G4 呼应
    let doc_topic = analyze(&service, "決してねこって悪くないよ。");
    assert!(
        doc_topic
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g4.kesshite_nai"),
        "体言话题「ねこって」不得打断同句 g4.kesshite_nai：{:?}",
        doc_topic.construction.occurrences
    );
}

#[test]
fn l9_wagahai_ha_grammaticalized_and_stack_cases_do_not_leak_case_ha() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier 语法化は屏蔽用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    let sentences = [
        ("挑撥するのはよくない。", None),
        ("投げ出されては困る。", None),
        ("若くはない。", None),
        ("取れん事はない。", None),
        ("教師ほどつらいものはない。", Some("construction.hodo_nai")),
        ("猫には相違ない。", None),
        ("人間は食べる為には生きる。", None),
        ("この家では猫が寝ている。", Some("relation.stack.de_ha")),
        ("普通の人間と異なるところはない。", None),
    ];

    for (sent, expect_entry) in sentences {
        let doc = analyze(&service, sent);
        if sent != "人間は食べる為には生きる。" {
            assert!(
                !doc.construction
                    .relation_explanations
                    .iter()
                    .any(|r| r.entry_id == "relation.case.ha"),
                "「{sent}」不应混入 relation.case.ha：{:?}",
                doc.construction.relation_explanations
            );
        } else {
            assert!(
                doc.construction
                    .relation_explanations
                    .iter()
                    .any(
                        |r| r.representative_surface == "為に" && r.entry_id == "construction.tame"
                    ),
                "「為には」应由 construction.tame 接管：{:?}",
                doc.construction.relation_explanations
            );
            assert!(
                !doc.construction
                    .relation_explanations
                    .iter()
                    .any(|r| r.source_surface.contains('為') && r.entry_id == "relation.case.ha"),
                "「為には」不得退化为 relation.case.ha：{:?}",
                doc.construction.relation_explanations
            );
        }
        if let Some(entry_id) = expect_entry {
            assert!(
                doc.construction
                    .relation_explanations
                    .iter()
                    .any(|r| r.entry_id == entry_id),
                "「{sent}」应命中 {entry_id}：{:?}",
                doc.construction.relation_explanations
            );
        }
    }

    for (sent, expected_sense, expect_observed) in [
        ("上手には書けない。", "negation_focus", false),
        ("少しは延びるだろう。", "lower_bound", false),
        ("しかしあの男のは吐かなくってすむ。", "topic_theme", false),
        ("君のはヴァイオリン癲癇だ。", "topic_theme", false),
        (
            "未だに発見の端緒をも見出し得ざるは残念の至に存候。",
            "topic_theme",
            false,
        ),
        ("そんなわけではあるまい。", "negation_focus", true),
        ("高くはあるが買う。", "predicate_concession", true),
        ("食べはするが、多くはない。", "predicate_concession", true),
        ("静かではあるが、不便だ。", "predicate_concession", true),
    ] {
        let doc = analyze(&service, sent);
        assert!(
            doc.construction.relation_explanations.iter().any(|r| {
                r.entry_id == "relation.case.ha"
                    && r.resolved_sense_id.as_deref() == Some(expected_sense)
                    && (!expect_observed
                        || r.status == readux_nlp::phrase::AnalysisStatus::Observed)
            }),
            "「{sent}」应命中 relation.case.ha::{expected_sense} (observed={expect_observed})：{:?}",
            doc.construction.relation_explanations
        );
    }
}

#[test]
fn l9_non_ha_whole_constructions_prioritized_and_suppress_internal_conflicts() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier 整体构式优先级用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 「ても／でも」不泄漏 relation.case.mo
    for sent in [
        "失敗しても挑戦したほうがましだ。",
        "気を遣わなくても大丈夫ですよ。",
    ] {
        let doc = analyze(&service, sent);
        assert!(
            !doc.construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.case.mo"),
            "「{sent}」不应混入 relation.case.mo：{:?}",
            doc.construction.relation_explanations
        );
    }

    // 2. QuoteComplement 骨架接管：「子どもだって」「自由とは」不再泄漏 r1.case.tte / r1.stack.to_ha
    let doc_datte = analyze(&service, "子どもだってそのくらいのことは知っている。");
    assert!(
        doc_datte
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "construction.datte_concessive"),
        "「子どもだって」应由 construction.datte_concessive 接管：{:?}",
        doc_datte.construction.relation_explanations
    );
    assert!(
        !doc_datte
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.case.tte"),
        "「子どもだって」不得泄漏 relation.case.tte"
    );

    let doc_towa = analyze(&service, "自由とは何かを改めて考えた。");
    assert!(
        doc_towa
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "construction.towa_topic"),
        "「自由とは」应由 construction.towa_topic 接管：{:?}",
        doc_towa.construction.relation_explanations
    );
    assert!(
        !doc_towa
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.stack.to_ha"),
        "「自由とは」不得泄漏 relation.stack.to_ha"
    );

    // 3. 入向修饰与 G3/G2 整体优先：「約束を守らないわけではない」不落入 nai_koto_mo_nai 且不泄漏 adnominal_clause
    let doc_wake = analyze(&service, "約束を守らないわけではない。");
    assert!(
        doc_wake
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g3.wake_dewa_nai" && o.superseded_by_occurrence_id.is_none()),
        "应优先命中 g3.wake_dewa_nai：{:?}",
        doc_wake.construction.occurrences
    );
    assert!(
        !doc_wake
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g3.nai_koto_mo_nai"),
        "不得由 g3.nai_koto_mo_nai 抢占"
    );
    assert!(
        !doc_wake
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.adnominal_clause"),
        "整体构式生效时不泄漏入向 adnominal_clause"
    );

    // 4. G7 与 Pass 1 边界隔离：「この仕事からは手を引くことにした。」
    let doc_g7 = analyze(&service, "この仕事からは手を引くことにした。");
    let te_wo_hiku = doc_g7
        .construction
        .occurrences
        .iter()
        .find(|o| o.rule_id == "g7.te_wo_hiku")
        .expect("应命中 g7.te_wo_hiku");
    assert_eq!(te_wo_hiku.actual_surface, "手を引く");
    assert!(
        doc_g7
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g3.koto_ni_suru"),
        "应同时保留 Pass 1 g3.koto_ni_suru"
    );

    // 5. Pass 3 呼应覆盖尾端及碎片边：「読書とは〜ことだ」「行くには行ったが」「広いし〜近いし」「驚くほどでもない」
    let doc_def = analyze(&service, "読書とは知識を深めることだ。");
    assert!(
        doc_def
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g3.koto_da" && o.superseded_by_occurrence_id.is_some()),
        "尾端 g3.koto_da 应被 g4.towa_no_koto_da 覆盖"
    );
    assert!(
        !doc_def
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.adnominal_clause"),
        "定义框尾端不泄漏 adnominal_clause"
    );

    let doc_dup = analyze(
        &service,
        "会場へ行くには行ったが、人が多すぎて入れなかった。",
    );
    assert!(
        !doc_dup
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.kedo_ga_clause"),
        "g4.niwa_ga_same_lemma 尾端不泄漏 kedo_ga_clause"
    );

    let doc_shi = analyze(&service, "この部屋は広いし駅からも近いし快適だ。");
    assert!(
        !doc_shi
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.mod.shi_clause"),
        "g4.shi_shi 尾端不泄漏 shi_clause"
    );

    let doc_hodo = analyze(&service, "驚くほどでもないが妙だ。");
    assert!(
        !doc_hodo
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g4.hodo_nai"),
        "已命中 g3.hodo_dewa_nai 时不得同位重复生成 g4.hodo_nai"
    );
}

#[test]
fn l9_to_disambiguation_and_grammaticalized_routing() {
    if !readux_pack::is_full_tier_active() {
        eprintln!("跳过 full-tier と消歧用例（当前为 Free 基线包）");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));

    // 1. 近代「と云う」「と来たら」「さればと云って」由构式拦截，不泄漏 relation.case.to
    let doc_toiu = analyze(&service, "先日は君の紹介で越智東風と云う人が来たよ。");
    assert!(
        doc_toiu
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g5.toiu_adnominal" && o.superseded_by_occurrence_id.is_none()),
        "と云う 应命中 g5.toiu_adnominal：{:?}",
        doc_toiu.construction.occurrences
    );
    assert!(
        !doc_toiu
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.case.to"),
        "と云う 不得泄漏 relation.case.to：{:?}",
        doc_toiu.construction.relation_explanations
    );

    let doc_tokitara = analyze(&service, "あの教師と来たら、変人なんだからねえ。");
    assert!(
        doc_tokitara
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g1.tokitara" && o.superseded_by_occurrence_id.is_none()),
        "と来たら 应命中 g1.tokitara：{:?}",
        doc_tokitara.construction.occurrences
    );
    assert!(
        !doc_tokitara
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.case.to"),
        "と来たら 不得泄漏 relation.case.to"
    );

    let doc_sareba = analyze(&service, "さればと云って強過ぎても者にならん。");
    assert!(
        doc_sareba
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g6.sareba_toitte" && o.superseded_by_occurrence_id.is_none()),
        "さればと云って 应命中 g6.sareba_toitte：{:?}",
        doc_sareba.construction.occurrences
    );
    assert!(
        !doc_sareba
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.case.to"),
        "さればと云って 不得泄漏 relation.case.to"
    );

    // 2. タリ型形容动词、形状詞-一般「〜とした／〜として」、词汇化「〜となく」与训读「一と〜」不误判为 g1.toshite 或泄漏 relation.case.to
    let doc_non_case_to = analyze(
        &service,
        "混沌として漠然としている。ふいと立った。何となく寂しい。なんとなしに笑った。それとなく伝えた。どことなく似ている。一と口食べる。一と息つく。一と通り見た。一としきり泣く。瀟洒とした部屋だ。静謐とした森だ。瀟洒として立つ。",
    );
    assert!(
        !doc_non_case_to
            .construction
            .occurrences
            .iter()
            .any(|o| o.rule_id == "g1.toshite" && o.superseded_by_occurrence_id.is_none()),
        "タリ型/形状詞-一般 不得误判为 g1.toshite：{:?}",
        doc_non_case_to.construction.occurrences
    );
    assert!(
        !doc_non_case_to
            .construction
            .relation_explanations
            .iter()
            .any(|r| r.entry_id == "relation.case.to"),
        "非格助词「と」（タリ型/形状詞-一般/代词となく/一と〜）不得泄漏 relation.case.to：{:?}",
        doc_non_case_to.construction.relation_explanations
    );

    // 2b. 句末 CompoundCase（「という／と云う」）命中 pred_quote_to 归入 quote_content
    for sent in [
        "彼は来ないという。",
        "それは夢と云う。",
        "翌朝の天気予報によると、関東地方では午後から強い北風が吹く見込みだという。",
        "誰がいるというのか。",
    ] {
        let doc = analyze(&service, sent);
        let to_rels: Vec<_> = doc
            .construction
            .relation_explanations
            .iter()
            .filter(|r| r.entry_id == "relation.case.to")
            .collect();
        assert!(
            !to_rels.is_empty()
                && to_rels
                    .iter()
                    .all(|r| r.resolved_sense_id.as_deref() == Some("quote_content")),
            "句末「という／と云う」应命中 pred_quote_to 归入 quote_content：{sent} -> {:?}",
            to_rels
        );
    }

    // 2c. 训读「一と月とたたねえ」仅保留外层「一と月＋と」一条 extent_limit；保留真实反例
    let doc_ichitotsuki = analyze(&service, "一と月とたたねえうちに太れる。");
    let ichitotsuki_to: Vec<_> = doc_ichitotsuki
        .construction
        .relation_explanations
        .iter()
        .filter(|r| r.entry_id == "relation.case.to")
        .collect();
    assert_eq!(
        ichitotsuki_to.len(),
        1,
        "一と月とたたねえ 不得拆出「一＋と」两条 relation.case.to：{ichitotsuki_to:?}"
    );
    assert_eq!(ichitotsuki_to[0].source_surface, "一と月");
    assert_eq!(
        ichitotsuki_to[0].resolved_sense_id.as_deref(),
        Some("extent_limit")
    );

    // 3. 格助词「と」五分义与边界反例验证
    for (sent, expected_sense) in [
        ("友達と相談した。", "comitative"),
        ("自分の境遇と比べて見た。", "comparison_base"),
        ("毛布と称する。", "quote_content"),
        ("一と書く。", "quote_content"),
        ("綺麗と書く。", "quote_content"),
        ("人間と生れたら教師となるに限る。", "result_change"),
        ("Ｈを鼻の高さとします。", "result_change"),
        ("有利とする。", "result_change"),
        ("これを不当とした。", "result_change"),
        ("一と月とたたねえうちに太れる。", "extent_limit"),
        ("幾世となく飾り付けられた。", "extent_limit"),
    ] {
        let doc = analyze(&service, sent);
        assert!(
            doc.construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.case.to"
                    && r.resolved_sense_id.as_deref() == Some(expected_sense)),
            "「{sent}」应命中 relation.case.to::{expected_sense}：{:?}",
            doc.construction.relation_explanations
        );
    }
}
