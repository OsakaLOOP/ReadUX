//! 入池、分层抽样、书内切分、精细统计与零交集导出。
use super::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::BufWriter,
    path::Path,
};

pub(super) fn normalize_sentence_key(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn hash_sentence_64(normalized: &str) -> i64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in normalized.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    if h == 0 {
        1
    } else {
        h as i64
    }
}

fn hash_sentence_with_seed(hash_key: i64, seed: u64) -> u64 {
    let mut h = (hash_key as u64) ^ seed.wrapping_mul(0x9e3779b97f4a7c15);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}

fn is_valid_single_split(split: &str) -> bool {
    matches!(split, "train" | "calibration" | "blind_test")
}

impl Workspace {
    /// 新增或更新书籍的作者、体裁与数据集归属（支持 train/calibration/blind_test/mixed）。
    pub fn register(&self, book: &str, author: &str, genre: &str, split: &str) -> Result<()> {
        self.register_with_options(book, author, genre, split, false)
    }

    pub fn register_with_options(
        &self,
        book: &str,
        author: &str,
        genre: &str,
        split: &str,
        reset_samples: bool,
    ) -> Result<()> {
        let author = author.trim();
        let genre = genre.trim();
        if genre.is_empty()
            || author.is_empty()
            || (!is_valid_single_split(split) && split != "mixed")
        {
            return Err("请填写作者或来源组、体裁及有效的数据集类型".into());
        }
        self.with_write_db(|db| {
            let version = match self.plan(book) {
                Ok(p) => p.text_version.clone(),
                Err(_) => {
                    use rusqlite::OptionalExtension;
                    db.query_row("SELECT version FROM corpus WHERE book=?", [book], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()?
                    .ok_or("请先打开该书籍")?
                }
            };
            let tx = db.transaction()?;
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM corpus WHERE book!=?1 AND version=?2 AND split IS NOT NULL)",
                params![book, version],
                |r| r.get::<_, bool>(0),
            )? {
                return Err("存在相同正文的其他书籍已在数据集中".into());
            }
            if tx.execute(
                "UPDATE corpus SET author=?1,genre=?2,split=?3 WHERE book=?4 AND version=?5",
                params![author, genre, split, book, version],
            )? == 0
            {
                return Err("未找到对应版本的书籍记录".into());
            }
            if reset_samples && split != "mixed" {
                tx.execute(
                    "UPDATE samples SET split=NULL WHERE book=?1 AND version=?2 AND archived=0",
                    params![book, version],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 将书籍移出数据集（保留已提取及已标注样本，仅清除分组归属）。
    pub fn unregister(&self, book: &str) -> Result<()> {
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            tx.execute("UPDATE corpus SET split=NULL WHERE book=?", [book])?;
            tx.execute("UPDATE samples SET split=NULL WHERE book=? AND archived=0", [book])?;
            tx.commit()?;
            Ok(())
        })
    }

    /// 在单本书内部按逻辑句原子性切分 train / calibration / blind_test（基于整型句哈希，免 BLOB 读取）。
    pub fn split_book(
        &self,
        book: &str,
        train_pct: usize,
        cal_pct: usize,
        blind_pct: usize,
        seed: Option<u64>,
    ) -> Result<Value> {
        if train_pct + cal_pct + blind_pct != 100 {
            return Err("训练、校准与盲测比例之和必须等于 100%".into());
        }
        self.with_write_db(|db| {
            let (version, author, genre): (String, Option<String>, Option<String>) = db
                .query_row(
                    "SELECT version, author, genre FROM corpus WHERE book=?",
                    [book],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(|_| "请先打开该书籍")?;
            if author.as_deref().unwrap_or("").trim().is_empty()
                || genre.as_deref().unwrap_or("").trim().is_empty()
            {
                return Err("请先填写书籍的作者与体裁信息".into());
            }
            if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM corpus WHERE book!=?1 AND version=?2 AND split IS NOT NULL)",
                params![book, version],
                |r| r.get::<_, bool>(0),
            )? {
                return Err("存在相同正文的其他书籍已在数据集中".into());
            }

            let rows = {
                let mut stmt = db.prepare(
                    "SELECT id, sentence_hash, origin, provenance
                     FROM samples
                     WHERE book=?1 AND version=?2 AND archived=0
                     ORDER BY offset, id",
                )?;
                let list = stmt
                    .query_map(params![book, version], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, Option<String>>(3)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                list
            };

            if rows.is_empty() {
                return Err("当前书籍尚未提取任何样本，请先提取分析单元".into());
            }

            struct SentenceGroup {
                hash_key: i64,
                ids: Vec<i64>,
                pinned_train: bool,
            }
            let mut by_key: HashMap<i64, usize> = HashMap::new();
            let mut groups: Vec<SentenceGroup> = Vec::new();
            for (id, sent_hash, origin, provenance) in rows {
                let key = if sent_hash != 0 { sent_hash } else { id };
                let llm_touched = origin.as_deref() == Some("synthesis")
                    || matches!(
                        provenance.as_deref(),
                        Some("llm_synth" | "llm_assist" | "assisted" | "llm_verified" | "llm_corrected")
                    );
                if let Some(&idx) = by_key.get(&key) {
                    groups[idx].ids.push(id);
                    groups[idx].pinned_train |= llm_touched;
                } else {
                    by_key.insert(key, groups.len());
                    groups.push(SentenceGroup {
                        hash_key: key,
                        ids: vec![id],
                        pinned_train: llm_touched,
                    });
                }
            }

            let total_sentences = groups.len();
            let seed_val = seed.unwrap_or(0x526561645558);
            let mut pinned = Vec::new();
            let mut free = Vec::new();
            for g in groups {
                if g.pinned_train {
                    pinned.push(g);
                } else {
                    free.push(g);
                }
            }
            free.sort_by(|a, b| {
                hash_sentence_with_seed(a.hash_key, seed_val)
                    .cmp(&hash_sentence_with_seed(b.hash_key, seed_val))
                    .then_with(|| a.hash_key.cmp(&b.hash_key))
            });

            let mut blind_target = (total_sentences * blind_pct + 50) / 100;
            let mut cal_target = (total_sentences * cal_pct + 50) / 100;
            if blind_pct > 0 && blind_target == 0 && free.len() >= 2 {
                blind_target = 1;
            }
            if cal_pct > 0 && cal_target == 0 && free.len().saturating_sub(blind_target) >= 2 {
                cal_target = 1;
            }
            blind_target = blind_target.min(free.len());
            cal_target = cal_target.min(free.len().saturating_sub(blind_target));

            let tx = db.transaction()?;
            tx.execute(
                "UPDATE corpus SET split='mixed' WHERE book=?1 AND version=?2",
                params![book, version],
            )?;
            let mut update_sample = tx.prepare("UPDATE samples SET split=?1 WHERE id=?2")?;
            let mut counts = BTreeMap::from([("train", 0usize), ("calibration", 0), ("blind_test", 0)]);

            for g in pinned {
                for id in g.ids {
                    update_sample.execute(params!["train", id])?;
                    *counts.get_mut("train").unwrap() += 1;
                }
            }
            for (idx, g) in free.into_iter().enumerate() {
                let split = if idx < blind_target {
                    "blind_test"
                } else if idx < blind_target + cal_target {
                    "calibration"
                } else {
                    "train"
                };
                for id in g.ids {
                    update_sample.execute(params![split, id])?;
                    *counts.get_mut(split).unwrap() += 1;
                }
            }
            drop(update_sample);
            tx.commit()?;
            Ok(json!({
                "train": counts["train"],
                "calibration": counts["calibration"],
                "blind_test": counts["blind_test"],
                "sentences": total_sentences
            }))
        })
    }

    /// 按句子原子性调整单个样本（及同句所有裁决点）的数据集归属；None 表示继承书籍默认集合。
    pub fn set_sample_split(&self, book: &str, id: i64, split: Option<&str>) -> Result<Value> {
        if let Some(s) = split {
            if !is_valid_single_split(s) {
                return Err("无效的数据集类型".into());
            }
        }
        self.with_write_db(|db| {
            let (target_book, target_version, sent_hash, cur_book_split): (
                String,
                String,
                i64,
                Option<String>,
            ) = db
                .query_row(
                    "SELECT s.book, s.version, s.sentence_hash, b.split
                     FROM samples s
                     JOIN corpus b ON b.book=s.book AND b.version=s.version
                     WHERE s.id=?1 AND (?2='' OR s.book=?2) AND s.archived=0",
                    params![id, book],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .map_err(|_| "样本不存在")?;

            let tx = db.transaction()?;
            if let Some(target_split) = split {
                if cur_book_split.as_deref() != Some(target_split) {
                    tx.execute(
                        "UPDATE corpus SET split='mixed' WHERE book=?1 AND version=?2",
                        params![target_book, target_version],
                    )?;
                }
            }
            if sent_hash != 0 {
                tx.execute(
                    "UPDATE samples SET split=?1
                     WHERE book=?2 AND version=?3 AND sentence_hash=?4 AND archived=0",
                    params![split, target_book, target_version, sent_hash],
                )?;
            } else {
                tx.execute("UPDATE samples SET split=?1 WHERE id=?2", params![split, id])?;
            }
            tx.commit()?;
            Self::sample(db, book, id)
        })
    }

    pub fn set_quota(&self, category: &str, genre: &str, split: &str, target: Option<usize>) -> Result<()> {
        self.with_write_db(|db| {
            if let Some(n) = target {
                db.execute("INSERT OR REPLACE INTO quotas VALUES(?,?,?,?)", params![category, genre, split, n])?;
            } else {
                db.execute("DELETE FROM quotas WHERE category=? AND genre=? AND split=?", [category, genre, split])?;
            }
            Ok(())
        })
    }

    pub fn overview(&self) -> Result<Value> {
        self.with_read_db(|db| {
        let books = db
            .prepare(
                "SELECT c.book, coalesce(c.author,''), coalesce(c.genre,''), c.split,
                        count(p.id),
                        count(*) FILTER (WHERE p.status='confirmed' AND p.stale=0),
                        count(*) FILTER (WHERE p.status='confirmed' AND p.provenance='human' AND p.stale=0),
                        count(*) FILTER (WHERE p.status='review' AND p.provenance='llm_synth' AND p.stale=0),
                        count(*) FILTER (WHERE p.status='doubt'),
                        count(*) FILTER (WHERE p.status='confirmed' AND p.scores IS NOT NULL AND p.stale=0),
                        count(*) FILTER (WHERE p.split='train'),
                        count(*) FILTER (WHERE p.split='calibration'),
                        count(*) FILTER (WHERE p.split='blind_test')
                 FROM corpus c
                 LEFT JOIN pool p ON p.book=c.book AND p.version=c.version
                 WHERE c.split IS NOT NULL
                 GROUP BY c.book, c.version
                 ORDER BY c.book",
            )?
            .query_map([], |r| {
                Ok(json!({
                    "book": r.get::<_, String>(0)?,
                    "author": r.get::<_, String>(1)?,
                    "genre": r.get::<_, String>(2)?,
                    "split": r.get::<_, String>(3)?,
                    "total": r.get::<_, usize>(4)?,
                    "confirmed": r.get::<_, usize>(5)?,
                    "human": r.get::<_, usize>(6)?,
                    "synth": r.get::<_, usize>(7)?,
                    "doubt": r.get::<_, usize>(8)?,
                    "soft": r.get::<_, usize>(9)?,
                    "train_count": r.get::<_, usize>(10)?,
                    "cal_count": r.get::<_, usize>(11)?,
                    "blind_count": r.get::<_, usize>(12)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let groups = db.prepare(
            "SELECT category,genre,split,count(DISTINCT book),count(*),
             count(*) FILTER (WHERE status='pending' AND stale=0 AND (origin IS NULL OR origin='random')),
             sum(status='confirmed' AND origin='random' AND provenance='human' AND stale=0),
             sum(status='doubt'),sum(status='review' AND provenance='llm_synth' AND stale=0),
             sum(stale!=0),max(target),sum(status='confirmed' AND stale=0),
             sum(status='pending' AND stale=0 AND (origin IS NULL OR origin='synthesis')),
             count(*) FILTER (WHERE status='pending' AND origin='random' AND stale=0),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND origin IN ('manual','legacy')),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND provenance='llm_verified'),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND provenance='llm_corrected'),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND scores IS NOT NULL),
             count(*) FILTER (WHERE status='confirmed' AND stale=0 AND provenance='human')
             FROM pool LEFT JOIN quotas USING(category,genre,split)
             GROUP BY category,genre,split ORDER BY category,split,genre",
        )?.query_map([], |r| Ok(json!({
            "category":r.get::<_,String>(0)?, "genre":r.get::<_,String>(1)?, "split":r.get::<_,String>(2)?,
            "books":r.get::<_,usize>(3)?, "total":r.get::<_,usize>(4)?, "todo":r.get::<_,usize>(5)?,
            "pilot":r.get::<_,usize>(6)?, "doubt":r.get::<_,usize>(7)?, "review":r.get::<_,usize>(8)?,
            "stale":r.get::<_,usize>(9)?, "target":r.get::<_,Option<usize>>(10)?,
            "confirmed":r.get::<_,usize>(11)?, "available":r.get::<_,usize>(12)?, "reserved":r.get::<_,usize>(13)?,
            "manual":r.get::<_,usize>(14)?, "verified":r.get::<_,usize>(15)?, "corrected":r.get::<_,usize>(16)?,
            "soft":r.get::<_,usize>(17)?, "human_confirmed":r.get::<_,usize>(18)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;

        // 统计句子级唯一数、跨集交集预警及同书/同作者/跨作者评估分布（纯整型句哈希，免 BLOB 读取）。
        let mut split_sents: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut split_totals: HashMap<String, [usize; 4]> = HashMap::new();
        let mut train_books: HashSet<String> = HashSet::new();
        let mut train_authors: HashSet<String> = HashSet::new();
        struct EvalRow {
            split: String,
            book: String,
            author: String,
        }
        let mut eval_confirmed_human = Vec::new();
        {
            let mut stmt = db.prepare(
                "SELECT p.split, p.book, coalesce(p.author,''), p.status, p.provenance,
                        p.scores IS NOT NULL, p.stale, p.sentence_hash, p.id
                 FROM pool p",
            )?;
            let iter = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, bool>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })?;
            for item in iter {
                let (split, book, author, status, provenance, has_scores, stale, sent_hash, id) = item?;
                let counts = split_totals.entry(split.clone()).or_insert([0; 4]);
                counts[0] += 1;
                if status == "confirmed" && stale == 0 {
                    counts[1] += 1;
                    if provenance.as_deref() == Some("human") {
                        counts[2] += 1;
                    }
                    if has_scores {
                        counts[3] += 1;
                    }
                    if split == "train" {
                        train_books.insert(book.clone());
                        let norm_author = author.trim().to_lowercase();
                        if !norm_author.is_empty() {
                            train_authors.insert(norm_author);
                        }
                    } else if provenance.as_deref() == Some("human") {
                        eval_confirmed_human.push(EvalRow {
                            split: split.clone(),
                            book: book.clone(),
                            author: author.clone(),
                        });
                    }
                }
                if stale == 0 {
                    let key = if sent_hash != 0 { sent_hash } else { -id };
                    split_sents.entry(split).or_default().insert(key);
                }
            }
        }

        let mut sent_presence: HashMap<i64, usize> = HashMap::new();
        for set in split_sents.values() {
            for &key in set {
                *sent_presence.entry(key).or_insert(0) += 1;
            }
        }
        let overlap_sentences = sent_presence.values().filter(|&&c| c > 1).count();

        let mut eval_breakdown: HashMap<&str, [usize; 3]> = HashMap::from([
            ("calibration", [0; 3]),
            ("blind_test", [0; 3]),
        ]);
        for item in eval_confirmed_human {
            if let Some(arr) = eval_breakdown.get_mut(item.split.as_str()) {
                if train_books.contains(&item.book) {
                    arr[0] += 1;
                } else if train_authors.contains(&item.author.trim().to_lowercase()) {
                    arr[1] += 1;
                } else {
                    arr[2] += 1;
                }
            }
        }

        let split_summary = |name: &str| {
            let arr = split_totals.get(name).copied().unwrap_or([0; 4]);
            let sents = split_sents.get(name).map_or(0, HashSet::len);
            json!({
                "total": arr[0],
                "confirmed": arr[1],
                "human": arr[2],
                "soft": arr[3],
                "sentences": sents
            })
        };
        let scope_json = |name: &str| {
            let arr = eval_breakdown.get(name).copied().unwrap_or([0; 3]);
            json!({
                "in_book": arr[0],
                "same_author": arr[1],
                "cross_author": arr[2]
            })
        };

        Ok(json!({
            "books": books,
            "groups": groups,
            "summary": {
                "overlap_sentences": overlap_sentences,
                "splits": {
                    "train": split_summary("train"),
                    "calibration": split_summary("calibration"),
                    "blind_test": split_summary("blind_test")
                },
                "eval_breakdown": {
                    "calibration": scope_json("calibration"),
                    "blind_test": scope_json("blind_test")
                }
            }
        }))
        })
    }

    pub fn queue(
        &self,
        category: &str,
        genre: &str,
        split: &str,
        mode: &str,
        amount: usize,
    ) -> Result<Value> {
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let group = [category, genre, split];
            let mut limit = amount;
            let mut order = "random()";
            let mut source = None;
            let selection = match mode {
                "pilot" => {
                    // 已完成的独立人工判断计入先导配额。
                    let done: usize = tx.query_row(
                        "SELECT count(*) FROM pool WHERE category=? AND genre=? AND split=?
                        AND status='confirmed' AND origin='random' AND provenance='human' AND stale=0",
                        group,
                        |r| r.get(0),
                    )?;
                    limit = amount.saturating_sub(done);
                    source = Some("random");
                    // 按每本书的已抽取数轮流分配，同书内随机排列。
                    order = "origin IS NULL,
                        row_number() OVER (PARTITION BY book ORDER BY origin IS NULL, random()) + coalesce(done,0), random()";
                    "status='pending' AND stale=0 AND (origin IS NULL OR origin='random')"
                }
                "synthesis" if split == "train" => {
                    order = "row_number() OVER (PARTITION BY book ORDER BY random()) + coalesce(done,0),random()";
                    "status='pending' AND stale=0 AND (origin IS NULL OR origin='synthesis')"
                }
                "uncertain" | "audit" if split == "train" => {
                    if mode == "audit" {
                        let n: usize = tx.query_row(
                            "SELECT count(*) FROM pool WHERE category=? AND genre=? AND split=?
                            AND status='review' AND provenance='llm_synth' AND stale=0",
                            group,
                            |r| r.get(0),
                        )?;
                        limit = (n * amount.min(100)).div_ceil(100);
                    } else {
                        order = "confidence IS NULL,confidence ASC,random()";
                    }
                    "status='review' AND provenance='llm_synth' AND stale=0"
                }
                "doubt" => "status='doubt'",
                "stale" => "stale!=0",
                "browse" => "1",
                _ => return Err("请选择适用的抽样方式".into()),
            };
            let sql = format!(
                "SELECT s.id,s.unit,s.offset,s.layer,s.category,s.surface,s.excerpt,s.status,s.scores,
                        s.book,s.stale,s.origin,s.provenance,s.split FROM pool s LEFT JOIN (SELECT book,count(*) done FROM pool
                WHERE category=?1 AND split=?3 AND origin=?4 AND status!='pending' GROUP BY book) USING(book)
                WHERE category=?1 AND genre=?2 AND split=?3
                               AND ({selection}) ORDER BY {order} LIMIT ?"
            );
            let mut rows = tx
                .prepare(&sql)?
                .query_map(params![category, genre, split, source.unwrap_or(mode), limit], Self::row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if let Some(origin) = source {
                let mut claim =
                    tx.prepare("UPDATE samples SET origin=? WHERE id=? AND origin IS NULL")?;
                for row in &mut rows {
                    claim.execute(params![origin, row["id"].as_i64()])?;
                    row["origin"] = json!(origin);
                }
            }
            tx.commit()?;
            Ok(json!(rows))
        })
    }

    pub fn export_sets(
        &self,
        dir: &Path,
        include_synth: bool,
        include_manual: bool,
    ) -> Result<Value> {
        self.export_sets_with_options(dir, include_synth, include_manual, false)
    }

    /// 按跨集句子严格零交集策略导出 train / calibration / blind_test，并按需附加书中/跨书评估子集。
    pub fn export_sets_with_options(
        &self,
        dir: &Path,
        include_synth: bool,
        include_manual: bool,
        include_manual_eval: bool,
    ) -> Result<Value> {
        self.with_read_db(|db| {
            let mut raw_samples: HashMap<&str, Vec<(String, Value)>> = HashMap::new();
            for split in ["blind_test", "calibration", "train"] {
                let mut query = db.prepare(
                    "SELECT id FROM pool WHERE split=?1 AND stale=0 AND selected IS NOT NULL AND (
                     (split IN ('calibration','blind_test') AND status='confirmed' AND provenance='human'
                      AND (origin='random' OR (?4 AND origin IN ('manual','legacy'))))
                     OR (split='train' AND (origin IN ('random','synthesis') OR (?2 AND origin IN ('manual','legacy')))
                     AND ((status='confirmed' AND provenance IN ('human','assisted','llm_verified','llm_corrected','legacy'))
                        OR (?3 AND origin='synthesis' AND status='review' AND provenance='llm_synth'))))
                     ORDER BY category,book,offset,id",
                )?;
                let mut list = Vec::new();
                for id in query.query_map(
                    params![split, include_manual, include_synth, include_manual_eval],
                    |r| r.get::<_, i64>(0),
                )? {
                    let sample = Self::sample(db, "", id?)?;
                    let sent_text = sample["sentence"]["sentence_text"]
                        .as_str()
                        .unwrap_or_default();
                    list.push((normalize_sentence_key(sent_text), sample));
                }
                raw_samples.insert(split, list);
            }

            // 按优先级 blind_test > calibration > train 执行跨集句子独占去重，确保导出集之间零句子交集。
            let mut blind_sents = HashSet::new();
            let mut kept_blind = Vec::new();
            for (key, sample) in raw_samples.remove("blind_test").unwrap_or_default() {
                blind_sents.insert(key);
                kept_blind.push(sample);
            }

            let mut cal_sents = HashSet::new();
            let mut kept_cal = Vec::new();
            let mut dropped_cal = 0usize;
            for (key, sample) in raw_samples.remove("calibration").unwrap_or_default() {
                if blind_sents.contains(&key) {
                    dropped_cal += 1;
                    continue;
                }
                cal_sents.insert(key);
                kept_cal.push(sample);
            }

            let mut train_sents = HashSet::new();
            let mut kept_train = Vec::new();
            let mut dropped_train = 0usize;
            for (key, sample) in raw_samples.remove("train").unwrap_or_default() {
                if blind_sents.contains(&key) || cal_sents.contains(&key) {
                    dropped_train += 1;
                    continue;
                }
                train_sents.insert(key);
                kept_train.push(sample);
            }

            if !blind_sents.is_disjoint(&cal_sents)
                || !blind_sents.is_disjoint(&train_sents)
                || !cal_sents.is_disjoint(&train_sents)
            {
                return Err("导出集合存在跨集句子重叠".into());
            }

            let mut train_books = HashSet::new();
            let mut train_authors = HashSet::new();
            for s in &kept_train {
                if let Some(b) = s["book_id"].as_str() {
                    train_books.insert(b.to_owned());
                }
                if let Some(a) = s["author"].as_str() {
                    let norm = a.trim().to_lowercase();
                    if !norm.is_empty() {
                        train_authors.insert(norm);
                    }
                }
            }

            let tag_eval_scope = |list: &mut Vec<Value>| -> [usize; 3] {
                let mut counts = [0usize; 3];
                for s in list.iter_mut() {
                    let book = s["book_id"].as_str().unwrap_or_default();
                    let author = s["author"].as_str().unwrap_or_default().trim().to_lowercase();
                    let scope = if train_books.contains(book) {
                        counts[0] += 1;
                        "in_book"
                    } else if !author.is_empty() && train_authors.contains(&author) {
                        counts[1] += 1;
                        "same_author"
                    } else {
                        counts[2] += 1;
                        "cross_author"
                    };
                    s["eval_scope"] = json!(scope);
                }
                counts
            };

            let cal_scopes = tag_eval_scope(&mut kept_cal);
            let blind_scopes = tag_eval_scope(&mut kept_blind);

            let write_jsonl = |path: &Path, items: &[&Value]| -> Result<()> {
                let mut out = BufWriter::new(File::create(path)?);
                for item in items {
                    serde_json::to_writer(&mut out, item)?;
                    writeln!(out)?;
                }
                out.flush()?;
                Ok(())
            };

            let write_split_and_scopes = |name: &str, items: &[Value]| -> Result<()> {
                let all_refs: Vec<&Value> = items.iter().collect();
                write_jsonl(&dir.join(format!("{name}.jsonl")), &all_refs)?;
                if name == "calibration" || name == "blind_test" {
                    let in_book: Vec<&Value> = items
                        .iter()
                        .filter(|s| s["eval_scope"] == "in_book")
                        .collect();
                    let cross_book: Vec<&Value> = items
                        .iter()
                        .filter(|s| s["eval_scope"] != "in_book")
                        .collect();
                    for (suffix, slice) in [("in_book", in_book), ("cross_book", cross_book)] {
                        let sub_path = dir.join(format!("{name}_{suffix}.jsonl"));
                        if slice.is_empty() {
                            if sub_path.exists() {
                                let _ = fs::remove_file(&sub_path);
                            }
                        } else {
                            write_jsonl(&sub_path, &slice)?;
                        }
                    }
                }
                Ok(())
            };

            write_split_and_scopes("train", &kept_train)?;
            write_split_and_scopes("calibration", &kept_cal)?;
            write_split_and_scopes("blind_test", &kept_blind)?;

            Ok(json!({
                "train": kept_train.len(),
                "calibration": kept_cal.len(),
                "blind_test": kept_blind.len(),
                "overlap_dropped": {
                    "calibration": dropped_cal,
                    "train": dropped_train
                },
                "calibration_scopes": {
                    "in_book": cal_scopes[0],
                    "same_author": cal_scopes[1],
                    "cross_author": cal_scopes[2]
                },
                "blind_test_scopes": {
                    "in_book": blind_scopes[0],
                    "same_author": blind_scopes[1],
                    "cross_author": blind_scopes[2]
                }
            }))
        })
    }

    // 只更新发生变化的候选池。匹配条件变化留待单元重新分析。
    pub fn sync_catalog(&self, matcher: &Value, embedded: &Value) -> Result<usize> {
        self.sync_catalog_with_mode(matcher, embedded, None, true)
    }

    /// 目录签名未变时仅检查未同步样本，避免打开单书时全库扫描。
    pub fn sync_catalog_if_needed(
        &self,
        matcher: &Value,
        embedded: &Value,
        catalog_sig: &str,
    ) -> Result<usize> {
        self.sync_catalog_with_mode(matcher, embedded, Some(catalog_sig), false)
    }

    /// 强制执行全量目录同步并刷新持久化签名。
    pub fn sync_catalog_forced(
        &self,
        matcher: &Value,
        embedded: &Value,
        catalog_sig: &str,
    ) -> Result<usize> {
        self.sync_catalog_with_mode(matcher, embedded, Some(catalog_sig), true)
    }

    fn sync_catalog_with_mode(
        &self,
        matcher: &Value,
        embedded: &Value,
        catalog_sig: Option<&str>,
        force: bool,
    ) -> Result<usize> {
        use rusqlite::OptionalExtension;
        const CATALOG_SIG_KEY: &str = "__catalog_sig__";
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let sig_matched = if !force {
                if let Some(sig) = catalog_sig {
                    let stored: Option<String> = tx
                        .query_row(
                            "SELECT policy FROM rule_cache WHERE id=?",
                            [CATALOG_SIG_KEY],
                            |r| r.get(0),
                        )
                        .optional()?;
                    stored.as_deref() == Some(sig)
                } else {
                    false
                }
            } else {
                false
            };
            let ids = if sig_matched {
                tx.prepare(
                    "SELECT DISTINCT rule_id FROM samples
                     WHERE archived=0 AND stale NOT IN (2,3) AND policy IS NULL AND rule_id IS NOT NULL",
                )?
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                tx.prepare(
                    "SELECT DISTINCT rule_id FROM samples WHERE rule_id IS NOT NULL AND archived=0",
                )?
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
            };
            if ids.is_empty() && sig_matched {
                return Ok(0);
            }
            let changed = Self::sync_rules(&tx, matcher, embedded, &ids)?;
            if let Some(sig) = catalog_sig {
                if !sig_matched {
                    tx.execute(
                        "INSERT OR REPLACE INTO rule_cache VALUES(?,?)",
                        params![CATALOG_SIG_KEY, sig],
                    )?;
                }
            } else {
                tx.execute("DELETE FROM rule_cache WHERE id=?", [CATALOG_SIG_KEY])?;
            }
            tx.commit()?;
            Ok(changed)
        })
    }

    fn sync_rules(
        tx: &Connection,
        matcher: &Value,
        embedded: &Value,
        ids: &[String],
    ) -> Result<usize> {
        use rusqlite::OptionalExtension;
        let mut changed = 0;
        fn rules(doc: &Value) -> BTreeMap<&str, &Value> {
            ["rules", "relation_rules", "morphology_group_rules"]
                .iter()
                .flat_map(|k| doc[*k].as_array().into_iter().flatten())
                .map(|r| (r["id"].as_str().unwrap(), r))
                .collect()
        }
        let live = rules(matcher);
        let built = rules(embedded);
        let mut stmt_shape_get = tx.prepare("SELECT shape FROM rule_shapes WHERE id=?")?;
        let mut stmt_shape_put = tx.prepare("INSERT OR REPLACE INTO rule_shapes VALUES(?,?)")?;
        let mut stmt_shape_stale = tx.prepare(
            "UPDATE samples SET stale=3 WHERE rule_id=? AND policy IS NOT NULL
             AND stale NOT IN (2,3) AND archived=0",
        )?;
        let mut stmt_cache_get = tx.prepare("SELECT policy FROM rule_cache WHERE id=?")?;
        let mut stmt_cache_put = tx.prepare("INSERT OR REPLACE INTO rule_cache VALUES(?,?)")?;
        let mut stmt_drop_stale = tx.prepare(
            "UPDATE samples SET stale=3 WHERE rule_id=? AND stale NOT IN (2,3) AND archived=0",
        )?;
        let mut stmt_unsynced = tx.prepare(
            "SELECT s.id,p.point,s.status,s.stale,s.category FROM samples s
             JOIN sample_payloads p ON p.sample_id=s.id
             WHERE s.rule_id=? AND s.policy IS NULL AND s.archived=0 AND s.stale!=2",
        )?;
        let mut stmt_all = tx.prepare(
            "SELECT s.id,p.point,s.status,s.stale,s.category FROM samples s
             JOIN sample_payloads p ON p.sample_id=s.id
             WHERE s.rule_id=? AND s.archived=0 AND s.stale!=2",
        )?;
        let mut stmt_mark_stale = tx.prepare("UPDATE samples SET stale=3 WHERE id=?")?;
        let mut stmt_update_sample = tx.prepare(
            "UPDATE samples SET options=?,stale=?,policy=1 WHERE id=?",
        )?;
        let mut stmt_update_payload = tx.prepare(
            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?, ?)",
        )?;

        for id in ids {
            let rule = live.get(id.as_str()).copied().unwrap_or(&Value::Null);
            let pool = &rule["disambiguation_pool"];
            let mut shape = rule.clone();
            let mut engine = built.get(id.as_str()).copied().cloned().unwrap_or_default();
            for item in [&mut shape, &mut engine] {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("disambiguation_pool");
                    obj.remove("deterministic");
                }
            }
            if let Some(obj) = shape.as_object_mut() {
                obj.insert("hard_branches".into(), pool["hard_branches"].clone());
            }
            if let Some(obj) = engine.as_object_mut() {
                let built_pool =
                    &built.get(id.as_str()).copied().unwrap_or(&Value::Null)["disambiguation_pool"];
                obj.insert("hard_branches".into(), built_pool["hard_branches"].clone());
            }
            let policy = pool.to_string();
            let signature = shape.to_string();
            let last: Option<String> = stmt_shape_get.query_row([id], |r| r.get(0)).optional()?;
            if last.as_ref() != Some(&signature) {
                if last.is_some() {
                    changed += stmt_shape_stale.execute([id])?;
                }
                stmt_shape_put.execute(params![id, signature])?;
            }
            let previous: Option<String> =
                stmt_cache_get.query_row([id], |r| r.get(0)).optional()?;
            let same = previous.as_deref() == Some(&policy);
            if pool.is_null() {
                changed += stmt_drop_stale.execute([id])?;
                continue;
            }
            let shape_mismatch = shape != engine;
            if shape_mismatch {
                changed += stmt_drop_stale.execute([id])?;
            }
            if !same {
                stmt_cache_put.execute(params![id, policy])?;
            }
            let map_row = |r: &rusqlite::Row<'_>| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            };
            let matched = if same && !shape_mismatch {
                stmt_unsynced
                    .query_map([id], map_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                stmt_all
                    .query_map([id], map_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (sid, blob, status, stale, category) in matched {
                if category != rule["entry_id"] {
                    stmt_mark_stale.execute([sid])?;
                    continue;
                }
                let mut point: DecisionPoint = rmp_serde::from_slice(&blob)?;
                let before = options(&point);
                point.initial_tier = serde_json::from_value(pool["default_tier"].clone())?;
                let fallback = point
                    .options
                    .iter()
                    .find(|o| o.is_fallback)
                    .map(|o| o.option_id.clone());
                point.options = pool["candidate_pool"]
                    .as_array()
                    .ok_or("缺少候选")?
                    .iter()
                    .map(|key| {
                        let key = key.as_str().unwrap();
                        let display = &pool["sense_display_map"][key];
                        readux_nlp::disambiguation::DecisionOption {
                            option_id: key.to_owned(),
                            global_slot_key: Some(format!("{category}::{key}")),
                            label: display["label"].as_str().unwrap_or_default().into(),
                            gloss: display["gloss"].as_str().unwrap_or_default().into(),
                            is_fallback: fallback.as_deref() == Some(key),
                        }
                    })
                    .collect();
                let after = options(&point);
                let next_stale = if stale == 3 || shape_mismatch {
                    3
                } else if stale == 1 || (before != after && status != "pending") {
                    1
                } else {
                    0
                };
                stmt_update_payload.execute(params![sid, rmp_serde::to_vec_named(&point)?])?;
                changed += stmt_update_sample.execute(params![after, next_stale, sid])?;
            }
        }
        Ok(changed)
    }
}
