mod reader_engine;
#[cfg(windows)]
mod windows_icons;

use reader_engine::ReaderEngine;
use readux_core::analysis::{Request, ResourcePaths, Response};
use readux_core::reader_state::{
    ReaderBookmark, ReadingStatsRecord, ReadingStatsSummary, SavedSelection, WordState,
};
use std::{path::PathBuf, sync::Arc};
use tauri::{Manager, State};

struct AppState {
    reader: Arc<ReaderEngine>,
    cancellation: Arc<std::sync::atomic::AtomicU64>,
}

fn dictionary_source_dir(
    data: &std::path::Path,
    portable: &std::path::Path,
    resources: &std::path::Path,
) -> PathBuf {
    [
        data.join("dict-sources"),
        portable.join("dict-sources"),
        resources.join("dict-sources"),
        resources.join("_up_/data/dict-sources"),
    ]
    .into_iter()
    .find(|path| {
        std::fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                let path = entry.path();
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|extension| extension == "kdict")
            })
        })
    })
    .unwrap_or_else(|| portable.join("dict-sources"))
}

#[tauri::command]
fn cancel_external(state: State<'_, AppState>) {
    state
        .cancellation
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

#[tauri::command]
async fn search_grammar_catalog(
    query: Option<String>,
    family: Option<String>,
    jlpt_level: Option<u8>,
    audit_status: Option<String>,
    source_ref: Option<String>,
) -> Result<Vec<readux_core::grammar_catalog::GrammarConcept>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        readux_core::grammar_catalog::search(
            query.as_deref(),
            family.as_deref(),
            jlpt_level,
            audit_status.as_deref(),
            source_ref.as_deref(),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn get_grammar_concept(
    concept_id: String,
) -> Result<readux_core::grammar_catalog::GrammarConceptBundle, String> {
    tauri::async_runtime::spawn_blocking(move || readux_core::grammar_catalog::get(&concept_id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn get_frontend_knowledge_pack() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(
        readux_core::knowledge_pack::export_frontend_knowledge_bundle_json,
    )
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn get_knowledge_pack_status() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        Ok(serde_json::json!({
            "active_pack": readux_core::knowledge_pack::active_pack_summary(),
            "section_digests": readux_core::knowledge_pack::active_section_digests(),
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn load_knowledge_pack_file(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let summary = readux_core::knowledge_pack::install_knowledge_pack_file(
            &p,
            readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
            "user_selected",
        )?;
        Ok(serde_json::json!({
            "active_pack": summary,
            "section_digests": readux_core::knowledge_pack::active_section_digests(),
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn subscribe_document_session(
    state: State<'_, AppState>,
    session_id: String,
    after_revision: Option<u64>,
    on_event: tauri::ipc::Channel<serde_json::Value>,
) -> Result<u64, String> {
    let analysis = state.reader.analysis.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cb: readux_core::analysis::SessionPushCallback =
            Arc::new(move |payload| on_event.send(payload).is_ok());
        analysis.subscribe_session(&session_id, after_revision, cb)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn unsubscribe_document_session(
    state: State<'_, AppState>,
    session_id: String,
    token: u64,
) -> Result<(), String> {
    let analysis = state.reader.analysis.clone();
    tauri::async_runtime::spawn_blocking(move || {
        analysis.unsubscribe_session(&session_id, token);
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn nlp_request(state: State<'_, AppState>, request: Request) -> Result<Response, String> {
    if matches!(request, Request::CancelExternal) {
        cancel_external(state);
        return Ok(Response {
            result: Some(serde_json::json!({"cancelled": true})),
            error: None,
        });
    }
    let reader = state.reader.clone();
    let is_open = matches!(request, Request::OpenDocument { .. });
    let closed_session_id = match &request {
        Request::CloseDocument { session_id } => Some(session_id.clone()),
        _ => None,
    };
    let generation = state
        .cancellation
        .load(std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let response = reader.analysis.dispatch_at(request, generation);
        if is_open {
            if let Some(sid) = response
                .result
                .as_ref()
                .and_then(|v| v["update"]["session_id"].as_str())
            {
                reader.track_session(sid.to_string());
            }
        } else if let Some(sid) = closed_session_id {
            reader.untrack_session(&sid);
        }
        Ok(response)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reader_library(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || {
        Ok(serde_json::json!({"books": reader.books()?, "path": reader.library_path()}))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_book_summary(
    state: State<'_, AppState>,
    id: String,
) -> Result<readux_core::library::LibraryBookSummary, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.book_summary(&id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_import(
    state: State<'_, AppState>,
    path: String,
) -> Result<readux_core::library::LibraryBook, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.import(&path))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_open_book(
    state: State<'_, AppState>,
    id: String,
) -> Result<readux_core::library::LibraryBook, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.open_book(&id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_open_text(
    state: State<'_, AppState>,
    text: String,
) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.open_text(text))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_close(state: State<'_, AppState>) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.close())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_reading_taskbar_icon(
    window: tauri::WebviewWindow,
    rgba: Option<Vec<u8>>,
    size: u32,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let state = window.state::<windows_icons::TaskbarIconState>();
        windows_icons::update(&window, &state, rgba, size)
    }
    #[cfg(not(windows))]
    {
        let icon = rgba
            .map(|rgba| tauri::image::Image::new_owned(rgba, size, size))
            .or_else(|| window.app_handle().default_window_icon().cloned());
        if let Some(icon) = icon {
            window.set_icon(icon).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

#[tauri::command]
async fn reader_progress(
    state: State<'_, AppState>,
    id: String,
    offset: usize,
    total: usize,
    chapter: Option<String>,
    seconds: u64,
) -> Result<readux_core::library::LibraryBookSummary, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reader.progress(&id, offset, total, chapter.as_deref(), seconds)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_organize(
    state: State<'_, AppState>,
    id: String,
    color: Option<String>,
    tags: Vec<String>,
) -> Result<readux_core::library::LibraryBookSummary, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.organize(&id, color.as_deref(), &tags))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_reset(
    state: State<'_, AppState>,
    id: String,
) -> Result<readux_core::library::LibraryBookSummary, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.reset(&id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_remove(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.remove(&id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_word(
    state: State<'_, AppState>,
    base: String,
    reading: String,
) -> Result<WordState, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.word(&base, &reading))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_mark(
    state: State<'_, AppState>,
    base: String,
    reading: String,
    known: bool,
) -> Result<WordState, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.mark(&base, &reading, known))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_expose(
    state: State<'_, AppState>,
    base: String,
    reading: String,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.expose(&base, &reading))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_selections(
    state: State<'_, AppState>,
    book: String,
    version: String,
) -> Result<Vec<SavedSelection>, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.selections(&book, &version))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_save_selection(
    state: State<'_, AppState>,
    selection: SavedSelection,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.save_selection(&selection))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_delete_selection(
    state: State<'_, AppState>,
    book: String,
    version: String,
    start: usize,
    end: usize,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reader.delete_selection(&book, &version, start, end)
    })
    .await
    .map_err(|error| error.to_string())?
}


#[tauri::command]
async fn reader_bookmarks_list(
    state: State<'_, AppState>,
    book: String,
    version: String,
) -> Result<Vec<ReaderBookmark>, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.bookmarks(&book, &version))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_bookmark_add(
    state: State<'_, AppState>,
    bookmark: ReaderBookmark,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.add_bookmark(&bookmark))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_bookmark_remove(
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.remove_bookmark(&id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_clear_selections(
    state: State<'_, AppState>,
    book: String,
    version: String,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.clear_selections(&book, &version))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_stats_record(
    state: State<'_, AppState>,
    record: ReadingStatsRecord,
) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.record_reading_stats(&record))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_stats_summary(
    state: State<'_, AppState>,
    book_id: String,
    today_date: String,
    since_date: String,
) -> Result<ReadingStatsSummary, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reader.reading_stats_summary(&book_id, &today_date, &since_date)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reader_stats_reset_speed(state: State<'_, AppState>) -> Result<(), String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || reader.reset_reading_speed_stats())
        .await
        .map_err(|error| error.to_string())?
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(windows)]
            {
                app.manage(windows_icons::TaskbarIconState::default());
                if let Some(window) = app.get_webview_window("main") {
                    windows_icons::apply(&window)?;
                }
            }

            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
            let data = std::env::var_os("READUX_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or(app.path().app_data_dir()?);
            let paths = if cfg!(debug_assertions) {
                let mut dev = ResourcePaths::development(&root);
                dev.provider_config = data.join("providers.local.json");
                dev.dictionaries = data.join("dicts");
                if std::env::var_os("READUX_FROZEN_STORE").is_none() {
                    let store = data.join("frozen-sources.sqlite");
                    if dev.frozen_store != store && dev.frozen_store.is_file() {
                        dev.extra_frozen_stores.push(dev.frozen_store);
                    }
                    dev.frozen_store = store;
                }
                dev
            } else {
                let resources = app.path().resource_dir()?;
                let portable = std::env::current_exe()?
                    .parent()
                    .ok_or("程序目录无效")?
                    .to_path_buf();
                let bundled = |relative: &str| {
                    let local = portable.join(relative);
                    if local.exists() {
                        local
                    } else {
                        let packaged = resources.join(relative);
                        if packaged.exists() {
                            packaged
                        } else {
                            resources.join("_up_").join(relative)
                        }
                    }
                };
                let dictionary = |name: &str| {
                    let override_name = format!("READUX_UNIDIC_{}", name.to_uppercase());
                    std::env::var_os(override_name)
                        .map(PathBuf::from)
                        .unwrap_or_else(|| {
                            let local = portable.join("nlp").join(format!("{name}.dic"));
                            if local.is_file() {
                                local
                            } else if resources.join("nlp").join(format!("{name}.dic")).is_file() {
                                resources.join("nlp").join(format!("{name}.dic"))
                            } else {
                                bundled(&format!(
                                    "experiments/unidic-source/unidic-{name}-202512.vibrato.dic"
                                ))
                            }
                        })
                };
                let sources = dictionary_source_dir(&data, &portable, &resources);
                let mut extra_frozen_stores =
                    readux_core::analysis::extra_frozen_stores_from_env();
                for candidate in [
                    portable.join("frozen-sources.sqlite"),
                    resources.join("frozen-sources.sqlite"),
                    resources.join("_up_/data/frozen-sources.sqlite"),
                ] {
                    if candidate.is_file() {
                        extra_frozen_stores.push(candidate);
                    }
                }
                // 当 Release / 便携构建直接从开发工作区内目录启动时，自动挂载工作区 data/frozen-sources.sqlite 为只读叠加来源。
                for ancestor in portable.ancestors().take(4) {
                    let workspace_frozen = ancestor.join("data/frozen-sources.sqlite");
                    if ancestor.join("Cargo.toml").is_file() && workspace_frozen.is_file() {
                        extra_frozen_stores.push(workspace_frozen);
                        break;
                    }
                }
                ResourcePaths {
                    cwj: dictionary("cwj"),
                    csj: dictionary("csj"),
                    dictionary_sources: sources,
                    dictionaries: data.join("dicts"),
                    provider_config: data.join("providers.local.json"),
                    provider_script: bundled("scripts/nlp_provider.py"),
                    frozen_store: std::env::var_os("READUX_FROZEN_STORE")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| data.join("frozen-sources.sqlite")),
                    extra_frozen_stores,
                    provider_defaults:
                        readux_core::providers::ProviderSettings::portable_with_resource_dir(
                            &portable,
                            Some(&resources),
                        ),
                }
            };
            let library = app.path().document_dir()?.join("ReadUX Library");
            let mut pack_resource_dirs = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(parent) = exe.parent() {
                    pack_resource_dirs.push(parent.to_path_buf());
                }
            }
            if let Ok(res_dir) = app.path().resource_dir() {
                pack_resource_dirs.push(res_dir);
            }
            if let Err(error) = readux_core::knowledge_pack::discover_and_install_knowledge_pack(
                Some(&data),
                &pack_resource_dirs,
                readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
            ) {
                eprintln!("自动装载知识包失败（将回退默认配置）：{error}");
            }
            let reader =
                Arc::new(ReaderEngine::new(paths, library, data).map_err(std::io::Error::other)?);
            // 应用启动即在低优先级后台预热词典微索引、高频词热身快照与主 UniDic CWJ，缓解冷启动延迟。
            reader.analysis.warmup_background();
            let background_reader = Arc::clone(&reader);
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(error) = background_reader.backfill_resource_dimensions() {
                    eprintln!("资源尺寸回填失败：{error}");
                }
            });
            let cancellation = reader.analysis.cancellation();
            app.manage(AppState {
                reader,
                cancellation,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            nlp_request,
            subscribe_document_session,
            unsubscribe_document_session,
            search_grammar_catalog,
            get_grammar_concept,
            get_frontend_knowledge_pack,
            get_knowledge_pack_status,
            load_knowledge_pack_file,
            cancel_external,
            reader_library,
            reader_book_summary,
            reader_import,
            reader_open_book,
            reader_open_text,
            reader_close,
            reader_progress,
            reader_organize,
            reader_reset,
            reader_remove,
            reader_word,
            reader_mark,
            reader_expose,
            reader_selections,
            reader_save_selection,
            reader_delete_selection,
            reader_clear_selections,
            reader_bookmarks_list,
            reader_bookmark_add,
            reader_bookmark_remove,
            reader_stats_record,
            reader_stats_summary,
            reader_stats_reset_speed,
            set_reading_taskbar_icon
        ])
        .run(tauri::generate_context!())
        .expect("桌面应用启动失败");
}
