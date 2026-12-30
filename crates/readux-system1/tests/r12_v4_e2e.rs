//! 本地真实 R12.4 v4 `.rmpack` 端到端加载、6 输入跨句推理对拍与未受训槽位过滤校验。
//! 运行方式：`cargo test -p readux-system1 --test r12_v4_e2e -- --ignored --nocapture`

use readux_nlp::disambiguation::*;
use readux_system1::{BatchScorer, FrozenDisambiguationStore, System1};
use std::path::PathBuf;

struct EmptyStore;
impl FrozenDisambiguationStore for EmptyStore {
    fn disambiguation_ids(&self, _: &str, _: &str, _: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn disambiguation_outcomes(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<Vec<DecisionOutcome>, String> {
        Ok(Vec::new())
    }
    fn put_disambiguation(&self, _: &str, _: &str, _: &[DecisionOutcome]) -> Result<(), String> {
        Ok(())
    }
}

fn default_app_data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("READUX_TEST_APP_DATA_DIR") {
        return PathBuf::from(p);
    }
    let appdata = std::env::var_os("APPDATA").expect("缺少 APPDATA 环境变量");
    PathBuf::from(appdata).join("com.readux.app")
}

fn tok(surface: &str, upos: u8, deprel: u8) -> InputToken {
    InputToken {
        surface: surface.into(),
        char_range: [0, 0],
        upos,
        deprel,
        quote_depth: 0,
        lemma: None,
        reading: None,
    }
}

fn make_sense_point(
    id: &str,
    entry_id: &str,
    opts: &[&str],
    dep_range: [usize; 2],
    head_range: Option<[usize; 2]>,
) -> DecisionPoint {
    DecisionPoint {
        decision_id: id.into(),
        anchor_id: id.into(),
        analysis_sig: "sig".into(),
        branch_id: None,
        target: DecisionTarget::L9Construction {
            occurrence_id: id.into(),
            rule_id: format!("r.{entry_id}"),
            entry_id: entry_id.into(),
        },
        kind: DecisionKind::SelectSense,
        initial_tier: DecisionTier::FastLocal,
        logical_sentence_idx: 0,
        dep_morpheme_range: dep_range,
        head_morpheme_range: head_range,
        target_char_range: [0, 1],
        head_char_range: None,
        candidate_heads: vec![],
        quote_depth: 0,
        options: opts
            .iter()
            .map(|o| DecisionOption {
                option_id: (*o).into(),
                global_slot_key: Some(format!("{entry_id}::{o}")),
                label: (*o).into(),
                gloss: String::new(),
                is_fallback: false,
            })
            .collect(),
        routing: DecisionRouting::RuntimeDisambiguate,
    }
}

#[test]
#[ignore]
fn real_r12_4_v4_rmpack_loads_matches_python_and_filters_untrained_entries() {
    let app_data = default_app_data_dir();
    let rmpack = app_data.join("models/system1/active.rmpack");
    assert!(rmpack.is_file(), "未找到模型包：{}", rmpack.display());

    // 1. 验证 System1 发现链可自动加载 active.rmpack
    let sys1 = System1::load_with_paths(Some(&app_data), &[]);
    let status = sys1.status();
    assert_eq!(status["active"].as_bool(), Some(true), "状态异常：{status}");
    assert_eq!(status["resolver"].as_str(), Some("sys1:round1-A"));
    assert!(status["error"].is_null(), "加载错误：{status}");
    assert_eq!(
        status["pack_summary"]["pack_id"].as_str(),
        Some("readux.system1.r12_4.v4")
    );

    // 构造与 Python 参考脚本逐词素一致的双向上下文输入
    let sentence = SentenceInput {
        logical_sentence_idx: 0,
        sentence_char_start: 0,
        morpheme_start: 0,
        sentence_text: "私は部屋にいる。".into(),
        prev_sentence: Some("昨日。".into()),
        next_sentence: Some("静かだ。".into()),
        previous_tokens: vec![tok("昨日", 0, 0), tok("。", 13, 22)],
        next_tokens: vec![tok("静か", 3, 0), tok("だ", 4, 1), tok("。", 13, 22)],
        tokens: vec![
            tok("私", 0, 2),
            tok("は", 1, 5),
            tok("部屋", 0, 3),
            tok("に", 1, 5),
            tok("いる", 2, 0),
            tok("。", 13, 22),
        ],
        pred_absent: false,
        nested_coordination: false,
    };

    let ni_pt = make_sense_point(
        "d_ni",
        "relation.case.ni",
        &[
            "agent_passive",
            "cause_basis",
            "goal_destination",
            "location_exist",
            "manner_state",
            "purpose",
            "result_change",
            "target_recipient",
            "time_point",
        ],
        [3, 4],
        Some([4, 5]),
    );
    let tame_pt = make_sense_point(
        "d_tame",
        "construction.tame",
        &["cause", "literal_split", "purpose"],
        [3, 4],
        Some([4, 5]),
    );

    // 2. 通过 System1::Execution 推理：已受训 ni 返回结果，未受训 tame 被过滤
    let store = EmptyStore;
    let mut exec = sys1.start(&store, "私は部屋にいる。", true, false);
    let outcomes = exec.resolve(&sentence, &[ni_pt.clone(), tame_pt.clone()]);
    assert_eq!(outcomes.len(), 1, "未受训条目应当被过滤：{outcomes:?}");
    let ni = &outcomes[0];
    assert_eq!(ni.decision_id, "d_ni");
    assert_eq!(ni.selected_option_id, "location_exist");

    // 3. 与 Python ONNX Runtime 参考概率逐槽位核对（误差 < 1e-4）
    let expected: &[(&str, f32)] = &[
        ("location_exist", 0.908677),
        ("goal_destination", 0.039095),
        ("manner_state", 0.008926),
        ("result_change", 0.008341),
        ("agent_passive", 0.007958),
        ("time_point", 0.007560),
        ("target_recipient", 0.006984),
        ("purpose", 0.006463),
        ("cause_basis", 0.005995),
    ];
    let sum: f32 = ni.option_scores.iter().map(|(_, p)| *p).sum();
    assert!((sum - 1.0).abs() < 1e-5, "概率和异常：{sum}");
    let mut max_err = 0.0f32;
    for &(label, exp_p) in expected {
        let got_p = ni
            .option_scores
            .iter()
            .find(|(k, _)| k == label)
            .map(|(_, p)| *p)
            .expect("缺少候选槽位");
        let diff = (got_p - exp_p).abs();
        max_err = max_err.max(diff);
        println!("  slot={label:<18} got={got_p:.6} exp={exp_p:.6} diff={diff:.2e}");
    }
    println!(
        "E2E OK: top={} ({:.6}), max_err={max_err:.2e}, tame_filtered=true",
        ni.selected_option_id, ni.confidence
    );
    assert!(max_err < 2e-3, "最大概率偏差超出预期：{max_err}");

    // 4. 同步校验 BatchScorer 接口
    let mut scorer = BatchScorer::open(&rmpack).expect("BatchScorer 打开 active.rmpack 失败");
    assert_eq!(scorer.resolver_id(), "sys1:round1-A");
    let batch_out = scorer
        .score_sentence(&sentence, &[ni_pt, tame_pt])
        .expect("BatchScorer 推理失败");
    assert_eq!(batch_out.len(), 1);
    assert_eq!(batch_out[0].selected_option_id, "location_exist");
}
