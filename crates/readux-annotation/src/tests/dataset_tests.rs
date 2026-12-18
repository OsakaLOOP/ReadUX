use super::*;

#[test]
fn chat_batch_import_is_partial_and_resumable() {
    let tmp = TempWorkspace::new("readux_chat");
    let work = &tmp.work;
    work.open("b", "家で本を読む。").unwrap();
    work.register("b", "作者", "现代小说", "train").unwrap();
    seed_sample(work, "b", 1, "one");
    seed_sample(work, "b", 2, "two");
    let category = work.detail("b", 1).unwrap()["category"].clone();
    let mut guide = json!({"version":1,"category":category,"prompt":""});
    let draw = json!({"books":["b"],"mode":"chat","amount":2,"category":category,"model":"local"});
    let id = work.training_draw(&draw, &guide).unwrap().as_i64().unwrap();
    guide["version"] = json!(2);
    let row = format!("{id}-001\tloc\t92%");
    let bad = format!("{id}-002\tunknown");
    let text = format!("编号\t义项\n{row}\n{row}\n{bad}");
    let result = work.chat_batch(id, &guide, "import", &text).unwrap();
    assert_eq!(result["invalid"], json!([bad]));
    assert_eq!(result["imported"], 1);
    assert_eq!(result["skipped"], 1);
    let rest = work.chat_batch(id, &guide, "open", "").unwrap();
    assert_eq!(rest["items"][0]["number"], 2);
    let second = format!("{id}-002\tX");
    let result = work.chat_batch(id, &guide, "import", &second).unwrap();
    assert_eq!(result["remaining"], 0);
    assert!(work.training_stats(&[]).unwrap()["batches"].as_array().unwrap().is_empty());
}

#[test]
fn register_allows_updating_and_cross_split_author_while_blocking_duplicate_text() {
    let tmp = TempWorkspace::new("readux_ann_register");
    tmp.work.open("b1", "家で本を読む。").unwrap();
    tmp.work.register("b1", "Natsume", "小説", "train").unwrap();

    // 允许同作者跨数据集（例如对比同作者跨书评估），不再强锁同一 split
    tmp.work.open("b2", "公園で友達と話す。").unwrap();
    tmp.work
        .register("b2", "natsume", "小説", "blind_test")
        .unwrap();

    // 已入池书籍可随时调整作者、体裁与集合归属，也可移出后再重新入池
    tmp.work
        .register("b1", "夏目漱石", "現代小説", "calibration")
        .unwrap();
    tmp.work.unregister("b1").unwrap();
    tmp.work
        .register("b1", "夏目漱石", "現代小説", "train")
        .unwrap();

    // 相同正文的不同书籍 ID 仍禁止同时入池
    tmp.work.open("b3", "家で本を読む。").unwrap();
    assert!(tmp.work.register("b3", "別著者", "小説", "train").is_err());
}

#[test]
fn pilot_and_synthesis_queues_prevent_duplicate_claims_and_leaks() {
    let tmp = TempWorkspace::new("readux_ann_queue");
    tmp.work.open("t1", "家で本を読む。").unwrap();
    tmp.work.register("t1", "著者1", "小説", "train").unwrap();
    seed_sample_at(&tmp.work, "t1", 1, 1, "t1_d1");
    seed_sample_at(&tmp.work, "t1", 2, 3, "t1_d2");

    tmp.work.open("t2", "駅で新聞を買う。").unwrap();
    tmp.work.register("t2", "著者2", "小説", "train").unwrap();
    seed_sample_at(&tmp.work, "t2", 3, 1, "t2_d1");
    seed_sample_at(&tmp.work, "t2", 4, 3, "t2_d2");

    tmp.work.open("bt", "海で泳ぐ。").unwrap();
    tmp.work
        .register("bt", "著者3", "小説", "blind_test")
        .unwrap();
    seed_sample_at(&tmp.work, "bt", 5, 1, "bt_d1");

    // 盲测集禁止领取 synthesis / uncertain / audit 队列
    assert!(tmp
        .work
        .queue("で", "小説", "blind_test", "synthesis", 1)
        .is_err());
    assert!(tmp
        .work
        .queue("で", "小説", "blind_test", "uncertain", 1)
        .is_err());
    assert!(tmp
        .work
        .queue("で", "小説", "blind_test", "audit", 1)
        .is_err());

    // 首次抽取 2 条先导配额：应跨两本书各取 1 条，并锁定 origin='random'
    let first = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
    let first_arr = first.as_array().unwrap();
    assert_eq!(first_arr.len(), 2);
    let first_ids: std::collections::BTreeSet<i64> = first_arr
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    let first_books: std::collections::BTreeSet<&str> = first_arr
        .iter()
        .map(|r| r["book_id"].as_str().unwrap())
        .collect();
    assert_eq!(first_books.len(), 2);
    assert!(first_arr.iter().all(|r| r["origin"] == "random"));

    // 未确认前重复抽取：应优先返回已锁定配额，不得重复占用剩余样本
    let repeat = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
    let repeat_ids: std::collections::BTreeSet<i64> = repeat
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(repeat_ids, first_ids);

    // synthesis 队列不得抽取已被先导配额锁定的样本
    let synth = tmp
        .work
        .queue("で", "小説", "train", "synthesis", 10)
        .unwrap();
    let synth_ids: std::collections::BTreeSet<i64> = synth
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(synth_ids.len(), 2);
    assert!(synth_ids.is_disjoint(&first_ids));

    // 确认 1 条先导样本后，剩余配额自动缩减为 1，再确认第 2 条后归零
    let mut iter = first_ids.iter().copied();
    let id_a = iter.next().unwrap();
    let id_b = iter.next().unwrap();
    let book_a = first_arr.iter().find(|r| r["id"] == id_a).unwrap()["book_id"]
        .as_str()
        .unwrap();
    let book_b = first_arr.iter().find(|r| r["id"] == id_b).unwrap()["book_id"]
        .as_str()
        .unwrap();
    tmp.work
        .review(book_a, id_a, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    let left = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
    let left_arr = left.as_array().unwrap();
    assert_eq!(left_arr.len(), 1);
    assert_eq!(left_arr[0]["id"], id_b);

    tmp.work
        .review(book_b, id_b, "confirmed", Some("means".into()), None, "")
        .unwrap();
    let empty = tmp.work.queue("で", "小説", "train", "pilot", 2).unwrap();
    assert_eq!(empty.as_array().unwrap().len(), 0);
}

#[test]
fn export_sets_accepts_reviewed_random_samples_for_evaluation() {
    let tmp = TempWorkspace::new("readux_ann_export_sets");

    // 训练集：包含 random/human、random/llm_verified、manual/human、synthesis/llm_synth
    tmp.work.open("tr", "家で本を読む。").unwrap();
    tmp.work.register("tr", "著者T", "小説", "train").unwrap();
    seed_sample_at(&tmp.work, "tr", 101, 1, "tr_pilot");
    seed_sample_at(&tmp.work, "tr", 102, 2, "tr_llm_ver");
    seed_sample_at(&tmp.work, "tr", 103, 3, "tr_manual");
    seed_sample_at(&tmp.work, "tr", 104, 4, "tr_synth");
    {
        let db = tmp.work.db().unwrap();
        db.execute(
            "UPDATE samples SET origin='random' WHERE id IN (101,102)",
            [],
        )
        .unwrap();
    }
    tmp.work
        .review("tr", 101, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    tmp.work
        .record_prediction("tr", 102, "means", "r", "m", Some(0.9), 1, false)
        .unwrap();
    tmp.work
        .review("tr", 102, "confirmed", Some("means".into()), None, "")
        .unwrap();
    tmp.work
        .review("tr", 103, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    tmp.work
        .record_prediction("tr", 104, "loc", "synth", "m", Some(0.8), 1, true)
        .unwrap();

    // 盲测集与校准集：仅允许 origin='random' AND provenance='human' AND stale=0
    for (book, author, text, base_id, split) in [
        ("cal", "著者C", "森で鳥が鳴く。", 200i64, "calibration"),
        ("bt", "著者B", "川で魚が跳ねる。", 300i64, "blind_test"),
    ] {
        tmp.work.open(book, text).unwrap();
        tmp.work.register(book, author, "小説", split).unwrap();
        seed_sample_text(
            &tmp.work,
            book,
            base_id + 1,
            1,
            &format!("{book}_pure"),
            text,
        );
        seed_sample_text(
            &tmp.work,
            book,
            base_id + 2,
            2,
            &format!("{book}_manual"),
            text,
        );
        seed_sample_text(
            &tmp.work,
            book,
            base_id + 3,
            3,
            &format!("{book}_llm_ver"),
            text,
        );
        seed_sample_text(
            &tmp.work,
            book,
            base_id + 4,
            4,
            &format!("{book}_assisted"),
            text,
        );
        seed_sample_text(
            &tmp.work,
            book,
            base_id + 5,
            5,
            &format!("{book}_synth_leak"),
            text,
        );
        {
            let db = tmp.work.db().unwrap();
            db.execute(
                "UPDATE samples SET origin='random' WHERE id IN (?,?,?)",
                params![base_id + 1, base_id + 3, base_id + 4],
            )
            .unwrap();
        }
        // 纯人工先导
        tmp.work
            .review(book, base_id + 1, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        // 手动浏览来源
        tmp.work
            .review(book, base_id + 2, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        // 经过模型建议确认（llm_verified）
        tmp.work
            .record_prediction(book, base_id + 3, "loc", "r", "m", Some(0.9), 1, false)
            .unwrap();
        tmp.work
            .review(book, base_id + 3, "confirmed", Some("loc".into()), None, "")
            .unwrap();
        // 模型提示后退回 pending 再人工确认（provenance='assisted'）
        tmp.work
            .record_prediction(book, base_id + 4, "loc", "r", "m", Some(0.9), 1, false)
            .unwrap();
        tmp.work
            .review(book, base_id + 4, "pending", None, None, "")
            .unwrap();
        tmp.work
            .review(
                book,
                base_id + 4,
                "confirmed",
                Some("means".into()),
                None,
                "",
            )
            .unwrap();
        // 即使底层异常存在 synthesis/llm_synth 行，导出也必须阻断
        {
            let db = tmp.work.db().unwrap();
            db.execute(
                "UPDATE samples SET origin='synthesis',status='review',provenance='llm_synth',selected='loc' WHERE id=?",
                [base_id + 5],
            )
            .unwrap();
        }
    }

    let read_ids = |p: PathBuf| -> Vec<i64> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                serde_json::from_str::<Value>(l).unwrap()["id"]
                    .as_i64()
                    .unwrap()
            })
            .collect()
    };

    let out_strict = tmp.dir.join("out_strict");
    std::fs::create_dir_all(&out_strict).unwrap();
    let stats_strict = tmp.work.export_sets(&out_strict, false, false).unwrap();
    assert_eq!(stats_strict["train"], 2);
    assert_eq!(stats_strict["calibration"], 3);
    assert_eq!(stats_strict["blind_test"], 3);
    assert_eq!(stats_strict["blind_test_scopes"]["cross_author"], 3);
    assert_eq!(read_ids(out_strict.join("train.jsonl")), vec![101, 102]);
    assert_eq!(
        read_ids(out_strict.join("calibration.jsonl")),
        vec![201, 203, 204]
    );
    assert_eq!(
        read_ids(out_strict.join("blind_test.jsonl")),
        vec![301, 303, 304]
    );

    // 开启 include_synth 与 include_manual 时，仅训练集放开，校准与盲测仍严格隔离
    let out_full = tmp.dir.join("out_full");
    std::fs::create_dir_all(&out_full).unwrap();
    let stats_full = tmp.work.export_sets(&out_full, true, true).unwrap();
    assert_eq!(stats_full["train"], 4);
    assert_eq!(stats_full["calibration"], 3);
    assert_eq!(stats_full["blind_test"], 3);
    assert_eq!(
        read_ids(out_full.join("train.jsonl")),
        vec![101, 102, 103, 104]
    );
    assert_eq!(
        read_ids(out_full.join("calibration.jsonl")),
        vec![201, 203, 204]
    );
    assert_eq!(
        read_ids(out_full.join("blind_test.jsonl")),
        vec![301, 303, 304]
    );
}

#[test]
fn split_book_and_export_enforce_zero_sentence_overlap_and_eval_scopes() {
    let tmp = TempWorkspace::new("readux_ann_split_and_overlap");
    tmp.work
        .open(
            "mix",
            "家で本を読む。森で鳥が鳴く。川で魚が跳ねる。山で風が吹く。",
        )
        .unwrap();
    tmp.work.register("mix", "著者M", "小説", "train").unwrap();

    let seed_with_sentence = |book: &str,
                              id: i64,
                              sent_idx: usize,
                              offset: usize,
                              sent_text: &str,
                              did: &str| {
        let plan = tmp.work.plan(book).unwrap();
        let v = version(&plan);
        let db = tmp.work.db().unwrap();
        let sentence = make_sentence(sent_text);
        let point = make_point(did, &["loc", "means"]);
        let sent_hash = dataset::hash_sentence_64(&dataset::normalize_sentence_key(sent_text));
        db.execute(
            "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
             VALUES(?,?,?,?,?,?,?)",
            params![book, &v, 0usize, sent_idx, rmp_serde::to_vec_named(&sentence).unwrap(), offset, sent_hash],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![id, book, &v, 0usize, sent_idx, offset, did, point.anchor_id, "relation", "で", "で", sent_text, "rule.de", "loc,means", sent_hash],
        )
        .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
            params![id, rmp_serde::to_vec_named(&point).unwrap()],
        )
        .unwrap();
    };

    // 同一句子内的两个裁决点必须同属一个集合；另外 3 句分别承载训练/校准/盲测
    seed_with_sentence("mix", 1, 0, 1, "家で本を読む。", "m_s0_a");
    seed_with_sentence("mix", 2, 0, 2, "家で本を読む。", "m_s0_b");
    seed_with_sentence("mix", 3, 1, 10, "森で鳥が鳴く。", "m_s1");
    seed_with_sentence("mix", 4, 2, 20, "川で魚が跳ねる。", "m_s2");
    seed_with_sentence("mix", 5, 3, 30, "山で風が吹く。", "m_s3");

    // 书内按句切分，同句 sample 1 和 2 必须落在同一个 split
    let split_res = tmp.work.split_book("mix", 50, 25, 25, Some(7)).unwrap();
    assert_eq!(split_res["sentences"], 4);
    let d1 = tmp.work.detail("mix", 1).unwrap();
    let d2 = tmp.work.detail("mix", 2).unwrap();
    assert_eq!(d1["split"], d2["split"]);
    assert_eq!(d1["book_split"], "mixed");

    // 手动按句指定：句 0 -> train，句 1 -> blind_test（同书），并加入一本同句重复的训练集书与一本跨作者盲测书
    tmp.work.set_sample_split("mix", 1, Some("train")).unwrap();
    assert_eq!(tmp.work.detail("mix", 2).unwrap()["split"], "train");
    tmp.work
        .set_sample_split("mix", 3, Some("blind_test"))
        .unwrap();
    tmp.work
        .set_sample_split("mix", 4, Some("calibration"))
        .unwrap();
    tmp.work.set_sample_split("mix", 5, Some("train")).unwrap();

    for id in [1i64, 2, 3, 4, 5] {
        tmp.work
            .review("mix", id, "confirmed", Some("loc".into()), None, "")
            .unwrap();
    }
    {
        let db = tmp.work.db().unwrap();
        db.execute(
            "UPDATE samples SET origin='random' WHERE id IN (1,2,3,4,5)",
            [],
        )
        .unwrap();
    }

    // 另一本训练集书籍包含与 blind_test 相同的句子「森で鳥が鳴く。」以及独立句子「空で星が光る。」
    tmp.work
        .open("tr_dup", "森で鳥が鳴く。空で星が光る。")
        .unwrap();
    tmp.work
        .register("tr_dup", "著者X", "随筆", "train")
        .unwrap();
    seed_with_sentence("tr_dup", 10, 0, 1, "森で鳥が鳴く。", "dup_overlap");
    seed_with_sentence("tr_dup", 11, 1, 10, "空で星が光る。", "dup_clean");
    for id in [10i64, 11] {
        tmp.work
            .review("tr_dup", id, "confirmed", Some("means".into()), None, "")
            .unwrap();
    }
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET origin='random' WHERE id IN (10,11)", [])
            .unwrap();
    }

    // 跨作者盲测书籍
    tmp.work.open("bt_cross", "海で波が立つ。").unwrap();
    tmp.work
        .register("bt_cross", "著者Y", "随筆", "blind_test")
        .unwrap();
    seed_with_sentence("bt_cross", 20, 0, 1, "海で波が立つ。", "bt_cross_1");
    tmp.work
        .review("bt_cross", 20, "confirmed", Some("loc".into()), None, "")
        .unwrap();
    {
        let db = tmp.work.db().unwrap();
        db.execute("UPDATE samples SET origin='random' WHERE id=20", [])
            .unwrap();
    }

    // overview 统计应检测出 1 条跨集重叠句
    let ov = tmp.work.overview().unwrap();
    assert_eq!(ov["summary"]["overlap_sentences"], 1);
    assert_eq!(ov["summary"]["eval_breakdown"]["blind_test"]["in_book"], 1);
    assert_eq!(
        ov["summary"]["eval_breakdown"]["blind_test"]["cross_author"],
        1
    );

    // 导出：优先级 blind_test > calibration > train，重叠句「森で鳥が鳴く。」自动从 train 剔除
    let out = tmp.dir.join("out_disjoint");
    std::fs::create_dir_all(&out).unwrap();
    let stats = tmp
        .work
        .export_sets_with_options(&out, false, false, false)
        .unwrap();
    assert_eq!(stats["overlap_dropped"]["train"], 1);
    assert_eq!(stats["blind_test"], 2);
    assert_eq!(stats["blind_test_scopes"]["in_book"], 1);
    assert_eq!(stats["blind_test_scopes"]["cross_author"], 1);
    assert_eq!(stats["train"], 4);

    let read_lines = |p: PathBuf| -> Vec<Value> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect()
    };
    let train_items = read_lines(out.join("train.jsonl"));
    let blind_items = read_lines(out.join("blind_test.jsonl"));
    let cal_items = read_lines(out.join("calibration.jsonl"));

    let sents_of = |items: &[Value]| -> std::collections::BTreeSet<String> {
        items
            .iter()
            .map(|v| {
                v["sentence"]["sentence_text"]
                    .as_str()
                    .unwrap()
                    .trim()
                    .to_owned()
            })
            .collect()
    };
    let tr_s = sents_of(&train_items);
    let bl_s = sents_of(&blind_items);
    let ca_s = sents_of(&cal_items);
    assert!(tr_s.is_disjoint(&bl_s));
    assert!(tr_s.is_disjoint(&ca_s));
    assert!(bl_s.is_disjoint(&ca_s));

    // 分别产出书中盲测与跨书盲测子集文件
    let bt_in_book = read_lines(out.join("blind_test_in_book.jsonl"));
    let bt_cross_book = read_lines(out.join("blind_test_cross_book.jsonl"));
    assert_eq!(bt_in_book.len(), 1);
    assert_eq!(bt_in_book[0]["eval_scope"], "in_book");
    assert_eq!(bt_cross_book.len(), 1);
    assert_eq!(bt_cross_book[0]["eval_scope"], "cross_author");
}

#[test]
fn browse_returns_details_and_fallback_filter_and_pending_reset_releases_reserved() {
    let tmp = TempWorkspace::new("readux_browse_details");
    let work = &tmp.work;
    work.open("book_a", "学校で学ぶ。家で休む。").unwrap();
    work.register("book_a", "作者甲", "小说", "train").unwrap();
    seed_sample(work, "book_a", 1, "dec_1");
    seed_sample(work, "book_a", 2, "dec_2");
    let category = work.detail("book_a", 1).unwrap()["category"]
        .as_str()
        .unwrap()
        .to_owned();
    let db = work.db().unwrap();
    db.execute(
        "UPDATE samples SET fallback_option='loc', branch_id='b_loc', suppressed_by='rule_x' WHERE id=1",
        [],
    )
    .unwrap();
    db.execute("UPDATE samples SET fallback_option='ins' WHERE id=2", [])
        .unwrap();
    drop(db);

    // 1) browse 一次往返直接返回当页 details，且支持物化 fallback_option 筛选
    let browsed = work
        .training_draw(
            &json!({
                "mode": "browse",
                "split": "train",
                "category": category,
                "books": [],
                "focus": "loc",
                "amount": 10,
                "offset": 0,
                "includeDetails": true
            }),
            &Value::Null,
        )
        .unwrap();
    assert_eq!(browsed["total"], 1);
    assert_eq!(browsed["rows"].as_array().unwrap().len(), 1);
    assert_eq!(browsed["details"].as_array().unwrap().len(), 1);
    assert_eq!(browsed["rows"][0]["id"], 1);
    assert_eq!(browsed["details"][0]["id"], 1);

    // 2) 单书 query_page 返回 anchor_id / branch_id / suppressed_by
    let page = work
        .query_page(
            "book_a",
            &PageQuery {
                page: 0,
                page_size: 10,
                include_details: false,
                ..Default::default()
            },
        )
        .unwrap();
    let r1 = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == 1)
        .unwrap();
    assert_eq!(r1["branch_id"], "b_loc");
    assert_eq!(r1["suppressed_by"], "rule_x");
    assert!(r1["anchor_id"].as_str().is_some_and(|s| !s.is_empty()));

    // 3) 对话批次领取后，若未受模型辅助且人工重置为 pending，origin 应释放回 NULL 以允许重新抽样
    let drawn = work
        .training_draw(
            &json!({
                "mode": "chat",
                "category": category,
                "books": [],
                "amount": 1,
                "model": "gpt-test",
                "includeRows": true
            }),
            &json!({"version": 1, "prompt": "准则"}),
        )
        .unwrap();
    let reserved_id = drawn["items"][0]["id"].as_i64().unwrap();
    let reset = work
        .review("book_a", reserved_id, "pending", None, None, "")
        .unwrap();
    assert!(
        reset["origin"].is_null(),
        "resetting unassisted chat_reserved sample to pending should clear origin"
    );

    // 4) training_stats 将非 human/chat/api 的已确认样本归入 other 而非混入 human
    let db = work.db().unwrap();
    db.execute(
        "UPDATE samples SET status='confirmed', selected='loc', provenance='assisted', model=NULL WHERE id=2",
        [],
    )
    .unwrap();
    drop(db);
    let stats = work.training_stats(&[]).unwrap();
    let other_count: usize = stats["counts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["category"] == category && c["kind"] == "other")
        .map(|c| c["n"].as_u64().unwrap() as usize)
        .sum();
    assert_eq!(other_count, 1);
}


#[test]
fn parallel_chat_batches_draw_disjoint_and_auto_import_routes_by_batch_id() {
    let tmp = TempWorkspace::new("readux_ann_parallel_batches");
    let work = &tmp.work;
    work.open("book_p", "家で本を読む。外で走る。学校で学ぶ。公園で遊ぶ。駅で待つ。店で食べる。").unwrap();
    work.register("book_p", "author_p", "novel", "train").unwrap();
    for id in 1..=6i64 {
        seed_sample(work, "book_p", id, &format!("dec_{id}"));
    }
    let detail = work.detail("book_p", 1).unwrap();
    let category = detail["category"].as_str().unwrap().to_owned();

    let guide = json!({"version": 1, "prompt": "测试准则"});
    let drawn = work
        .training_draw(
            &json!({
                "mode": "chat",
                "category": category,
                "amount": 2,
                "batches": 3,
                "model": "gpt-test",
                "includeRows": true
            }),
            &guide,
        )
        .unwrap();
    let choice = drawn["first"]["items"][0]["choices"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let batches = drawn["batches"].as_array().unwrap();
    assert_eq!(batches.len(), 3);
    assert_eq!(drawn["total_items"], 6);
    let b1 = batches[0]["id"].as_i64().unwrap();
    let b2 = batches[1]["id"].as_i64().unwrap();
    let b3 = batches[2]["id"].as_i64().unwrap();
    assert_ne!(b1, b2);
    assert_ne!(b2, b3);

    // 验证 3 个批次样本完全互斥
    let mut seen_ids = std::collections::HashSet::new();
    for bid in [b1, b2, b3] {
        let opened = work.chat_batch(bid, &guide, "open", "").unwrap();
        let items = opened["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        for item in items {
            assert!(seen_ids.insert(item["id"].as_i64().unwrap()));
        }
    }
    assert_eq!(seen_ids.len(), 6);

    // 跨批次混贴 TSV，通过 import_auto 自动分流导入 b1 的 2 条与 b2 的 1 条，并保留非法行
    let tsv = format!(
        "{b1}-001\t{choice}\t0.9\t地点\n{b2}-001\t{choice}\t0.8\t手段\n{b1}-002\t{choice}\t0.95\t地点2\nbad-line\t{choice}\t0.5\t坏行\n"
    );
    let res = work
        .chat_batch(0, &json!({}), "import_auto", &tsv)
        .unwrap();
    assert_eq!(res["imported"], 3);
    assert_eq!(res["skipped"], 0);
    assert_eq!(res["invalid"].as_array().unwrap().len(), 1);

    let pending = work.pending_batches().unwrap();
    let pending_arr = pending.as_array().unwrap();
    // b1 已完成(remaining=0)，仅剩 b2(remaining=1) 与 b3(remaining=2)
    assert_eq!(pending_arr.len(), 2);
    let rem_map: std::collections::HashMap<i64, usize> = pending_arr
        .iter()
        .map(|v| (v["id"].as_i64().unwrap(), v["remaining"].as_u64().unwrap() as usize))
        .collect();
    assert_eq!(rem_map.get(&b1), None);
    assert_eq!(rem_map.get(&b2), Some(&1));
    assert_eq!(rem_map.get(&b3), Some(&2));
}


#[test]
fn export_pilot_pool_respects_flags_excludes_attachment_and_enriches_metadata() {
    let tmp = TempWorkspace::new("readux_ann_pilot_pool");
    let work = &tmp.work;
    work.open("book_train", "家で本を読む。外で走る。学校で学ぶ。公園で遊ぶ。").unwrap();
    work.register("book_train", "author_a", "novel", "train").unwrap();
    for id in 1..=4i64 {
        seed_sample(work, "book_train", id, &format!("dec_t_{id}"));
    }

    // 1: human random, 2: unverified chat llm_synth, 3: manual human, 4: attachment (must be excluded)
    let db = work.db().unwrap();
    db.execute(
        "UPDATE samples SET status='confirmed', selected='loc', origin='random', provenance='human' WHERE id=1",
        [],
    ).unwrap();
    db.execute(
        "UPDATE samples SET status='confirmed', selected='loc', origin='synthesis', provenance='llm_synth', model='chat:gpt-test' WHERE id=2",
        [],
    ).unwrap();
    db.execute(
        "UPDATE samples SET status='confirmed', selected='loc', origin='manual', provenance='human' WHERE id=3",
        [],
    ).unwrap();
    db.execute(
        "UPDATE samples SET status='confirmed', selected='loc', origin='random', provenance='human', layer='attachment' WHERE id=4",
        [],
    ).unwrap();
    drop(db);

    let out_strict = tmp.dir.join("pilot_strict");
    let res_strict = work.export_pilot_pool(&out_strict, false, false).unwrap();
    assert_eq!(res_strict["count"], 1, "strict pilot pool should only include reviewed random non-attachment sample");

    let out_all = tmp.dir.join("pilot_all");
    let res_all = work.export_pilot_pool(&out_all, true, true).unwrap();
    assert_eq!(res_all["count"], 3, "pilot pool with synth+manual should include 3 non-attachment samples");

    let lines: Vec<Value> = std::fs::read_to_string(out_all.join("pilot_pool.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|r| r["layer"] != "attachment"));
    assert!(lines.iter().all(|r| r["text_source"] == "book"));
    let chat_row = lines.iter().find(|r| r["id"] == 2).unwrap();
    assert_eq!(chat_row["channel"], "chat");
    let human_row = lines.iter().find(|r| r["id"] == 1).unwrap();
    assert_eq!(human_row["channel"], "human");

    // 正式导出同样排除 attachment 并补齐 text_source/channel
    let out_formal = tmp.dir.join("formal");
    std::fs::create_dir_all(&out_formal).unwrap();
    let res_formal = work.export_sets_with_options(&out_formal, true, true, false).unwrap();
    assert_eq!(res_formal["train"], 3, "formal export should also exclude attachment layer");
}
