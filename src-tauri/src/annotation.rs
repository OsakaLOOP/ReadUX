use crate::AppState;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs::File, io::BufWriter, time::Duration};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Action {
    Read,
    Overview,
    TrainingStats { books: Vec<String> },
    ImportExamples { data: Value },
    GenerateExamples { prompt: String, key: String },
    TrainingDraw { draw: Value },
    ChatBatch { id: i64, category: String, operation: String, text: String },
    SaveChat { id: i64, text: String },
    QueryPage(readux_annotation::PageQuery),
    Reload { ids: Option<Vec<i64>>, #[serde(default)] #[allow(dead_code)] synced: bool },
    RefreshUnit { #[serde(default)] text: Option<String>, index: usize },
    RefreshStale { #[serde(default)] book_only: bool },
    RefreshTargeted {
        #[serde(default)]
        layer: String,
        #[serde(default)]
        category: String,
        #[serde(default)]
        unit_indices: Option<Vec<usize>>,
        #[serde(default)]
        all_units: bool,
    },
    ClearStale { #[serde(default)] book_only: bool },
    Reanchor {
        #[serde(default)]
        text: Option<String>,
    },
    ExtractBatch {
        #[serde(default)]
        max_units: Option<usize>,
        #[serde(default)]
        mode: String,
    },
    CancelBatch,
    Quota { category: String, genre: String, split: String, target: Option<usize> },
    Register {
        #[serde(default)]
        period: Option<String>,
        author: String,
        genre: String,
        split: String,
        #[serde(default)]
        reset_samples: bool,
    },
    Unregister,
    SplitBook {
        train_pct: usize,
        cal_pct: usize,
        blind_pct: usize,
        #[serde(default)]
        seed: Option<u64>,
    },
    SetSampleSplit {
        id: i64,
        split: Option<String>,
    },
    Queue {
        category: String,
        genre: String,
        split: String,
        mode: String,
        amount: usize,
    },
    Rubric {
        category: String,
        prompt: Option<String>,
    },
    Sync {
        category: Option<String>,
        tier: Option<String>,
    },
    ExportSets {
        include_synth: bool,
        include_manual: bool,
        #[serde(default)]
        include_manual_eval: bool,
        #[serde(default)]
        colab: Option<String>,
    },
    Open {
        #[serde(default)]
        text: Option<String>,
    },
    Close,
    Extract {
        index: usize,
    },
    Detail {
        id: i64,
    },
    Details {
        ids: Vec<i64>,
    },
    SaveNote {
        id: i64,
        note: String,
    },
    Review {
        id: i64,
        status: String,
        choice: Option<String>,
        #[serde(default)]
        scores: Option<std::collections::BTreeMap<String, f64>>,
        note: String,
    },
    Suggest {
        id: i64,
        key: String,
        #[serde(default)]
        synthesis: bool,
    },
    Export {
        #[serde(default)]
        status: Option<String>,
    },
    ExportText {
        content: String,
        default_name: String,
        ext: String,
    },
    ModelList,
    ModelImport {
        #[serde(default)]
        dir: Option<String>,
        #[serde(default)]
        name: Option<String>,
    },
    ModelDelete {
        sha256: String,
    },
    ModelRename {
        sha256: String,
        name: String,
    },
    ModelScan {
        sha256: String,
        #[serde(default)]
        scope: String,
        #[serde(default)]
        category: String,
        #[serde(default)]
        book_only: bool,
        #[serde(default)]
        force: bool,
    },
    ModelSummary {
        sha256: String,
        #[serde(default)]
        compare_sha256: Option<String>,
        #[serde(default)]
        split: String,
        #[serde(default)]
        threshold: Option<f64>,
    },
    ModelAudit {
        sha256: String,
        sample_id: i64,
        verdict: String,
        #[serde(default)]
        choice: Option<String>,
        #[serde(default)]
        note: String,
    },
    ModelPredictions {
        sha256: String,
        #[serde(default)]
        compare_sha256: Option<String>,
        ids: Vec<i64>,
    },
    SlotQuota {
        category: String,
        sense: String,
        #[serde(default)]
        target: Option<i64>,
        #[serde(default)]
        min_floor: Option<i64>,
        #[serde(default)]
        synthetic_cap: Option<f64>,
    },
    ModelRuntimeGet,
    ModelRuntimeSet {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        clear: bool,
    },
}

#[tauri::command]
pub(crate) async fn annotation_request(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book: String,
    request: Action,
) -> Result<Value, String> {
    if matches!(request, Action::CancelBatch) {
        state.reader.annotations.cancel_batch();
        return Ok(json!({ "cancelled": true }));
    }
    let reader = state.reader.clone();
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let work = &reader.annotations;
        let run = || -> Result<Value, Box<dyn std::error::Error>> {
            let _ = ensure_live_catalog_loaded(false)?;
            match request {
                Action::CancelBatch => unreachable!(),
                Action::Read => Ok(serde_json::to_value(reader.library.read_book(&book)?)?),
                Action::Open { text } => {
                    let mut opened = match text {
                        Some(text) => work.open(&book, &text)?,
                        None => {
                            let stamp = reader.library.book_markdown_stamp(&book).ok();
                            if let Some(s) = stamp {
                                if let Some(cached) = work.open_cached(&book, s)? {
                                    cached
                                } else {
                                    let markdown = reader.library.read_book_markdown(&book)?;
                                    let doc = readux_core::reader_markdown::compile_analysis_document(
                                        &markdown,
                                    );
                                    let chapters = serde_json::to_value(doc.chapters)?;
                                    work.open_with_chapters(
                                        &book,
                                        &doc.analysis_text,
                                        chapters,
                                        stamp,
                                    )?
                                }
                            } else {
                                let markdown = reader.library.read_book_markdown(&book)?;
                                let doc = readux_core::reader_markdown::compile_analysis_document(
                                    &markdown,
                                );
                                let chapters = serde_json::to_value(doc.chapters)?;
                                work.open_with_chapters(
                                    &book,
                                    &doc.analysis_text,
                                    chapters,
                                    stamp,
                                )?
                            }
                        }
                    };
                    if let Some(obj) = opened.as_object_mut() {
                        obj.insert("env".into(), env_info(work));
                    }
                    Ok(opened)
                }
                Action::Reanchor { text } => {
                    let analysis_text = match text {
                        Some(t) => Some(t),
                        None => {
                            if work.has_plan(&book) {
                                None
                            } else {
                                let markdown = reader.library.read_book_markdown(&book)?;
                                Some(readux_core::reader_markdown::compile_analysis_text(
                                    &markdown,
                                ))
                            }
                        }
                    };
                    work.reanchor(&book, analysis_text.as_deref())
                }
                Action::ExtractBatch { max_units, mode } => {
                    let effective_mode = if mode.is_empty() { "pending" } else { mode.as_str() };
                    let target_book = book.clone();
                    work.extract_batch(
                        &CoreAnalyzer(&reader.analysis),
                        &book,
                        max_units,
                        effective_mode,
                        |done_units, total_units, decisions| {
                            let _ = app_handle.emit(
                                "annotation:progress",
                                json!({
                                    "kind": "extract",
                                    "book": target_book,
                                    "done_units": done_units,
                                    "total_units": total_units,
                                    "decisions": decisions,
                                }),
                            );
                        },
                    )
                }
                Action::RefreshTargeted {
                    layer,
                    category,
                    unit_indices,
                    all_units,
                } => {
                    let target_book = book.clone();
                    let emit_progress = |done_units, total_units, decisions| {
                        let _ = app_handle.emit(
                            "annotation:progress",
                            json!({
                                "kind": "refresh",
                                "book": target_book,
                                "done_units": done_units,
                                "total_units": total_units,
                                "decisions": decisions,
                            }),
                        );
                    };
                    if all_units {
                        work.refresh_all_units(&CoreAnalyzer(&reader.analysis), &book, emit_progress)
                    } else {
                        work.refresh_units_targeted(
                            &CoreAnalyzer(&reader.analysis),
                            &book,
                            &layer,
                            &category,
                            unit_indices.as_deref(),
                            emit_progress,
                        )
                    }
                }
                Action::QueryPage(query) => work.query_page(&book, &query),
                Action::Reload { ids, synced: _ } => {
                    match ids {
                        Some(ids) => work.queue_rows(&ids),
                        None => work.current_rows(&book),
                    }
                }
                Action::RefreshUnit { text, index } => {
                    if book == "synthetic" {
                        work.refresh_examples(&CoreAnalyzer(&reader.analysis), &[index])
                    } else if let Some(text) = text {
                        work.refresh_unit(&CoreAnalyzer(&reader.analysis), &book, &text, index)
                    } else if reader
                        .library
                        .book_markdown_stamp(&book)
                        .is_ok_and(|stamp| work.has_cached_plan(&book, stamp))
                    {
                        work.refresh_unit_cached(&CoreAnalyzer(&reader.analysis), &book, index)
                    } else {
                        let markdown = reader.library.read_book_markdown(&book)?;
                        let analysis_text =
                            readux_core::reader_markdown::compile_analysis_text(&markdown);
                        work.refresh_unit(&CoreAnalyzer(&reader.analysis), &book, &analysis_text, index)
                    }
                }
                Action::RefreshStale { book_only } => {
                    let filter = book_only.then_some(book.as_str());
                    let target_book = book.clone();
                    work.refresh_stale_units_with_progress(
                        &CoreAnalyzer(&reader.analysis),
                        filter,
                        |target_book| {
                            let markdown = reader.library.read_book_markdown(target_book)?;
                            Ok(readux_core::reader_markdown::compile_analysis_text(
                                &markdown,
                            ))
                        },
                        |done_units, total_units, decisions| {
                            let _ = app_handle.emit(
                                "annotation:progress",
                                json!({
                                    "kind": "refresh",
                                    "book": target_book,
                                    "done_units": done_units,
                                    "total_units": total_units,
                                    "decisions": decisions,
                                }),
                            );
                        },
                    )
                }
                Action::ClearStale { book_only } => {
                    work.clear_stale(book_only.then_some(book.as_str()))
                }
                Action::Quota { category,genre,split,target } => {
                    work.set_quota(&category,&genre,&split,target)?;
                    Ok(Value::Null)
                }
                Action::Overview => work.overview(),
                Action::ImportExamples { data } => work.import_examples(&CoreAnalyzer(&reader.analysis), &data),
                Action::GenerateExamples { prompt, key } => {
                    let response = completion(&key, json!({
                        "messages":[{"role":"user","content":prompt}]
                    }))?;
                    let text = response.pointer("/choices/0/message/content")
                        .and_then(Value::as_str).ok_or("DeepSeek 未返回例句")?;
                    Ok(json!({"text":text,"model":response["model"]}))
                }
                Action::TrainingStats { books } => work.training_stats(&books),
                Action::TrainingDraw { draw } => {
                    if draw["mode"] == "batches" {
                        return work.pending_batches();
                    }
                    if draw["mode"] == "browse" {
                        return work.training_draw(&draw, &Value::Null);
                    }
                    let category = draw["category"].as_str().ok_or("请选择条目")?;
                    let guide = rubric(category, None)?;
                    if draw["mode"] == "chat" && category != "passive_potential" && guide["tier"] != "fast_local" {
                        return Err("该条目已移出首轮训练范围".into());
                    }
                    work.training_draw(&draw, &guide)
                }
                Action::ChatBatch { id, category, operation, text } => {
                    let mut guide = if matches!(operation.as_str(), "release" | "import_auto") { json!({}) } else { rubric(&category, None)? };
                    guide["category"] = json!(category);
                    work.chat_batch(id, &guide, &operation, &text)
                }
                Action::SaveChat { id, text } => {
                    let Some(file) = app.dialog().file().set_file_name(format!("readux-{id}.md")).blocking_save_file() else {
                        return Ok(Value::Null);
                    };
                    std::fs::write(file.into_path()?, text)?;
                    Ok(json!(true))
                }
                Action::Register {
                    period,
                    author,
                    genre,
                    split,
                    reset_samples,
                } => {
                    work.register_with_options(&book, &author, &genre, &split, reset_samples)?;
                    if let Some(value) = period { work.set_period(&book, &value)?; }
                    work.overview()
                }
                Action::Unregister => {
                    work.unregister(&book)?;
                    work.overview()
                }
                Action::SplitBook {
                    train_pct,
                    cal_pct,
                    blind_pct,
                    seed,
                } => {
                    let counts = work.split_book(&book, train_pct, cal_pct, blind_pct, seed)?;
                    Ok(json!({ "counts": counts, "overview": work.overview()? }))
                }
                Action::SetSampleSplit { id, split } => {
                    work.set_sample_split(&book, id, split.as_deref())
                }
                Action::Queue {
                    category,
                    genre,
                    split,
                    mode,
                    amount,
                } => work.queue(&category, &genre, &split, &mode, amount),
                Action::Rubric { category, prompt } => rubric(&category, prompt),
                Action::Sync { category, tier } => {
                    if category.is_some() && tier.is_some() {
                        run_policy_sync(&root(), category, tier)?;
                    } else {
                        run_catalog_build_if_source(&root())?;
                    }
                    let rev = ensure_live_catalog_loaded(true)?;
                    Ok(json!({
                        "reloaded": true,
                        "catalog_revision": rev,
                        "env": env_info(work),
                    }))
                }
                Action::ExportSets {
                    include_synth,
                    include_manual,
                    include_manual_eval,
                    colab,
                } => {
                    let Some(dir) = app.dialog().file().blocking_pick_folder() else {
                        return Ok(Value::Null);
                    };
                    let dir = dir.into_path()?;
                    if let Some(mode) = colab {
                        let formal = mode == "formal";
                        let sets = dir.join("data");
                        std::fs::create_dir_all(&sets)?;
                        if formal {
                            work.export_sets_with_options(&sets, include_synth, include_manual, false)?;
                        } else {
                            work.export_pilot_pool(&sets, include_synth, include_manual)?;
                        }
                        let mut repo = root();
                        if !repo.join("scripts/system1/round1.py").is_file() {
                            use tauri::Manager;
                            repo = app.path().resource_dir()?;
                        }
                        for python in python_candidates() {
                            let mut command = std::process::Command::new(python);
                            command.current_dir(&repo)
                                .args(["-X", "utf8", "scripts/system1/round1.py", "--db"])
                                .arg(work.db_path()).arg("--out").arg(&dir);
                            if formal {
                                command.arg("--sets").arg(&sets);
                            } else {
                                command.arg("--pilot-pool").arg(sets.join("pilot_pool.jsonl"));
                            }
                            #[cfg(windows)]
                            {
                                use std::os::windows::process::CommandExt;
                                command.creation_flags(0x08000000);
                            }
                            match command.output() {
                                Ok(out) if out.status.success() => return Ok(json!({"path": dir})),
                                Ok(out) => return Err(String::from_utf8_lossy(&out.stderr).into_owned().into()),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                                Err(e) => return Err(e.into()),
                            }
                        }
                        return Err("导出训练包需要安装 Python 和 msgpack，可设置 READUX_PYTHON".into());
                    }
                    work.export_sets_with_options(
                        &dir,
                        include_synth,
                        include_manual,
                        include_manual_eval,
                    )
                }
                Action::Close => {
                    work.close(&book);
                    Ok(Value::Null)
                }
                Action::Extract { index } => work.extract(&CoreAnalyzer(&reader.analysis), &book, index),
                Action::Detail { id } => work.detail(&book, id),
                Action::Details { ids } => Ok(json!(work.details(&book, &ids)?)),
                Action::SaveNote { id, note } => work.save_note(&book, id, &note),
                Action::Review {
                    id,
                    status,
                    choice,
                    scores,
                    note,
                } => work.review(&book, id, &status, choice, scores, &note),
                Action::Suggest { id, key, synthesis } => {
                    let sample = work.detail(&book, id)?;
                    if sample["stale"] == 2 {
                        return Err("当前规则不再命中该样本，请先核对、归档或刷新文本段".into());
                    }
                    if matches!(sample["split"].as_str(), Some("blind_test" | "calibration")) {
                        return Err("评估集（校准集/盲测集）仅限人工标注，不支持模型辅助".into());
                    }
                    if synthesis {
                        if sample["split"] != "train" {
                            return Err("批量合成仅限训练集样本".into());
                        }
                        if sample["status"] != "pending" {
                            return Err("批量合成仅支持待标注状态的样本".into());
                        }
                        if !sample["origin"].is_null() && sample["origin"] != "synthesis" {
                            return Err("该样本已分配至其他人工抽样队列，不可用于批量合成".into());
                        }
                    }
                    let guide = rubric(sample["category"].as_str().unwrap(), None)?;
                    if synthesis && guide["prompt"] == "" {
                        return Err("请先在「分类准则」中保存该条目的判定依据".into());
                    }
                    let (option, reason, confidence, model) = suggest(&sample, &key, &guide)?;
                    work.record_prediction(
                        &book,
                        id,
                        &option,
                        &reason,
                        &model,
                        Some(confidence),
                        guide["version"].as_i64().unwrap(),
                        synthesis,
                    )
                }
                Action::Export { status } => {
                    let target_status = status.as_deref().unwrap_or("confirmed");
                    let default_name = if target_status == "doubt" {
                        "readux-doubt-annotations.jsonl"
                    } else {
                        "readux-annotations.jsonl"
                    };
                    let Some(file) = app
                        .dialog()
                        .file()
                        .add_filter("JSON Lines", &["jsonl"])
                        .set_file_name(default_name)
                        .blocking_save_file()
                    else {
                        return Ok(Value::Null);
                    };
                    let path = file.into_path()?;
                    if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                        return Err("请选择 .jsonl 文件".into());
                    }
                    Ok(json!(work.export_status(
                        &book,
                        target_status,
                        BufWriter::new(File::create(path)?)
                    )?))
                }
                Action::ModelList => work.list_onnx_models(),
                Action::ModelImport { dir, name } => {
                    let path = match dir.filter(|d| !d.trim().is_empty()) {
                        Some(d) => std::path::PathBuf::from(d),
                        None => {
                            let Some(folder) = app.dialog().file().blocking_pick_folder() else {
                                return Ok(Value::Null);
                            };
                            folder.into_path()?
                        }
                    };
                    let saved_dylib = load_saved_ort_dylib(&app);
                    let extra_dirs = ort_extra_dirs(&app);
                    let scorer = readux_core::disambiguation::BatchScorer::open_with_dylib(
                        &path,
                        saved_dylib.as_deref(),
                        &extra_dirs,
                    )
                    .map_err(|e| format!("无法加载 ONNX 模型目录：{}", e))?;
                    let model_name = name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| {
                            let leaf = path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("system1");
                            let generic = matches!(leaf, "system1_v1" | "out" | "A" | "B");
                            let parent_label = if generic {
                                path.ancestors()
                                    .skip(1)
                                    .filter_map(|a| a.file_name().and_then(|s| s.to_str()))
                                    .find(|seg| !matches!(*seg, "out" | "A" | "B" | "system1_v1"))
                            } else {
                                None
                            };
                            let short_sha: String = scorer.model_sha256().chars().take(6).collect();
                            match parent_label {
                                Some(p) if !p.is_empty() => format!("{p} · {short_sha}"),
                                _ => format!("{leaf} · {short_sha}"),
                            }
                        });
                    work.register_onnx_model(
                        scorer.model_sha256(),
                        &model_name,
                        scorer.resolver_id(),
                        &path.to_string_lossy(),
                    )
                }
                Action::ModelDelete { sha256 } => work.delete_onnx_model(&sha256),
                Action::ModelRename { sha256, name } => work.rename_onnx_model(&sha256, &name),
                Action::ModelScan {
                    sha256,
                    scope,
                    category,
                    book_only,
                    force,
                } => {
                    let dir = work.get_onnx_model_dir(&sha256)?;
                    let saved_dylib = load_saved_ort_dylib(&app);
                    let extra_dirs = ort_extra_dirs(&app);
                    let mut scorer = readux_core::disambiguation::BatchScorer::open_with_dylib(
                        std::path::Path::new(&dir),
                        saved_dylib.as_deref(),
                        &extra_dirs,
                    )
                    .map_err(|e| format!("无法打开 ONNX 模型：{}", e))?;
                    if scorer.model_sha256() != sha256 {
                        return Err("模型目录文件内容已变化，请重新导入该模型".into());
                    }
                    let eff_scope = if scope.is_empty() { "confirmed" } else { scope.as_str() };
                    let book_filter = (book_only && !book.is_empty()).then_some(book.as_str());
                    let cat_filter = (!category.is_empty()).then_some(category.as_str());
                    let groups = work.collect_scan_groups(
                        &sha256,
                        book_filter,
                        cat_filter,
                        eff_scope,
                        force,
                    )?;
                    work.reset_batch_cancel();
                    let total_groups = groups.len();
                    let mut done_groups = 0usize;
                    let mut total_scored = 0usize;
                    let mut buffer: Vec<readux_annotation::ModelPredictionInput> = Vec::with_capacity(256);
                    let target_book = book.clone();

                    for group in groups {
                        if work.is_batch_cancelled() {
                            break;
                        }
                        let points: Vec<_> = group.items.iter().map(|it| it.point.clone()).collect();
                        if let Ok(outcomes) = scorer.score_sentence(&group.sentence, &points) {
                            let by_id: std::collections::HashMap<&str, _> = outcomes
                                .iter()
                                .map(|o| (o.decision_id.as_str(), o))
                                .collect();
                            for item in &group.items {
                                let Some(out) = by_id.get(item.point.decision_id.as_str()) else {
                                    continue;
                                };
                                let mut sorted = out.option_scores.clone();
                                sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
                                let second = sorted.get(1).map(|(id, p)| (id.clone(), *p as f64));
                                let conf = out.confidence as f64;
                                let margin = match &second {
                                    Some((_, p2)) => (conf - *p2).max(0.0),
                                    None => conf,
                                };
                                let scores_map: serde_json::Map<String, Value> = sorted
                                    .iter()
                                    .map(|(k, v)| (k.clone(), json!((*v as f64 * 10000.0).round() / 10000.0)))
                                    .collect();
                                let scores_json = serde_json::to_string(&scores_map).unwrap_or_else(|_| "{}".into());
                                let disagree_rule = item
                                    .fallback_option
                                    .as_deref()
                                    .is_some_and(|fb| fb != out.selected_option_id);
                                let disagree_label = item
                                    .selected
                                    .as_deref()
                                    .is_some_and(|sel| sel != out.selected_option_id);
                                buffer.push(readux_annotation::ModelPredictionInput {
                                    sample_id: item.sample_id,
                                    pred_option: out.selected_option_id.clone(),
                                    confidence: conf,
                                    second_option: second.map(|(id, _)| id),
                                    margin,
                                    scores_json,
                                    disagree_rule,
                                    disagree_label,
                                });
                            }
                        }
                        done_groups += 1;
                        if buffer.len() >= 200 || done_groups == total_groups {
                            total_scored += work.save_model_predictions(&sha256, &buffer)?;
                            buffer.clear();
                            let _ = app_handle.emit(
                                "annotation:progress",
                                json!({
                                    "kind": "scan",
                                    "book": target_book,
                                    "done_units": done_groups,
                                    "total_units": total_groups,
                                    "decisions": total_scored,
                                }),
                            );
                        }
                    }
                    if !buffer.is_empty() {
                        total_scored += work.save_model_predictions(&sha256, &buffer)?;
                    }
                    Ok(json!({
                        "scanned_sentences": done_groups,
                        "total_sentences": total_groups,
                        "scored": total_scored,
                        "cancelled": work.is_batch_cancelled(),
                    }))
                }
                Action::ModelSummary {
                    sha256,
                    compare_sha256,
                    split,
                    threshold,
                } => work.model_summary(
                    &sha256,
                    compare_sha256.as_deref(),
                    &split,
                    threshold.unwrap_or(0.85),
                ),
                Action::ModelAudit {
                    sha256,
                    sample_id,
                    verdict,
                    choice,
                    note,
                } => work.record_error_audit(&book, &sha256, sample_id, &verdict, choice, &note),
                Action::ModelPredictions {
                    sha256,
                    compare_sha256,
                    ids,
                } => work.model_predictions_for_ids(&sha256, compare_sha256.as_deref(), &ids),
                Action::SlotQuota {
                    category,
                    sense,
                    target,
                    min_floor,
                    synthetic_cap,
                } => work.set_slot_quota(&category, &sense, target, min_floor, synthetic_cap),
                Action::ModelRuntimeGet => Ok(ort_runtime_status_json(&app)),
                Action::ModelRuntimeSet { path, clear } => {
                    if clear {
                        save_ort_dylib(&app, None)?;
                    } else {
                        let chosen = match path.filter(|s| !s.trim().is_empty()) {
                            Some(p) => std::path::PathBuf::from(p),
                            None => {
                                let Some(picked) = app
                                    .dialog()
                                    .file()
                                    .add_filter("ONNX Runtime 动态库", &["dll", "so", "dylib"])
                                    .blocking_pick_file()
                                else {
                                    return Ok(ort_runtime_status_json(&app));
                                };
                                picked.into_path()?
                            }
                        };
                        if !chosen.is_file() {
                            return Err(format!("所选动态库文件不存在：{}", chosen.display()).into());
                        }
                        save_ort_dylib(&app, Some(&chosen))?;
                    }
                    Ok(ort_runtime_status_json(&app))
                }
                Action::ExportText {
                    content,
                    default_name,
                    ext,
                } => {
                    let label = if ext == "jsonl" { "JSON Lines" } else { "Text" };
                    let Some(file) = app
                        .dialog()
                        .file()
                        .add_filter(label, &[ext.as_str()])
                        .set_file_name(&default_name)
                        .blocking_save_file()
                    else {
                        return Ok(json!(false));
                    };
                    let path = file.into_path()?;
                    std::fs::write(path, content.as_bytes())?;
                    Ok(json!(true))
                }
            }
        };
        run().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn root() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("READUX_REPO_ROOT") {
        if !dir.is_empty() {
            return std::path::PathBuf::from(dir);
        }
    }
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}

fn env_info(work: &readux_annotation::Workspace) -> Value {
    let repo = root();
    let live_catalog = repo
        .join("configs/unidic-nlp/constructions/compiled/construction_matcher.json")
        .is_file();
    let in_worktree = repo.join(".git").is_file();
    let db_path = work.db_path();
    let worktree_global_db = in_worktree && !db_path.starts_with(&repo);
    let write_protection = work
        .write_protection_status()
        .unwrap_or(readux_annotation::WriteProtectionStatus::Writable);
    json!({
        "db_path": db_path.to_string_lossy(),
        "catalog_source": if live_catalog { "live_file" } else { "bundled" },
        "catalog_revision": readux_annotation::catalog_revision(),
        "in_worktree": in_worktree,
        "worktree_global_db": worktree_global_db,
        "write_protection": write_protection,
    })
}

fn python_candidates() -> Vec<std::ffi::OsString> {
    if let Some(py) = std::env::var_os("READUX_PYTHON") {
        if !py.is_empty() {
            return vec![py];
        }
    }
    vec!["python".into(), "python3".into()]
}

fn run_policy_sync(
    repo: &std::path::Path,
    category: Option<String>,
    tier: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let script = repo.join("scripts/annotation_policy.py");
    if !script.is_file() {
        return Err(
            "仅源码工作区支持同步规则（未找到 scripts/annotation_policy.py，可设置 READUX_REPO_ROOT）"
                .into(),
        );
    }
    for python in python_candidates() {
        let mut command = std::process::Command::new(&python);
        command
            .current_dir(repo)
            .args(["-X", "utf8", "scripts/annotation_policy.py"]);
        if let (Some(category), Some(tier)) = (&category, &tier) {
            command.args([category, tier]);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.output() {
            Ok(result) if result.status.success() => return Ok(()),
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr).trim().to_owned();
                let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
                let detail = if !stderr.is_empty() { stderr } else { stdout };
                return Err(if detail.is_empty() {
                    format!("同步规则脚本执行失败（退出码 {:?}）", result.status.code()).into()
                } else {
                    detail.into()
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(format!(
                    "无法启动 Python 解释器 {}：{err}",
                    python.to_string_lossy()
                )
                .into());
            }
        }
    }
    Err("未找到可用的 Python 解释器（已尝试 python / python3，可设置 READUX_PYTHON）".into())
}

fn run_catalog_build_if_source(repo: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let script = repo.join("scripts/build_construction_catalog.py");
    if !script.is_file() {
        return Ok(());
    }
    for python in python_candidates() {
        let mut command = std::process::Command::new(&python);
        command
            .current_dir(repo)
            .args(["-X", "utf8", "scripts/build_construction_catalog.py"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.output() {
            Ok(result) if result.status.success() => return Ok(()),
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr).trim().to_owned();
                let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
                let detail = if !stderr.is_empty() { stderr } else { stdout };
                return Err(if detail.is_empty() {
                    format!("构式目录编译失败（退出码 {:?}）", result.status.code()).into()
                } else {
                    detail.into()
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(format!(
                    "无法启动 Python 解释器 {}：{err}",
                    python.to_string_lossy()
                )
                .into());
            }
        }
    }
    Ok(())
}

fn ensure_live_lexicon_loaded(force: bool) -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Mutex;
    use std::time::SystemTime;

    struct LoadedLexiconStamp {
        path: std::path::PathBuf,
        modified: Option<SystemTime>,
        len: u64,
    }

    static LOADED_LEXICON_STAMP: Mutex<Option<LoadedLexiconStamp>> = Mutex::new(None);

    let path = root().join("configs/unidic-nlp/lexicons/compiled/shared_lexicon.json");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.is_file() {
            let modified = meta.modified().ok();
            let len = meta.len();
            let unchanged = !force && {
                let guard = LOADED_LEXICON_STAMP.lock().unwrap();
                guard
                    .as_ref()
                    .is_some_and(|s| s.path == path && s.modified == modified && s.len == len)
            };
            if unchanged {
                return Ok(());
            }
            let raw = std::fs::read_to_string(&path)?;
            let _ = readux_annotation::reload_lexicon_from_str(&raw)?;
            *LOADED_LEXICON_STAMP.lock().unwrap() = Some(LoadedLexiconStamp {
                path,
                modified,
                len,
            });
        }
    }
    Ok(())
}

/// 若工作区存在编译后的 `shared_lexicon.json` 与 `construction_matcher.json` 且发生变更（或强制重载），热更新内存词表与目录。
fn ensure_live_catalog_loaded(force: bool) -> Result<String, Box<dyn std::error::Error>> {
    use std::sync::Mutex;
    use std::time::SystemTime;

    ensure_live_lexicon_loaded(force)?;

    struct LoadedCatalogStamp {
        path: std::path::PathBuf,
        modified: Option<SystemTime>,
        len: u64,
    }

    static LOADED_STAMP: Mutex<Option<LoadedCatalogStamp>> = Mutex::new(None);

    let path = root().join("configs/unidic-nlp/constructions/compiled/construction_matcher.json");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.is_file() {
            let modified = meta.modified().ok();
            let len = meta.len();
            let unchanged = !force && {
                let guard = LOADED_STAMP.lock().unwrap();
                guard
                    .as_ref()
                    .is_some_and(|s| s.path == path && s.modified == modified && s.len == len)
            };
            if unchanged {
                return Ok(readux_annotation::catalog_revision());
            }
            let is_initial = LOADED_STAMP.lock().unwrap().is_none();
            let raw = std::fs::read_to_string(&path)?;
            let rev = if is_initial && readux_annotation::is_bundled_catalog_source(&raw) {
                readux_annotation::catalog_revision()
            } else {
                readux_annotation::reload_catalog_from_str(&raw)?
            };
            *LOADED_STAMP.lock().unwrap() = Some(LoadedCatalogStamp {
                path,
                modified,
                len,
            });
            return Ok(rev);
        }
    }
    Ok(readux_annotation::catalog_revision())
}

struct CoreAnalyzer<'a>(&'a readux_core::analysis::AnalysisService);

impl readux_annotation::AnnotationAnalyzer for CoreAnalyzer<'_> {
    fn cancellation_generation(&self) -> u64 {
        self.0
            .cancellation()
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    fn analyze_l9_for_annotation(
        &self,
        prepared: &readux_annotation::PreparedText,
        routing: &readux_annotation::RegisterRouting,
        generation: u64,
        bypass_layer_b1: bool,
    ) -> Result<readux_annotation::AnnotationL9Output, String> {
        let out = self.0.engine().analyze_l9_for_annotation(
            prepared,
            routing,
            generation,
            bypass_layer_b1,
        )?;
        Ok(readux_annotation::AnnotationL9Output {
            text: out.text,
            sentence_starts: out.sentence_starts,
            construction: out.construction,
            disambiguation: out.disambiguation,
            has_external_sources: out.has_external_sources,
            hit_layer_b1: out.hit_layer_b1,
        })
    }
}

fn embedded_bundle(category: &str) -> Option<&'static str> {
    #[cfg(not(debug_assertions))]
    {
        match category {
            "relation.case.ha" => Some(include_str!(
                "../../configs/unidic-nlp/constructions/source/bundles/relation.case.ha.json"
            )),
            "relation.case.to" => Some(include_str!(
                "../../configs/unidic-nlp/constructions/source/bundles/relation.case.to.json"
            )),
            _ => None,
        }
    }
    #[cfg(debug_assertions)]
    {
        let _ = category;
        None
    }
}

fn rubric(category: &str, prompt: Option<String>) -> Result<Value, Box<dyn std::error::Error>> {
    let source = root().join("configs/unidic-nlp/constructions/source");
    let path = source.join("rubrics.json");
    let mut config: Value = if path.is_file() {
        serde_json::from_slice(&std::fs::read(&path)?)?
    } else {
        #[cfg(not(debug_assertions))]
        {
            serde_json::from_str(include_str!(
                "../../configs/unidic-nlp/constructions/source/rubrics.json"
            ))?
        }
        #[cfg(debug_assertions)]
        {
            return Err(format!("开发态未找到准则文件 {}（可设置 READUX_REPO_ROOT）", path.display()).into());
        }
    };
    let bundle_path = source.join("bundles").join(format!("{category}.json"));
    let mut bundle_val: Option<Value> = if bundle_path.is_file() {
        Some(serde_json::from_slice(&std::fs::read(&bundle_path)?)?)
    } else {
        embedded_bundle(category)
            .map(serde_json::from_str)
            .transpose()?
    };

    if let Some(prompt) = prompt {
        if bundle_path.is_file() {
            let mut bd = bundle_val.unwrap_or_else(|| json!({}));
            let version = bd["rubric"]["version"].as_i64().unwrap_or(0) + 1;
            bd["rubric"] = json!({"version": version, "prompt": prompt.trim()});
            std::fs::write(&bundle_path, serde_json::to_string_pretty(&bd)? + "\n")?;
            bundle_val = Some(bd);
        } else if path.is_file() {
            let entry = &mut config["entries"][category];
            let version = entry["version"].as_i64().unwrap_or(0) + 1;
            *entry = json!({"version": version, "prompt": prompt.trim()});
            std::fs::write(&path, serde_json::to_string_pretty(&config)? + "\n")?;
        } else {
            return Err("仅源码工作区支持写回准则（未找到 configs/unidic-nlp/constructions/source/rubrics.json，可设置 READUX_REPO_ROOT）".into());
        }
    }

    let policy_path = source.join("disambiguation.json");
    let policy: Value = if policy_path.is_file() {
        serde_json::from_slice(&std::fs::read(&policy_path)?)?
    } else {
        #[cfg(not(debug_assertions))]
        {
            serde_json::from_str(include_str!(
                "../../configs/unidic-nlp/constructions/source/disambiguation.json"
            ))?
        }
        #[cfg(debug_assertions)]
        {
            return Err(format!("开发态未找到消歧策略文件 {}（可设置 READUX_REPO_ROOT）", policy_path.display()).into());
        }
    };
    let bundle_tier = bundle_val
        .as_ref()
        .and_then(|bd| bd["disambiguation"]["default_tier"].as_str())
        .map(str::to_owned);
    let tier = bundle_tier.or_else(|| {
        ["fast_local", "deep_reasoning", "deterministic", "static_parallel"]
            .into_iter()
            .find(|k| {
                policy[*k]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == category))
            })
            .map(str::to_owned)
    });
    let entry = bundle_val
        .as_ref()
        .and_then(|bd| bd.get("rubric"))
        .filter(|v| v.is_object())
        .unwrap_or(&config["entries"][category]);
    Ok(json!({
        "system": config["system"],
        "tier": tier,
        "prompt": entry["prompt"].as_str().unwrap_or(""),
        "version": entry["version"].as_i64().unwrap_or(0)
    }))
}

fn completion(key: &str, mut body: Value) -> Result<Value, Box<dyn std::error::Error>> {
    let key = if key.trim().is_empty() {
        std::env::var("DEEPSEEK_API_KEY").unwrap_or_default()
    } else {
        key.trim().to_owned()
    };
    if key.is_empty() {
        return Err("请填写 DeepSeek API Key，或设置 DEEPSEEK_API_KEY".into());
    }
    body["model"] = json!("deepseek-flash");
    body["thinking"] = json!({"type":"disabled"});
    let response = reqwest::blocking::Client::builder().timeout(Duration::from_secs(90)).build()?
        .post("https://api.deepseek.com/chat/completions").bearer_auth(key)
        .json(&body).send()?;
    if !response.status().is_success() {
        return Err(format!("DeepSeek 请求失败，HTTP {}", response.status().as_u16()).into());
    }
    Ok(response.json()?)
}

fn suggest(
    sample: &Value,
    key: &str,
    guide: &Value,
) -> Result<(String, String, f64, String), Box<dyn std::error::Error>> {
    let point = &sample["point"];
    let sentence = &sample["sentence"];
    let start = sample["sentence_start"].as_u64().unwrap();
    let local = |range: &Value| {
        range.as_array().map(|r| {
            r.iter()
                .map(|n| n.as_i64().unwrap() - start as i64)
                .collect::<Vec<_>>()
        })
    };
    let candidates=point["options"].as_array().unwrap().iter().map(|o|{
        let head=point["candidate_heads"].as_array().unwrap().iter().find(|v|v["option_id"]==o["option_id"]);
        json!({"id":o["option_id"],"label":o["label"],"gloss":o["gloss"],"head":head.and_then(|h|local(&h["head_char_range"]))})
    }).collect::<Vec<_>>();
    let input = json!({"previous":sentence["prev_sentence"],"sentence":sentence["sentence_text"],"next":sentence["next_sentence"],
        "task":point["kind"],"entry":point["target"]["entry_id"],"target":local(&point["target_char_range"]),
        "head":local(&point["head_char_range"]),"options":candidates});
    let response = completion(key, json!({"response_format":{"type":"json_object"},
            "messages":[{"role":"system","content":format!("{}\n{}",
                guide["system"].as_str().unwrap(),guide["prompt"].as_str().unwrap())},
            {"role":"user","content":input.to_string()}]}))?;
    let answer: Value = serde_json::from_str(
        response
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .ok_or("DeepSeek 未返回标注")?,
    )?;
    Ok((
        answer["option_id"]
            .as_str()
            .ok_or("模型缺少选项")?
            .to_owned(),
        answer["reason"].as_str().ok_or("模型缺少理由")?.to_owned(),
        answer["confidence"]
            .as_f64()
            .filter(|v| (0.0..=1.0).contains(v))
            .ok_or("模型缺少有效置信度")?,
        response["model"]
            .as_str()
            .unwrap_or("deepseek-flash")
            .to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn root_and_python_honor_env_overrides_and_fallbacks() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("READUX_REPO_ROOT");
        std::env::remove_var("READUX_PYTHON");

        assert!(root().join("Cargo.toml").is_file());
        assert_eq!(
            python_candidates(),
            vec![std::ffi::OsString::from("python"), "python3".into()]
        );

        let custom = std::env::temp_dir().join("readux_custom_root_probe");
        std::env::set_var("READUX_REPO_ROOT", &custom);
        std::env::set_var("READUX_PYTHON", "/opt/bin/python3.11");
        assert_eq!(root(), custom);
        assert_eq!(
            python_candidates(),
            vec![std::ffi::OsString::from("/opt/bin/python3.11")]
        );

        std::env::remove_var("READUX_REPO_ROOT");
        std::env::remove_var("READUX_PYTHON");
    }

    #[test]
    fn sync_and_rubric_write_require_source_workspace() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("readux_tauri_ann_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("READUX_REPO_ROOT", &dir);

        let sync_err = run_policy_sync(&root(), None, None).unwrap_err().to_string();
        assert!(sync_err.contains("仅源码工作区支持同步规则"));

        // 只读读取仍可通过内嵌 rubrics/disambiguation 回退工作，写回则明确拒绝
        let read_only = rubric("で", None).unwrap();
        assert!(read_only["system"].is_string());
        let write_err = rubric("で", Some("新准则".into())).unwrap_err().to_string();
        assert!(write_err.contains("仅源码工作区支持写回准则"));

        std::env::remove_var("READUX_REPO_ROOT");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn ort_dylib_config_file(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("ort_dylib_path.txt"))
}

fn load_saved_ort_dylib(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    let cfg = ort_dylib_config_file(app)?;
    let raw = std::fs::read_to_string(cfg).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(trimmed))
    }
}

fn save_ort_dylib(
    app: &tauri::AppHandle,
    path: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = ort_dylib_config_file(app).ok_or("无法获取应用配置目录")?;
    match path {
        Some(p) => {
            if let Some(parent) = cfg.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&cfg, p.to_string_lossy().as_bytes())?;
        }
        None => {
            if cfg.exists() {
                let _ = std::fs::remove_file(&cfg);
            }
        }
    }
    Ok(())
}

fn ort_extra_dirs(app: &tauri::AppHandle) -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        dirs.push(res);
    }
    dirs
}

fn ort_runtime_status_json(app: &tauri::AppHandle) -> Value {
    let saved = load_saved_ort_dylib(app);
    let env_path = std::env::var_os("ORT_DYLIB_PATH").map(std::path::PathBuf::from);
    let extra = ort_extra_dirs(app);
    let resolved = readux_core::disambiguation::resolve_onnxruntime_dylib(
        None,
        saved.as_deref(),
        &extra,
    );
    json!({
        "lib_name": readux_core::disambiguation::onnxruntime_lib_filename(),
        "saved_path": saved.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "env_path": env_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "resolved_path": resolved.as_ref().map(|p| p.to_string_lossy().into_owned()),
    })
}
