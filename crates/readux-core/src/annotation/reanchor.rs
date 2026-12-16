//! 正文版本变更后的样本坐标重锚与文本定位器。
use super::*;

impl Workspace {
    /// 将历史版本的已标注/编辑样本按新正文重锚迁移至当前正文版本，物理清理旧版未编辑 pending 槽位。
    pub fn reanchor(&self, book: &str, text: Option<&str>) -> Result<Value> {
        use rusqlite::OptionalExtension;

        let plan = match text {
            Some(raw) => {
                let p = Arc::new(DocumentPlan::new(
                    Some(book.to_owned()),
                    raw,
                    Default::default(),
                ));
                self.remember_plan(Arc::clone(&p), None, None);
                p
            }
            None => self.plan(book)?,
        };
        let cur_v = version(&plan);

        struct LegacyRow {
            id: i64,
            old_v: String,
            unit: usize,
            sentence: usize,
            offset: usize,
            decision_id: Option<String>,
            surface: String,
            stale: i64,
            ctx_ver: Option<String>,
            ctx_origin: usize,
            ctx_payload: Vec<u8>,
            point_blob: Vec<u8>,
        }

        let legacy_rows: Vec<LegacyRow> = self.with_read_db(|db| {
            let mut stmt = db.prepare(
                "SELECT s.id, s.version, s.unit, s.sentence, s.offset, s.decision_id, s.surface, s.stale,
                        s.context_version, c.origin, c.payload, p.point
                 FROM samples s
                 JOIN sample_payloads p ON p.sample_id=s.id
                 JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
                  AND c.unit=s.unit AND c.sentence=s.sentence
                 WHERE s.book=?1 AND s.archived=0 AND s.version!=?2
                   AND (s.status!='pending' OR s.selected IS NOT NULL OR s.suggestion IS NOT NULL
                        OR s.scores IS NOT NULL OR coalesce(s.note,'')!='' OR s.reason IS NOT NULL)
                 ORDER BY s.offset, s.id",
            )?;
            let rows = stmt
                .query_map(params![book, cur_v], |r| {
                    Ok(LegacyRow {
                        id: r.get(0)?,
                        old_v: r.get(1)?,
                        unit: r.get(2)?,
                        sentence: r.get(3)?,
                        offset: r.get(4)?,
                        decision_id: r.get(5)?,
                        surface: r.get(6)?,
                        stale: r.get(7)?,
                        ctx_ver: r.get(8)?,
                        ctx_origin: r.get(9)?,
                        ctx_payload: r.get(10)?,
                        point_blob: r.get(11)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;

        let locator = ReanchorLocator::new(&plan.prepared.text);
        let new_chars = &locator.chars;

        enum ReanchorOutcome {
            Matched {
                id: i64,
                old_ctx_ver: String,
                old_unit: usize,
                old_sent: usize,
                decision_id: Option<String>,
                new_unit: usize,
                new_sent_origin: usize,
                new_sent_hash: i64,
                new_sentence_payload: Vec<u8>,
                new_offset: usize,
                new_excerpt: String,
                new_point_blob: Vec<u8>,
                preserve_stale_2: bool,
            },
            Unmatched {
                id: i64,
                old_offset: usize,
                decision_id: Option<String>,
                old_ctx_ver: String,
            },
        }

        let mut outcomes = Vec::with_capacity(legacy_rows.len());
        for row in legacy_rows {
            let old_ctx_ver = row.ctx_ver.unwrap_or_else(|| row.old_v.clone());
            let mut point: DecisionPoint = rmp_serde::from_slice(&row.point_blob)?;
            let mut sent: SentenceInput = rmp_serde::from_slice(&row.ctx_payload)?;
            let context_start = row.offset.saturating_sub(point.target_char_range[0]);
            let old_sent_global = context_start + row.ctx_origin;
            let old_target_in_sent = point.target_char_range[0].saturating_sub(row.ctx_origin);

            if let Some((new_sent_global, new_target_in_sent, new_sent_text)) = locator.locate(
                &sent.sentence_text,
                old_sent_global,
                old_target_in_sent,
                &row.surface,
            ) {
                let new_target_global = new_sent_global + new_target_in_sent;
                let new_unit = find_unit_for_char(&plan, new_target_global);
                let new_unit_start = plan.units[new_unit].context_range[0];
                let new_sent_origin = new_sent_global.saturating_sub(new_unit_start);
                let new_target_local = new_target_global.saturating_sub(new_unit_start);
                let delta = new_target_local as isize - point.target_char_range[0] as isize;
                let shift = |r: [usize; 2]| -> [usize; 2] {
                    [
                        (r[0] as isize + delta).max(0) as usize,
                        (r[1] as isize + delta).max(0) as usize,
                    ]
                };
                point.target_char_range = shift(point.target_char_range);
                if let Some(h) = point.head_char_range {
                    point.head_char_range = Some(shift(h));
                }
                for ch in &mut point.candidate_heads {
                    ch.head_char_range = shift(ch.head_char_range);
                }
                if sent.sentence_text != new_sent_text {
                    sent.sentence_text = new_sent_text.clone();
                }
                let surf_len = row.surface.chars().count();
                let ex_start = new_target_global.saturating_sub(20);
                let ex_end = (new_target_global + surf_len + 26).min(new_chars.len());
                let new_excerpt: String = new_chars[ex_start..ex_end].iter().collect();
                let new_sent_hash =
                    dataset::hash_sentence_64(&dataset::normalize_sentence_key(&new_sent_text));
                let new_point_blob = rmp_serde::to_vec_named(&point)?;
                let new_sentence_payload = rmp_serde::to_vec_named(&sent)?;

                outcomes.push(ReanchorOutcome::Matched {
                    id: row.id,
                    old_ctx_ver,
                    old_unit: row.unit,
                    old_sent: row.sentence,
                    decision_id: row.decision_id,
                    new_unit,
                    new_sent_origin,
                    new_sent_hash,
                    new_sentence_payload,
                    new_offset: new_target_global,
                    new_excerpt,
                    new_point_blob,
                    preserve_stale_2: row.stale == 2,
                });
            } else {
                outcomes.push(ReanchorOutcome::Unmatched {
                    id: row.id,
                    old_offset: row.offset,
                    decision_id: row.decision_id,
                    old_ctx_ver,
                });
            }
        }

        let (migrated, unmatched, deleted_pending) = self.with_write_db(|db| {
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO corpus(book, version) VALUES(?1, ?2)
                 ON CONFLICT(book) DO UPDATE SET version=excluded.version",
                params![book, cur_v],
            )?;

            // 删除旧版未编辑的机器 pending 槽位及冷负载
            tx.execute(
                "DELETE FROM sample_payloads
                 WHERE sample_id IN (
                     SELECT id FROM samples
                     WHERE book=?1 AND archived=0 AND version!=?2
                       AND status='pending' AND selected IS NULL AND suggestion IS NULL
                       AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL
                 )",
                params![book, cur_v],
            )?;
            let deleted_pending = tx.execute(
                "DELETE FROM samples
                 WHERE book=?1 AND archived=0 AND version!=?2
                   AND status='pending' AND selected IS NULL AND suggestion IS NULL
                   AND scores IS NULL AND coalesce(note,'')='' AND reason IS NULL",
                params![book, cur_v],
            )?;

            // 为 (new_unit, old_ctx_key) 分配互不冲突的新 sentence 序号，防止多旧单元落入同一新单元时撞键
            let mut next_sent_by_unit: HashMap<usize, usize> = HashMap::new();
            let mut assigned_ctx_map: HashMap<(usize, String, usize, usize), usize> =
                HashMap::new();

            let mut migrated = 0usize;
            let mut unmatched = 0usize;
            for item in outcomes {
                match item {
                    ReanchorOutcome::Matched {
                        id,
                        old_ctx_ver,
                        old_unit,
                        old_sent,
                        decision_id,
                        new_unit,
                        new_sent_origin,
                        new_sent_hash,
                        new_sentence_payload,
                        new_offset,
                        new_excerpt,
                        new_point_blob,
                        preserve_stale_2,
                    } => {
                        let conflict = if let Some(ref did) = decision_id {
                            tx.query_row(
                                "SELECT EXISTS(
                                    SELECT 1 FROM samples
                                    WHERE book=?1 AND version=?2 AND offset=?3 AND decision_id=?4
                                      AND archived=0 AND id!=?5
                                )",
                                params![book, cur_v, new_offset, did, id],
                                |r| r.get::<_, bool>(0),
                            )?
                        } else {
                            false
                        };
                        if conflict {
                            tx.execute(
                                "UPDATE samples
                                 SET archived=1, stale=0,
                                     decision_id=CASE
                                       WHEN decision_id IS NULL OR decision_id NOT LIKE '%#archived:'||id
                                       THEN coalesce(decision_id,'')||'#archived:'||id
                                       ELSE decision_id
                                     END
                                 WHERE id=?1",
                                [id],
                            )?;
                            continue;
                        }
                        let ctx_key = (new_unit, old_ctx_ver, old_unit, old_sent);
                        let new_sent_idx = if let Some(&existing_idx) =
                            assigned_ctx_map.get(&ctx_key)
                        {
                            existing_idx
                        } else {
                            let next_idx = match next_sent_by_unit.get(&new_unit).copied() {
                                Some(v) => v,
                                None => tx
                                    .query_row(
                                        "SELECT coalesce(max(sentence)+1, 0) FROM contexts
                                         WHERE book=?1 AND version=?2 AND unit=?3",
                                        params![book, cur_v, new_unit],
                                        |r| r.get::<_, usize>(0),
                                    )
                                    .optional()?
                                    .unwrap_or(0),
                            };
                            next_sent_by_unit.insert(new_unit, next_idx + 1);
                            assigned_ctx_map.insert(ctx_key, next_idx);
                            tx.execute(
                                "INSERT OR REPLACE INTO contexts(book, version, unit, sentence, payload, origin, sentence_hash)
                                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                                params![
                                    book,
                                    cur_v,
                                    new_unit,
                                    next_idx,
                                    new_sentence_payload,
                                    new_sent_origin,
                                    new_sent_hash
                                ],
                            )?;
                            next_idx
                        };
                        let new_stale = if preserve_stale_2 { 2 } else { 0 };
                        tx.execute(
                            "UPDATE samples SET version=?1, unit=?2, sentence=?3, offset=?4,
                             excerpt=?5, context_version=?1, sentence_hash=?6, stale=?7
                             WHERE id=?8",
                            params![
                                cur_v,
                                new_unit,
                                new_sent_idx,
                                new_offset,
                                new_excerpt,
                                new_sent_hash,
                                new_stale,
                                id
                            ],
                        )?;
                        tx.execute(
                            "INSERT OR REPLACE INTO sample_payloads(sample_id, point) VALUES(?1, ?2)",
                            params![id, new_point_blob],
                        )?;
                        migrated += 1;
                    }
                    ReanchorOutcome::Unmatched {
                        id,
                        old_offset,
                        decision_id,
                        old_ctx_ver,
                    } => {
                        let conflict = if let Some(ref did) = decision_id {
                            tx.query_row(
                                "SELECT EXISTS(
                                    SELECT 1 FROM samples
                                    WHERE book=?1 AND version=?2 AND offset=?3 AND decision_id=?4
                                      AND archived=0 AND id!=?5
                                )",
                                params![book, cur_v, old_offset, did, id],
                                |r| r.get::<_, bool>(0),
                            )?
                        } else {
                            false
                        };
                        if conflict {
                            tx.execute(
                                "UPDATE samples
                                 SET archived=1, stale=0,
                                     decision_id=CASE
                                       WHEN decision_id IS NULL OR decision_id NOT LIKE '%#archived:'||id
                                       THEN coalesce(decision_id,'')||'#archived:'||id
                                       ELSE decision_id
                                     END
                                 WHERE id=?1",
                                [id],
                            )?;
                            continue;
                        }
                        tx.execute(
                            "UPDATE samples SET version=?1, stale=2, context_version=?2 WHERE id=?3",
                            params![cur_v, old_ctx_ver, id],
                        )?;
                        unmatched += 1;
                    }
                }
            }

            // 清理旧版本抽取进度记录与无样本引用的历史上下文载荷
            tx.execute(
                "DELETE FROM units WHERE book=?1 AND version!=?2",
                params![book, cur_v],
            )?;
            tx.execute(
                "DELETE FROM contexts AS c
                 WHERE c.book=?1
                   AND NOT EXISTS(
                       SELECT 1 FROM samples s
                       WHERE s.book=c.book
                         AND coalesce(s.context_version, s.version)=c.version
                         AND s.unit=c.unit
                         AND s.sentence=c.sentence
                   )",
                params![book],
            )?;
            tx.commit()?;
            Ok((migrated, unmatched, deleted_pending))
        })?;

        self.display_versions
            .lock()
            .unwrap()
            .insert(book.to_owned(), cur_v.clone());

        Ok(json!({
            "version": cur_v,
            "migrated": migrated,
            "unmatched": unmatched,
            "deleted_pending": deleted_pending,
        }))
    }
}

fn find_unit_for_char(plan: &DocumentPlan, global_char: usize) -> usize {
    if let Some(pos) = plan
        .units
        .iter()
        .position(|u| u.anchor.char_range[0] <= global_char && global_char < u.anchor.char_range[1])
    {
        return pos;
    }
    if let Some(pos) = plan
        .units
        .iter()
        .position(|u| u.context_range[0] <= global_char && global_char < u.context_range[1])
    {
        return pos;
    }
    plan.units
        .iter()
        .enumerate()
        .min_by_key(|(_, u)| {
            let mid = (u.anchor.char_range[0] + u.anchor.char_range[1]) / 2;
            mid.abs_diff(global_char)
        })
        .map(|(idx, _)| idx)
        .unwrap_or(0)
}

/// 基于字符与去空白规范化串的新旧正文句段定位器（用于 `reanchor` 坐标重映射）。
struct ReanchorLocator<'a> {
    text: &'a str,
    chars: Vec<char>,
    char_bytes: Vec<usize>,
    norm_str: String,
    norm_byte_offsets: Vec<usize>,
    norm_orig_chars: Vec<usize>,
}

impl<'a> ReanchorLocator<'a> {
    fn new(text: &'a str) -> Self {
        let mut chars = Vec::new();
        let mut char_bytes = Vec::new();
        let mut norm_str = String::new();
        let mut norm_byte_offsets = Vec::new();
        let mut norm_orig_chars = Vec::new();

        for (idx, (byte_pos, ch)) in text.char_indices().enumerate() {
            chars.push(ch);
            char_bytes.push(byte_pos);
            if !ch.is_whitespace() {
                norm_byte_offsets.push(norm_str.len());
                norm_orig_chars.push(idx);
                norm_str.push(ch);
            }
        }
        char_bytes.push(text.len());
        norm_byte_offsets.push(norm_str.len());

        Self {
            text,
            chars,
            char_bytes,
            norm_str,
            norm_byte_offsets,
            norm_orig_chars,
        }
    }

    fn byte_to_char(&self, byte_idx: usize) -> usize {
        self.char_bytes
            .binary_search(&byte_idx)
            .unwrap_or_else(|x| x)
    }

    fn norm_byte_to_norm_char(&self, byte_idx: usize) -> usize {
        self.norm_byte_offsets
            .binary_search(&byte_idx)
            .unwrap_or_else(|x| x)
    }

    fn slice_chars(&self, a: usize, b: usize) -> String {
        let start = a.min(self.chars.len());
        let end = b.min(self.chars.len());
        self.chars[start..end].iter().collect()
    }

    fn find_surface_in_chars(
        span: &[char],
        surface: &[char],
        expected_pos: usize,
    ) -> Option<usize> {
        if surface.is_empty() {
            return Some(expected_pos.min(span.len()));
        }
        if span.len() < surface.len() {
            return None;
        }
        span.windows(surface.len())
            .enumerate()
            .filter(|(_, w)| *w == surface)
            .min_by_key(|(pos, _)| pos.abs_diff(expected_pos))
            .map(|(pos, _)| pos)
    }

    fn dice_similarity(a: &str, b: &str) -> f64 {
        let a_chars: Vec<char> = a.chars().collect();
        let b_chars: Vec<char> = b.chars().collect();
        if a_chars.is_empty() || b_chars.is_empty() {
            return 0.0;
        }
        let mut counts: HashMap<char, usize> = HashMap::with_capacity(a_chars.len());
        for &c in &a_chars {
            *counts.entry(c).or_insert(0) += 1;
        }
        let mut common = 0usize;
        for &c in &b_chars {
            if let Some(cnt) = counts.get_mut(&c) {
                if *cnt > 0 {
                    *cnt -= 1;
                    common += 1;
                }
            }
        }
        (2.0 * common as f64) / ((a_chars.len() + b_chars.len()) as f64)
    }

    fn locate(
        &self,
        old_sent: &str,
        old_sent_global: usize,
        old_target_in_sent: usize,
        surface: &str,
    ) -> Option<(usize, usize, String)> {
        let surf_chars: Vec<char> = surface.chars().collect();

        // 1) 原文精确串匹配（择邻近 old_sent_global 者）
        if !old_sent.is_empty() {
            if let Some((best_char, _)) = self
                .text
                .match_indices(old_sent)
                .map(|(byte_pos, _)| {
                    let c = self.byte_to_char(byte_pos);
                    (c, c.abs_diff(old_sent_global))
                })
                .min_by_key(|(_, dist)| *dist)
            {
                let sent_chars = old_sent.chars().count();
                let target_in_sent = Self::find_surface_in_chars(
                    &self.chars[best_char..(best_char + sent_chars).min(self.chars.len())],
                    &surf_chars,
                    old_target_in_sent,
                )
                .unwrap_or_else(|| old_target_in_sent.min(sent_chars));
                return Some((best_char, target_in_sent, old_sent.to_owned()));
            }
        }

        // 2) 去空白规范化串匹配（容忍换行、空格调整）
        let norm_key = dataset::normalize_sentence_key(old_sent);
        let norm_key_len = norm_key.chars().count();
        if !norm_key.is_empty() && norm_key_len > 0 {
            if let Some((start_char, end_char, _)) = self
                .norm_str
                .match_indices(&norm_key)
                .filter_map(|(norm_byte_pos, _)| {
                    let norm_start = self.norm_byte_to_norm_char(norm_byte_pos);
                    let norm_end = norm_start + norm_key_len;
                    let orig_start = *self.norm_orig_chars.get(norm_start)?;
                    let orig_end = *self.norm_orig_chars.get(norm_end.saturating_sub(1))? + 1;
                    Some((orig_start, orig_end, orig_start.abs_diff(old_sent_global)))
                })
                .min_by_key(|(_, _, dist)| *dist)
            {
                let new_sent_text = self.slice_chars(start_char, end_char);
                let target_in_sent = Self::find_surface_in_chars(
                    &self.chars[start_char..end_char],
                    &surf_chars,
                    old_target_in_sent,
                )?;
                return Some((start_char, target_in_sent, new_sent_text));
            }
        }

        // 3) 局部窗口模糊匹配（容忍句内错别字或小幅润色修改，要求目标表层仍在句内）
        if surf_chars.is_empty() || self.chars.is_empty() {
            return None;
        }
        let old_sent_len = old_sent.chars().count();
        let win_start = old_sent_global.saturating_sub(2500);
        let win_end = (old_sent_global + old_sent_len + 2500).min(self.chars.len());
        if win_start >= win_end {
            return None;
        }

        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut span_start = win_start;
        for idx in win_start..win_end {
            let ch = self.chars[idx];
            if matches!(ch, '。' | '！' | '？' | '\n') {
                let end = if ch == '\n' { idx } else { idx + 1 };
                if end > span_start {
                    spans.push((span_start, end));
                }
                span_start = idx + 1;
            }
        }
        if span_start < win_end {
            spans.push((span_start, win_end));
        }

        let min_threshold = if norm_key_len <= 6 { 0.35 } else { 0.45 };
        let mut best: Option<(f64, usize, usize, usize, String)> = None;
        for (raw_a, b) in spans {
            let mut a = raw_a;
            while a < b && self.chars[a].is_whitespace() {
                a += 1;
            }
            if a >= b {
                continue;
            }
            let Some(target_in_span) =
                Self::find_surface_in_chars(&self.chars[a..b], &surf_chars, old_target_in_sent)
            else {
                continue;
            };
            let span_text = self.slice_chars(a, b);
            let span_norm = dataset::normalize_sentence_key(&span_text);
            let score = Self::dice_similarity(&norm_key, &span_norm);
            if score < min_threshold {
                continue;
            }
            let dist = a.abs_diff(old_sent_global);
            let better = match &best {
                None => true,
                Some((best_score, best_dist, ..)) => {
                    score > best_score + 0.02
                        || ((score - best_score).abs() <= 0.02 && dist < *best_dist)
                }
            };
            if better {
                best = Some((score, dist, a, target_in_span, span_text));
            }
        }
        best.map(|(_, _, a, pos, text)| (a, pos, text))
    }
}
