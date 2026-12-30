//! 查词架构重构后的桌面端实测基准（Stage 2 合并、Stage 3 点词与 `.kmeta.bin` 加载耗时）。
//!
//! 运行方式：
//! `cargo test -p readux-core --test lookup_bench --release -- --ignored --nocapture`

use readux_construction::model::UnifiedDocument;
use readux_core::analysis::ResourcePaths;
use readux_core::analysis_engine::AnalysisEngine;
use readux_core::dictionary::{
    lookup::DictionaryEngine,
    meta_index::DictMetaIndex,
    targets::{build_lookup_skeleton, query_spec, resolve_skeleton, LookupQuerySpec},
};
use readux_nlp::model::QueryForm;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).floor() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[test]
#[ignore = "依赖本机 data/dicts 真实词典与 experiments/p4-sample-review 样本"]
fn bench_desktop_lookup_architecture() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dicts_dir = root.join("data/dicts");
    assert!(dicts_dir.is_dir(), "缺少 {}", dicts_dir.display());

    // 1. 单本 .kmeta.bin 冷加载耗时与体积
    let mut kmeta_files: Vec<PathBuf> = std::fs::read_dir(&dicts_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".kmeta.bin"))
        .collect();
    kmeta_files.sort();
    let mut total_raw = 0usize;
    let mut total_est = 0usize;
    let mut total_load_ms = 0.0f64;
    let mut metas = Vec::new();
    for path in &kmeta_files {
        let t0 = Instant::now();
        let bytes = std::fs::read(path).unwrap();
        let meta = DictMetaIndex::from_bytes(&bytes, None).unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        total_raw += bytes.len();
        total_est += meta.estimated_bytes();
        total_load_ms += ms;
        println!(
            "[desktop kmeta] {} keys={} slots={} raw={:.2}MiB est_mem={:.2}MiB load={:.2}ms",
            path.file_name().unwrap().to_string_lossy(),
            meta.key_count(),
            meta.slot_count(),
            bytes.len() as f64 / (1024.0 * 1024.0),
            meta.estimated_bytes() as f64 / (1024.0 * 1024.0),
            ms
        );
        metas.push(Arc::new(meta));
    }
    println!(
        "[desktop kmeta total] {} dicts raw={:.2}MiB est_mem={:.2}MiB load={:.2}ms",
        metas.len(),
        total_raw as f64 / (1024.0 * 1024.0),
        total_est as f64 / (1024.0 * 1024.0),
        total_load_ms
    );

    // 2. 纯 Rust Stage 2 resolve_skeleton 基准（使用真实 p01/p02/p03/p10 单元）
    let mut skeletons = Vec::new();
    for sample in ["p01", "p02", "p03", "p10"] {
        let p = root.join(format!("experiments/p4-sample-review/{sample}.json"));
        if !p.is_file() {
            continue;
        }
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let doc: UnifiedDocument = serde_json::from_value(raw["unit"]["document"].clone()).unwrap();
        let t_skel = Instant::now();
        let skel = build_lookup_skeleton(&doc.pre_l9_view()).unwrap();
        let skel_ms = t_skel.elapsed().as_secs_f64() * 1000.0;
        let skel_bytes = serde_json::to_vec(&skel).unwrap().len();
        println!(
            "[sample] {sample}: chars={} cands={} grammar={} skel_build={:.3}ms skel_json={}B",
            doc.characters,
            skel.candidates.len(),
            skel.grammar_targets.len(),
            skel_ms,
            skel_bytes
        );
        skeletons.push((sample, doc.characters, skel));
    }
    assert!(!skeletons.is_empty(), "未找到任何 p4 样本");

    let mut stage2_cold = Vec::new();
    for (_, chars, skel) in &skeletons {
        let t0 = Instant::now();
        let _ = resolve_skeleton(skel, [0, *chars], &metas).unwrap();
        stage2_cold.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let mut stage2_warm = Vec::new();
    for _ in 0..100 {
        for (_, chars, skel) in &skeletons {
            let t0 = Instant::now();
            let _ = resolve_skeleton(skel, [0, *chars], &metas).unwrap();
            stage2_warm.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    stage2_warm.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut stage2_empty = Vec::new();
    for _ in 0..50 {
        for (_, chars, skel) in &skeletons {
            let t0 = Instant::now();
            let _ = resolve_skeleton(skel, [0, *chars], &[]).unwrap();
            stage2_empty.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    stage2_empty.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "[desktop stage2 resolve_skeleton] cold_avg={:.3}ms warm_p50={:.3}ms warm_p95={:.3}ms empty_metas_p50={:.3}ms",
        stage2_cold.iter().sum::<f64>() / stage2_cold.len() as f64,
        percentile(&stage2_warm, 0.50),
        percentile(&stage2_warm, 0.95),
        percentile(&stage2_empty, 0.50),
    );

    // 3. Stage 3 query_spec 冷/热延迟
    let t_eng = Instant::now();
    let dict_engine = DictionaryEngine::new(&dicts_dir).unwrap();
    let eng_ms = t_eng.elapsed().as_secs_f64() * 1000.0;
    println!("[desktop DictionaryEngine::new] {:.2}ms", eng_ms);

    let words = [
        "食べる",
        "煙草",
        "日本",
        "走る",
        "問題",
        "考える",
        "時間",
        "世界",
        "言葉",
        "学生",
        "今日",
        "読む",
        "書く",
        "見る",
        "聞く",
        "行く",
        "来る",
        "作る",
        "使う",
        "思う",
    ];
    let mut q_cold = Vec::new();
    let mut q_hot = Vec::new();
    for w in words {
        let spec = LookupQuerySpec {
            observed_form: w.into(),
            lookup_forms: vec![QueryForm {
                kind: "lemma".into(),
                form: w.into(),
                reading: None,
                reading_field: None,
            }],
            pos: None,
        };
        let t0 = Instant::now();
        let _ = query_spec(&dict_engine, &spec, None, &[]);
        q_cold.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    for w in words {
        let spec = LookupQuerySpec {
            observed_form: w.into(),
            lookup_forms: vec![QueryForm {
                kind: "lemma".into(),
                form: w.into(),
                reading: None,
                reading_field: None,
            }],
            pos: None,
        };
        let t0 = Instant::now();
        let _ = query_spec(&dict_engine, &spec, None, &[]);
        q_hot.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    q_cold.sort_by(|a, b| a.partial_cmp(b).unwrap());
    q_hot.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "[desktop stage3 query_spec (20 words)] cold_p50={:.2}ms cold_p95={:.2}ms hot_p50={:.2}ms hot_p95={:.2}ms",
        percentile(&q_cold, 0.50),
        percentile(&q_cold, 0.95),
        percentile(&q_hot, 0.50),
        percentile(&q_hot, 0.95),
    );

    // 4. 换词典热重载验证（隔离临时目录）
    let tmp_dir =
        std::env::temp_dir().join(format!("readux_dict_swap_bench_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let tmp_dicts = tmp_dir.join("dicts");
    let tmp_sources = tmp_dir.join("dict-sources");
    std::fs::create_dir_all(&tmp_dicts).unwrap();
    std::fs::create_dir_all(&tmp_sources).unwrap();
    for f in ["starter.db", "starter.kmeta.bin"] {
        std::fs::copy(dicts_dir.join(f), tmp_dicts.join(f)).unwrap();
    }
    let mut paths = ResourcePaths::development(&root);
    paths.dictionaries = tmp_dicts.clone();
    paths.dictionary_sources = tmp_sources;

    let engine = AnalysisEngine::new(paths);
    let (_, epoch1) = engine.dict_meta_snapshot();
    std::fs::copy(dicts_dir.join("crown.db"), tmp_dicts.join("crown.db")).unwrap();
    std::fs::copy(
        dicts_dir.join("crown.kmeta.bin"),
        tmp_dicts.join("crown.kmeta.bin"),
    )
    .unwrap();
    let epoch2 = engine.reload_dictionaries().unwrap();
    let (metas2, _) = engine.dict_meta_snapshot();
    println!(
        "[dict swap] epoch={}->{} dicts_after={}",
        epoch1,
        epoch2,
        metas2.len()
    );
    assert!(epoch2 > epoch1);
    assert_eq!(metas2.len(), 2);

    drop(engine);
    drop(dict_engine);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
#[ignore = "长书（~129k 字 / 177 单元）首屏 open() 与切分耗时实测"]
fn bench_long_book_first_screen() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let para = "学生なら問題ない。煙草を食べる。本を読む。今は対戦中なので、基本的な説明だけ行う。\n\n";
    let text = para.repeat(3000);
    let tmp_dir =
        std::env::temp_dir().join(format!("readux_long_book_bench_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let tmp_dicts = tmp_dir.join("dicts");
    let tmp_sources = tmp_dir.join("dict-sources");
    std::fs::create_dir_all(&tmp_dicts).unwrap();
    std::fs::create_dir_all(&tmp_sources).unwrap();
    for f in ["starter.db", "starter.kmeta.bin"] {
        std::fs::copy(root.join("data/dicts").join(f), tmp_dicts.join(f)).unwrap();
    }
    let mut paths = ResourcePaths::development(&root);
    paths.dictionaries = tmp_dicts;
    paths.dictionary_sources = tmp_sources;

    let engine = Arc::new(AnalysisEngine::new(paths));
    let sessions = readux_core::document_session::DocumentSessions::new(engine.clone());

    let t_plan = Instant::now();
    let plan = readux_core::document_plan::DocumentPlan::new(
        Some("long-bench".into()),
        &text,
        readux_nlp::routing::RegisterPolicy::default(),
    );
    let plan_ms = t_plan.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[long book] chars={} units={} DocumentPlan::new={:.2}ms",
        text.chars().count(),
        plan.units.len(),
        plan_ms
    );

    let t_open1 = Instant::now();
    let opened1 = sessions
        .open(
            Some("long-bench-1".into()),
            &text,
            readux_nlp::routing::RegisterPolicy::default(),
            0,
        )
        .unwrap();
    let open1_ms = t_open1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[long book open #1 (cold dict, uncached)] {:.2}ms progress={}",
        open1_ms, opened1["update"]["progress"]
    );

    // 预热词典后再测一次 open()
    let _ = engine.dict_meta_snapshot();
    let t_open2 = Instant::now();
    let opened2 = sessions
        .open(
            Some("long-bench-2".into()),
            &text,
            readux_nlp::routing::RegisterPolicy::default(),
            0,
        )
        .unwrap();
    let open2_ms = t_open2.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[long book open #2 (warm dict)] {:.2}ms progress={}",
        open2_ms, opened2["update"]["progress"]
    );

    drop(sessions);
    drop(engine);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
