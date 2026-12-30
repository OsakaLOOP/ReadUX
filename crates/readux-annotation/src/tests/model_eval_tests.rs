use super::*;

#[test]
fn onnx_model_eval_audit_and_two_round_compare() {
    let db_path = std::env::temp_dir().join(format!("readux_model_eval_test_{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let work = Workspace::new(db_path.clone());
    work.open("book1", "家で本を読む。").unwrap();
    work.register("book1", "作者A", "现代小说", "train").unwrap();

    // 写入 3 条已确认样本
    seed_sample(&work, "book1", 101, "d1");
    seed_sample(&work, "book1", 102, "d2");
    seed_sample(&work, "book1", 103, "d3");
    work.review("book1", 101, "confirmed", Some("loc".into()), None, "").unwrap();
    work.review("book1", 102, "confirmed", Some("loc".into()), None, "").unwrap();
    work.review("book1", 103, "confirmed", Some("means".into()), None, "").unwrap();

    // 登记旧模型 A 并写入预测：101 错(高置信), 102 对, 103 错(高置信)
    work.register_onnx_model("sha_old", "round3", "sys1:r3", "/tmp/r3").unwrap();
    work.save_model_predictions(
        "sha_old",
        &[
            ModelPredictionInput {
                sample_id: 101,
                pred_option: "means".into(),
                confidence: 0.92,
                second_option: Some("loc".into()),
                margin: 0.84,
                scores_json: r#"{"loc":0.08,"means":0.92}"#.into(),
                disagree_rule: true,
                disagree_label: true,
            },
            ModelPredictionInput {
                sample_id: 102,
                pred_option: "loc".into(),
                confidence: 0.95,
                second_option: Some("means".into()),
                margin: 0.90,
                scores_json: r#"{"loc":0.95,"means":0.05}"#.into(),
                disagree_rule: false,
                disagree_label: false,
            },
            ModelPredictionInput {
                sample_id: 103,
                pred_option: "loc".into(),
                confidence: 0.91,
                second_option: Some("means".into()),
                margin: 0.82,
                scores_json: r#"{"loc":0.91,"means":0.09}"#.into(),
                disagree_rule: false,
                disagree_label: true,
            },
        ],
    )
    .unwrap();

    // 单书分页筛选高置信错误，应返回 101 和 103（按置信度降序）
    let page = work
        .query_page(
            "book1",
            &PageQuery {
                model_sha: "sha_old".into(),
                model_filter: "high_conf_err".into(),
                model_threshold: Some(0.85),
                ..Default::default()
            },
        )
        .unwrap();
    let ids: Vec<i64> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![101, 103]);

    // 核查 101：原标没错，模型错了 (model_error)
    work.record_error_audit("book1", "sha_old", 101, "model_error", None, "固定场所用法")
        .unwrap();
    // 核查 103：原标错了，采纳模型改为 loc (label_error)
    work.record_error_audit("book1", "sha_old", 103, "label_error", Some("loc".into()), "原标手误")
        .unwrap();

    // 核查后 103 的 disagree_label 应自动同步为 0，只剩 101 是高置信错且已核查，未核查高置信错为 0
    let unaudited = work
        .query_page(
            "book1",
            &PageQuery {
                model_sha: "sha_old".into(),
                model_filter: "unaudited_err".into(),
                model_threshold: Some(0.85),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(unaudited["total"].as_u64().unwrap(), 0);

    // 登记新模型 B：101 修对了，102 回退错，103 命中新真值 loc
    work.register_onnx_model("sha_new", "round4", "sys1:r4", "/tmp/r4").unwrap();
    work.save_model_predictions(
        "sha_new",
        &[
            ModelPredictionInput {
                sample_id: 101,
                pred_option: "loc".into(),
                confidence: 0.89,
                second_option: Some("means".into()),
                margin: 0.78,
                scores_json: r#"{"loc":0.89,"means":0.11}"#.into(),
                disagree_rule: false,
                disagree_label: false,
            },
            ModelPredictionInput {
                sample_id: 102,
                pred_option: "means".into(),
                confidence: 0.88,
                second_option: Some("loc".into()),
                margin: 0.76,
                scores_json: r#"{"loc":0.12,"means":0.88}"#.into(),
                disagree_rule: true,
                disagree_label: true,
            },
            ModelPredictionInput {
                sample_id: 103,
                pred_option: "loc".into(),
                confidence: 0.94,
                second_option: Some("means".into()),
                margin: 0.88,
                scores_json: r#"{"loc":0.94,"means":0.06}"#.into(),
                disagree_rule: false,
                disagree_label: false,
            },
        ],
    )
    .unwrap();

    // 两轮对比汇总
    let summary = work
        .model_summary("sha_new", Some("sha_old"), "train", 0.85)
        .unwrap();
    let cmp = &summary["overall"]["compare"];
    assert_eq!(cmp["shared"].as_u64().unwrap(), 2); // 101, 102 未改标
    assert_eq!(cmp["fixed"].as_u64().unwrap(), 1); // 101 修复
    assert_eq!(cmp["regression"].as_u64().unwrap(), 1); // 102 回退
    assert_eq!(cmp["prev_model_err_total"].as_u64().unwrap(), 1);
    assert_eq!(cmp["prev_model_err_fixed"].as_u64().unwrap(), 1);
    assert_eq!(cmp["prev_label_err_total"].as_u64().unwrap(), 1);
    assert_eq!(cmp["prev_label_err_matched"].as_u64().unwrap(), 1);

    // 回归筛选应精准定位 102
    let reg = work
        .query_page(
            "book1",
            &PageQuery {
                model_sha: "sha_new".into(),
                compare_sha: "sha_old".into(),
                model_filter: "regression".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(reg["rows"].as_array().unwrap().len(), 1);
    assert_eq!(reg["rows"][0]["id"].as_i64().unwrap(), 102);

    // 批量查询预测与对比结果
    let preds = work
        .model_predictions_for_ids("sha_new", Some("sha_old"), &[101, 102])
        .unwrap();
    assert_eq!(preds["102"]["pred_option"].as_str(), Some("means"));
    assert_eq!(preds["102"]["compare"]["pred_option"].as_str(), Some("loc"));
    let _ = std::fs::remove_file(&db_path);
}


#[test]
fn slot_quotas_and_al_quota_draw_prioritize_scarce_slots() {
    let db_path = std::env::temp_dir().join(format!("readux_slot_quota_test_{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let work = Workspace::new(db_path.clone());
    work.open("book1", "家で本を読む。").unwrap();
    work.register("book1", "作者A", "现代小说", "train").unwrap();

    // 101: 已确认多数类 loc；102/103/104: 待标样本
    seed_sample(&work, "book1", 101, "d1");
    seed_sample(&work, "book1", 102, "d2");
    seed_sample(&work, "book1", 103, "d3");
    seed_sample(&work, "book1", 104, "d4");
    work.review("book1", 101, "confirmed", Some("loc".into()), None, "").unwrap();

    // 手动设定槽位配额：loc 目标 1（已饱和），means 目标 10（高缺口）
    work.set_slot_quota("で", "loc", Some(1), Some(0), None).unwrap();
    let quotas = work.set_slot_quota("で", "means", Some(10), Some(5), None).unwrap();
    assert_eq!(quotas.as_array().unwrap().len(), 2);

    // training_stats 应返回 slot_quotas
    let stats = work.training_stats(&[]).unwrap();
    let sq = stats["slot_quotas"].as_array().unwrap();
    assert_eq!(sq.len(), 2);

    // 登记模型预测：
    // 102: 高置信多数类 loc (conf=0.95) -> 应被显著压低
    // 103: 高概率指向缺口槽位 means (0.80) -> 应排第 1
    // 104: 边界低 margin (0.55/0.45) -> 应排第 2
    work.register_onnx_model("sha_q", "round4", "sys1:r4", "/tmp/r4").unwrap();
    work.save_model_predictions(
        "sha_q",
        &[
            ModelPredictionInput {
                sample_id: 102,
                pred_option: "loc".into(),
                confidence: 0.95,
                second_option: Some("means".into()),
                margin: 0.90,
                scores_json: r#"{"loc":0.95,"means":0.05}"#.into(),
                disagree_rule: false,
                disagree_label: false,
            },
            ModelPredictionInput {
                sample_id: 103,
                pred_option: "means".into(),
                confidence: 0.80,
                second_option: Some("loc".into()),
                margin: 0.60,
                scores_json: r#"{"loc":0.20,"means":0.80}"#.into(),
                disagree_rule: true,
                disagree_label: false,
            },
            ModelPredictionInput {
                sample_id: 104,
                pred_option: "loc".into(),
                confidence: 0.55,
                second_option: Some("means".into()),
                margin: 0.10,
                scores_json: r#"{"loc":0.55,"means":0.45}"#.into(),
                disagree_rule: false,
                disagree_label: false,
            },
        ],
    )
    .unwrap();

    let drawn = work
        .training_draw(
            &json!({
                "mode": "al_quota_draw",
                "category": "で",
                "amount": 2,
                "books": [],
                "modelSha": "sha_q",
                "senseGoals": { "loc": 1, "means": 10 }
            }),
            &json!({}),
        )
        .unwrap();
    let ids: Vec<i64> = drawn
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![103, 104]);

    // 无模型扫描缓存时也能正常退化抽样
    let drawn_fb = work
        .training_draw(
            &json!({
                "mode": "al_quota_draw",
                "category": "で",
                "amount": 2,
                "books": [],
                "modelSha": "",
                "senseGoals": { "loc": 1, "means": 10 }
            }),
            &json!({}),
        )
        .unwrap();
    assert_eq!(drawn_fb.as_array().unwrap().len(), 2);

    // mode="chat" + strategy="al_quota_draw" 应打包为互不重叠的 chat_batches（并按 total_limit 切片）
    let chat_quota = work
        .training_draw(
            &json!({
                "mode": "chat",
                "strategy": "al_quota_draw",
                "category": "で",
                "amount": 1,
                "batches": 2,
                "model": "gpt-test",
                "books": [],
                "modelSha": "sha_q",
                "senseGoals": { "loc": 1, "means": 10 },
                "includeRows": true
            }),
            &json!({ "version": 1, "prompt": "测试准则" }),
        )
        .unwrap();
    let batches = chat_quota["batches"].as_array().unwrap();
    assert_eq!(batches.len(), 2);
    assert_eq!(chat_quota["total_items"].as_u64().unwrap(), 2);
    let b1 = batches[0]["id"].as_i64().unwrap();
    let b2 = batches[1]["id"].as_i64().unwrap();
    let b1_first_id = chat_quota["first"]["items"][0]["id"].as_i64().unwrap();
    assert_eq!(b1_first_id, 103);

    // 释放两批以归还 origin，再验证 al_boundary 打包为单批时优先捞出低 margin 的 104
    work.chat_batch(b1, &json!({}), "release", "").unwrap();
    work.chat_batch(b2, &json!({}), "release", "").unwrap();
    let chat_boundary = work
        .training_draw(
            &json!({
                "mode": "chat",
                "strategy": "al_boundary",
                "category": "で",
                "amount": 1,
                "batches": 1,
                "model": "gpt-test",
                "books": [],
                "modelSha": "sha_q",
                "includeRows": true
            }),
            &json!({ "version": 1, "prompt": "测试准则" }),
        )
        .unwrap();
    assert_eq!(chat_boundary["items"][0]["id"].as_i64().unwrap(), 104);

    // 清空配额应从表里删除
    let after_clear = work.set_slot_quota("で", "loc", None, Some(0), None).unwrap();
    assert_eq!(after_clear.as_array().unwrap().len(), 1);
    let _ = std::fs::remove_file(&db_path);
}


#[test]
fn register_onnx_model_disambiguates_duplicate_names_and_supports_rename() {
    let db_path = std::env::temp_dir().join(format!("readux_model_name_test_{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let work = Workspace::new(db_path.clone());

    let m1 = work.register_onnx_model("abcdef123456", "system1_v1", "sys1:r1", "/tmp/m1").unwrap();
    assert_eq!(m1["name"].as_str(), Some("system1_v1"));

    // 同名不同哈希应自动追加短哈希，避免重名无法分辨
    let m2 = work.register_onnx_model("987654fedcba", "system1_v1", "sys1:r2", "/tmp/m2").unwrap();
    assert_eq!(m2["name"].as_str(), Some("system1_v1 (987654)"));

    // 支持手动重命名
    let renamed = work.rename_onnx_model("987654fedcba", "v2-双向256").unwrap();
    assert_eq!(renamed["name"].as_str(), Some("v2-双向256"));

    // 同一哈希再次导入目录时保留已改好的自定义名称
    let m2_again = work.register_onnx_model("987654fedcba", "system1_v1", "sys1:r2", "/tmp/m2_new").unwrap();
    assert_eq!(m2_again["name"].as_str(), Some("v2-双向256"));

    let _ = std::fs::remove_file(&db_path);
}
