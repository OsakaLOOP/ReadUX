//! 标注样本的分页检索、facets 汇总与详情加载。
use super::*;

impl Workspace {
    pub(super) const ROW_COLUMNS: &'static str =
        "id,unit,offset,layer,category,surface,excerpt,status,scores,book,stale,origin,provenance,selected,rule_id,options,anchor_id,branch_id,suppressed_by";

    pub(super) fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        let layer: String = r.get("layer")?;
        let category: String = r.get("category")?;
        let stale: i64 = r.get("stale")?;
        let selected: Option<String> = r.get("selected")?;
        let scores_raw: Option<String> = r.get("scores")?;
        let rule_id: Option<String> = r.get("rule_id")?;
        let options_csv: Option<String> = r.get("options")?;
        let option_missing = Self::compute_row_option_missing(
            &layer,
            rule_id.as_deref(),
            selected.as_deref(),
            scores_raw.as_deref(),
            options_csv.as_deref(),
        );
        Ok(json!({
            "id": r.get::<_, i64>("id")?,
            "unit": r.get::<_, usize>("unit")?,
            "offset": r.get::<_, usize>("offset")?,
            "layer": layer,
            "category": category,
            "surface": r.get::<_, String>("surface")?,
            "excerpt": r.get::<_, String>("excerpt")?,
            "status": r.get::<_, String>("status")?,
            "has_scores": scores_raw.is_some(),
            "book_id": r.get::<_, String>("book")?,
            "text_source": if r.get::<_, String>("book")? == "synthetic" { "synthetic" } else { "book" },
            "stale": stale,
            "unmatched": stale == 2,
            "option_missing": option_missing,
            "anchor_id": r.get::<_, Option<String>>("anchor_id").ok().flatten(),
            "branch_id": r.get::<_, Option<String>>("branch_id").ok().flatten(),
            "suppressed_by": r.get::<_, Option<String>>("suppressed_by").ok().flatten(),
            "origin": r.get::<_, Option<String>>("origin")?,
            "provenance": r.get::<_, Option<String>>("provenance")?,
            "split": r.get::<_, Option<String>>("split")?
        }))
    }

    pub(super) fn rows(
        db: &Connection,
        book: &str,
        v: &str,
        unit: Option<usize>,
    ) -> Result<Vec<Value>> {
        let sql = "SELECT s.id,s.unit,s.offset,s.layer,s.category,s.surface,s.excerpt,s.status,s.scores,s.book,s.stale,s.origin,s.provenance,s.selected,s.rule_id,s.options,s.anchor_id,s.branch_id,s.suppressed_by,
                          coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split
                   FROM samples s LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
                   WHERE s.book=?1 AND s.version=?2 AND (?3 IS NULL OR s.unit=?3)
                     AND s.archived=0 ORDER BY s.offset,s.id";
        let mut query = db.prepare(sql)?;
        let rows = query.query_map(params![book, v, unit], Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 服务端按筛选、排序与页码查询样本列表、聚合计数及当页详情。
    pub fn query_page(&self, book: &str, query: &PageQuery) -> Result<Value> {
        let v = self.display_version_for(book)?;
        self.with_read_db(|db| Self::query_page_with_db(db, book, &v, query))
    }

    fn escape_like(raw: &str) -> String {
        raw.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    }

    pub(super) fn query_page_with_db(
        db: &Connection,
        book: &str,
        v: &str,
        q: &PageQuery,
    ) -> Result<Value> {
        use rusqlite::types::Value as SqlVal;

        let page_size = q.page_size.clamp(1, MAX_PAGE_SIZE);
        let search_trimmed = q.query.trim();
        let has_search = !search_trimmed.is_empty();
        let like_pat = if has_search {
            format!("%{}%", Self::escape_like(search_trimmed))
        } else {
            String::new()
        };

        let mut scope_sql = String::from("s.book=? AND s.version=? AND s.archived=0");
        let mut scope_params: Vec<SqlVal> = vec![book.to_owned().into(), v.to_owned().into()];

        if !q.layer.is_empty() {
            scope_sql.push_str(" AND s.layer=?");
            scope_params.push(q.layer.clone().into());
        }
        if !q.category.is_empty() {
            scope_sql.push_str(" AND s.category=?");
            scope_params.push(q.category.clone().into());
        }
        if let Some(start) = q.chapter_start {
            scope_sql.push_str(" AND s.offset>=?");
            scope_params.push((start as i64).into());
        }
        if let Some(end) = q.chapter_end {
            scope_sql.push_str(" AND s.offset<?");
            scope_params.push((end as i64).into());
        }
        if q.exclude_stale_2 {
            scope_sql.push_str(" AND s.stale!=2");
        }
        if has_search {
            scope_sql.push_str(
                " AND (s.excerpt LIKE ? ESCAPE '\\' OR s.surface LIKE ? ESCAPE '\\' OR s.category LIKE ? ESCAPE '\\'",
            );
            scope_params.push(like_pat.clone().into());
            scope_params.push(like_pat.clone().into());
            scope_params.push(like_pat.into());
            if !q.matching_categories.is_empty() {
                scope_sql.push_str(" OR s.category IN (");
                for (i, cat) in q.matching_categories.iter().enumerate() {
                    if i > 0 {
                        scope_sql.push(',');
                    }
                    scope_sql.push('?');
                    scope_params.push(cat.clone().into());
                }
                scope_sql.push(')');
            }
            scope_sql.push(')');
        }
        let model_threshold = q.model_threshold.unwrap_or(0.85);
        let model_clause = model_eval::build_model_filter_sql(
            "s",
            &q.model_sha,
            &q.compare_sha,
            &q.model_filter,
            model_threshold,
            &mut scope_params,
        );
        let has_model_filter = model_clause.is_some();
        if let Some(clause) = model_clause {
            scope_sql.push_str(" AND ");
            scope_sql.push_str(&clause);
        }

        // 1) 覆盖索引聚合当前对象类型下的全部语法条目与状态计数（免回表、免临时 B-tree）
        let can_share_facet_scan = q.category.is_empty()
            && q.chapter_start.is_none()
            && q.chapter_end.is_none()
            && !q.exclude_stale_2
            && !has_search
            && !has_model_filter;
        let mut status_counts = BTreeMap::from([
            ("pending", 0usize),
            ("review", 0usize),
            ("doubt", 0usize),
            ("confirmed", 0usize),
            ("skipped", 0usize),
        ]);
        let mut cat_map: BTreeMap<String, (String, usize, usize)> = BTreeMap::new();
        {
            let mut cat_stmt = if q.layer.is_empty() {
                db.prepare_cached(
                    "SELECT layer, category, status, count(*)
                     FROM samples
                     WHERE book=?1 AND version=?2 AND archived=0
                     GROUP BY layer, category, status",
                )?
            } else {
                db.prepare_cached(
                    "SELECT ?3, category, status, count(*)
                     FROM samples
                     WHERE book=?1 AND version=?2 AND archived=0 AND layer=?3
                     GROUP BY category, status",
                )?
            };
            let mut rows = if q.layer.is_empty() {
                cat_stmt.query(params![book, v])?
            } else {
                cat_stmt.query(params![book, v, q.layer])?
            };
            while let Some(r) = rows.next()? {
                let row_layer: String = r.get(0)?;
                let row_cat: String = r.get(1)?;
                let row_status: String = r.get(2)?;
                let cnt: usize = r.get(3)?;
                if can_share_facet_scan {
                    if let Some(slot) = status_counts.get_mut(row_status.as_str()) {
                        *slot += cnt;
                    }
                }
                let entry = cat_map
                    .entry(row_cat)
                    .or_insert_with(|| (row_layer.clone(), 0, 0));
                if row_layer < entry.0 {
                    entry.0 = row_layer;
                }
                entry.1 += cnt;
                if q.status.is_empty() || row_status == q.status {
                    entry.2 += cnt;
                }
            }
        }
        let categories: Vec<Value> = cat_map
            .into_iter()
            .map(|(cat, (cat_layer, cat_total, cat_count))| {
                json!({
                    "category": cat,
                    "layer": cat_layer,
                    "total": cat_total,
                    "count": cat_count,
                })
            })
            .collect();

        // 2) 若存在章节/条目/关键词等细粒度筛选，则按 scope_sql 单独统计状态分布
        if !can_share_facet_scan {
            let status_sql = format!(
                "SELECT s.status, count(*) FROM samples s WHERE {scope_sql} GROUP BY s.status"
            );
            let mut stmt = db.prepare(&status_sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(scope_params.iter()))?;
            while let Some(r) = rows.next()? {
                let st: String = r.get(0)?;
                let cnt: usize = r.get(1)?;
                if let Some(slot) = status_counts.get_mut(st.as_str()) {
                    *slot = cnt;
                }
            }
        }
        let scope_total: usize = status_counts.values().sum();

        // 3) 整书未命中段落统计（命中局部覆盖索引 idx_samples_unmatched，常规书籍近零耗时）
        let (stale_unit_count, unmatched_count): (usize, usize) = db.query_row(
            "SELECT count(DISTINCT unit), count(*)
             FROM samples WHERE book=?1 AND version=?2 AND archived=0 AND stale=2",
            params![book, v],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        // 4) 当页行数与列表
        let mut page_sql_where = scope_sql;
        let mut page_params = scope_params;
        let filtered_total = if q.status.is_empty() {
            scope_total
        } else {
            page_sql_where.push_str(" AND s.status=?");
            page_params.push(q.status.clone().into());
            status_counts.get(q.status.as_str()).copied().unwrap_or(0)
        };

        let max_page = if filtered_total == 0 {
            0
        } else {
            (filtered_total - 1) / page_size
        };
        let effective_page = q.page.min(max_page);
        let offset = effective_page * page_size;

        let order_clause = if has_model_filter
            && matches!(q.model_filter.as_str(), "high_conf_err" | "unaudited_err" | "disagree_rule" | "regression")
        {
            page_params.push(q.model_sha.trim().to_owned().into());
            "(SELECT mp.confidence FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=s.id) DESC, s.offset, s.id"
        } else if has_model_filter && q.model_filter == "low_margin" {
            page_params.push(q.model_sha.trim().to_owned().into());
            "(SELECT mp.margin FROM model_predictions mp WHERE mp.model_sha256=? AND mp.sample_id=s.id) ASC, s.offset, s.id"
        } else if q.sort_mode == "random" {
            let seed_i64 = (q.random_seed & 0x7fff_ffff) as i64;
            page_params.push(seed_i64.into());
            "rand_rank(s.id, ?), s.id"
        } else {
            "s.offset, s.id"
        };

        let list_sql = format!(
            "SELECT s.id, s.unit, s.offset, s.layer, s.category, s.surface, s.excerpt, s.status, s.scores,
                    s.book, s.stale, s.origin, s.provenance, s.selected, s.rule_id, s.options,
                    s.anchor_id, s.branch_id, s.suppressed_by,
                    coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS split
             FROM samples s
             LEFT JOIN corpus b ON b.book=s.book AND b.version=s.version
             WHERE {page_sql_where}
             ORDER BY {order_clause}
             LIMIT ? OFFSET ?"
        );
        page_params.push((page_size as i64).into());
        page_params.push((offset as i64).into());

        let page_rows = {
            let mut stmt = db.prepare(&list_sql)?;
            let mapped =
                stmt.query_map(rusqlite::params_from_iter(page_params.iter()), Self::row)?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let details = if q.include_details && !page_rows.is_empty() {
            let ids: Vec<i64> = page_rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            Self::details_with_db(db, book, &ids)?
        } else {
            Vec::new()
        };

        Ok(json!({
            "page": effective_page,
            "page_size": page_size,
            "total": filtered_total,
            "rows": page_rows,
            "details": details,
            "facets": {
                "status_counts": {
                    "total": scope_total,
                    "pending": status_counts["pending"],
                    "review": status_counts["review"],
                    "doubt": status_counts["doubt"],
                    "confirmed": status_counts["confirmed"],
                    "skipped": status_counts["skipped"],
                },
                "categories": categories,
                "stale_unit_count": stale_unit_count,
                "unmatched_count": unmatched_count,
                "clearable_stale_count": 0,
            }
        }))
    }

    pub fn queue_rows(&self, ids: &[i64]) -> Result<Value> {
        use rusqlite::OptionalExtension;
        self.with_read_db(|db| {
            let sql = format!("SELECT {}, split FROM pool WHERE id=?", Self::ROW_COLUMNS);
            let mut query = db.prepare(&sql)?;
            let mut rows = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(row) = query.query_row([id], Self::row).optional()? {
                    rows.push(row);
                }
            }
            Ok(json!(rows))
        })
    }

    pub(super) const SAMPLE_SELECT: &str = "SELECT s.id,s.unit,p.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,
            coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS effective_split,
            b.author,b.split AS book_split,s.branch_id,s.suppressed_by
            ,CASE WHEN s.book='synthetic' THEN (SELECT json_object('batch',batch,'method',method,'model',model,'original',original,'sense',sense) FROM synthetic_examples WHERE unit=s.unit) END
            FROM samples s
            JOIN sample_payloads p ON p.sample_id=s.id
            JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
            AND c.unit=s.unit AND c.sentence=s.sentence JOIN corpus b ON b.book=s.book AND b.version=s.version";

    pub(super) const SAMPLE_SQL: &str = "SELECT s.id,s.unit,p.point,c.payload,s.status,s.suggestion,s.reason,s.selected,s.note,s.offset,c.origin,s.scores,
            s.book,s.version,s.category,s.layer,s.origin,s.provenance,s.model,s.confidence,s.rubric_version,s.stale,b.genre,
            coalesce(s.split, CASE WHEN b.split IN ('train','calibration','blind_test') THEN b.split END) AS effective_split,
            b.author,b.split AS book_split,s.branch_id,s.suppressed_by
            ,CASE WHEN s.book='synthetic' THEN (SELECT json_object('batch',batch,'method',method,'model',model,'original',original,'sense',sense) FROM synthetic_examples WHERE unit=s.unit) END
            FROM samples s
            JOIN sample_payloads p ON p.sample_id=s.id
            JOIN contexts c ON c.book=s.book AND c.version=coalesce(s.context_version,s.version)
            AND c.unit=s.unit AND c.sentence=s.sentence JOIN corpus b ON b.book=s.book AND b.version=s.version
            WHERE s.id=?1 AND (?2='' OR s.book=?2) AND s.archived=0";

    pub(super) fn row_to_sample(row: &rusqlite::Row<'_>) -> Result<Value> {
        let id: i64 = row.get(0)?;
        let unit: usize = row.get(1)?;
        let mut point: DecisionPoint = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(2)?)?;
        Self::overlay_point_from_catalog(&mut point);
        let sentence: SentenceInput = rmp_serde::from_slice(&row.get::<_, Vec<u8>>(3)?)?;
        let sentence_start: usize = row.get(10)?;
        let context_start = row
            .get::<_, usize>(9)?
            .saturating_sub(point.target_char_range[0]);
        let scores = match row.get::<_, Option<String>>(11)? {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(&raw)?,
            _ => Value::Null,
        };
        let selected: Option<String> = row.get(7)?;
        let stale: i64 = row.get(21)?;
        let option_missing = Self::compute_detail_option_missing(
            &point,
            selected.as_deref(),
            if scores.is_null() {
                None
            } else {
                Some(&scores)
            },
        );
        Ok(
            json!({"id":id,"book_id":row.get::<_,String>(12)?,"text_version":row.get::<_,String>(13)?,"unit":unit,"context_start":context_start,
            "category":row.get::<_,String>(14)?,"layer":row.get::<_,String>(15)?,
            "origin":row.get::<_,Option<String>>(16)?,"provenance":row.get::<_,Option<String>>(17)?,
            "model":row.get::<_,Option<String>>(18)?.map(|m| m.strip_prefix("api:").or_else(|| m.strip_prefix("chat:")).unwrap_or(&m).to_owned()),"confidence":row.get::<_,Option<f64>>(19)?,
            "channel":row.get::<_,Option<String>>(18)?.and_then(|m| {
                if m.starts_with("chat:") { Some("chat") }
                else if m.starts_with("api:") { Some("api") } else { None }
            }),
            "rubric_version":row.get::<_,Option<i64>>(20)?,"stale":stale,
            "unmatched":stale == 2,"option_missing":option_missing,
            "genre":row.get::<_,Option<String>>(22)?,"split":row.get::<_,Option<String>>(23)?,"author":row.get::<_,Option<String>>(24)?,
            "book_split":row.get::<_,Option<String>>(25)?,
            "text_source":if row.get::<_,String>(12)? == "synthetic" { "synthetic" } else { "book" },
            "generation":row.get::<_,Option<String>>(28)?.map(|v| serde_json::from_str::<Value>(&v)).transpose()?,
            "branch_id":row.get::<_,Option<String>>(26)?,
            "suppressed_by":row.get::<_,Option<String>>(27)?,
            "offset":row.get::<_,usize>(9)?,"sentence_start":sentence_start,"decision_id":point.decision_id,"anchor_id":point.anchor_id,"point":point,"sentence":sentence,
            "status":row.get::<_,String>(4)?,"suggestion":row.get::<_,Option<String>>(5)?,
            "reason":row.get::<_,Option<String>>(6)?,"selected_option_id":selected,
            "confidence_scores":scores,"note":row.get::<_,String>(8)?}),
        )
    }

    pub(super) fn sample(db: &Connection, book: &str, id: i64) -> Result<Value> {
        let mut query = db.prepare_cached(Self::SAMPLE_SQL)?;
        let mut rows = query.query(params![id, book])?;
        Self::row_to_sample(rows.next()?.ok_or("样本不存在")?)
    }

    pub(super) fn details_with_db(db: &Connection, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        use rusqlite::types::Value as SqlVal;
        let placeholders = std::iter::repeat("?")
            .take(ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "{} WHERE s.id IN ({placeholders}) AND (?='' OR s.book=?) AND s.archived=0",
            Self::SAMPLE_SELECT
        );
        let mut params_vec: Vec<SqlVal> = Vec::with_capacity(ids.len() + 2);
        for &id in ids {
            params_vec.push(id.into());
        }
        params_vec.push(book.to_owned().into());
        params_vec.push(book.to_owned().into());

        let mut by_id: HashMap<i64, Value> = HashMap::with_capacity(ids.len());
        let mut stmt = db.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(params_vec.iter()))?;
        while let Some(row) = rows.next()? {
            let item = Self::row_to_sample(row)?;
            if let Some(id) = item["id"].as_i64() {
                by_id.insert(id, item);
            }
        }
        Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }

    pub fn detail(&self, book: &str, id: i64) -> Result<Value> {
        self.with_read_db(|db| Self::sample(db, book, id))
    }

    pub fn details(&self, book: &str, ids: &[i64]) -> Result<Vec<Value>> {
        self.with_read_db(|db| Self::details_with_db(db, book, ids))
    }
}
