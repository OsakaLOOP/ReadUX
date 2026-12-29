//! 单本词典只读元数据索引（`DictMetaIndex` / `.kmeta.bin`）与现行 `ExactExistenceIndex` +
//! `TargetMetaEntry` 的全真对拍验收测试（需本机 `%APPDATA%/com.readux.app/dicts` 词典）。
//!
//! 运行方式：
//! `cargo test -p readux-dictionary --test kmeta_parity --release -- --ignored --nocapture`

#[cfg(feature = "desktop")]
mod desktop_parity {
    use readux_dictionary::dictionary::{
        exact_index::ExactExistenceIndex,
        lookup::DictionaryEngine,
        lookup_state,
        meta_index::{check_form_across_metas, DictMetaIndex},
        target_source::{is_kana_query, normalize_form, normalize_reading, DictionaryTargetSource},
    };
    use rusqlite::Connection;
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;

    fn dicts_dir() -> PathBuf {
        let appdata = std::env::var_os("APPDATA").expect("APPDATA env missing");
        PathBuf::from(appdata).join("com.readux.app/dicts")
    }

    fn legacy_check_word(
        meta_by_word: &std::collections::HashMap<
            String,
            Arc<Vec<readux_dictionary::dictionary::target_source::TargetMetaEntry>>,
        >,
        form: &str,
        reading: Option<&str>,
    ) -> (bool, bool) {
        let Some(entries) = meta_by_word.get(form) else {
            return (false, false);
        };
        if entries.is_empty() {
            return (false, false);
        }
        let target_form_key = lookup_state::normalize_form_identity(form);
        let alias_reading_key = reading
            .filter(|v| !v.is_empty() && *v != "*")
            .or_else(|| is_kana_query(form).then_some(form))
            .map(lookup_state::normalize_reading_identity);
        let requested_reading_lookup = reading
            .filter(|v| !v.is_empty() && *v != "*")
            .map(normalize_reading);

        let mut has_any = false;
        for meta in entries.iter() {
            if meta.is_explicit_alias {
                if let (Some(req), Some(actual)) = (
                    alias_reading_key.as_deref(),
                    meta.normalized_reading_identity.as_deref(),
                ) {
                    if req != actual {
                        continue;
                    }
                }
            } else if !meta
                .normalized_match_forms
                .iter()
                .any(|f| f == &target_form_key)
            {
                continue;
            }
            if let (Some(req), Some(actual)) = (
                requested_reading_lookup.as_deref(),
                meta.normalized_reading_lookup.as_deref(),
            ) {
                if req != actual {
                    continue;
                }
            }
            has_any = true;
            if meta.lexical {
                return (true, true);
            }
        }
        (has_any, false)
    }

    #[test]
    #[ignore = "依赖本机 %APPDATA%/com.readux.app/dicts 真实词典数据"]
    fn verify_kmeta_parity_with_legacy_engine() {
        let dir = dicts_dir();
        assert!(dir.is_dir(), "找不到词典目录：{}", dir.display());

        let mut db_paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("db"))
            .collect();
        db_paths.sort();
        assert!(!db_paths.is_empty(), "词典目录为空");

        let mut metas = Vec::new();
        let mut total_bytes = 0usize;
        let mut total_load_ms = 0.0f64;
        let mut sample_words: HashSet<String> = HashSet::new();

        for db_path in &db_paths {
            let t0 = Instant::now();
            let meta = DictMetaIndex::build_from_sqlite(db_path).expect("build_from_sqlite");
            let build_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let raw = meta.to_bytes();
            let t1 = Instant::now();
            let reloaded =
                DictMetaIndex::from_bytes(&raw, Some(&meta.bundle_id)).expect("from_bytes");
            let load_ms = t1.elapsed().as_secs_f64() * 1000.0;
            total_load_ms += load_ms;
            total_bytes += raw.len();
            println!(
                "{}: keys={} slots={} raw={:.2}MB est_mem={:.2}MB build={:.1}ms load={:.2}ms",
                db_path.file_name().unwrap().to_string_lossy(),
                reloaded.key_count(),
                reloaded.slot_count(),
                raw.len() as f64 / (1024.0 * 1024.0),
                reloaded.estimated_bytes() as f64 / (1024.0 * 1024.0),
                build_ms,
                load_ms,
            );
            metas.push(Arc::new(reloaded));

            let conn = Connection::open(db_path).unwrap();
            for sql in [
                "SELECT headword FROM entries WHERE id % 131 = 0 LIMIT 800",
                "SELECT COALESCE(display_value, normalized_value) FROM entry_keys WHERE kind = 0 AND entry_id % 173 = 0 LIMIT 600",
                "SELECT alias FROM aliases LIMIT 500",
            ] {
                if let Ok(mut stmt) = conn.prepare(sql) {
                    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                        for w in rows.flatten() {
                            if !w.is_empty() {
                                sample_words.insert(w);
                            }
                        }
                    }
                }
            }
        }
        println!(
            "TOTAL: {} dicts, raw={:.2}MB, cold_load={:.2}ms, sample_words={}",
            metas.len(),
            total_bytes as f64 / (1024.0 * 1024.0),
            total_load_ms,
            sample_words.len()
        );

        for w in [
            "走る", "はしる", "食べる", "たべる", "する", "なる", "ある", "有る", "いる", "居る",
            "日本", "東京", "お墨付き", "可能性", "基本的", "から", "まで", "について",
            "的", "化", "不", "未", "線状降水帯", "存在しないテスト語彙XYZ",
        ] {
            sample_words.insert(w.to_string());
        }

        let engine = DictionaryEngine::new(&dir).expect("DictionaryEngine::new");
        let legacy_meta = engine.lookup_target_metadata_batch(&sample_words);

        // 1. 路由位图对拍（对比 exact-index.v1.bin）
        let exact_path = dir.join("exact-index.v1.bin");
        if exact_path.is_file() {
            let exact_bytes = std::fs::read(&exact_path).unwrap();
            let sig_len = u32::from_le_bytes(exact_bytes[8..12].try_into().unwrap()) as usize;
            let sig = std::str::from_utf8(&exact_bytes[12..12 + sig_len]).unwrap();
            let exact = ExactExistenceIndex::from_bytes(&exact_bytes, sig).unwrap();
            let mut route_mismatch = 0usize;
            for w in &sample_words {
                let norm = normalize_form(w);
                let em = exact.route(w, &norm);
                for (i, meta) in metas.iter().enumerate() {
                    let r = meta.route(w, &norm);
                    if r.has_direct_key != em.has_direct_key(i)
                        || r.has_direct_headword != em.has_direct_headword(i)
                        || r.has_alias != em.has_alias(i)
                    {
                        route_mismatch += 1;
                        if route_mismatch <= 10 {
                            println!("ROUTE MISMATCH db={i} word={w} norm={norm} new={r:?} old=({},{},{})",
                                em.has_direct_key(i), em.has_direct_headword(i), em.has_alias(i));
                        }
                    }
                }
            }
            assert_eq!(route_mismatch, 0, "路由位图存在 {route_mismatch} 处不一致");
            println!("ROUTE PARITY: 0 mismatches across {} words x {} dicts", sample_words.len(), metas.len());
        }

        // 2. Stage 2 Check(form, reading) 对拍（同时对比 KdictEngine 与 SQLite legacy）
        let kdict_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/dict-sources");
        let mut kdict_bundles = Vec::new();
        for name in ["crown.kdict", "daijirin.kdict", "shogakukan.kdict", "starter.kdict"] {
            let p = kdict_dir.join(name);
            if p.is_file() {
                kdict_bundles.push((std::fs::read(&p).unwrap(), None));
            }
        }
        let kdict_engine = readux_dictionary::dictionary::kdict::KdictEngine::from_bytes_bundles(
            kdict_bundles,
        )
        .expect("KdictEngine::from_bytes_bundles");
        let kdict_meta = kdict_engine.lookup_target_metadata_batch(&sample_words);

        let mut check_mismatch_kdict = 0usize;
        let mut check_mismatch_sqlite = 0usize;
        let mut samples_checked = 0usize;
        for w in &sample_words {
            for reading in [None, Some("ハシル"), Some("タベル"), Some("ナレル"), Some("ワタシ"), Some("ナイ")] {
                let got = check_form_across_metas(&metas, w, reading);
                let want_kdict = legacy_check_word(&kdict_meta, w, reading);
                let want_sqlite = legacy_check_word(&legacy_meta, w, reading);
                samples_checked += 1;
                if got != want_kdict {
                    check_mismatch_kdict += 1;
                    if check_mismatch_kdict <= 20 {
                        println!(
                            "KDICT CHECK MISMATCH word={w:?} reading={reading:?} new={got:?} kdict={want_kdict:?}"
                        );
                    }
                }
                if got != want_sqlite {
                    check_mismatch_sqlite += 1;
                }
            }
        }
        println!(
            "CHECK PARITY vs KdictEngine: {check_mismatch_kdict} mismatches / {samples_checked} (vs SQLite legacy without alias_keys: {check_mismatch_sqlite})"
        );
        assert_eq!(
            check_mismatch_kdict, 0,
            "Check(form, reading) 与 KdictEngine 存在 {check_mismatch_kdict} 处不一致"
        );
    }
}
