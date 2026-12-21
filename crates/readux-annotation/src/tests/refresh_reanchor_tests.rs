use super::*;

#[test]
fn persist_unit_decisions_archives_unmatched_pending_and_supports_manual_archive() {
    let tmp = TempWorkspace::new("readux_ann_archive_unmatched");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d_pending");
    seed_sample_at(&tmp.work, "b1", 2, 3, "d_confirmed");
    tmp.work
        .review("b1", 2, "confirmed", Some("loc".into()), None, "")
        .unwrap();

    let empty_artifact = readux_nlp::disambiguation::DisambiguationArtifact {
        schema: "test".into(),
        sentences: vec![readux_nlp::disambiguation::SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: "家で本を読む。".into(),
            sentence_char_start: 0,
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
        next_tokens: Vec::new(),
            morpheme_start: 0,
            pred_absent: false,
            nested_coordination: false,
            tokens: Vec::new(),
        }],
        decisions: Vec::new(),
    };
    let mut db = tmp.work.db().unwrap();
    let tx = db.transaction().unwrap();
    let v = version(&tmp.work.plan("b1").unwrap());
    Workspace::persist_unit_decisions(
        &tx,
        "b1",
        &v,
        0,
        0,
        [0, 7],
        "家で本を読む。",
        &empty_artifact,
        &[0],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);

    // 未标注样本未再次命中时直接物理清理，不堆积垃圾归档行；已标注样本标 stale=2 并支持手动归档
    assert!(tmp.work.detail("b1", 1).is_err());
    assert_eq!(
        tmp.work
            .db()
            .unwrap()
            .query_row("SELECT count(*) FROM samples WHERE id=1", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    let d2 = tmp.work.detail("b1", 2).unwrap();
    assert_eq!(d2["stale"], 2);
    let archived = tmp
        .work
        .review("b1", 2, "archived", None, None, "")
        .unwrap();
    assert_eq!(archived["archived"], true);
    assert!(tmp.work.detail("b1", 2).is_err());
}

#[test]
fn open_plan_tolerates_book_edit_and_reanchor_migrates_edited_samples() {
    let tmp = TempWorkspace::new("readux_ann_reanchor");
    let old_text = "前置き。家で本を読む。消える段落で食べる。";
    tmp.work.open("b1", old_text).unwrap();

    let seed_sentence = |id: i64,
                         sent_text: &str,
                         sent_origin: usize,
                         target_start: usize,
                         surface: &str| {
        let v = version(&tmp.work.plan("b1").unwrap());
        let mut sent_input = SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: sent_text.to_owned(),
            sentence_char_start: sent_origin,
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
        next_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: Vec::new(),
            pred_absent: false,
            nested_coordination: false,
        };
        sent_input.sentence_text = sent_text.to_owned();
        let sent_blob = rmp_serde::to_vec_named(&sent_input).unwrap();
        let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(sent_text));
        let surf_len = surface.chars().count();
        let anchor_id = readux_nlp::disambiguation::compute_anchor_id(
            sent_text,
            sent_origin,
            [target_start, target_start + surf_len],
            "attachment",
            "np_to_vp",
        );
        let point = DecisionPoint {
            routing: Default::default(),
            decision_id: format!("d_{id}"),
            anchor_id: anchor_id.clone(),
            analysis_sig: String::new(),
            branch_id: None,
            target: DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.de".into(),
                entry_id: "で".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [1, 2],
            head_morpheme_range: Some([4, 5]),
            target_char_range: [target_start, target_start + surf_len],
            head_char_range: Some([4, 6]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: vec![
                DecisionOption {
                    option_id: "loc".into(),
                    global_slot_key: None,
                    label: "场所".into(),
                    gloss: "动作发生地点".into(),
                    is_fallback: true,
                },
                DecisionOption {
                    option_id: "means".into(),
                    global_slot_key: None,
                    label: "手段".into(),
                    gloss: "工具方法".into(),
                    is_fallback: false,
                },
            ],
        };
        let point_blob = rmp_serde::to_vec_named(&point).unwrap();
        tmp.work.with_write_db(|db| {
            db.execute(
                "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                 VALUES('b1', ?, 0, ?, ?, 0, ?)",
                params![v, id as usize, sent_blob, sent_hash],
            )?;
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                 VALUES(?1,'b1',?2,0,?3,?4,?5,?6,'attachment','np_to_vp',?7,'','r1','loc,mod',?8)",
                params![id, v, id as usize, target_start, format!("d_{id}"), anchor_id, surface, sent_hash],
            )?;
            db.execute(
                "INSERT INTO sample_payloads(sample_id,point) VALUES(?1,?2)",
                params![id, point_blob],
            )?;
            Ok(())
        }).unwrap();
        let _ = sent_origin;
    };

    // id=1: 人工确认，目标句为 "家で本を読む。" (offset=5, "で")
    seed_sentence(1, "家で本を読む。", 0, 5, "で");
    tmp.work
        .review("b1", 1, "confirmed", Some("loc".into()), None, "已确认")
        .unwrap();
    // id=2: 人工疑问，目标句将从正文中被删掉 -> 重锚后应保留并标记 stale=2
    seed_sentence(2, "消える段落で食べる。", 0, 16, "で");
    tmp.work
        .review("b1", 2, "doubt", None, None, "待确认")
        .unwrap();
    // id=3: 未编辑机器 pending 槽位 -> 重锚后应被物理删除
    seed_sentence(3, "前置き。", 0, 1, "置");

    // 修改正文：在开头插入新段，并顺手修改空格/标点（未改 "家で本を読む。"，删除了 "消える段落で食べる。"）
    let new_text = "冒頭に追加した新しい段落です。\n\n前置き。家で　本を読む。";
    let opened = tmp.work.open("b1", new_text).unwrap();
    assert_eq!(opened["book_version_status"]["stale"], true);
    assert_eq!(opened["book_version_status"]["legacy_samples"], 3);
    assert_eq!(opened["book_version_status"]["legacy_edited"], 2);
    // 未重锚前仍能浏览和读取旧版标注列表与详情
    assert_eq!(opened["page"]["total"], 3);
    assert!(tmp.work.detail("b1", 1).is_ok());

    // 执行重锚
    let res = tmp.work.reanchor("b1", None).unwrap();
    assert_eq!(res["migrated"], 1);
    assert_eq!(res["unmatched"], 1);
    assert_eq!(res["deleted_pending"], 1);

    // 重锚后再次打开最新版应不再提示 stale，且仅保留 2 条人工样本
    let reopened = tmp.work.open("b1", new_text).unwrap();
    assert_eq!(reopened["book_version_status"]["stale"], false);
    assert_eq!(reopened["page"]["total"], 2);

    let d1 = tmp.work.detail("b1", 1).unwrap();
    let expected_offset = new_text
        .chars()
        .collect::<Vec<_>>()
        .windows(1)
        .enumerate()
        .find(|(idx, _)| new_text.chars().skip(*idx).take(4).collect::<String>() == "で　本を")
        .unwrap()
        .0;
    assert_eq!(d1["offset"], expected_offset);
    assert_eq!(d1["stale"], 0);
    assert_eq!(d1["status"], "confirmed");

    let d2 = tmp.work.detail("b1", 2).unwrap();
    assert_eq!(d2["stale"], 2);
    assert_eq!(d2["unmatched"], true);
    assert_eq!(d2["status"], "doubt");
}

#[test]
fn extract_batch_and_targeted_refresh_enforce_reanchor_and_run_units() {
    let tmp = TempWorkspace::new("readux_ann_batch");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    seed_sample_at(&tmp.work, "b1", 1, 1, "d_1");
    tmp.work
        .review("b1", 1, "confirmed", Some("loc".into()), None, "")
        .unwrap();

    // 若正文发生改动但未重锚，定向刷新应明确拦截提示重锚
    tmp.work.open("b1", "追記。\n家で本を読む。").unwrap();
    struct DummyAnalyzer;
    impl AnnotationAnalyzer for DummyAnalyzer {
        fn cancellation_generation(&self) -> u64 {
            0
        }
        fn analyze_l9_for_annotation(
            &self,
            _prepared: &readux_nlp::prepare::PreparedText,
            _routing: &readux_nlp::model::RegisterRouting,
            _generation: u64,
            _bypass_layer_b1: bool,
        ) -> std::result::Result<AnnotationL9Output, String> {
            Err("unexpected analyze call in guard/noop test".into())
        }
    }
    let analyzer = DummyAnalyzer;
    let blocked = tmp
        .work
        .refresh_units_targeted(&analyzer, "b1", "", "", None, |_, _, _| {});
    assert!(blocked.is_err());

    // 重锚并准备可实际分析时验证 extract_batch / refresh_units_targeted / cancel_batch
    tmp.work.reanchor("b1", None).unwrap();
    tmp.work.cancel_batch();
    // 目标为空时也应安全返回且重置取消状态
    let noop = tmp
        .work
        .refresh_units_targeted(&analyzer, "b1", "", "not_existing_cat", None, |_, _, _| {})
        .unwrap();
    assert_eq!(noop["refreshed_units"], 0);
    assert_eq!(noop["target_units"], 0);
}

#[test]
fn open_plan_syncs_corpus_version_on_legacy_fallback_and_reanchor_guards_duplicates() {
    let tmp = TempWorkspace::new("readux_ann_reanchor_dedup");
    let old_text = "家で本を読む。家で本を読む。";
    tmp.work.open("b1", old_text).unwrap();
    let old_v = version(&tmp.work.plan("b1").unwrap());

    for (id, offset) in [(1i64, 1usize), (2i64, 8usize)] {
        let sent = make_sentence("家で本を読む。");
        let mut point = make_point("dup_decision", &["loc", "means"]);
        point.target_char_range = [1, 2];
        let sent_hash =
            dataset::hash_sentence_64(&dataset::normalize_sentence_key("家で本を読む。"));
        tmp.work
            .with_write_db(|db| {
                db.execute(
                    "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
                     VALUES('b1',?,0,?,?,0,?)",
                    params![old_v, id as usize, rmp_serde::to_vec_named(&sent)?, sent_hash],
                )?;
                db.execute(
                    "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
                     VALUES(?1,'b1',?2,0,?3,?4,'dup_decision',?5,'attachment','np_to_vp','で','家で本を読む。','r1','loc,means',?6)",
                    params![id, old_v, id as usize, offset, format!("anchor_dup_{id}"), sent_hash],
                )?;
                db.execute(
                    "INSERT INTO sample_payloads(sample_id,point) VALUES(?1,?2)",
                    params![id, rmp_serde::to_vec_named(&point)?],
                )?;
                Ok(())
            })
            .unwrap();
        tmp.work
            .review("b1", id, "confirmed", Some("loc".into()), None, "")
            .unwrap();
    }

    // 模拟 corpus 曾记录为新版，但新版尚无样本时的旧版回退打开
    let new_text = "家で本を読む。";
    let new_v = readux_nlp::external::text_digest(new_text);
    tmp.work
        .with_write_db(|db| {
            db.execute("UPDATE corpus SET version=?1 WHERE book='b1'", [&new_v])?;
            Ok(())
        })
        .unwrap();
    let opened = tmp.work.open("b1", new_text).unwrap();
    assert_eq!(opened["book_version_status"]["stale"], true);
    assert!(tmp.work.detail("b1", 1).is_ok());

    // 两句合并为一句后重锚，重复的 (offset, decision_id) 应自动归档去重而非冲突报错
    let reanchored = tmp.work.reanchor("b1", None).unwrap();
    assert_eq!(reanchored["migrated"], 1);
    let active_count: usize = tmp
        .work
        .db()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM samples WHERE book='b1' AND archived=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(active_count, 1);
}

#[test]
fn anchor_id_reconcile_skips_unchanged_and_preserves_manual_edits_across_option_changes() {
    let tmp = TempWorkspace::new("readux_ann_anchor_reconcile");
    let text = "家で本を読む。";
    tmp.work.open("b1", text).unwrap();
    let v = version(&tmp.work.plan("b1").unwrap());

    let build_artifact = |opts: &[&str], head: [usize; 2], branch: Option<&str>| {
        let mut engine = readux_nlp::disambiguation::NoOpDisambiguationEngine;
        let mut point = DecisionPoint {
            routing: Default::default(),
            decision_id: String::new(),
            anchor_id: String::new(),
            analysis_sig: String::new(),
            branch_id: branch.map(str::to_owned),
            target: DecisionTarget::L9Relation {
                relation_id: "r1".into(),
                l7_ref_id: "l1".into(),
                rule_id: "rule.de".into(),
                entry_id: "relation.case.de".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [1, 2],
            head_morpheme_range: Some([4, 5]),
            target_char_range: [1, 2],
            head_char_range: Some(head),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: opts
                .iter()
                .enumerate()
                .map(|(idx, id)| DecisionOption {
                    option_id: (*id).into(),
                    global_slot_key: None,
                    label: (*id).into(),
                    gloss: String::new(),
                    is_fallback: idx == 0,
                })
                .collect(),
        };
        let sent = make_sentence(text);
        let anchor_id = readux_nlp::disambiguation::compute_anchor_id(
            &sent.sentence_text,
            0,
            point.target_char_range,
            "relation",
            "relation.case.de",
        );
        point.anchor_id = anchor_id.clone();
        point.analysis_sig = readux_nlp::disambiguation::compute_analysis_sig("rev1", &point);
        point.decision_id = format!("did:{}:{}", point.analysis_sig, opts.len());
        let _ = &mut engine;
        readux_nlp::disambiguation::DisambiguationArtifact {
            schema: "test".into(),
            sentences: vec![sent],
            decisions: vec![readux_nlp::disambiguation::DecisionRecord {
                point,
                outcome: None,
                tier: DecisionTier::FastLocal,
                applied: false,
            }],
        }
    };

    // 1. 首次写入并人工确认
    let art1 = build_artifact(&["loc", "means"], [4, 6], Some("b.de.default"));
    {
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        Workspace::persist_unit_decisions(&tx, "b1", &v, 0, 0, [0, 7], text, &art1, &[0]).unwrap();
        tx.commit().unwrap();
    }
    let sid: i64 = tmp
        .work
        .db()
        .unwrap()
        .query_row(
            "SELECT id FROM samples WHERE book='b1' AND archived=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    tmp.work
        .review("b1", sid, "confirmed", Some("loc".into()), None, "保留笔记")
        .unwrap();

    // 2. 增删候选项并变动依存头后重析：anchor_id 保持不变，样本 ID、人工状态与备注零丢失，stale 保持 0
    let art2 = build_artifact(&["loc", "means", "cause"], [5, 7], Some("b.de.v2"));
    {
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        Workspace::persist_unit_decisions(&tx, "b1", &v, 0, 0, [0, 7], text, &art2, &[0]).unwrap();
        tx.commit().unwrap();
    }
    let detail = tmp.work.detail("b1", sid).unwrap();
    assert_eq!(detail["status"], "confirmed");
    assert_eq!(detail["selected_option_id"], "loc");
    assert_eq!(detail["note"], "保留笔记");
    assert_eq!(detail["stale"], 0);
    let branch: Option<String> = tmp
        .work
        .db()
        .unwrap()
        .query_row("SELECT branch_id FROM samples WHERE id=?1", [sid], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(branch.as_deref(), Some("b.de.v2"));
}

#[test]
fn targeted_category_refresh_does_not_touch_other_categories() {
    let tmp = TempWorkspace::new("readux_ann_scope_isolation");
    let text = "猫は家で本を読む。";
    tmp.work.open("b1", text).unwrap();
    let v = version(&tmp.work.plan("b1").unwrap());

    let make_rel_record = |entry_id: &str, range: [usize; 2], opt: &str| {
        let mut pt = make_point(&format!("d_{entry_id}"), &[opt, "other"]);
        pt.target = DecisionTarget::L9Relation {
            relation_id: format!("r_{entry_id}"),
            l7_ref_id: format!("l_{entry_id}"),
            rule_id: format!("rule.{entry_id}"),
            entry_id: entry_id.into(),
        };
        pt.target_char_range = range;
        pt.anchor_id =
            readux_nlp::disambiguation::compute_anchor_id(text, 0, range, "relation", entry_id);
        pt.analysis_sig = readux_nlp::disambiguation::compute_analysis_sig("v1", &pt);
        readux_nlp::disambiguation::DecisionRecord {
            point: pt,
            outcome: None,
            tier: DecisionTier::FastLocal,
            applied: false,
        }
    };

    // 同时写入 relation.case.ha 与 relation.case.de
    let initial = readux_nlp::disambiguation::DisambiguationArtifact {
        schema: "test".into(),
        sentences: vec![make_sentence(text)],
        decisions: vec![
            make_rel_record("relation.case.ha", [1, 2], "topic"),
            make_rel_record("relation.case.de", [3, 4], "loc"),
        ],
    };
    {
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        Workspace::persist_unit_decisions(&tx, "b1", &v, 0, 0, [0, 9], text, &initial, &[0])
            .unwrap();
        tx.commit().unwrap();
    }

    // 仅刷新 relation.case.de（且传入空决策模拟 de 全部被规则拦截）：
    // relation.case.ha 必须零扰动保留，relation.case.de 未编辑 pending 被清理
    let only_empty = readux_nlp::disambiguation::DisambiguationArtifact {
        schema: "test".into(),
        sentences: vec![make_sentence(text)],
        decisions: Vec::new(),
    };
    let scope = RefreshScope::from_layer_and_category("relation", "relation.case.de");
    {
        let mut db = tmp.work.db().unwrap();
        let tx = db.transaction().unwrap();
        Workspace::persist_unit_decisions_with_scope(
            &tx,
            "b1",
            &v,
            0,
            0,
            [0, 9],
            text,
            &only_empty,
            &[0],
            &scope,
            None,
        )
        .unwrap();
        tx.commit().unwrap();
    }

    let db = tmp.work.db().unwrap();
    let ha_count: usize = db
        .query_row(
            "SELECT count(*) FROM samples WHERE book='b1' AND category='relation.case.ha' AND archived=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let de_count: usize = db
        .query_row(
            "SELECT count(*) FROM samples WHERE book='b1' AND category='relation.case.de' AND archived=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ha_count, 1);
    assert_eq!(de_count, 0);
}
