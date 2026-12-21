use super::storage::create_fresh_schema;
use super::*;
use readux_nlp::disambiguation::{DecisionKind, DecisionOption, DecisionTier};
use rusqlite::params;

pub(super) static CATALOG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod dataset_tests;
mod refresh_reanchor_tests;
mod model_eval_tests;
mod storage_tests;

fn seed_sample(work: &Workspace, book: &str, id: i64, decision_id: &str) {
    let plan = work.plan(book).unwrap();
    let v = version(&plan);
    let db = work.db().unwrap();
    let sentence = SentenceInput {
        logical_sentence_idx: 0,
        sentence_text: "家で本を読む。".into(),
        sentence_char_start: 0,
        prev_sentence: None,
        next_sentence: None,
        previous_tokens: Vec::new(),
        next_tokens: Vec::new(),
        morpheme_start: 0,
        tokens: Vec::new(),
        pred_absent: false,
        nested_coordination: false,
    };
    let anchor_id = format!("anchor:{decision_id}");
    let point = DecisionPoint {
        routing: Default::default(),
        decision_id: decision_id.into(),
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
        target_char_range: [1, 2],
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
    let sent_hash =
        dataset::hash_sentence_64(&dataset::normalize_sentence_key(&sentence.sentence_text));
    db.execute(
        "INSERT OR REPLACE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
         VALUES(?,?,?,?,?,?,?)",
        params![
            book,
            &v,
            0usize,
            0usize,
            rmp_serde::to_vec_named(&sentence).unwrap(),
            0usize,
            sent_hash
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,sentence_hash)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            id,
            book,
            &v,
            0usize,
            0usize,
            1usize,
            decision_id,
            anchor_id,
            "relation",
            "で",
            "で",
            "家で本を読む。",
            sent_hash
        ],
    )
    .unwrap();
    db.execute(
        "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
        params![id, rmp_serde::to_vec_named(&point).unwrap()],
    )
    .unwrap();
}

fn insert_versioned_sample(
    db: &Connection,
    id: i64,
    book: &str,
    ver: &str,
    offset: usize,
    decision_id: &str,
    options: &[&str],
    status: &str,
    selected: Option<&str>,
    scores: Option<&str>,
    note: &str,
) {
    let sentence = SentenceInput {
        logical_sentence_idx: 0,
        sentence_text: "家で本を読む。".into(),
        sentence_char_start: 0,
        prev_sentence: None,
        next_sentence: None,
        previous_tokens: Vec::new(),
        next_tokens: Vec::new(),
        morpheme_start: 0,
        tokens: Vec::new(),
        pred_absent: false,
        nested_coordination: false,
    };
    let anchor_id = format!("anchor:{offset}:{decision_id}");
    let point = DecisionPoint {
        routing: Default::default(),
        decision_id: decision_id.into(),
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
        target_char_range: [1, 2],
        head_char_range: Some([4, 6]),
        candidate_heads: Vec::new(),
        quote_depth: 0,
        options: options
            .iter()
            .enumerate()
            .map(|(i, id)| DecisionOption {
                option_id: (*id).into(),
                global_slot_key: None,
                label: (*id).into(),
                gloss: String::new(),
                is_fallback: i == 0,
            })
            .collect(),
    };
    let has_inline_point: bool = db
        .prepare("PRAGMA table_info(samples)")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .filter_map(|r| r.ok())
        .any(|c| c == "point");
    if has_inline_point {
        db.execute(
            "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin) VALUES(?,?,?,?,?,?)",
            params![book, ver, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize],
        )
        .unwrap();
        db.execute(
            "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,point,status,selected,scores,note)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                id,
                book,
                ver,
                0usize,
                0usize,
                offset,
                decision_id,
                "relation",
                "で",
                "で",
                "家で本を読む。",
                rmp_serde::to_vec_named(&point).unwrap(),
                status,
                selected,
                scores,
                note
            ],
        )
        .unwrap();
    } else {
        let sent_hash =
            dataset::hash_sentence_64(&dataset::normalize_sentence_key(&sentence.sentence_text));
        db.execute(
            "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
             VALUES(?,?,?,?,?,?,?)",
            params![book, ver, 0usize, 0usize, rmp_serde::to_vec_named(&sentence).unwrap(), 0usize, sent_hash],
        )
        .unwrap();
        let has_anchor_col: bool = db
            .prepare("PRAGMA table_info(samples)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .filter_map(|r| r.ok())
            .any(|c| c == "anchor_id");
        if has_anchor_col {
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,status,selected,scores,note,sentence_hash)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    book,
                    ver,
                    0usize,
                    0usize,
                    offset,
                    decision_id,
                    anchor_id,
                    "relation",
                    "で",
                    "で",
                    "家で本を読む。",
                    status,
                    selected,
                    scores,
                    note,
                    sent_hash
                ],
            )
            .unwrap();
        } else {
            db.execute(
                "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,layer,category,surface,excerpt,status,selected,scores,note,sentence_hash)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    book,
                    ver,
                    0usize,
                    0usize,
                    offset,
                    decision_id,
                    "relation",
                    "で",
                    "で",
                    "家で本を読む。",
                    status,
                    selected,
                    scores,
                    note,
                    sent_hash
                ],
            )
            .unwrap();
        }
        db.execute(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
            params![id, rmp_serde::to_vec_named(&point).unwrap()],
        )
        .unwrap();
    }
}

fn make_sentence(text: &str) -> SentenceInput {
    SentenceInput {
        logical_sentence_idx: 0,
        sentence_text: text.into(),
        sentence_char_start: 0,
        prev_sentence: None,
        next_sentence: None,
        previous_tokens: Vec::new(),
        next_tokens: Vec::new(),
        morpheme_start: 0,
        tokens: Vec::new(),
        pred_absent: false,
        nested_coordination: false,
    }
}

fn make_point(decision_id: &str, options: &[&str]) -> DecisionPoint {
    DecisionPoint {
        routing: Default::default(),
        decision_id: decision_id.into(),
        anchor_id: format!("anchor:{decision_id}"),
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
        target_char_range: [1, 2],
        head_char_range: Some([4, 6]),
        candidate_heads: Vec::new(),
        quote_depth: 0,
        options: options
            .iter()
            .enumerate()
            .map(|(i, id)| DecisionOption {
                option_id: (*id).into(),
                global_slot_key: None,
                label: (*id).into(),
                gloss: String::new(),
                is_fallback: i == 0,
            })
            .collect(),
    }
}

fn seed_sample_text(
    work: &Workspace,
    book: &str,
    id: i64,
    offset: usize,
    decision_id: &str,
    sent_text: &str,
) {
    let plan = work.plan(book).unwrap();
    let v = version(&plan);
    let db = work.db().unwrap();
    let sentence = make_sentence(sent_text);
    let point = make_point(decision_id, &["loc", "means"]);
    let sent_hash =
        dataset::hash_sentence_64(&dataset::normalize_sentence_key(&sentence.sentence_text));
    db.execute(
        "INSERT OR IGNORE INTO contexts(book,version,unit,sentence,payload,origin,sentence_hash)
         VALUES(?,?,?,?,?,?,?)",
        params![
            book,
            &v,
            0usize,
            0usize,
            rmp_serde::to_vec_named(&sentence).unwrap(),
            0usize,
            sent_hash
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO samples(id,book,version,unit,sentence,offset,decision_id,anchor_id,layer,category,surface,excerpt,rule_id,options,sentence_hash)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            id,
            book,
            &v,
            0usize,
            0usize,
            offset,
            decision_id,
            point.anchor_id,
            "relation",
            "で",
            "で",
            sent_text,
            "rule.de",
            "loc,means",
            sent_hash
        ],
    )
    .unwrap();
    db.execute(
        "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
        params![id, rmp_serde::to_vec_named(&point).unwrap()],
    )
    .unwrap();
}

fn seed_sample_at(work: &Workspace, book: &str, id: i64, offset: usize, decision_id: &str) {
    seed_sample_text(work, book, id, offset, decision_id, "家で本を読む。");
}

struct TempWorkspace {
    dir: PathBuf,
    work: Workspace,
}

impl TempWorkspace {
    fn new(prefix: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}_{}",
            std::process::id(),
            seq,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let work = Workspace::new(dir.join("annotations.sqlite"));
        Self { dir, work }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
