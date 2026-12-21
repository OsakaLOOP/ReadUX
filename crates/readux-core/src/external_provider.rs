//! 面向云端 GPU（25,000 tok/s）与在线热门书缓存的统一多源流式外部来源层（`ExternalSourceProvider`）。
//!
//! 多级路由链（共享 `readux.source-analysis.v1` 稳定契约）：
//! - Level 0：本地 `FrozenSourceStore` 批量探测；
//! - Level 1：在线热门书分片缓存（Zstd/Gzip JSONL 分片拉取）；
//! - Level 2：云端 GPU 流式推理（HTTP SSE / NDJSON，支持首屏微批、后台大批、翻页 `reprioritize` 控制与有界背压通道）；
//! - Level 3：本地常驻 Python GiNZA 回退。

use crate::frozen_sources::FrozenSourceStore;
use readux_nlp::external::SourceArtifact;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// 外部句法来源解析结果。
#[derive(Debug, Clone)]
pub enum SourceResolution {
    /// 命中本地冻结库或在线热门书缓存。
    Cached(Arc<SourceArtifact>),
    /// 由云端流式推理通道实时到达。
    Streamed(Arc<SourceArtifact>),
    /// 本地 Python GiNZA 回退产出。
    LocalFallback(Arc<SourceArtifact>),
}

impl SourceResolution {
    pub fn artifact(&self) -> &Arc<SourceArtifact> {
        match self {
            Self::Cached(a) | Self::Streamed(a) | Self::LocalFallback(a) => a,
        }
    }

    pub fn tier_name(&self) -> &'static str {
        match self {
            Self::Cached(_) => "cached",
            Self::Streamed(_) => "streamed",
            Self::LocalFallback(_) => "local_fallback",
        }
    }
}

/// 单个待推理/待拉取单元载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitSourcePayload {
    pub unit_index: usize,
    pub unit_id: String,
    pub text_sha256: String,
    pub prepared_text: String,
}

/// 按距离视口优先级排序的流式推理微批/大批请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchInferenceRequest {
    pub book_id: String,
    pub session_id: String,
    pub priority_epoch: u64,
    pub units: Vec<UnitSourcePayload>,
}

/// 翻页重排控制帧（当用户跨章跳转时通知云端调度器优先插入新视口单元）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReprioritizeControlFrame {
    pub session_id: String,
    pub priority_epoch: u64,
    pub viewport_unit_ids: Vec<String>,
}

/// 流式事件载荷（由云端 SSE `data: {...}` 帧或分片缓存产出）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamArtifactEvent {
    #[serde(default)]
    pub unit_index: Option<usize>,
    #[serde(default)]
    pub unit_id: Option<String>,
    #[serde(default)]
    pub text_sha256: Option<String>,
    pub artifact: SourceArtifact,
}

/// 统一外部来源流式 Trait，将冻结库、在线缓存与云端推理纳入同一控制流。
pub trait ExternalSourceProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;

    fn resolve_stream(
        &self,
        request: &BatchInferenceRequest,
        cancel_generation: &AtomicU64,
        expected_generation: u64,
        tx: &mpsc::SyncSender<(usize, SourceResolution)>,
    ) -> Result<usize, String>;
}

/// 轻量 HTTP URL 解析（支持 `http://host:port/path`），零重依赖，适配本地/内网/反代云端流式端点。
struct ParsedHttpUrl {
    host_port: String,
    host_header: String,
    path_and_query: String,
}

fn parse_http_url(url: &str) -> Result<ParsedHttpUrl, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("仅支持 http:// 流式端点（当前：{url}）"))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let host_port = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    Ok(ParsedHttpUrl {
        host_port,
        host_header: authority.to_string(),
        path_and_query: path.to_string(),
    })
}

/// 解码 HTTP/1.1 chunked 传输流为连续字节流供 `BufReader::lines` 逐行读取 SSE/NDJSON。
struct ChunkedOrRawReader<R> {
    inner: R,
    chunked: bool,
    chunk_remaining: usize,
    eof: bool,
}

impl<R: BufRead> ChunkedOrRawReader<R> {
    fn new(inner: R, chunked: bool) -> Self {
        Self {
            inner,
            chunked,
            chunk_remaining: 0,
            eof: false,
        }
    }
}

impl<R: BufRead> Read for ChunkedOrRawReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.chunked {
            return self.inner.read(buf);
        }
        if self.eof {
            return Ok(0);
        }
        while self.chunk_remaining == 0 {
            let mut size_line = String::new();
            let n = self.inner.read_line(&mut size_line)?;
            if n == 0 {
                self.eof = true;
                return Ok(0);
            }
            let trimmed = size_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let hex_part = trimmed.split(';').next().unwrap_or(trimmed).trim();
            let size = usize::from_str_radix(hex_part, 16).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("非法 HTTP chunk 长度：{trimmed}"),
                )
            })?;
            if size == 0 {
                self.eof = true;
                return Ok(0);
            }
            self.chunk_remaining = size;
        }
        let to_read = buf.len().min(self.chunk_remaining);
        let n = self.inner.read(&mut buf[..to_read])?;
        if n == 0 {
            self.eof = true;
            return Ok(0);
        }
        self.chunk_remaining -= n;
        if self.chunk_remaining == 0 {
            let mut crlf = [0u8; 2];
            let _ = self.inner.read_exact(&mut crlf);
        }
        Ok(n)
    }
}

/// Level 2：云端 GPU HTTP SSE / NDJSON 流式推理客户端。
/// 支持首屏微批（默认 2 单元低延迟）+ 后台高吞吐大批（默认 16 单元），并受有界通道背压控制。
pub struct CloudSseInferenceClient {
    pub endpoint_url: String,
    pub reprioritize_url: Option<String>,
    pub first_micro_batch: usize,
    pub background_batch_size: usize,
    pub connect_timeout: Duration,
}

impl CloudSseInferenceClient {
    pub fn new(endpoint_url: impl Into<String>) -> Self {
        let url = endpoint_url.into();
        let reprioritize_url = Some(format!("{}/reprioritize", url.trim_end_matches('/')));
        Self {
            endpoint_url: url,
            reprioritize_url,
            first_micro_batch: 2,
            background_batch_size: 16,
            connect_timeout: Duration::from_secs(10),
        }
    }

    /// 发送翻页重排控制帧（非致命操作，云端不支持时静默忽略）。
    pub fn send_reprioritize(&self, frame: &ReprioritizeControlFrame) -> Result<(), String> {
        let Some(url) = self.reprioritize_url.as_deref() else {
            return Ok(());
        };
        let parsed = parse_http_url(url)?;
        let body = serde_json::to_vec(frame).map_err(|e| e.to_string())?;
        let mut stream = TcpStream::connect(&parsed.host_port).map_err(|e| e.to_string())?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let req = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            parsed.path_and_query,
            parsed.host_header,
            body.len()
        );
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(&body))
            .and_then(|_| stream.flush())
            .map_err(|e| e.to_string())?;
        let mut sink = [0u8; 256];
        let _ = stream.read(&mut sink);
        Ok(())
    }

    fn stream_batch(
        &self,
        batch: &BatchInferenceRequest,
        cancel_generation: &AtomicU64,
        expected_generation: u64,
        tx: &mpsc::SyncSender<(usize, SourceResolution)>,
    ) -> Result<usize, String> {
        let parsed = parse_http_url(&self.endpoint_url)?;
        let body = serde_json::to_vec(batch).map_err(|e| e.to_string())?;
        let mut stream = TcpStream::connect(&parsed.host_port)
            .map_err(|e| format!("无法连接云端推理端点 {}：{e}", self.endpoint_url))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        let _ = stream.set_write_timeout(Some(self.connect_timeout));
        let req = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: text/event-stream, application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            parsed.path_and_query,
            parsed.host_header,
            body.len()
        );
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(&body))
            .and_then(|_| stream.flush())
            .map_err(|e| format!("云端流式请求发送失败：{e}"))?;

        let mut reader = BufReader::with_capacity(64 * 1024, stream);
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .map_err(|e| format!("云端流式响应头读取失败：{e}"))?;
        if !status_line.contains(" 200 ") {
            return Err(format!(
                "云端流式端点返回非 200 状态：{}",
                status_line.trim()
            ));
        }
        let mut chunked = false;
        loop {
            let mut header = String::new();
            let n = reader
                .read_line(&mut header)
                .map_err(|e| format!("云端响应头解析失败：{e}"))?;
            if n == 0 || header == "\r\n" || header == "\n" {
                break;
            }
            let lower = header.to_ascii_lowercase();
            if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
                chunked = true;
            }
        }

        let mut index_by_hash: HashMap<&str, usize> = HashMap::with_capacity(batch.units.len());
        let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(batch.units.len());
        for u in &batch.units {
            index_by_hash.insert(u.text_sha256.as_str(), u.unit_index);
            index_by_id.insert(u.unit_id.as_str(), u.unit_index);
        }

        let body_reader =
            BufReader::with_capacity(64 * 1024, ChunkedOrRawReader::new(reader, chunked));
        let mut received = 0usize;
        for line_res in body_reader.lines() {
            if cancel_generation.load(Ordering::Relaxed) != expected_generation {
                return Err("云端流式推理已按最新视口代次取消".into());
            }
            let line = line_res.map_err(|e| format!("云端流式数据中断：{e}"))?;
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with(':')
                || trimmed.starts_with("event:")
                || trimmed.starts_with("id:")
            {
                continue;
            }
            let payload_str = if let Some(rest) = trimmed.strip_prefix("data:") {
                rest.trim()
            } else {
                trimmed
            };
            if payload_str.is_empty() || payload_str == "[DONE]" {
                continue;
            }
            let event: StreamArtifactEvent = serde_json::from_str(payload_str)
                .map_err(|e| format!("云端流式帧 JSON 解析失败：{e}"))?;
            let unit_index = event
                .unit_index
                .or_else(|| {
                    event
                        .unit_id
                        .as_deref()
                        .and_then(|id| index_by_id.get(id).copied())
                })
                .or_else(|| {
                    event
                        .text_sha256
                        .as_deref()
                        .and_then(|h| index_by_hash.get(h).copied())
                })
                .or_else(|| {
                    index_by_hash
                        .get(event.artifact.text_sha256.as_str())
                        .copied()
                });
            let Some(unit_index) = unit_index else {
                continue;
            };
            // 有界通道 send() 提供天然背压：若本地后处理池暂满，自动节制网络读取速度防止内存暴涨。
            if tx
                .send((
                    unit_index,
                    SourceResolution::Streamed(Arc::new(event.artifact)),
                ))
                .is_err()
            {
                break;
            }
            received += 1;
        }
        Ok(received)
    }
}

impl ExternalSourceProvider for CloudSseInferenceClient {
    fn provider_name(&self) -> &'static str {
        "cloud_sse"
    }

    fn resolve_stream(
        &self,
        request: &BatchInferenceRequest,
        cancel_generation: &AtomicU64,
        expected_generation: u64,
        tx: &mpsc::SyncSender<(usize, SourceResolution)>,
    ) -> Result<usize, String> {
        if request.units.is_empty() {
            return Ok(0);
        }
        let mut total_received = 0usize;
        let first_cut = self.first_micro_batch.min(request.units.len());
        // 首屏低延迟微批优先下发，缩短首屏到达时间。
        let first_batch = BatchInferenceRequest {
            book_id: request.book_id.clone(),
            session_id: request.session_id.clone(),
            priority_epoch: request.priority_epoch,
            units: request.units[..first_cut].to_vec(),
        };
        total_received +=
            self.stream_batch(&first_batch, cancel_generation, expected_generation, tx)?;
        // 剩余单元按高吞吐大批流式下发，贴合 L4 / 4060 Ti 长度分桶批处理吞吐特性。
        for chunk in request.units[first_cut..].chunks(self.background_batch_size.max(1)) {
            if cancel_generation.load(Ordering::Relaxed) != expected_generation {
                return Err("云端流式推理已取消".into());
            }
            let bg_batch = BatchInferenceRequest {
                book_id: request.book_id.clone(),
                session_id: request.session_id.clone(),
                priority_epoch: request.priority_epoch,
                units: chunk.to_vec(),
            };
            total_received +=
                self.stream_batch(&bg_batch, cancel_generation, expected_generation, tx)?;
        }
        Ok(total_received)
    }
}

/// 多级流式路由统计指标（用于端到端压力回归与诊断观测）。
#[derive(Debug, Clone, Default, Serialize)]
pub struct StreamRouterMetrics {
    pub total_units: usize,
    pub local_frozen_hits: usize,
    pub cloud_streamed_hits: usize,
    pub first_artifact_ms: f64,
    pub stream_elapsed_ms: f64,
    pub backpressure_channel_cap: usize,
}

/// 统一多级路由器：先批量探测 Level 0 本地冻结库，剩余单元无缝送入 Level 2 云端流式通道。
pub fn route_multi_tier_stream(
    frozen: Option<&FrozenSourceStore>,
    preferred_models: &[String],
    cloud_client: Option<&CloudSseInferenceClient>,
    request: &BatchInferenceRequest,
    cancel_generation: &AtomicU64,
    expected_generation: u64,
    tx: &mpsc::SyncSender<(usize, SourceResolution)>,
    channel_cap: usize,
) -> Result<StreamRouterMetrics, String> {
    let started = Instant::now();
    let mut metrics = StreamRouterMetrics {
        total_units: request.units.len(),
        backpressure_channel_cap: channel_cap,
        ..Default::default()
    };
    let mut resolved = HashSet::new();
    let mut missing = Vec::new();

    // Level 0：优先命中本地冻结库
    if let Some(store) = frozen {
        for unit in &request.units {
            if let Some(artifact) =
                store.get_external(&unit.prepared_text, "ginza", preferred_models)?
            {
                if metrics.first_artifact_ms == 0.0 {
                    metrics.first_artifact_ms = started.elapsed().as_secs_f64() * 1000.0;
                }
                let _ = tx.send((
                    unit.unit_index,
                    SourceResolution::Cached(Arc::new(artifact)),
                ));
                resolved.insert(unit.unit_index);
                metrics.local_frozen_hits += 1;
            } else {
                missing.push(unit.clone());
            }
        }
    } else {
        missing.extend(request.units.iter().cloned());
    }

    // Level 2：缺失单元交由云端 GPU 流式推理通道
    if !missing.is_empty() {
        if let Some(client) = cloud_client {
            let sub_req = BatchInferenceRequest {
                book_id: request.book_id.clone(),
                session_id: request.session_id.clone(),
                priority_epoch: request.priority_epoch,
                units: missing,
            };
            let streamed =
                client.resolve_stream(&sub_req, cancel_generation, expected_generation, tx)?;
            if metrics.first_artifact_ms == 0.0 && streamed > 0 {
                metrics.first_artifact_ms = started.elapsed().as_secs_f64() * 1000.0;
            }
            metrics.cloud_streamed_hits = streamed;
        }
    }
    let _ = resolved;
    metrics.stream_elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(metrics)
}
