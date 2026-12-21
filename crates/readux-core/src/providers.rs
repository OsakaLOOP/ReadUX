//! 本机模型进程管理。请求串行复用模型，取消和超时释放对应进程。
use crate::frozen_sources::SourcePolicy;
use readux_nlp::external::SourceArtifact;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const PROTOCOL: &str = "readux.provider-process.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub python: PathBuf,
    pub model: String,
    pub enabled: bool,
    pub timeout_seconds: u64,
    #[serde(default)]
    pub dictionary: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSettings {
    pub ginza: ProviderConfig,
    #[serde(default = "default_analysis_timing_enabled")]
    pub analysis_timing_enabled: bool,
    #[serde(default)]
    pub source_policy: SourcePolicy,
    #[serde(default = "default_auto_freeze_sources")]
    pub auto_freeze_sources: bool,
    #[serde(default)]
    pub preferred_models: Vec<String>,
}

fn default_analysis_timing_enabled() -> bool {
    true
}

fn default_auto_freeze_sources() -> bool {
    true
}

fn python_site_packages_dirs(python: &Path) -> Vec<PathBuf> {
    let Some(parent) = python.parent() else {
        return Vec::new();
    };
    let is_bin_dir = parent
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("Scripts") || name.eq_ignore_ascii_case("bin")
        });
    let env_root = if is_bin_dir {
        parent.parent().unwrap_or(parent)
    } else {
        parent
    };
    let mut dirs = Vec::new();
    let win_site = env_root.join("Lib/site-packages");
    if win_site.is_dir() {
        dirs.push(win_site);
    }
    let unix_lib = env_root.join("lib");
    if let Ok(entries) = fs::read_dir(unix_lib) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("site-packages");
            if candidate.is_dir() {
                dirs.push(candidate);
            }
        }
    }
    dirs
}

fn python_has_spacy_model(python: &Path, model: &str) -> Option<bool> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return Some(false);
    }
    if Path::new(trimmed).exists() {
        return Some(true);
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Some(false);
    }
    let site_dirs = python_site_packages_dirs(python);
    if site_dirs.is_empty() {
        return None;
    }
    Some(site_dirs.iter().any(|dir| dir.join(trimmed).is_dir()))
}

/// 当环境缺少 `ja_ginza_electra`（如精简便携 Python 运行时）但已安装 `ja_ginza` 时，回退至 `ja_ginza`。
pub(crate) fn effective_ginza_config(config: &ProviderConfig) -> ProviderConfig {
    let mut resolved = config.clone();
    if resolved.model == "ja_ginza_electra"
        && python_has_spacy_model(&resolved.python, "ja_ginza_electra") == Some(false)
        && python_has_spacy_model(&resolved.python, "ja_ginza") == Some(true)
    {
        resolved.model = "ja_ginza".into();
    }
    resolved
}

impl ProviderSettings {
    pub fn development(root: &Path) -> Self {
        Self {
            ginza: ProviderConfig {
                python: readux_nlp::sources::resolve_dev_resource(
                    root,
                    Some("READUX_GINZA_PYTHON"),
                    &[
                        "experiments/ginza311/Scripts/python.exe",
                        "experiments/ginza311/bin/python",
                    ],
                ),
                model: "ja_ginza_electra".into(),
                enabled: true,
                timeout_seconds: 120,
                dictionary: PathBuf::new(),
            },
            analysis_timing_enabled: true,
            source_policy: SourcePolicy::PreferFrozen,
            auto_freeze_sources: true,
            preferred_models: Vec::new(),
        }
    }

    /// 便携包默认值：随程序分发的 Python 运行时位于 `python` 目录，并按实际内置模型选择默认模型。
    pub fn portable(root: &Path) -> Self {
        Self::portable_with_resource_dir(root, None)
    }

    pub fn portable_with_resource_dir(root: &Path, resource_dir: Option<&Path>) -> Self {
        let mut settings = Self::development(root);
        let mut bundled_paths = vec![
            root.join("python/python.exe"),
            root.join("python/Scripts/python.exe"),
            root.join("python/bin/python3.11"),
            root.join("python/bin/python3"),
        ];
        if let Some(resource_dir) = resource_dir {
            bundled_paths.extend([
                resource_dir.join("python/python.exe"),
                resource_dir.join("python/Scripts/python.exe"),
                resource_dir.join("python/bin/python3.11"),
                resource_dir.join("python/bin/python3"),
            ]);
        }
        for bundled in bundled_paths {
            if bundled.is_file() {
                settings.ginza.python = bundled;
                break;
            }
        }
        settings.ginza = effective_ginza_config(&settings.ginza);
        settings
    }
}

struct Worker {
    child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    input: ChildStdin,
    output: Receiver<Result<Value, String>>,
    manifest: Value,
    identity: String,
    /// 非破坏性取消后尚未排空的旧响应计数；下次复用该常驻子进程时自动跳过过期响应，避免切书杀进程重启。
    pending_stale: usize,
}

/// 主程序退出或被安装器结束时，Windows 同步释放所属分析进程。
#[cfg(windows)]
fn worker_job(child: &Child) -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(handle);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }
}

fn worker_identity(id: &str, config: &ProviderConfig, script: &Path) -> String {
    serde_json::to_string(&(
        PROTOCOL,
        id,
        &config.python,
        &config.model,
        &config.dictionary,
        script,
    ))
    .expect("provider identity must be serializable")
}

impl Worker {
    fn start(
        id: &str,
        config: &ProviderConfig,
        script: &Path,
        log: &Path,
        cancel: &AtomicU64,
        generation: u64,
    ) -> Result<Self, String> {
        let identity = worker_identity(id, config, script);
        let mut command = Command::new(&config.python);
        command
            .args(["-B", "-X", "utf8", "-u"])
            .arg(script)
            .args(["--provider", id, "--model", &config.model])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(
                File::create(log).map_err(|e| format!("无法创建来源日志：{e}"))?,
            ));
        if !config.dictionary.as_os_str().is_empty() {
            command.arg("--dictionary").arg(&config.dictionary);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("无法启动 {}：{e}", config.python.display()))?;
        #[cfg(windows)]
        let job = match worker_job(&child) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("无法管理分析进程：{error}"));
            }
        };
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let value = line.map_err(|e| e.to_string()).and_then(|line| {
                    serde_json::from_str(&line).map_err(|e| format!("来源消息解析失败：{e}"))
                });
                if sender.send(value).is_err() {
                    break;
                }
            }
        });
        let mut worker = Self {
            child,
            input,
            output: receiver,
            manifest: Value::Null,
            identity,
            pending_stale: 0,
            #[cfg(windows)]
            _job: job,
        };
        let ready = worker.receive(config.timeout_seconds, cancel, generation)?;
        if ready["event"] != "ready" {
            return Err(ready["error"].as_str().unwrap_or("来源初始化失败").into());
        }
        worker.manifest = ready["manifest"].clone();
        Ok(worker)
    }

    fn receive(&self, timeout: u64, cancel: &AtomicU64, generation: u64) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(timeout);
        loop {
            if cancel.load(Ordering::Relaxed) != generation {
                return Err("来源分析已取消".into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("来源分析超过 {timeout} 秒"));
            }
            match self
                .output
                .recv_timeout(remaining.min(Duration::from_millis(100)))
            {
                Ok(value) => {
                    let value = value?;
                    if value["protocol"] != PROTOCOL {
                        return Err("来源进程协议版本不匹配".into());
                    }
                    return Ok(value);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("来源进程已退出，请重试并检查日志".into())
                }
            }
        }
    }

    fn analyze(
        &mut self,
        text: &str,
        request_id: &str,
        timeout: u64,
        cancel: &AtomicU64,
        generation: u64,
    ) -> Result<SourceArtifact, String> {
        // 先非阻塞清理已到达管道的过期响应，复用常驻进程。
        while self.pending_stale > 0 {
            match self.output.try_recv() {
                Ok(_) => self.pending_stale -= 1,
                Err(_) => break,
            }
        }
        let message = json!({"protocol": PROTOCOL, "command": "analyze", "request_id": request_id, "text": text});
        writeln!(self.input, "{message}")
            .and_then(|_| self.input.flush())
            .map_err(|e| format!("来源请求发送失败：{e}"))?;
        let value = loop {
            match self.receive(timeout, cancel, generation) {
                Ok(v) => {
                    if v["request_id"] == request_id {
                        break v;
                    }
                    if self.pending_stale > 0 {
                        self.pending_stale -= 1;
                        continue;
                    }
                    return Err("来源响应请求身份不匹配".into());
                }
                Err(err) => {
                    if cancel.load(Ordering::Relaxed) != generation {
                        self.pending_stale += 1;
                    }
                    return Err(err);
                }
            }
        };
        if value["event"] != "result" {
            return Err(value["error"].as_str().unwrap_or("来源分析失败").into());
        }
        let artifact: SourceArtifact = serde_json::from_value(value["result"].clone())
            .map_err(|e| format!("来源结果协议不匹配：{e}"))?;
        artifact.validate_lightweight(text.chars().count())?;
        Ok(artifact)
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 带文件元数据戳的配置缓存快照，支持零读盘命中与外部配置文件修改感知。
pub(crate) struct CachedSettingsSnapshot {
    stamp: Option<(u64, u128)>,
    settings: ProviderSettings,
}

fn config_file_stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), nanos))
}

pub(crate) fn load_settings_cached(
    config_path: &Path,
    defaults: &ProviderSettings,
    cache: &std::sync::RwLock<Option<CachedSettingsSnapshot>>,
) -> Result<ProviderSettings, String> {
    let current_stamp = config_file_stamp(config_path);
    if let Ok(guard) = cache.read() {
        if let Some(cached) = guard.as_ref() {
            if cached.stamp == current_stamp {
                return Ok(cached.settings.clone());
            }
        }
    }
    let loaded = match fs::read_to_string(config_path) {
        Ok(contents) => {
            serde_json::from_str(&contents).map_err(|e| format!("来源配置无效：{e}"))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => defaults.clone(),
        Err(e) => return Err(format!("无法读取来源配置：{e}")),
    };
    if let Ok(mut guard) = cache.write() {
        *guard = Some(CachedSettingsSnapshot {
            stamp: current_stamp,
            settings: loaded.clone(),
        });
    }
    Ok(loaded)
}

pub struct ProviderManager {
    config_path: PathBuf,
    script: PathBuf,
    defaults: ProviderSettings,
    workers: Mutex<HashMap<String, Arc<Mutex<Worker>>>>,
    pub cancellation: Arc<AtomicU64>,
    sequence: AtomicU64,
    cache: Mutex<crate::analysis_cache::AnalysisCache<SourceArtifact>>,
    /// 共享只读配置镜像，避免任何锁竞争并支持跨线程零读盘缓存命中。
    settings_cache: Arc<std::sync::RwLock<Option<CachedSettingsSnapshot>>>,
}

pub(crate) fn cache_identity_from_settings(settings: &ProviderSettings) -> Result<String, String> {
    let mut normalized = settings.clone();
    normalized.ginza = effective_ginza_config(&settings.ginza);
    let mut value = serde_json::to_value(normalized).map_err(|error| error.to_string())?;
    if let Some(object) = value.as_object_mut() {
        object.remove("analysis_timing_enabled");
        object.remove("auto_freeze_sources");
        object.remove("source_policy");
        object.remove("preferred_models");
    }
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

impl ProviderManager {
    pub fn new(config_path: PathBuf, script: PathBuf, defaults: ProviderSettings) -> Self {
        Self {
            config_path,
            script,
            defaults,
            workers: Mutex::new(HashMap::new()),
            cancellation: Arc::new(AtomicU64::new(0)),
            sequence: AtomicU64::new(0),
            cache: Mutex::new(crate::analysis_cache::AnalysisCache::new(32 * 1024 * 1024)),
            settings_cache: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    pub(crate) fn settings_handle(&self) -> Arc<std::sync::RwLock<Option<CachedSettingsSnapshot>>> {
        self.settings_cache.clone()
    }

    pub fn settings(&self) -> Result<ProviderSettings, String> {
        load_settings_cached(&self.config_path, &self.defaults, &self.settings_cache)
    }

    pub fn analysis_timing_enabled(&self) -> Result<bool, String> {
        Ok(self.settings()?.analysis_timing_enabled)
    }

    pub fn cache_identity(&self) -> Result<String, String> {
        cache_identity_from_settings(&self.settings()?)
    }

    fn write_settings_cache(&self, settings: ProviderSettings) {
        if let Ok(mut guard) = self.settings_cache.write() {
            *guard = Some(CachedSettingsSnapshot {
                stamp: config_file_stamp(&self.config_path),
                settings,
            });
        }
    }

    pub fn configure(&self, settings: ProviderSettings) -> Result<Value, String> {
        for (id, config) in [("ginza", &settings.ginza)] {
            if config.timeout_seconds == 0 || config.model.trim().is_empty() {
                return Err(format!("{id} 的模型和超时设置无效"));
            }
        }
        let previous = self.settings().ok();
        fs::create_dir_all(self.config_path.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(
            &self.config_path,
            serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        self.write_settings_cache(settings.clone());
        let new_identity = worker_identity("ginza", &settings.ginza, &self.script);
        {
            let mut workers = self.workers.lock().unwrap();
            let keep_worker = settings.ginza.enabled
                && workers
                    .get("ginza")
                    .map(|worker| {
                        let mut worker = worker.lock().unwrap();
                        worker.identity == new_identity && worker.is_alive()
                    })
                    .unwrap_or(false);
            if !keep_worker {
                workers.remove("ginza");
            }
        }
        let previous_config = previous
            .as_ref()
            .and_then(|value| serde_json::to_string(&value.ginza).ok());
        let new_config =
            serde_json::to_string(&settings.ginza).map_err(|error| error.to_string())?;
        if previous_config.as_deref() != Some(new_config.as_str()) {
            self.cache.lock().unwrap().clear();
        }
        self.status()
    }

    pub fn set_analysis_timing(&self, enabled: bool) -> Result<Value, String> {
        let mut settings = self.settings()?;
        settings.analysis_timing_enabled = enabled;
        fs::create_dir_all(self.config_path.parent().unwrap())
            .map_err(|error| error.to_string())?;
        fs::write(
            &self.config_path,
            serde_json::to_vec_pretty(&settings).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        self.write_settings_cache(settings);
        Ok(json!({"analysis_timing_enabled": enabled}))
    }

    pub fn status(&self) -> Result<Value, String> {
        let settings = self.settings()?;
        let workers_snapshot: Vec<(String, Option<Arc<Mutex<Worker>>>)> = {
            let workers = self.workers.lock().unwrap();
            [("ginza", &settings.ginza)]
                .into_iter()
                .map(|(id, _)| (id.to_string(), workers.get(id).cloned()))
                .collect()
        };
        let providers: Vec<Value> = [("ginza", &settings.ginza)]
            .into_iter()
            .zip(workers_snapshot)
            .map(|((id, config), (_, worker_opt))| {
                let effective = effective_ginza_config(config);
                let identity = worker_identity(id, &effective, &self.script);
                let state = worker_opt
                    .map(|worker| {
                        let mut worker = worker.lock().unwrap();
                        if worker.identity == identity && worker.is_alive() {
                            (Some(worker.child.id()), Some(worker.manifest.clone()))
                        } else {
                            (None, None)
                        }
                    })
                    .unwrap_or((None, None));
                let loaded = state.0.is_some();
                json!({"id": id, "configured": effective.python.is_file() && self.script.is_file(), "available": loaded, "enabled": effective.enabled,
                    "loaded": loaded, "pid": state.0, "manifest": state.1})
            })
            .collect();
        Ok(
            json!({"settings": settings, "providers": providers, "config_path": self.config_path, "script": self.script}),
        )
    }

    fn ensure_worker(
        &self,
        id: &str,
        config: &ProviderConfig,
        generation: u64,
    ) -> Result<(Arc<Mutex<Worker>>, bool), String> {
        if self.cancellation.load(Ordering::Relaxed) != generation {
            return Err("来源初始化已取消".into());
        }
        let config = effective_ginza_config(config);
        let identity = worker_identity(id, &config, &self.script);
        {
            let mut workers = self.workers.lock().unwrap();
            if let Some(existing) = workers.get(id).cloned() {
                let reusable = {
                    let mut worker = existing.lock().unwrap();
                    worker.identity == identity && worker.is_alive()
                };
                if reusable {
                    return Ok((existing, true));
                }
                workers.remove(id);
            }
        }
        let log_dir = self.config_path.parent().unwrap().join("provider-logs");
        fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
        let worker = Worker::start(
            id,
            &config,
            &self.script,
            &log_dir.join(format!("{id}.log")),
            &self.cancellation,
            generation,
        )
        .map_err(|error| format!("{id} 初始化失败：{error}"))?;
        let worker = Arc::new(Mutex::new(worker));
        let mut workers = self.workers.lock().unwrap();
        workers.insert(id.into(), worker.clone());
        Ok((worker, false))
    }

    pub fn check(&self, generation: u64) -> Result<Value, String> {
        let settings = self.settings()?;
        let mut diagnostics = Vec::new();
        for (id, config) in [("ginza", &settings.ginza)] {
            if !config.enabled {
                self.workers.lock().unwrap().remove(id);
                diagnostics.push(json!({"id": id, "status": "disabled"}));
                continue;
            }
            let result = self.ensure_worker(id, config, generation);
            diagnostics.push(match result {
                Ok((worker, _)) => { let worker = worker.lock().unwrap(); json!({"id": id, "status": "ready", "manifest": worker.manifest, "pid": worker.child.id()}) },
                Err(error) => json!({"id": id, "status": if self.cancellation.load(Ordering::Relaxed) != generation { "cancelled" } else { "failed" }, "error": error}),
            });
        }
        Ok(json!({"providers": diagnostics}))
    }

    pub fn analyze(&self, text: &str, generation: u64) -> (Vec<SourceArtifact>, Vec<Value>) {
        self.analyze_with_digest(text, None, generation)
    }

    pub fn analyze_with_digest(
        &self,
        text: &str,
        text_sha256: Option<&str>,
        generation: u64,
    ) -> (Vec<SourceArtifact>, Vec<Value>) {
        let settings = match self.settings() {
            Ok(s) => s,
            Err(e) => {
                return (
                    vec![],
                    vec![json!({"id": "configuration", "status": "failed", "error": e})],
                )
            }
        };
        let mut artifacts = Vec::new();
        let mut diagnostics = Vec::new();
        let digest = text_sha256
            .map(str::to_owned)
            .unwrap_or_else(|| readux_nlp::external::fast_digest_str(text));
        for (id, config) in [("ginza", settings.ginza.clone())] {
            if !config.enabled {
                diagnostics.push(json!({"id": id, "status": "disabled"}));
                continue;
            }
            if self.cancellation.load(Ordering::Relaxed) != generation {
                diagnostics.push(json!({"id": id, "status": "cancelled"}));
                continue;
            }
            let seq = self.sequence.fetch_add(1, Ordering::Relaxed) + 1;
            let request_id = format!("{id}-{seq}");
            let started = Instant::now();
            let mut cache_hit = false;
            let mut result = Err("来源分析未启动".to_string());
            for attempt in 0..2 {
                let (worker, reused) = match self.ensure_worker(id, &config, generation) {
                    Ok(pair) => pair,
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                };
                let (resource, identity) = {
                    let worker = worker.lock().unwrap();
                    (
                        worker.manifest["resource_digest"]
                            .as_str()
                            .unwrap_or("unknown")
                            .to_string(),
                        worker.identity.clone(),
                    )
                };
                let key = format!("{id}:{identity}:{resource}:{digest}");
                if let Some(artifact) = self.cache.lock().unwrap().get(&key) {
                    cache_hit = true;
                    result = Ok((*artifact).clone());
                    break;
                }
                let attempt_result = {
                    worker.lock().unwrap().analyze(
                        text,
                        &request_id,
                        config.timeout_seconds,
                        &self.cancellation,
                        generation,
                    )
                };
                match attempt_result {
                    Ok(artifact) => {
                        let est_bytes =
                            artifact.nodes.len() * 512 + artifact.relations.len() * 128 + 1024;
                        self.cache.lock().unwrap().insert_sized(
                            key,
                            Arc::new(artifact.clone()),
                            est_bytes,
                        );
                        result = Ok(artifact);
                        break;
                    }
                    Err(err) => {
                        result = Err(err);
                        // 若复用的常驻进程刚被外部终止或管道已断，移除旧句柄并拉起新进程透明重试一次。
                        if attempt == 0
                            && reused
                            && self.cancellation.load(Ordering::Relaxed) == generation
                        {
                            self.workers.lock().unwrap().remove(id);
                            continue;
                        }
                        break;
                    }
                }
            }
            match result {
                Ok(artifact) => {
                    diagnostics.push(json!({"id": id, "status": "ready", "elapsed_ms": started.elapsed().as_millis(), "request_id": request_id, "cache_hit": cache_hit}));
                    artifacts.push(artifact);
                }
                Err(error) => {
                    let cancelled = self.cancellation.load(Ordering::Relaxed) != generation;
                    // 非破坏性取消：仅在非取消故障或子进程已退出时移除并重启进程，切书/翻页保持常驻复用。
                    let should_remove = !cancelled || {
                        self.workers
                            .lock()
                            .unwrap()
                            .get(id)
                            .map(|w| !w.lock().unwrap().is_alive())
                            .unwrap_or(true)
                    };
                    if should_remove {
                        self.workers.lock().unwrap().remove(id);
                    }
                    diagnostics.push(json!({"id": id, "status": if cancelled { "cancelled" } else { "failed" }, "error": error, "request_id": request_id}));
                }
            }
        }
        artifacts.sort_by(|a, b| a.provider.id.cmp(&b.provider.id));
        diagnostics.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        (artifacts, diagnostics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_portable_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("readux-provider-{label}-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn portable_defaults_select_ja_ginza_when_electra_absent() {
        let dir = temp_portable_dir("minimal");
        let python = dir.join("python/python.exe");
        let site = dir.join("python/Lib/site-packages");
        fs::create_dir_all(site.join("ja_ginza")).unwrap();
        fs::write(&python, b"").unwrap();

        let minimal_settings = ProviderSettings::portable_with_resource_dir(&dir, None);
        assert_eq!(minimal_settings.ginza.python, python);
        assert_eq!(minimal_settings.ginza.model, "ja_ginza");

        // 显式指定自定义模型路径/名称时不应被意外覆盖
        let mut custom = minimal_settings.ginza.clone();
        custom.model = "custom_model".into();
        assert_eq!(effective_ginza_config(&custom).model, "custom_model");

        // 若便携环境中存在 ja_ginza_electra，则保持使用 ja_ginza_electra
        fs::create_dir_all(site.join("ja_ginza_electra")).unwrap();
        let electra_settings = ProviderSettings::portable_with_resource_dir(&dir, None);
        assert_eq!(electra_settings.ginza.model, "ja_ginza_electra");

        let _ = fs::remove_dir_all(&dir);
    }
}
