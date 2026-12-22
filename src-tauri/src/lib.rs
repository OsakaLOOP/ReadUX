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
    data_dir: PathBuf,
    resource_dirs: Vec<PathBuf>,
}

fn persist_file_atomically(dest: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("写入临时文件失败：{e}"))?;
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("原子替换文件失败：{e}")
    })
}

fn build_runtime_packs_status(state: &AppState) -> serde_json::Value {
    let active = readux_core::knowledge_pack::active_pack();
    let (default_origin, default_path) = readux_core::readux_pack::default_knowledge_pack_origin()
        .unwrap_or(("embedded_baseline", None));
    let default_summary = readux_core::readux_pack::default_knowledge_pack()
        .ok()
        .map(|p| p.summary());
    let knowledge_summary = active
        .as_ref()
        .map(|a| a.summary.clone())
        .or(default_summary);
    let knowledge_origin = active
        .as_ref()
        .map(|a| a.origin.clone())
        .unwrap_or_else(|| default_origin.to_owned());
    let knowledge_source = active
        .as_ref()
        .and_then(|a| a.source_path.clone())
        .or(default_path);
    serde_json::json!({
        "knowledge": {
            "active_pack": knowledge_summary,
            "section_digests": readux_core::knowledge_pack::active_section_digests(),
            "origin": knowledge_origin,
            "source_path": knowledge_source,
        },
        "system1": state.reader.analysis.engine().system1_status(),
    })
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
async fn get_knowledge_pack_status(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let status = build_runtime_packs_status(&state);
    Ok(status["knowledge"].clone())
}

fn install_knowledge_pack_bytes_to_active(
    reader: &ReaderEngine,
    data_dir: &std::path::Path,
    bytes: Vec<u8>,
    origin: &str,
) -> Result<serde_json::Value, String> {
    let dest = data_dir.join("packs/active.rkpack");
    let summary = readux_core::knowledge_pack::install_knowledge_pack_bytes(
        bytes.clone(),
        readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
        origin,
        Some(dest.to_string_lossy().into_owned()),
    )?;
    persist_file_atomically(&dest, &bytes)?;
    reader.analysis.invalidate_sessions();
    let frontend_bundle_json =
        readux_core::knowledge_pack::export_frontend_knowledge_bundle_json()?;
    Ok(serde_json::json!({
        "kind": "knowledge",
        "active_pack": summary,
        "section_digests": readux_core::knowledge_pack::active_section_digests(),
        "origin": origin,
        "source_path": dest.to_string_lossy(),
        "frontend_bundle_json": frontend_bundle_json,
    }))
}

fn install_model_pack_bytes_to_active(
    reader: &ReaderEngine,
    data_dir: &std::path::Path,
    bytes: Vec<u8>,
) -> Result<serde_json::Value, String> {
    let archive = readux_core::readux_pack::PackArchive::from_bytes(
        bytes.clone(),
        readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
    )
    .map_err(|e| e.to_string())?;
    let _ = archive.into_model().map_err(|e| e.to_string())?;
    let dest = data_dir.join("models/system1/active.rmpack");
    let active_dir = data_dir.join("models/system1/active");
    persist_file_atomically(&dest, &bytes)?;
    if active_dir.is_dir() {
        let _ = std::fs::remove_dir_all(&active_dir);
    }
    let status = match reader.analysis.engine().reload_system1_from_path(&dest) {
        Ok(s) => s,
        Err(err) => {
            let _ = std::fs::remove_file(&dest);
            return Err(err);
        }
    };
    reader.analysis.invalidate_sessions();
    Ok(serde_json::json!({
        "kind": "model",
        "system1": status,
    }))
}

fn install_model_pack_from_path_to_active(
    reader: &ReaderEngine,
    data_dir: &std::path::Path,
    src: &std::path::Path,
) -> Result<serde_json::Value, String> {
    if src.is_file() {
        let bytes = std::fs::read(src).map_err(|e| format!("读取模型包失败：{e}"))?;
        let res = install_model_pack_bytes_to_active(reader, data_dir, bytes)?;
        return Ok(res["system1"].clone());
    }
    if !src.is_dir() {
        return Err(format!("模型路径不存在：{}", src.display()));
    }
    const REQUIRED_FILES: [&str; 5] = [
        "manifest.json",
        "tokenizer.json",
        "encoder.onnx",
        "sense.onnx",
        "attachment.onnx",
    ];
    for file in REQUIRED_FILES {
        if !src.join(file).is_file() {
            return Err(format!("模型目录缺少必需文件：{file}"));
        }
    }
    let status = reader.analysis.engine().reload_system1_from_path(src)?;
    let active_pack = data_dir.join("models/system1/active.rmpack");
    let active_dir = data_dir.join("models/system1/active");
    let same_dir = match (src.canonicalize(), active_dir.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => src == active_dir,
    };
    if !same_dir {
        std::fs::create_dir_all(&active_dir).map_err(|e| format!("创建模型目录失败：{e}"))?;
        for file in REQUIRED_FILES {
            let bytes =
                std::fs::read(src.join(file)).map_err(|e| format!("读取 {file} 失败：{e}"))?;
            persist_file_atomically(&active_dir.join(file), &bytes)?;
        }
    }
    if active_pack.is_file() {
        let _ = std::fs::remove_file(&active_pack);
    }
    let final_status = if !same_dir {
        reader.analysis.engine().reload_system1_from_path(&active_dir)?
    } else {
        status
    };
    reader.analysis.invalidate_sessions();
    Ok(final_status)
}

fn reset_runtime_pack_impl(
    reader: &ReaderEngine,
    data_dir: &std::path::Path,
    resource_dirs: &[PathBuf],
    kind: &str,
) -> Result<serde_json::Value, String> {
    let reset_knowledge = matches!(kind, "knowledge" | "all");
    let reset_model = matches!(kind, "model" | "all");
    if !reset_knowledge && !reset_model {
        return Err(format!("不支持的重置包类型：{kind}"));
    }

    let mut knowledge_summary = None;
    let mut frontend_bundle_json = None;
    if reset_knowledge {
        let active_dest = data_dir.join("packs/active.rkpack");
        if active_dest.is_file() {
            std::fs::remove_file(&active_dest)
                .map_err(|e| format!("移除已激活知识包失败：{e}"))?;
        }
        let discovered = readux_core::knowledge_pack::discover_and_install_knowledge_pack(
            Some(data_dir),
            resource_dirs,
            readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
        )?;
        let summary = match discovered {
            Some(s) => s,
            None => readux_core::knowledge_pack::reset_to_default_knowledge_pack()?,
        };
        knowledge_summary = Some(summary);
        frontend_bundle_json =
            Some(readux_core::knowledge_pack::export_frontend_knowledge_bundle_json()?);
    }

    let mut system1_status = None;
    if reset_model {
        let active_pack = data_dir.join("models/system1/active.rmpack");
        if active_pack.is_file() {
            std::fs::remove_file(&active_pack)
                .map_err(|e| format!("移除已激活模型包失败：{e}"))?;
        }
        let active_dir = data_dir.join("models/system1/active");
        if active_dir.is_dir() {
            std::fs::remove_dir_all(&active_dir)
                .map_err(|e| format!("移除已激活模型目录失败：{e}"))?;
        }
        system1_status = Some(
            reader
                .analysis
                .engine()
                .reset_system1(Some(data_dir), resource_dirs),
        );
    }

    reader.analysis.invalidate_sessions();
    Ok(serde_json::json!({
        "kind": kind,
        "active_pack": knowledge_summary,
        "section_digests": readux_core::knowledge_pack::active_section_digests(),
        "frontend_bundle_json": frontend_bundle_json,
        "system1": system1_status.unwrap_or_else(|| reader.analysis.engine().system1_status()),
    }))
}

#[tauri::command]
async fn get_runtime_packs_status(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    Ok(build_runtime_packs_status(&state))
}

#[tauri::command]
async fn import_knowledge_pack_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    let data_dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| format!("读取知识包失败：{e}"))?;
        install_knowledge_pack_bytes_to_active(&reader, &data_dir, bytes, "user_selected")
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn load_knowledge_pack_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<serde_json::Value, String> {
    import_knowledge_pack_file(state, path).await
}

#[tauri::command]
async fn reset_runtime_pack(
    state: State<'_, AppState>,
    kind: Option<String>,
) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    let data_dir = state.data_dir.clone();
    let resource_dirs = state.resource_dirs.clone();
    let kind_str = kind.unwrap_or_else(|| "all".to_owned());
    tauri::async_runtime::spawn_blocking(move || {
        reset_runtime_pack_impl(&reader, &data_dir, &resource_dirs, &kind_str)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn reset_knowledge_pack(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    reset_runtime_pack(state, Some("knowledge".to_owned())).await
}

#[tauri::command]
async fn import_model_pack_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    let data_dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_model_pack_from_path_to_active(&reader, &data_dir, &PathBuf::from(&path))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn load_model_pack_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<serde_json::Value, String> {
    import_model_pack_file(state, path).await
}

#[tauri::command]
async fn reset_model_pack(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let res = reset_runtime_pack(state, Some("model".to_owned())).await?;
    Ok(res["system1"].clone())
}

#[tauri::command]
async fn desktop_backend_oauth_exchange(
    api_base: String,
    gateway_token: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let base = api_base.trim_end_matches('/');
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .map_err(|e| format!("初始化 HTTP 客户端失败：{e}"))?;
        let resp = client
            .post(format!("{base}/v1/auth/oauth/exchange"))
            .json(&serde_json::json!({ "gatewayToken": gateway_token }))
            .send()
            .map_err(|e| format!("连接后端失败：{e}"))?;
        let status = resp.status();
        let val: serde_json::Value = resp
            .json()
            .map_err(|e| format!("解析登录响应失败：{e}"))?;
        if !status.is_success() {
            let msg = val["error"].as_str().unwrap_or("登录失败");
            return Err(format!("{msg} ({status})"));
        }
        Ok(val)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn desktop_backend_pack_catalog(
    api_base: String,
    auth_token: Option<String>,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let base = api_base.trim_end_matches('/');
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .map_err(|e| format!("初始化 HTTP 客户端失败：{e}"))?;
        let mut req = client.get(format!("{base}/v1/packs/catalog"));
        if let Some(tok) = auth_token.filter(|s| !s.trim().is_empty()) {
            req = req.bearer_auth(tok.trim());
        }
        let resp = req.send().map_err(|e| format!("请求资产包目录失败：{e}"))?;
        let status = resp.status();
        let val: serde_json::Value = resp
            .json()
            .map_err(|e| format!("解析目录响应失败：{e}"))?;
        if !status.is_success() {
            let msg = val["error"].as_str().unwrap_or("获取目录失败");
            return Err(format!("{msg} ({status})"));
        }
        Ok(val)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn download_and_install_pack(
    state: State<'_, AppState>,
    api_base: String,
    auth_token: String,
    pack_id: String,
    kind: String,
    version: Option<String>,
    snapshot_version: Option<String>,
) -> Result<serde_json::Value, String> {
    let reader = state.reader.clone();
    let data_dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let base = api_base.trim_end_matches('/');
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .map_err(|e| format!("初始化下载客户端失败：{e}"))?;
        let mut body = serde_json::json!({
            "packId": pack_id,
            "kind": kind,
        });
        if let Some(v) = version {
            body["version"] = serde_json::Value::String(v);
        }
        if let Some(sv) = snapshot_version {
            body["snapshotVersion"] = serde_json::Value::String(sv);
        }
        let mut req = client
            .post(format!("{base}/v1/packs/download-url"))
            .json(&body);
        if !auth_token.trim().is_empty() {
            req = req.bearer_auth(auth_token.trim());
        }
        let issued_resp = req.send().map_err(|e| format!("申请预签名下载链接失败：{e}"))?;
        let issued_status = issued_resp.status();
        let issued_val: serde_json::Value = issued_resp
            .json()
            .map_err(|e| format!("解析下载链接响应失败：{e}"))?;
        if !issued_status.is_success() {
            let msg = issued_val["error"].as_str().unwrap_or("无权下载该资产包");
            return Err(format!("{msg} ({issued_status})"));
        }
        let download_url = issued_val["downloadUrl"]
            .as_str()
            .ok_or("服务端未返回 downloadUrl")?;
        let dl_resp = client
            .get(download_url)
            .send()
            .map_err(|e| format!("下载资产包失败：{e}"))?;
        if !dl_resp.status().is_success() {
            return Err(format!("下载资产包返回错误状态 {}", dl_resp.status()));
        }
        let bytes = dl_resp
            .bytes()
            .map_err(|e| format!("读取下载字节流失败：{e}"))?
            .to_vec();

        if kind == "model" {
            install_model_pack_bytes_to_active(&reader, &data_dir, bytes)
        } else {
            install_knowledge_pack_bytes_to_active(&reader, &data_dir, bytes, "online_update")
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn desktop_install_remote_pack(
    state: State<'_, AppState>,
    api_base: String,
    auth_token: String,
    pack_id: String,
    kind: String,
    version: Option<String>,
    snapshot_version: Option<String>,
) -> Result<serde_json::Value, String> {
    download_and_install_pack(
        state,
        api_base,
        auth_token,
        pack_id,
        kind,
        version,
        snapshot_version,
    )
    .await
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
    readux_pack_embedded::ensure_registered();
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
            let reader = Arc::new(
                ReaderEngine::new(paths, library, data.clone()).map_err(std::io::Error::other)?,
            );
            if !reader.analysis.engine().system1_status()["active"]
                .as_bool()
                .unwrap_or(false)
            {
                let _ = reader
                    .analysis
                    .engine()
                    .reset_system1(Some(&data), &pack_resource_dirs);
            }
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
                data_dir: data,
                resource_dirs: pack_resource_dirs,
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
            get_runtime_packs_status,
            import_knowledge_pack_file,
            import_model_pack_file,
            reset_runtime_pack,
            download_and_install_pack,
            load_knowledge_pack_file,
            reset_knowledge_pack,
            load_model_pack_path,
            reset_model_pack,
            desktop_backend_oauth_exchange,
            desktop_backend_pack_catalog,
            desktop_install_remote_pack,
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
