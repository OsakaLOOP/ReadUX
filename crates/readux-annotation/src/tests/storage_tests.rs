use super::*;

#[test]
fn details_and_review_restore_work_with_wal() {
    let dir = std::env::temp_dir().join(format!(
        "readux_ann_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("annotations.sqlite");
    let work = Workspace::new(db_path);
    work.open("book1", "家で本を読む。").unwrap();
    seed_sample(&work, "book1", 10, "d1");
    seed_sample(&work, "book1", 11, "d2");

    // 批量读取仅返回存在样本，保持请求顺序
    let batch = work.details("book1", &[11, 999, 10]).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0]["id"], 11);
    assert_eq!(batch[1]["id"], 10);

    // 无建议时不能退回 review 状态
    assert!(work.review("book1", 10, "review", None, None, "").is_err());

    // 生成模型建议 -> 确认 -> 撤回至 review 仍保留 suggestion 与 reason
    work.suggest("book1", 10, "loc", "地点名词后接で").unwrap();
    let confirmed = work
        .review("book1", 10, "confirmed", Some("means".into()), None, "备注")
        .unwrap();
    assert_eq!(confirmed["status"], "confirmed");
    assert_eq!(confirmed["selected_option_id"], "means");
    assert_eq!(confirmed["confidence_scores"], Value::Null);
    assert_eq!(confirmed["suggestion"], "loc");

    let restored = work.review("book1", 10, "review", None, None, "").unwrap();
    assert_eq!(restored["status"], "review");
    assert_eq!(restored["selected_option_id"], Value::Null);
    assert_eq!(restored["confidence_scores"], Value::Null);
    assert_eq!(restored["suggestion"], "loc");
    assert_eq!(restored["reason"], "地点名词后接で");

    // 置信度分布保存：自动归一化并推导主选；改回单选时清除分布
    let mut raw = BTreeMap::new();
    raw.insert("loc".into(), 3.0);
    raw.insert("means".into(), 7.0);
    let soft = work
        .review("book1", 11, "confirmed", None, Some(raw), "")
        .unwrap();
    assert_eq!(soft["selected_option_id"], "means");
    assert_eq!(soft["confidence_scores"]["loc"], 0.3);
    assert_eq!(soft["confidence_scores"]["means"], 0.7);

    let hard = work
        .review("book1", 11, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    assert_eq!(hard["selected_option_id"], "loc");
    assert_eq!(hard["confidence_scores"], Value::Null);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrates_compatible_annotations_across_catalog_revisions() {
    let dir = std::env::temp_dir().join(format!(
        "readux_ann_migrate_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("annotations.sqlite");
    let work = Workspace::new(db_path);
    let text = "家で本を読む。";
    let opened = work.open("book1", text).unwrap();
    assert_eq!(opened["migrated"], 0);

    let plan = work.plan("book1").unwrap();
    let cur_v = version(&plan);
    let old_v = format!("{}:old_rev_0001", plan.text_version);
    let db = work.db().unwrap();

    // 1) 兼容的 confirmed + note（decision_id 变化但位置、对象、候选一致）
    insert_versioned_sample(
        &db,
        1,
        "book1",
        &old_v,
        1,
        "old_d1",
        &["loc", "means"],
        "confirmed",
        Some("means"),
        None,
        "手段用法",
    );
    insert_versioned_sample(
        &db,
        101,
        "book1",
        &cur_v,
        1,
        "new_d1",
        &["loc", "means"],
        "pending",
        None,
        None,
        "",
    );

    // 2) 兼容的带置信度分布样本
    insert_versioned_sample(
        &db,
        2,
        "book1",
        &old_v,
        3,
        "old_d2",
        &["loc", "means"],
        "confirmed",
        Some("loc"),
        Some("{\"loc\":0.8,\"means\":0.2}"),
        "",
    );
    insert_versioned_sample(
        &db,
        102,
        "book1",
        &cur_v,
        3,
        "new_d2",
        &["loc", "means"],
        "pending",
        None,
        None,
        "",
    );

    // 3) 候选发生变化时保留原判断，等待复核。
    insert_versioned_sample(
        &db,
        3,
        "book1",
        &old_v,
        5,
        "old_d3",
        &["loc", "obsolete"],
        "confirmed",
        Some("obsolete"),
        None,
        "旧备注",
    );
    insert_versioned_sample(
        &db,
        103,
        "book1",
        &cur_v,
        5,
        "new_d3",
        &["loc", "means"],
        "pending",
        None,
        None,
        "",
    );

    // 4) 新版本已有人工修改时不被覆盖
    insert_versioned_sample(
        &db,
        4,
        "book1",
        &old_v,
        7,
        "old_d4",
        &["loc", "means"],
        "confirmed",
        Some("loc"),
        None,
        "旧",
    );
    insert_versioned_sample(
        &db,
        104,
        "book1",
        &cur_v,
        7,
        "new_d4",
        &["loc", "means"],
        "confirmed",
        Some("means"),
        None,
        "新",
    );

    drop(db);

    // open 时自动执行迁移
    let reopened = work.open("book1", text).unwrap();
    assert_eq!(reopened["migrated"], 3);

    let d1 = work.detail("book1", 101).unwrap();
    assert_eq!(d1["status"], "confirmed");
    assert_eq!(d1["selected_option_id"], "means");
    assert_eq!(d1["note"], "手段用法");

    let d2 = work.detail("book1", 102).unwrap();
    assert_eq!(d2["status"], "confirmed");
    assert_eq!(d2["selected_option_id"], "loc");
    assert_eq!(d2["confidence_scores"]["loc"], 0.8);

    let d3 = work.detail("book1", 103).unwrap();
    assert_eq!(d3["status"], "confirmed");
    assert_eq!(d3["selected_option_id"], "obsolete");
    assert_eq!(d3["stale"], 0);
    assert_eq!(d3["option_missing"], true);
    assert_eq!(d3["note"], "旧备注");

    let d4 = work.detail("book1", 104).unwrap();
    assert_eq!(d4["selected_option_id"], "means");
    assert_eq!(d4["note"], "新");

    // 幂等性：再次 open 不会重复迁移
    let again = work.open("book1", text).unwrap();
    assert_eq!(again["migrated"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doubt_status_supports_llm_suggest_and_export() {
    let dir = std::env::temp_dir().join(format!(
        "readux_ann_doubt_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("annotations.sqlite");
    let work = Workspace::new(db_path);
    work.open("book1", "家で本を読む。").unwrap();
    seed_sample(&work, "book1", 20, "d20");
    seed_sample(&work, "book1", 21, "d21");

    // 标为疑问（可不选候选，也可带暂选与备注）
    let d20 = work
        .review("book1", 20, "doubt", None, None, "需再核对语境")
        .unwrap();
    assert_eq!(d20["status"], "doubt");
    assert_eq!(d20["selected_option_id"], Value::Null);
    assert_eq!(d20["note"], "需再核对语境");

    // 对疑问样本调用 LLM 建议：保留 doubt 状态并写入建议理由
    let suggested = work
        .suggest("book1", 20, "means", "上下文更偏手段")
        .unwrap();
    assert_eq!(suggested["status"], "doubt");
    assert_eq!(suggested["suggestion"], "means");
    assert_eq!(suggested["reason"], "上下文更偏手段");

    // 另一条为 confirmed，对比导出过滤
    work.review("book1", 21, "confirmed", Some("loc".into()), None, "")
        .unwrap();

    let mut doubt_buf = Vec::new();
    let doubt_n = work
        .export_status("book1", "doubt", &mut doubt_buf)
        .unwrap();
    assert_eq!(doubt_n, 1);
    let doubt_line: Value =
        serde_json::from_slice(doubt_buf.split(|&b| b == b'\n').next().unwrap()).unwrap();
    assert_eq!(doubt_line["id"], 20);
    assert_eq!(doubt_line["status"], "doubt");
    assert_eq!(doubt_line["model"], "deepseek-flash");

    let mut confirmed_buf = Vec::new();
    let confirmed_n = work.export("book1", &mut confirmed_buf).unwrap();
    assert_eq!(confirmed_n, 1);
    let conf_line: Value =
        serde_json::from_slice(confirmed_buf.split(|&b| b == b'\n').next().unwrap()).unwrap();
    assert_eq!(conf_line["id"], 21);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn archived_rows_avoid_unique_conflict_and_queue_rows_skips_missing() {
    // 1) 模拟旧版建表（含全表级 UNIQUE(book,version,offset,decision_id)）的存量库
    let tmp = TempWorkspace::new("readux_ann_legacy_unique");
    let legacy_text = "家で本を読む。";
    let plan = DocumentPlan::new(Some("book1".into()), legacy_text, Default::default());
    let cur_v = version(&plan);
    let old_v = format!("{cur_v}:old_rev");
    {
        let db = tmp.work.db().unwrap();
        db.execute_batch(
            "CREATE TABLE units (
                book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
             CREATE TABLE contexts (
                book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                PRIMARY KEY(book,version,unit,sentence));
             CREATE TABLE samples (
                id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
                archived INTEGER DEFAULT 0,
                UNIQUE(book,version,offset,decision_id));",
        )
        .unwrap();
        insert_versioned_sample(
            &db,
            1,
            "book1",
            &cur_v,
            1,
            "d_dup",
            &["loc", "means"],
            "confirmed",
            Some("loc"),
            None,
            "已归档副本",
        );
        db.execute("UPDATE samples SET archived=1 WHERE id=1", [])
            .unwrap();
        insert_versioned_sample(
            &db,
            2,
            "book1",
            &old_v,
            1,
            "d_dup",
            &["loc", "means"],
            "confirmed",
            Some("means"),
            None,
            "待迁移",
        );
    }

    // open() 会补齐索引并将已归档行 decision_id 加后缀，使 migrate() 与后续提取均不冲突
    let opened = tmp.work.open("book1", legacy_text).unwrap();
    assert_eq!(opened["migrated"], 1);
    let migrated = tmp.work.detail("book1", 2).unwrap();
    assert_eq!(migrated["selected_option_id"], "means");

    // 同位置再次执行单元裁决持久化：已有 archived=1 行时不应冲突，且仍能更新活跃行
    {
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        let artifact = readux_nlp::disambiguation::DisambiguationArtifact {
            schema: "v1".into(),
            sentences: vec![make_sentence(legacy_text)],
            decisions: vec![readux_nlp::disambiguation::DecisionRecord {
                point: make_point("d_dup", &["loc", "means"]),
                outcome: None,
                tier: DecisionTier::FastLocal,
                applied: false,
            }],
        };
        Workspace::persist_unit_decisions(
            &tx,
            "book1",
            &cur_v,
            0,
            0,
            [0, legacy_text.chars().count()],
            legacy_text,
            &artifact,
            &[0],
        )
        .unwrap();
        tx.commit().unwrap();
    }

    // 2) 新建库允许 archived=1 与 archived=0 同位共存，但禁止两条 archived=0 冲突
    let fresh = TempWorkspace::new("readux_ann_fresh_unique");
    fresh.work.open("book1", "家で本を読む。").unwrap();
    fresh
        .work
        .register("book1", "著者A", "小説", "train")
        .unwrap();
    seed_sample_at(&fresh.work, "book1", 10, 1, "same_d");
    seed_sample_at(&fresh.work, "book1", 11, 2, "other_d");
    {
        let db = fresh.work.db().unwrap();
        db.execute("UPDATE samples SET archived=1 WHERE id=10", [])
            .unwrap();
    }
    // 新库部分唯一索引允许与 archived=1 同键插入
    seed_sample_at(&fresh.work, "book1", 12, 1, "same_d");
    let fv = version(&fresh.work.plan("book1").unwrap());
    {
        let db = fresh.work.db().unwrap();
        let dup = db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt)
             VALUES(13,'book1',?,0,0,1,'same_d','anchor:same_d','relation','で','で','家で本を読む。')",
            [&fv],
        );
        assert!(dup.is_err());
    }

    // 3) queue_rows 遇到已归档或不存在的 id 时应跳过而非报错
    let rows = fresh.work.queue_rows(&[10, 999_999, 12, 11]).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["id"], 12);
    assert_eq!(arr[1]["id"], 11);
}

#[test]
fn runtime_catalog_overlay_reflects_live_options_and_flags_option_missing_without_db_writes() {
    let _catalog_guard = CATALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    struct CatalogReset;
    impl Drop for CatalogReset {
        fn drop(&mut self) {
            let _ = readux_construction::construction::reload_catalog_from_str(
                readux_construction::construction::catalog_source(),
            );
        }
    }
    let _reset = CatalogReset;

    let base: Value = serde_json::from_str(readux_construction::construction::catalog_source()).unwrap();
    let make_catalog_with_rule = |candidates: &[&str], loc_label: &str, loc_gloss: &str| {
        let mut doc = base.clone();
        let mut display = serde_json::Map::new();
        for &c in candidates {
            if c == "loc" {
                display.insert(c.into(), json!({"label": loc_label, "gloss": loc_gloss}));
            } else {
                display.insert(c.into(), json!({"label": c, "gloss": format!("{c}_gloss")}));
            }
        }
        let mut synthetic = doc["relation_rules"].as_array().unwrap()[0].clone();
        synthetic["id"] = json!("rule.test.overlay");
        synthetic["entry_id"] = json!("で");
        synthetic["disambiguation_pool"] = json!({
            "default_tier": "fast_local",
            "default_sense_id": candidates[0],
            "candidate_pool": candidates,
            "hard_branches": [],
            "sense_display_map": display
        });
        doc["relation_rules"]
            .as_array_mut()
            .unwrap()
            .push(synthetic);
        serde_json::to_string(&doc).unwrap()
    };

    readux_construction::construction::reload_catalog_from_str(&make_catalog_with_rule(
        &["loc", "means"],
        "场所",
        "旧地点释义",
    ))
    .unwrap();

    let tmp = TempWorkspace::new("readux_ann_overlay");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    tmp.work.register("b1", "著者", "小説", "train").unwrap();
    let plan = tmp.work.plan("b1").unwrap();
    let v = version(&plan);
    {
        let db = tmp.work.db().unwrap();
        let sentence = make_sentence("家で本を読む。");
        let mut point = make_point("d_overlay", &["loc", "means"]);
        point.target = DecisionTarget::L9Relation {
            relation_id: "r1".into(),
            l7_ref_id: "l1".into(),
            rule_id: "rule.test.overlay".into(),
            entry_id: "で".into(),
        };
        let sent_hash =
            dataset::hash_sentence_64(&dataset::normalize_sentence_key("家で本を読む。"));
        db.execute(
            "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
             VALUES(?,?,?,?,?,?,?)",
            params!["b1", &v, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize, sent_hash],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
             VALUES(1,'b1',?,0,0,1,'d_overlay','anchor:d_overlay','relation','で','で','家で本を読む。','rule.test.overlay','loc,means',?)",
            params![&v, sent_hash],
        )
        .unwrap();
        db.execute(
            "INSERT INTO sample_payloads(sample_id, point) VALUES(1, ?)",
            params![rmp_serde::to_vec_named(&point).unwrap()],
        )
        .unwrap();
    }
    tmp.work
        .review("b1", 1, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET origin='random' WHERE id=1", [])
            .unwrap();
    }

    // 1) 修改词条文案与新增候选后，零 DB 写入即可读到最新 label/gloss/options，且 stale 仍为 0
    readux_construction::construction::reload_catalog_from_str(&make_catalog_with_rule(
        &["loc", "means", "cause"],
        "空间场所",
        "新版释义",
    ))
    .unwrap();
    let updated_detail = tmp.work.detail("b1", 1).unwrap();
    assert_eq!(updated_detail["stale"], 0);
    assert_eq!(updated_detail["option_missing"], false);
    let opts = updated_detail["point"]["options"].as_array().unwrap();
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[0]["label"], "空间场所");
    assert_eq!(opts[0]["gloss"], "新版释义");

    // 2) 若当前目录移除已选选项 loc，读时计算 option_missing=true，统计不丢失，导出严格拦截并报告
    readux_construction::construction::reload_catalog_from_str(&make_catalog_with_rule(
        &["means", "cause"],
        "空间场所",
        "新版释义",
    ))
    .unwrap();
    let missing_detail = tmp.work.detail("b1", 1).unwrap();
    assert_eq!(missing_detail["option_missing"], true);
    assert_eq!(missing_detail["stale"], 0);
    let page = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
    assert_eq!(page["rows"][0]["option_missing"], true);

    let ov = tmp.work.overview().unwrap();
    assert_eq!(ov["books"][0]["confirmed"], 1);

    let export_dir = tmp.dir.join("out");
    std::fs::create_dir_all(&export_dir).unwrap();
    let exp = tmp.work.export_sets(&export_dir, false, false).unwrap();
    assert_eq!(exp["train"], 0);
    assert_eq!(exp["skipped"]["option_missing"], 1);

    // 3) 若仅软分布 scores 中包含已下线选项，列表行与详情均应一致标出 option_missing=true
    readux_construction::construction::reload_catalog_from_str(&make_catalog_with_rule(
        &["loc", "means", "cause"],
        "空间场所",
        "新版释义",
    ))
    .unwrap();
    let mut dist = BTreeMap::new();
    dist.insert("means".to_string(), 0.7);
    dist.insert("cause".to_string(), 0.3);
    tmp.work
        .review("b1", 1, "confirmed", Some("means".into()), Some(dist), "")
        .unwrap();
    readux_construction::construction::reload_catalog_from_str(&make_catalog_with_rule(
        &["loc", "means"],
        "空间场所",
        "新版释义",
    ))
    .unwrap();
    let dist_detail = tmp.work.detail("b1", 1).unwrap();
    assert_eq!(dist_detail["option_missing"], true);
    let dist_page = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
    assert_eq!(dist_page["rows"][0]["option_missing"], true);

    // 4) 点击任意新选项即可直接覆写恢复
    let fixed = tmp
        .work
        .review("b1", 1, "confirmed", Some("means".into()), None, "")
        .unwrap();
    assert_eq!(fixed["option_missing"], false);
}

#[test]
fn v2_to_v3_migration_clears_legacy_stale_1_3_and_drops_sync_tables() {
    let tmp = TempWorkspace::new("readux_ann_v2_v3_mig");
    let text = "家で本を読む。";
    let plan = DocumentPlan::new(Some("b1".into()), text, Default::default());
    let cur_v = version(&plan);
    {
        let db = tmp.work.db().unwrap();
        create_fresh_schema(&db).unwrap();
        db.execute_batch(
            "ALTER TABLE samples ADD COLUMN policy INTEGER;
             CREATE TABLE IF NOT EXISTS rule_cache (id TEXT PRIMARY KEY, policy TEXT);
             CREATE TABLE IF NOT EXISTS rule_shapes (id TEXT PRIMARY KEY, shape TEXT);",
        )
        .unwrap();
        db.pragma_update(None, "user_version", 2i64).unwrap();
    }
    tmp.work.open("b1", text).unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d_s1");
    seed_sample_at(&tmp.work, "b1", 2, 2, "d_s2");
    seed_sample_at(&tmp.work, "b1", 3, 3, "d_s3");
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET stale=1 WHERE id=1", [])
            .unwrap();
        db.execute("UPDATE samples SET stale=2 WHERE id=2", [])
            .unwrap();
        db.execute("UPDATE samples SET stale=3 WHERE id=3", [])
            .unwrap();
        db.pragma_update(None, "user_version", 2i64).unwrap();
    }

    // 重建 Workspace 以触发 v2 -> v3 升级
    let work_v3 = Workspace::new(tmp.dir.join("annotations.sqlite"));
    let reopened = work_v3.open("b1", text).unwrap();
    assert_eq!(reopened["page"]["total"], 3);
    assert_eq!(work_v3.detail("b1", 1).unwrap()["stale"], 0);
    assert_eq!(work_v3.detail("b1", 2).unwrap()["stale"], 2);
    assert_eq!(work_v3.detail("b1", 2).unwrap()["unmatched"], true);
    assert_eq!(work_v3.detail("b1", 3).unwrap()["stale"], 0);

    let db = work_v3.db().unwrap();
    let ver: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    let has_rule_cache: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='rule_cache')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!has_rule_cache);
    let has_policy: bool = db
        .prepare("PRAGMA table_info(samples)")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .any(|name| name.as_deref() == Ok("policy"));
    assert!(!has_policy);
    let _ = cur_v;
}

#[test]
fn keep_unmatched_and_prediction_rules_work_without_stale_3_blocking() {
    let tmp = TempWorkspace::new("readux_ann_stale_relax");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d1");
    seed_sample_at(&tmp.work, "b1", 2, 2, "d2");
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET stale=2 WHERE id=2", [])
            .unwrap();
    }

    // 1) 未命中样本 (stale=2) 禁止写入模型建议，正常样本允许
    let pred = tmp
        .work
        .record_prediction("b1", 1, "loc", "依据", "m1", Some(0.9), 1, false)
        .unwrap();
    assert_eq!(pred["status"], "confirmed");
    assert!(tmp
        .work
        .record_prediction("b1", 2, "loc", "依据", "m1", Some(0.9), 1, false)
        .is_err());

    // 2) keep_unmatched 可将未命中标记清除以保留人工标注
    let kept = tmp
        .work
        .review("b1", 2, "keep_unmatched", None, None, "")
        .unwrap();
    assert_eq!(kept["stale"], 0);
    assert_eq!(kept["unmatched"], false);
}

#[test]
fn v1_to_v2_migration_splits_payloads_cleans_dead_archived_and_computes_hashes() {
    let tmp = TempWorkspace::new("readux_ann_v1_v2_mig");
    let text = "家で本を読む。森で鳥が鳴く。";
    let plan = DocumentPlan::new(Some("b1".into()), text, Default::default());
    let cur_v = version(&plan);

    {
        let db = tmp.work.db().unwrap();
        db.execute_batch(
            "CREATE TABLE units (
                book TEXT, version TEXT, unit INTEGER, PRIMARY KEY(book,version,unit));
             CREATE TABLE contexts (
                book TEXT, version TEXT, unit INTEGER, sentence INTEGER, payload BLOB NOT NULL, origin INTEGER,
                PRIMARY KEY(book,version,unit,sentence));
             CREATE TABLE samples (
                id INTEGER PRIMARY KEY, book TEXT, version TEXT, unit INTEGER, sentence INTEGER,
                offset INTEGER, decision_id TEXT, layer TEXT, category TEXT, surface TEXT, excerpt TEXT, point BLOB,
                status TEXT DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT DEFAULT '',
                archived INTEGER DEFAULT 0, UNIQUE(book,version,offset,decision_id));",
        )
        .unwrap();

        // 1) 活跃样本 2 条（1 已确认、1 待标注）
        insert_versioned_sample(
            &db,
            1,
            "b1",
            &cur_v,
            1,
            "active_1",
            &["loc", "means"],
            "confirmed",
            Some("loc"),
            None,
            "保留",
        );
        insert_versioned_sample(
            &db,
            2,
            "b1",
            &cur_v,
            10,
            "active_2",
            &["loc", "means"],
            "pending",
            None,
            None,
            "",
        );
        // 2) 曾编辑过的归档样本 1 条（必须保留）
        insert_versioned_sample(
            &db,
            3,
            "b1",
            &cur_v,
            2,
            "arch_edited",
            &["loc", "means"],
            "confirmed",
            Some("means"),
            None,
            "历史记录",
        );
        db.execute("UPDATE samples SET archived=1 WHERE id=3", [])
            .unwrap();
        // 3) 未触碰的死归档 pending 行 5 条（应被物理删除）
        for i in 0..5 {
            let sid = 10 + i;
            insert_versioned_sample(
                &db,
                sid,
                "b1",
                &cur_v,
                20 + i as usize,
                &format!("dead_{i}"),
                &["loc", "means"],
                "pending",
                None,
                None,
                "",
            );
            db.execute("UPDATE samples SET archived=1 WHERE id=?", [sid])
                .unwrap();
        }
        // 4) 孤立死 context 1 条（应被清理）
        db.execute(
            "INSERT INTO contexts VALUES('b1', 'dead_ctx_ver', 9, 0, ?, 0)",
            [rmp_serde::to_vec_named(&make_sentence("孤立句子。")).unwrap()],
        )
        .unwrap();
    }

    let opened = tmp.work.open("b1", text).unwrap();
    assert_eq!(opened["page"]["total"], 2);
    assert_eq!(opened["page"]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(opened["page"]["details"].as_array().unwrap().len(), 2);

    // 验证备份文件已生成
    assert!(tmp.dir.join("annotations.sqlite.v1.bak").is_file());

    let db = tmp.work.db().unwrap();
    let user_ver: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(user_ver, SCHEMA_VERSION);

    // 验证死归档行被删除，已编辑归档行与活跃行共 3 条完整保留且冷负载落入 sample_payloads
    let total_samples: usize = db
        .query_row("SELECT count(*) FROM samples", [], |r| r.get(0))
        .unwrap();
    let total_payloads: usize = db
        .query_row("SELECT count(*) FROM sample_payloads", [], |r| r.get(0))
        .unwrap();
    let archived_kept: usize = db
        .query_row("SELECT count(*) FROM samples WHERE archived=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let dead_ctx: usize = db
        .query_row(
            "SELECT count(*) FROM contexts WHERE version='dead_ctx_ver'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let zero_hash: usize = db
        .query_row(
            "SELECT count(*) FROM samples WHERE sentence_hash=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total_samples, 3);
    assert_eq!(total_payloads, 3);
    assert_eq!(archived_kept, 1);
    assert_eq!(dead_ctx, 0);
    assert_eq!(zero_hash, 0);
}

#[test]
fn query_page_paginates_filters_and_sorts_deterministically() {
    let tmp = TempWorkspace::new("readux_ann_query_page");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    for i in 1..=95i64 {
        seed_sample_at(&tmp.work, "b1", i, i as usize, &format!("d_{i}"));
    }
    tmp.work
        .review("b1", 5, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    tmp.work
        .review("b1", 10, "doubt", None, None, "疑问")
        .unwrap();

    let p0 = tmp.work.query_page("b1", &PageQuery::default()).unwrap();
    let p1 = tmp
        .work
        .query_page(
            "b1",
            &PageQuery {
                page: 1,
                ..Default::default()
            },
        )
        .unwrap();
    let p2 = tmp
        .work
        .query_page(
            "b1",
            &PageQuery {
                page: 2,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(p0["total"], 95);
    assert_eq!(p0["rows"].as_array().unwrap().len(), 40);
    assert_eq!(p0["details"].as_array().unwrap().len(), 40);
    assert_eq!(p1["rows"].as_array().unwrap().len(), 40);
    assert_eq!(p2["rows"].as_array().unwrap().len(), 15);
    assert_eq!(p0["facets"]["status_counts"]["confirmed"], 1);
    assert_eq!(p0["facets"]["status_counts"]["doubt"], 1);
    assert_eq!(p0["facets"]["status_counts"]["pending"], 93);

    // 随机分页稳定性：同种子跨 3 页覆盖全部 95 个 ID 且无重复
    let mut seen = std::collections::BTreeSet::new();
    for pg in 0..3 {
        let res = tmp
            .work
            .query_page(
                "b1",
                &PageQuery {
                    sort_mode: "random".into(),
                    random_seed: 42,
                    page: pg,
                    include_details: false,
                    ..Default::default()
                },
            )
            .unwrap();
        for r in res["rows"].as_array().unwrap() {
            seen.insert(r["id"].as_i64().unwrap());
        }
    }
    assert_eq!(seen.len(), 95);

    // 状态筛选
    let confirmed_only = tmp
        .work
        .query_page(
            "b1",
            &PageQuery {
                status: "confirmed".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(confirmed_only["total"], 1);
    assert_eq!(confirmed_only["rows"][0]["id"], 5);
}

#[test]
fn v3_to_v4_migration_and_readonly_open_work() {
    let tmp = TempWorkspace::new("readux_ann_v3_v4_mig");
    let text = "家で本を読む。";
    tmp.work.open("b1", text).unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d_1");
    seed_sample_at(&tmp.work, "b1", 2, 3, "d_2");
    tmp.work
        .review("b1", 2, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET stale=2 WHERE id=2", [])
            .unwrap();
        db.execute("DROP INDEX IF EXISTS idx_samples_unmatched", [])
            .unwrap();
        db.pragma_update(None, "user_version", 3i64).unwrap();
    }

    let work_v4 = Workspace::new(tmp.dir.join("annotations.sqlite"));
    let opened = work_v4.open("b1", text).unwrap();
    assert_eq!(opened["page"]["total"], 2);
    assert_eq!(opened["facets"]["stale_unit_count"], 1);
    assert_eq!(opened["facets"]["unmatched_count"], 1);
    assert_eq!(opened["facets"]["status_counts"]["pending"], 1);
    assert_eq!(opened["facets"]["status_counts"]["confirmed"], 1);

    let db = work_v4.db().unwrap();
    let ver: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    let has_idx: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name='idx_samples_unmatched')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(has_idx);

    // 再次打开应走纯只读快路径且返回一致分页结果
    let reopened = work_v4.open("b1", text).unwrap();
    assert_eq!(reopened["page"]["total"], 2);
    assert_eq!(reopened["page"]["details"].as_array().unwrap().len(), 2);
}

#[test]
fn v4_to_v5_indexes_and_duplicate_suffix_units_cleanup_work() {
    let tmp = TempWorkspace::new("readux_ann_v4_v5_mig");
    let text = "家で本を読む。";
    tmp.work.open("b1", text).unwrap();
    let cur_v = version(&tmp.work.plan("b1").unwrap());
    {
        let db = tmp.work.db().unwrap();
        db.execute(
            "INSERT OR IGNORE INTO units(book,version,unit) VALUES('b1',?,0)",
            [&cur_v],
        )
        .unwrap();
        db.execute(
            "INSERT OR IGNORE INTO units(book,version,unit) VALUES('b1',?,0)",
            [format!("{cur_v}:old_cat")],
        )
        .unwrap();
        for idx in [
            "idx_samples_book_unit",
            "idx_samples_match",
            "idx_samples_ctx_ref",
            "idx_contexts_book_unit",
        ] {
            db.execute(&format!("DROP INDEX IF EXISTS {idx}"), [])
                .unwrap();
        }
        db.pragma_update(None, "user_version", 4i64).unwrap();
    }

    let work_v5 = Workspace::new(tmp.dir.join("annotations.sqlite"));
    work_v5.open("b1", text).unwrap();

    let db = work_v5.db().unwrap();
    let ver: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    for idx in [
        "idx_samples_book_unit",
        "idx_samples_match",
        "idx_samples_ctx_ref",
        "idx_contexts_book_unit",
    ] {
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",
                [idx],
                |r| r.get(0),
            )
            .unwrap();
        assert!(exists, "缺少索引 {idx}");
    }
    let leftover_suffix_units: i64 = db
        .query_row(
            "SELECT count(*) FROM units WHERE book='b1' AND instr(version, ':')>0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leftover_suffix_units, 0);
}

#[test]
fn v5_to_v6_migration_backfills_anchor_id_dedups_and_preserves_edits() {
    let tmp = TempWorkspace::new("readux_ann_v5_v6_mig");
    let text = "家で本を読む。";
    let v = readux_nlp::external::text_digest(text);
    {
        let db = Connection::open(tmp.dir.join("annotations.sqlite")).unwrap();
        // 手动构造 v5 表结构（不含 anchor_id / workspace_meta）并插入两条同位置重复样本（一条已确认，一条待标）
        db.execute_batch(
            "CREATE TABLE units (book TEXT NOT NULL, version TEXT NOT NULL, unit INTEGER NOT NULL, PRIMARY KEY(book, version, unit));
             CREATE TABLE contexts (book TEXT NOT NULL, version TEXT NOT NULL, unit INTEGER NOT NULL, sentence INTEGER NOT NULL, payload BLOB NOT NULL, origin INTEGER NOT NULL, sentence_hash INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(book, version, unit, sentence));
             CREATE TABLE sample_payloads (sample_id INTEGER PRIMARY KEY, point BLOB NOT NULL);
             CREATE TABLE samples (id INTEGER PRIMARY KEY, book TEXT NOT NULL, version TEXT NOT NULL, unit INTEGER NOT NULL, sentence INTEGER NOT NULL, offset INTEGER NOT NULL, decision_id TEXT, layer TEXT NOT NULL, category TEXT NOT NULL, surface TEXT NOT NULL, excerpt TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending', suggestion TEXT, reason TEXT, selected TEXT, scores TEXT, note TEXT NOT NULL DEFAULT '', context_version TEXT, origin TEXT, assisted INTEGER NOT NULL DEFAULT 0, provenance TEXT, model TEXT, confidence REAL, rubric_version INTEGER, stale INTEGER NOT NULL DEFAULT 0, rule_id TEXT, options TEXT, archived INTEGER NOT NULL DEFAULT 0, split TEXT, sentence_hash INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE corpus (book TEXT PRIMARY KEY, version TEXT NOT NULL, author TEXT, genre TEXT, split TEXT);
             CREATE TABLE quotas (category TEXT, genre TEXT, split TEXT, target INTEGER, PRIMARY KEY(category, genre, split));
             CREATE UNIQUE INDEX sample_active_unique ON samples(book, version, offset, decision_id) WHERE archived=0;",
        )
        .unwrap();
        db.execute("INSERT INTO corpus(book,version) VALUES('b1',?1)", [&v])
            .unwrap();
        let sent = make_sentence(text);
        let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(text));
        db.execute(
            "INSERT INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash) VALUES('b1',?,0,0,?,0,?)",
            params![&v, rmp_serde::to_vec_named(&sent).unwrap(), sent_hash],
        )
        .unwrap();
        // 样本 1（未编辑 pending）和样本 2（已人工确认）落在同一句内偏移 [1, 2]，迁移后必须保留已确认样本 2、安全归档重复副本 1
        for (id, did, status, sel) in [
            (1i64, "old_did_1", "pending", None),
            (2i64, "old_did_2", "confirmed", Some("loc")),
        ] {
            let mut pt = make_point(did, &["loc", "means"]);
            pt.anchor_id.clear();
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,status,selected,sentence_hash)
                 VALUES(?1,'b1',?2,0,0,1,?3,'relation','で','で',?4,?5,?6,?7)",
                params![id, &v, did, text, status, sel, sent_hash],
            )
            .unwrap();
            db.execute(
                "INSERT INTO sample_payloads(sample_id,point) VALUES(?1,?2)",
                params![id, rmp_serde::to_vec_named(&pt).unwrap()],
            )
            .unwrap();
        }
        db.pragma_update(None, "user_version", 5i64).unwrap();
    }

    let work_v6 = Workspace::new(tmp.dir.join("annotations.sqlite"));
    let opened = work_v6.open("b1", text).unwrap();
    assert_eq!(opened["page"]["total"], 1);
    assert_eq!(opened["page"]["rows"][0]["id"], 2);
    assert_eq!(opened["page"]["rows"][0]["status"], "confirmed");
    assert!(tmp.dir.join("annotations.sqlite.v5.bak").exists());

    let db = work_v6.db().unwrap();
    let ver: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    let reason: Option<String> = db
        .query_row("SELECT archive_reason FROM samples WHERE id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(reason.as_deref(), Some("migration_dedup"));
}

#[test]
fn workspace_meta_blocks_older_catalog_writes_and_allows_reads() {
    let _catalog_guard = CATALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    struct CatalogReset;
    impl Drop for CatalogReset {
        fn drop(&mut self) {
            let _ = readux_construction::construction::reload_catalog_from_str(
                readux_construction::construction::catalog_source(),
            );
        }
    }
    let _reset = CatalogReset;

    let mut doc: Value = serde_json::from_str(readux_construction::construction::catalog_source()).unwrap();
    doc["catalog_generated_at"] = json!(100u64);
    readux_construction::construction::reload_catalog_from_str(&serde_json::to_string(&doc).unwrap())
        .unwrap();

    let tmp = TempWorkspace::new("readux_ann_write_protect");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d_1");
    {
        let db = tmp.work.db().unwrap();
        // 模拟更新的分支曾以 catalog_generated_at = 200 写入过该库
        db.execute(
            "INSERT OR REPLACE INTO workspace_meta(key, value, updated_at) VALUES('catalog_generated_at', '200', 1)",
            [],
        )
        .unwrap();
    }

    // 显式启用跨版本写保护时，旧目录仅可读取。
    tmp.work.set_allow_older_catalog(false);
    let status = tmp.work.write_protection_status().unwrap();
    assert!(matches!(
        status,
        WriteProtectionStatus::ReadOnlyProtected {
            db_catalog_generated_at: 200,
            current_catalog_generated_at: 100,
            ..
        }
    ));
    assert!(tmp.work.detail("b1", 1).is_ok());

    // 写操作必须被阻断
    let write_err = tmp
        .work
        .review("b1", 1, "confirmed", Some("loc".into()), None, "");
    assert!(write_err.is_err());

    // 显式允许旧目录后放行
    tmp.work.set_allow_older_catalog(true);
    assert_eq!(
        tmp.work.write_protection_status().unwrap(),
        WriteProtectionStatus::Writable
    );
    assert!(tmp
        .work
        .review("b1", 1, "confirmed", Some("loc".into()), None, "")
        .is_ok());
}


#[test]
fn v10_to_v11_migration_promotes_legacy_review_rows_to_confirmed_preserving_source() {
    let tmp = TempWorkspace::new("readux_ann_v10_to_v11");
    let work = &tmp.work;
    work.open("book_m", "家で本を読む。外で走る。").unwrap();
    work.register("book_m", "author_m", "novel", "train").unwrap();
    seed_sample(work, "book_m", 1, "dec_m1");
    seed_sample(work, "book_m", 2, "dec_m2");
    {
        let db = work.db().unwrap();
        db.execute(
            "UPDATE samples SET status='review', origin='synthesis', provenance='llm_synth',
             model='chat:gpt-5', suggestion='loc', selected=NULL, stale=1 WHERE id=1",
            [],
        )
        .unwrap();
        db.execute(
            "UPDATE samples SET status='review', origin='synthesis', provenance='llm_synth',
             model='chat:gpt-5', suggestion=NULL, selected=NULL WHERE id=2",
            [],
        )
        .unwrap();
        db.pragma_update(None, "user_version", 10).unwrap();
    }

    let reopened = Workspace::new(tmp.work.path.clone());
    let d1 = reopened.detail("book_m", 1).unwrap();
    assert_eq!(d1["status"], "confirmed");
    assert_eq!(d1["selected_option_id"], "loc");
    assert_eq!(d1["origin"], "synthesis");
    assert_eq!(d1["provenance"], "llm_synth");
    assert_eq!(d1["model"], "gpt-5");
    assert_eq!(d1["stale"], 0);

    let d2 = reopened.detail("book_m", 2).unwrap();
    assert_eq!(d2["status"], "pending");
}
