use ort::{session::Session, value::Tensor};
use readux_nlp::disambiguation::*;
use readux_pack::{PackArchive, PackSummary, VerifyPolicy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use tokenizers::Tokenizer;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const SENSE_V3_META_DIM: usize = 16;

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    resolver_id: String,
    slots: Vec<String>,
    sense_temperature: f32,
    attachment_temperature: f32,
    #[serde(default)]
    entry_temperatures: HashMap<String, f32>,
    #[serde(default)]
    supported_entries: Vec<String>,
    #[serde(default)]
    active_slots: Vec<String>,
    #[serde(default)]
    slot_biases: Vec<f32>,
    #[serde(default)]
    fallback_biases: Vec<f32>,
    #[serde(default)]
    hidden_size: Option<usize>,
    #[serde(default)]
    bidirectional_all: bool,
    #[serde(default)]
    cls_id: Option<i64>,
    #[serde(default)]
    sep_id: Option<i64>,
    #[serde(default)]
    max_seq_len: Option<usize>,
    #[serde(default)]
    curr_cap: Option<usize>,
    #[serde(default)]
    prev_cap: Option<usize>,
    #[serde(default)]
    next_cap: Option<usize>,
    #[serde(default)]
    v4_cross_ctx: bool,
}

/// 解析模型运行期允许推理的活跃条目集合：
/// 1. 优先采用清单显式声明的 `supported_entries`；
/// 2. 向后兼容旧版 R6/R7 模型：若 `supported_entries` 缺省但 `entry_temperatures` 非空，
///    则以已校准条目键集作为活跃集，阻断未受训槽位输出伪概率；
/// 3. 两者均为空时（如最小合成测试清单）不做条目过滤。
fn resolve_active_entries(manifest: &Manifest) -> Option<HashSet<String>> {
    if !manifest.supported_entries.is_empty() {
        return Some(manifest.supported_entries.iter().cloned().collect());
    }
    if !manifest.entry_temperatures.is_empty() {
        return Some(manifest.entry_temperatures.keys().cloned().collect());
    }
    None
}

fn resolve_active_slots(manifest: &Manifest) -> Option<HashSet<String>> {
    if !manifest.active_slots.is_empty() {
        return Some(manifest.active_slots.iter().cloned().collect());
    }
    None
}

fn point_entry_key(p: &DecisionPoint) -> Option<&str> {
    if let Some(first) = p.options.first() {
        if let Some(slot_key) = first.global_slot_key.as_deref() {
            if let Some((entry, _)) = slot_key.split_once("::") {
                return Some(entry);
            }
        }
    }
    match &p.target {
        DecisionTarget::L9Relation { entry_id, .. }
        | DecisionTarget::L9Construction { entry_id, .. }
        | DecisionTarget::L9MorphologyGroup { entry_id, .. } => Some(entry_id.as_str()),
        DecisionTarget::L4Operator { .. } => Some("L4.passive_potential"),
        DecisionTarget::L7Attachment { .. } => None,
    }
}

fn point_is_active(
    p: &DecisionPoint,
    active_entries: Option<&HashSet<String>>,
    active_slots: Option<&HashSet<String>>,
) -> bool {
    if let Some(entries) = active_entries {
        let Some(entry_key) = point_entry_key(p) else {
            return false;
        };
        if !entries.contains(entry_key) {
            return false;
        }
    }
    if let Some(slots) = active_slots {
        let matched = p
            .options
            .iter()
            .filter_map(|o| o.global_slot_key.as_deref())
            .filter(|k| slots.contains(*k))
            .count();
        if matched == 0 {
            return false;
        }
    }
    true
}

pub struct Model {
    pub digest: String,
    pub resolver: String,
    pub repair: bool,
    pub pack_summary: Option<PackSummary>,
    tokenizer: Tokenizer,
    slots: HashMap<String, usize>,
    active_entries: Option<HashSet<String>>,
    active_slots: Option<HashSet<String>>,
    temperatures: [f32; 2],
    entry_temperatures: HashMap<String, f32>,
    slot_biases: Vec<f32>,
    fallback_biases: Vec<f32>,
    sense_v3: bool,
    sense_v4: bool,
    sense_v4_ctx: bool,
    hidden_size: usize,
    bidirectional_all: bool,
    cls_id: i64,
    sep_id: Option<i64>,
    max_seq_len: usize,
    curr_cap: usize,
    prev_cap: usize,
    next_cap: usize,
    encoder: Session,
    sense: Session,
    attachment: Session,
}

pub(super) struct Encoded {
    start: usize,
    hidden_size: usize,
    vectors: Vec<Vec<f32>>,
    upos: Vec<u8>,
    deprel: Vec<u8>,
    quote_depth: Vec<u8>,
    cls: Vec<f32>,
    ctx_vectors: Vec<Vec<f32>>,
    ctx_struct: Vec<[i64; 4]>,
}

impl Encoded {
    fn pool(&self, [a, b]: [usize; 2]) -> Option<Vec<f32>> {
        let rows = self
            .vectors
            .get(a.checked_sub(self.start)?..b.checked_sub(self.start)?)?;
        if rows.is_empty() {
            return None;
        }
        let d = self.hidden_size;
        let inv = 1.0 / rows.len() as f32;
        let mut out = vec![0.0f32; d];
        for row in rows {
            for (v, x) in out.iter_mut().zip(row) {
                *v += *x * inv;
            }
        }
        Some(out)
    }

    /// 构造与训练端 `build_student_v3_features` 逐位一致的 v3 特征（256d 为 2320 维）。
    fn build_v3_features(
        &self,
        dep_range: [usize; 2],
        head_range: Option<[usize; 2]>,
    ) -> Option<Vec<f32>> {
        let m = self.vectors.len();
        let d_dim = self.hidden_size;
        let a = dep_range[0].checked_sub(self.start)?;
        let b = dep_range[1].checked_sub(self.start)?;
        if a >= b || b > m {
            return None;
        }
        let dep = self.pool(dep_range)?;
        let (has_head, c, d_end, head) = match head_range {
            Some(hr) => {
                let hc = hr[0].checked_sub(self.start)?;
                let hd = hr[1].checked_sub(self.start)?;
                if hc >= hd || hd > m {
                    return None;
                }
                (true, hc, hd, self.pool(hr)?)
            }
            None => (false, a, b, self.cls.clone()),
        };
        let zero = vec![0.0f32; d_dim];
        let dep_l_ok = a > 0;
        let dep_r_ok = b < m;
        let head_l_ok = has_head && c > 0;
        let head_r1_ok = has_head && d_end < m;
        let head_r2_ok = has_head && (d_end + 1) < m;

        let dep_l: &[f32] = if dep_l_ok { &self.vectors[a - 1] } else { &zero };
        let dep_r: &[f32] = if dep_r_ok { &self.vectors[b] } else { &zero };
        let head_l: &[f32] = if head_l_ok { &self.vectors[c - 1] } else { &zero };
        let head_r1: &[f32] = if head_r1_ok { &self.vectors[d_end] } else { &zero };
        let head_r2: &[f32] = if head_r2_ok { &self.vectors[d_end + 1] } else { &zero };

        let rel = if has_head {
            c as f32 - a as f32
        } else {
            0.0
        };
        let dep_u = self.upos.get(b - 1).copied().unwrap_or(0).min(15) as f32 / 15.0;
        let head_u = if has_head {
            self.upos.get(d_end - 1).copied().unwrap_or(0).min(15) as f32 / 15.0
        } else {
            0.0
        };
        let hr1_u = if head_r1_ok {
            self.upos.get(d_end).copied().unwrap_or(0).min(15) as f32 / 15.0
        } else {
            0.0
        };
        let dep_dr = self.deprel.get(b - 1).copied().unwrap_or(0).min(23) as f32 / 23.0;
        let m_f = m.max(1) as f32;

        let meta: [f32; SENSE_V3_META_DIM] = [
            if has_head { 1.0 } else { 0.0 },
            if dep_l_ok { 1.0 } else { 0.0 },
            if dep_r_ok { 1.0 } else { 0.0 },
            if head_l_ok { 1.0 } else { 0.0 },
            if head_r1_ok { 1.0 } else { 0.0 },
            if head_r2_ok { 1.0 } else { 0.0 },
            if has_head { (rel / 16.0).clamp(-1.0, 1.0) } else { 0.0 },
            if has_head { rel.abs().ln_1p() / 4.0 } else { 0.0 },
            (b - a).min(8) as f32 / 8.0,
            if has_head { (d_end - c).min(8) as f32 / 8.0 } else { 0.0 },
            a as f32 / m_f,
            if has_head { c as f32 / m_f } else { 0.0 },
            dep_u,
            head_u,
            hr1_u,
            dep_dr,
        ];

        let mut out = Vec::with_capacity(d_dim * 9 + SENSE_V3_META_DIM);
        out.extend_from_slice(&dep);
        out.extend_from_slice(&head);
        out.extend((0..d_dim).map(|i| dep[i] * head[i]));
        out.extend_from_slice(&self.cls);
        out.extend_from_slice(dep_l);
        out.extend_from_slice(dep_r);
        out.extend_from_slice(head_l);
        out.extend_from_slice(head_r1);
        out.extend_from_slice(head_r2);
        out.extend_from_slice(&meta);
        Some(out)
    }

    /// 构造 v4 `sense.onnx` 的单句四张量输入：`words [M, D]`、`m_struct [M, 3]` 与 `points [P, 6 + K]`。
    fn build_v4_point_row(
        &self,
        dep_range: [usize; 2],
        head_range: Option<[usize; 2]>,
        fallback_idx: Option<usize>,
        legal_slots: &[usize],
    ) -> Option<Vec<i64>> {
        let m = self.vectors.len();
        let a = dep_range[0].checked_sub(self.start)?;
        let b = dep_range[1].checked_sub(self.start)?;
        if a >= b || b > m {
            return None;
        }
        let (has_head, c, d_end) = match head_range {
            Some(hr) => {
                let hc = hr[0].checked_sub(self.start)?;
                let hd = hr[1].checked_sub(self.start)?;
                if hc >= hd || hd > m {
                    return None;
                }
                (1i64, hc, hd)
            }
            None => (0i64, a, b),
        };
        let fb = fallback_idx.map_or(-1i64, |v| v as i64);
        let mut row = Vec::with_capacity(6 + legal_slots.len());
        row.push(a as i64);
        row.push(b as i64);
        row.push(c as i64);
        row.push(d_end as i64);
        row.push(has_head);
        row.push(fb);
        row.extend(legal_slots.iter().map(|&s| s as i64));
        Some(row)
    }
}

pub fn onnxruntime_lib_filename() -> String {
    format!(
        "{}onnxruntime{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

pub fn resolve_onnxruntime_dylib(
    model_dir: Option<&Path>,
    explicit: Option<&Path>,
    extra_dirs: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    if let Some(p) = explicit {
        if !p.as_os_str().is_empty() && p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Some(env) = std::env::var_os("ORT_DYLIB_PATH") {
        let p = std::path::PathBuf::from(env);
        if p.is_file() {
            return Some(p);
        }
    }
    let name = onnxruntime_lib_filename();
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(md) = model_dir {
        dirs.push(md.to_path_buf());
        if let Some(parent) = md.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    for d in extra_dirs {
        dirs.push(d.clone());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            dirs.push(exe_dir.to_path_buf());
            dirs.push(exe_dir.join("resources"));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var).filter(|d| {
            let norm = d.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
            !norm.contains("\\windows\\system32") && !norm.contains("\\windows\\syswow64")
        }));
    }
    for d in dirs {
        let cand = d.join(&name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub(super) struct LoadedModelPayloads {
    pub manifest_bytes: Vec<u8>,
    pub tokenizer_bytes: Vec<u8>,
    pub encoder_bytes: Vec<u8>,
    pub sense_bytes: Vec<u8>,
    pub attachment_bytes: Vec<u8>,
    pub digest: String,
    pub pack_summary: Option<PackSummary>,
}

pub(super) fn load_model_payloads(path: &Path) -> Result<LoadedModelPayloads> {
    let mut digest = Sha256::new();
    let mut pack_summary: Option<PackSummary> = None;
    let (manifest_bytes, tokenizer_bytes, encoder_bytes, sense_bytes, attachment_bytes) =
        if path.is_file() {
            let archive = PackArchive::from_file(path, VerifyPolicy::AllowUnsignedCustom)
                .map_err(|e| format!("打开 .rmpack 失败：{e}"))?;
            let model_pack = archive.into_model().map_err(err)?;
            let pm = model_pack.manifest();
            pack_summary = Some(PackSummary {
                kind: pm.kind,
                pack_id: pm.pack_id.clone(),
                tier: pm.tier,
                pack_version: pm.pack_version.clone(),
                generated_at: pm.generated_at.clone(),
                signature_status: model_pack.archive().signature_status(),
                section_digests: pm.section_digests.clone(),
            });
            let manifest_bytes = if let Some(b) = model_pack.read_optional_asset("model_manifest").map_err(err)? {
                b
            } else if let Some(b) = model_pack.read_optional_asset("system1_manifest").map_err(err)? {
                b
            } else if let Some(b) = model_pack.read_optional_asset("manifest").map_err(err)? {
                b
            } else if let Some(meta) = pm.metadata.get("system1") {
                serde_json::to_vec(meta).map_err(err)?
            } else {
                return Err("模型包缺少 System 1 模型清单（model_manifest / system1）".into());
            };
            let tokenizer_bytes = model_pack.read_asset("tokenizer").map_err(err)?;
            let encoder_bytes = model_pack.read_asset("encoder").map_err(err)?;
            let sense_bytes = model_pack.read_asset("sense").map_err(err)?;
            let attachment_bytes = model_pack.read_asset("attachment").map_err(err)?;
            for chunk in [
                &manifest_bytes,
                &tokenizer_bytes,
                &encoder_bytes,
                &sense_bytes,
                &attachment_bytes,
            ] {
                digest.update(chunk);
            }
            (
                manifest_bytes,
                tokenizer_bytes,
                encoder_bytes,
                sense_bytes,
                attachment_bytes,
            )
        } else {
            let mut read = |file: &str| -> Result<Vec<u8>> {
                let data = std::fs::read(path.join(file)).map_err(|e| format!("{file}: {e}"))?;
                digest.update(&data);
                Ok(data)
            };
            (
                read("manifest.json")?,
                read("tokenizer.json")?,
                read("encoder.onnx")?,
                read("sense.onnx")?,
                read("attachment.onnx")?,
            )
        };
    Ok(LoadedModelPayloads {
        manifest_bytes,
        tokenizer_bytes,
        encoder_bytes,
        sense_bytes,
        attachment_bytes,
        digest: format!("{:x}", digest.finalize()),
        pack_summary,
    })
}

impl Model {
    pub fn open(dir: &Path, repair: bool) -> Result<Self> {
        Self::open_with_dylib(dir, repair, None, &[])
    }

    pub fn open_with_dylib(
        path: &Path,
        repair: bool,
        explicit_dylib: Option<&Path>,
        extra_dirs: &[std::path::PathBuf],
    ) -> Result<Self> {
        let model_dir_hint = if path.is_file() {
            path.parent()
        } else {
            Some(path)
        };
        let payloads = load_model_payloads(path)?;
        let LoadedModelPayloads {
            manifest_bytes,
            tokenizer_bytes,
            encoder_bytes,
            sense_bytes,
            attachment_bytes,
            digest: digest_hex,
            pack_summary,
        } = payloads;

        let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(err)?;
        let active_entries = resolve_active_entries(&manifest);
        let active_slots = resolve_active_slots(&manifest);
        let temperatures = [manifest.sense_temperature, manifest.attachment_temperature];
        let count = manifest.slots.len();
        let slots: HashMap<_, _> = manifest
            .slots
            .into_iter()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        let sense_v4 = manifest.schema == "readux.system1.modernbert.v4";
        let sense_v3 = manifest.schema == "readux.system1.modernbert.v3";
        let modern = sense_v4 || sense_v3 || manifest.schema == "readux.system1.modernbert.v2";
        let hidden_size = manifest.hidden_size.unwrap_or(256);
        if (!modern && manifest.schema != "readux.system1.rope8.v1")
            || !(64..=2048).contains(&hidden_size)
            || (!manifest.slot_biases.is_empty() && manifest.slot_biases.len() != count)
            || (!manifest.fallback_biases.is_empty() && manifest.fallback_biases.len() != count)
            || !manifest.resolver_id.starts_with("sys1:")
            || count == 0
            || count > SLOT_COUNT
            || slots.len() != count
            || temperatures.iter().chain(manifest.entry_temperatures.values()).any(|t| !t.is_finite() || *t <= 0.)
        {
            return Err("System 1 模型协议、槽位或温度参数无效".into());
        }
        let tokenizer = Tokenizer::from_bytes(tokenizer_bytes).map_err(err)?;
        let cls_id = manifest.cls_id.unwrap_or(1);
        let sep_id = manifest.sep_id;
        let max_seq_len = manifest.max_seq_len.unwrap_or(128).clamp(64, 512);
        let curr_cap = manifest.curr_cap.unwrap_or(160).clamp(32, max_seq_len);
        let prev_cap = manifest.prev_cap.unwrap_or(48).clamp(0, max_seq_len);
        let next_cap = manifest.next_cap.unwrap_or(48).clamp(0, max_seq_len);
        let limit = if modern { 32000 } else { 24000 };
        if tokenizer.get_vocab_size(true) > limit
            || tokenizer.id_to_token(cls_id as u32).is_none()
            || sep_id.is_some_and(|sid| tokenizer.id_to_token(sid as u32).is_none())
            || (!modern && (cls_id != 1 || tokenizer.token_to_id("[CLS]") != Some(1)))
        {
            return Err("System 1 分词器词表或起始符无效".into());
        }
        let lib = resolve_onnxruntime_dylib(model_dir_hint, explicit_dylib, extra_dirs).ok_or_else(|| {
            format!(
                "找不到 ONNX Runtime 动态库（{}）。请在「模型与对比」中选择动态库路径、设置环境变量 ORT_DYLIB_PATH，或将其放到程序目录 / 模型目录",
                onnxruntime_lib_filename()
            )
        })?;
        let init_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ort::init_from(lib.to_string_lossy())
                .with_name("ReadUX")
                .commit()
                .map_err(err)
        }));
        match init_res {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => return Err(format!("加载 ONNX Runtime 失败（{}）: {e}", lib.display())),
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<String>()
                    .map(|s| s.as_str())
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("动态库版本不兼容");
                return Err(format!(
                    "ONNX Runtime 动态库版本不兼容（{}）：{msg}。请改用 ONNX Runtime 1.22.x 并在「模型与对比」中重新选择动态库路径。",
                    lib.display()
                ));
            }
        }
        let session = |bytes: &[u8]| -> Result<Session> {
            Session::builder()
                .map_err(err)?
                .with_intra_threads(1)
                .map_err(err)?
                .commit_from_memory(bytes)
                .map_err(err)
        };
        let encoder = session(&encoder_bytes)?;
        let sense = session(&sense_bytes)?;
        let attachment = session(&attachment_bytes)?;
        let sense_v4_ctx = sense_v4
            && (manifest.v4_cross_ctx || sense.inputs.iter().any(|i| i.name == "ctx_words"));
        Ok(Self {
            resolver: manifest.resolver_id,
            digest: digest_hex,
            repair,
            pack_summary,
            slots,
            active_entries,
            active_slots,
            temperatures,
            entry_temperatures: manifest.entry_temperatures,
            slot_biases: manifest.slot_biases,
            fallback_biases: manifest.fallback_biases,
            sense_v3,
            sense_v4,
            sense_v4_ctx,
            hidden_size,
            bidirectional_all: manifest.bidirectional_all,
            cls_id,
            sep_id,
            max_seq_len,
            curr_cap,
            prev_cap,
            next_cap,
            tokenizer,
            encoder,
            sense,
            attachment,
        })
    }

    pub(super) fn supports_bidirectional(&self) -> bool {
        self.sep_id.is_some()
    }

    pub(super) fn bidirectional_all(&self) -> bool {
        self.bidirectional_all && self.sep_id.is_some()
    }

    pub(super) fn is_point_active(&self, p: &DecisionPoint) -> bool {
        point_is_active(
            p,
            self.active_entries.as_ref(),
            self.active_slots.as_ref(),
        )
    }

    /// 将单个词素按分词器切分为 `[token_id, upos, deprel, quote_depth]` 特征行；
    /// 当分词结果为空（如被归一化器擦除的全角空格等）时回退单元素 `[0, ...]`，与训练导出侧对齐并避免整句截断。
    fn split_token_rows(tokenizer: &Tokenizer, t: &InputToken) -> Result<Vec<[i64; 4]>> {
        let enc = tokenizer.encode(t.surface.as_str(), false).map_err(err)?;
        let ids = enc.get_ids();
        if ids.is_empty() {
            return Ok(vec![[
                0,
                t.upos as i64,
                t.deprel as i64,
                t.quote_depth as i64,
            ]]);
        }
        Ok(ids
            .iter()
            .map(|&id| {
                [
                    id as i64,
                    t.upos as i64,
                    t.deprel as i64,
                    t.quote_depth as i64,
                ]
            })
            .collect())
    }

    pub(super) fn encode(&mut self, s: &SentenceInput) -> Result<Encoded> {
        let split = |t: &InputToken| Self::split_token_rows(&self.tokenizer, t);
        let (input, spans, offset, ctx_positions) = if self.sep_id.is_none() && self.max_seq_len <= 128 {
            // 兼容 v1 模型：完全沿用 128 单向窗口编码
            let cap = self.max_seq_len.saturating_sub(1);
            let mut pieces = Vec::new();
            let mut spans = Vec::new();
            for token in &s.tokens {
                let ids = split(token)?;
                if ids.is_empty() || pieces.len() + ids.len() > cap {
                    break;
                }
                spans.push(pieces.len()..pieces.len() + ids.len());
                pieces.extend(ids);
            }
            let limit = 32.min(cap.saturating_sub(pieces.len()));
            let mut prefix = Vec::new();
            for token in s.previous_tokens.iter().rev() {
                let ids = split(token)?;
                if prefix.len() + ids.len() > limit {
                    break;
                }
                prefix.extend(ids.into_iter().rev());
            }
            let offset = prefix.len() + 1;
            let input: Vec<i64> = std::iter::once([self.cls_id, 0, 0, 0])
                .chain(prefix.into_iter().rev())
                .chain(pieces)
                .flatten()
                .collect();
            (input, spans, offset, Vec::<(usize, [i64; 4])>::new())
        } else {
            // v2/v3/v4 双向窗口：[CLS] prev <sep> curr <sep> next，按清单配置分配本句与前后句预算
            let sep_slots = if self.sep_id.is_some() { 2 } else { 0 };
            let usable = self.max_seq_len.saturating_sub(1 + sep_slots);
            let has_ctx = !s.previous_tokens.is_empty() || !s.next_tokens.is_empty();
            let curr_cap = if has_ctx { self.curr_cap.min(usable) } else { usable };
            let mut pieces = Vec::new();
            let mut spans = Vec::new();
            for token in &s.tokens {
                let ids = split(token)?;
                if ids.is_empty() || pieces.len() + ids.len() > curr_cap {
                    break;
                }
                spans.push(pieces.len()..pieces.len() + ids.len());
                pieces.extend(ids);
            }
            let rem = usable.saturating_sub(pieces.len());
            let mut prefix = Vec::new();
            let mut suffix = Vec::new();
            match (!s.previous_tokens.is_empty(), !s.next_tokens.is_empty()) {
                (true, true) => {
                    if self.prev_cap == self.next_cap {
                        let half = rem / 2;
                        let prev_lim = self.prev_cap.min(half);
                        let next_lim = self.next_cap.min(rem.saturating_sub(prev_lim));
                        if prev_lim > 0 {
                            for token in s.previous_tokens.iter().rev() {
                                let ids = split(token)?;
                                if prefix.len() + ids.len() > prev_lim {
                                    break;
                                }
                                prefix.extend(ids.into_iter().rev());
                            }
                        }
                        if next_lim > 0 {
                            for token in &s.next_tokens {
                                let ids = split(token)?;
                                if suffix.len() + ids.len() > next_lim {
                                    break;
                                }
                                suffix.extend(ids);
                            }
                        }
                    } else {
                        let denom = (self.prev_cap + self.next_cap).max(1);
                        let p_share = (rem * self.prev_cap) / denom;
                        let next_lim = self.next_cap.min(rem.saturating_sub(self.prev_cap.min(p_share)));
                        if next_lim > 0 {
                            for token in &s.next_tokens {
                                let ids = split(token)?;
                                if suffix.len() + ids.len() > next_lim {
                                    break;
                                }
                                suffix.extend(ids);
                            }
                        }
                        let prev_lim = self.prev_cap.min(rem.saturating_sub(suffix.len()));
                        if prev_lim > 0 {
                            for token in s.previous_tokens.iter().rev() {
                                let ids = split(token)?;
                                if prefix.len() + ids.len() > prev_lim {
                                    break;
                                }
                                prefix.extend(ids.into_iter().rev());
                            }
                        }
                    }
                }
                (true, false) => {
                    let prev_lim = self.prev_cap.min(rem);
                    if prev_lim > 0 {
                        for token in s.previous_tokens.iter().rev() {
                            let ids = split(token)?;
                            if prefix.len() + ids.len() > prev_lim {
                                break;
                            }
                            prefix.extend(ids.into_iter().rev());
                        }
                    }
                }
                (false, true) => {
                    let next_lim = self.next_cap.min(rem);
                    if next_lim > 0 {
                        for token in &s.next_tokens {
                            let ids = split(token)?;
                            if suffix.len() + ids.len() > next_lim {
                                break;
                            }
                            suffix.extend(ids);
                        }
                    }
                }
                (false, false) => {}
            }
            let mut seq: Vec<[i64; 4]> = Vec::with_capacity(1 + sep_slots + prefix.len() + pieces.len() + suffix.len());
            // 仅当存在 sep_id 时记录跨句上下文位置，避免 sep_id=None 且 max_seq_len>128 时与训练侧对齐偏离
            let mut ctx_pos: Vec<(usize, [i64; 4])> = if self.sep_id.is_some() {
                Vec::with_capacity(prefix.len() + suffix.len())
            } else {
                Vec::new()
            };
            seq.push([self.cls_id, 0, 0, 0]);
            for row in prefix.into_iter().rev() {
                let idx = seq.len();
                if self.sep_id.is_some() {
                    ctx_pos.push((idx, [row[1], row[2], row[3], 1]));
                }
                seq.push(row);
            }
            if let Some(sid) = self.sep_id {
                seq.push([sid, 0, 0, 0]);
            }
            let offset = seq.len();
            seq.extend(pieces);
            if let Some(sid) = self.sep_id {
                seq.push([sid, 0, 0, 0]);
            }
            for row in suffix {
                let idx = seq.len();
                if self.sep_id.is_some() {
                    ctx_pos.push((idx, [row[1], row[2], row[3], 2]));
                }
                seq.push(row);
            }
            let input: Vec<i64> = seq.into_iter().flatten().collect();
            (input, spans, offset, ctx_pos)
        };
        let d = self.hidden_size;
        let len = input.len() / 4;
        let tensor = Tensor::from_array(([1, len, 4], input)).map_err(err)?;
        let out = self.encoder.run(ort::inputs![tensor]).map_err(err)?;
        let (shape, hidden) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        if **shape != [1, len as i64, d as i64] {
            return Err(format!("编码器输出维度不符（期望 {d}）"));
        }
        let n_morphemes = spans.len();
        let mut vectors = Vec::with_capacity(n_morphemes);
        for span in spans {
            let mut vec = vec![0.0f32; d];
            let inv = 1.0 / span.len() as f32;
            for j in span {
                let row_off = (offset + j) * d;
                for k in 0..d {
                    vec[k] += hidden[row_off + k] * inv;
                }
            }
            vectors.push(vec);
        }
        let mut ctx_vectors = Vec::with_capacity(ctx_positions.len());
        let mut ctx_struct = Vec::with_capacity(ctx_positions.len());
        if self.sense_v4_ctx && self.sep_id.is_some() {
            for (pos_idx, st) in ctx_positions {
                let row_off = pos_idx * d;
                ctx_vectors.push(hidden[row_off..row_off + d].to_vec());
                ctx_struct.push(st);
            }
        }
        let upos: Vec<u8> = s.tokens.iter().take(n_morphemes).map(|t| t.upos).collect();
        let deprel: Vec<u8> = s.tokens.iter().take(n_morphemes).map(|t| t.deprel).collect();
        let quote_depth: Vec<u8> = s
            .tokens
            .iter()
            .take(n_morphemes)
            .map(|t| t.quote_depth)
            .collect();
        Ok(Encoded {
            start: s.morpheme_start,
            hidden_size: d,
            vectors,
            upos,
            deprel,
            quote_depth,
            cls: hidden[..d].to_vec(),
            ctx_vectors,
            ctx_struct,
        })
    }

    pub(super) fn score(
        &mut self,
        enc: &Encoded,
        points: &[&DecisionPoint],
    ) -> Result<Vec<DecisionOutcome>> {
        let attachment = points[0].kind == DecisionKind::RepairAttachment;
        if !attachment && self.sense_v4 {
            return self.score_v4(enc, points);
        }
        let d_dim = self.hidden_size;
        let mut data = Vec::<f32>::new();
        let mut rows = Vec::new();
        for &p in points {
            let Some(dep) = enc.pool(p.dep_morpheme_range) else {
                continue;
            };
            if attachment {
                let Some(heads) = p
                    .candidate_heads
                    .iter()
                    .map(|h| enc.pool([h.head_morpheme_idx, h.head_morpheme_idx + 1]))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let start = data.len() / (d_dim * 2);
                rows.push((p, None, (start..start + heads.len()).collect::<Vec<_>>()));
                for head in heads {
                    data.extend_from_slice(&dep);
                    data.extend_from_slice(&head);
                }
            } else {
                if !self.is_point_active(p) {
                    continue;
                }
                let Some(slots) = p
                    .options
                    .iter()
                    .map(|v| self.slots.get(v.global_slot_key.as_ref()?).copied())
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                if self.sense_v3 {
                    let Some(feat) = enc.build_v3_features(p.dep_morpheme_range, p.head_morpheme_range) else {
                        continue;
                    };
                    let row_idx = rows.len();
                    rows.push((p, Some(row_idx), slots));
                    data.extend_from_slice(&feat);
                } else {
                    let head = match p.head_morpheme_range {
                        Some(r) => match enc.pool(r) {
                            Some(v) => v,
                            None => continue,
                        },
                        None => enc.cls.clone(),
                    };
                    let row_idx = rows.len();
                    rows.push((p, Some(row_idx), slots));
                    data.extend_from_slice(&dep);
                    data.extend_from_slice(&head);
                    data.extend((0..d_dim).map(|i| dep[i] * head[i]));
                    data.extend_from_slice(&enc.cls);
                }
            }
        }
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let (session, width) = if attachment {
            (&mut self.attachment, d_dim * 2)
        } else if self.sense_v3 {
            (&mut self.sense, d_dim * 9 + SENSE_V3_META_DIM)
        } else {
            (&mut self.sense, d_dim * 4)
        };
        let n = data.len() / width;
        let tensor = Tensor::from_array(([n, width], data)).map_err(err)?;
        let out = session.run(ort::inputs![tensor]).map_err(err)?;
        let (shape, logits) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        let cols = if attachment {
            1
        } else if shape.len() == 2 && shape[1] > 0 {
            shape[1] as usize
        } else {
            SLOT_COUNT
        };
        if logits.len() != n * cols || (!attachment && (cols < self.slots.len() || cols > SLOT_COUNT)) {
            return Err("分类头输出槽位数不符".into());
        }
        let temperature = self.temperatures[attachment as usize];
        Ok(rows
            .into_iter()
            .filter_map(|(p, row_idx, slots)| {
                let temperature = if attachment {
                    temperature
                } else {
                    p.options.first()?.global_slot_key.as_ref()?.split_once("::")
                        .and_then(|(entry, _)| self.entry_temperatures.get(entry))
                        .copied()
                        .unwrap_or(temperature)
                };
                let logit = |j: usize, is_fb: bool| {
                    if attachment {
                        logits[j]
                    } else {
                        let slot = j % cols;
                        let sb = self.slot_biases.get(slot).copied().unwrap_or(0.0);
                        let fb = if is_fb {
                            self.fallback_biases.get(slot).copied().unwrap_or(0.0)
                        } else {
                            0.0
                        };
                        logits[j] + sb + fb
                    }
                };
                let indices: Vec<usize> = match row_idx {
                    Some(ri) => slots.into_iter().map(|slot| ri * cols + slot).collect(),
                    None => slots,
                };
                // 仅取合法槽位，减去局部最大值后归一化。
                let max = p
                    .options
                    .iter()
                    .zip(&indices)
                    .map(|(v, &j)| logit(j, v.is_fallback))
                    .fold(f32::NEG_INFINITY, f32::max);
                let mut scores: Vec<_> = p
                    .options
                    .iter()
                    .zip(indices)
                    .map(|(v, j)| (v.option_id.clone(), ((logit(j, v.is_fallback) - max) / temperature).exp()))
                    .collect();
                let sum = scores.iter().map(|x| x.1).sum::<f32>();
                if !sum.is_finite() {
                    return None;
                }
                for (_, v) in &mut scores {
                    *v /= sum;
                }
                let (id, confidence) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.clone();
                Some(DecisionOutcome {
                    decision_id: p.decision_id.clone(),
                    selected_option_id: id,
                    confidence,
                    option_scores: scores,
                    resolved_by: self.resolver.clone(),
                })
            })
            .collect())
    }

    fn score_v4(&mut self, enc: &Encoded, points: &[&DecisionPoint]) -> Result<Vec<DecisionOutcome>> {
        let m = enc.vectors.len();
        let d = enc.hidden_size;
        if m == 0 {
            return Ok(Vec::new());
        }
        let mut valid_rows: Vec<(&DecisionPoint, Vec<usize>, Vec<i64>)> = Vec::new();
        let mut max_k = 0usize;
        for &p in points {
            if !self.is_point_active(p) {
                continue;
            }
            let Some(slots) = p
                .options
                .iter()
                .map(|v| self.slots.get(v.global_slot_key.as_ref()?).copied())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            if slots.is_empty() {
                continue;
            }
            let fb_idx = p.options.iter().position(|v| v.is_fallback);
            let Some(pt_row) =
                enc.build_v4_point_row(p.dep_morpheme_range, p.head_morpheme_range, fb_idx, &slots)
            else {
                continue;
            };
            max_k = max_k.max(slots.len());
            valid_rows.push((p, slots, pt_row));
        }
        if valid_rows.is_empty() || max_k == 0 {
            return Ok(Vec::new());
        }

        let n_pts = valid_rows.len();
        let cols_in = 6 + max_k;
        let mut pts_flat = vec![-1i64; n_pts * cols_in];
        for (ri, (_, _, pt_row)) in valid_rows.iter().enumerate() {
            pts_flat[ri * cols_in..ri * cols_in + pt_row.len()].copy_from_slice(pt_row);
        }

        let mut words_flat = Vec::with_capacity(m * d);
        for v in &enc.vectors {
            words_flat.extend_from_slice(v);
        }
        let mut ms_flat = Vec::with_capacity(m * 3);
        for i in 0..m {
            ms_flat.push(enc.upos.get(i).copied().unwrap_or(0) as i64);
            ms_flat.push(enc.deprel.get(i).copied().unwrap_or(0) as i64);
            ms_flat.push(enc.quote_depth.get(i).copied().unwrap_or(0) as i64);
        }

        let t_words = Tensor::from_array(([m, d], words_flat)).map_err(err)?;
        let t_cls = Tensor::from_array(([1, d], enc.cls.clone())).map_err(err)?;
        let t_ms = Tensor::from_array(([m, 3], ms_flat)).map_err(err)?;
        let t_pts = Tensor::from_array(([n_pts, cols_in], pts_flat)).map_err(err)?;

        let out = if self.sense_v4_ctx {
            let c_len = enc.ctx_vectors.len();
            let (eff_c, ctx_w_flat, ctx_s_flat) = if c_len == 0 {
                (1usize, vec![0.0f32; d], vec![0i64; 4])
            } else {
                let mut wf = Vec::with_capacity(c_len * d);
                for v in &enc.ctx_vectors {
                    wf.extend_from_slice(v);
                }
                let mut sf = Vec::with_capacity(c_len * 4);
                for s_row in &enc.ctx_struct {
                    sf.extend_from_slice(s_row);
                }
                (c_len, wf, sf)
            };
            let t_ctx_w = Tensor::from_array(([eff_c, d], ctx_w_flat)).map_err(err)?;
            let t_ctx_s = Tensor::from_array(([eff_c, 4], ctx_s_flat)).map_err(err)?;
            self.sense
                .run(ort::inputs![
                    "words" => t_words,
                    "cls" => t_cls,
                    "m_struct" => t_ms,
                    "points" => t_pts,
                    "ctx_words" => t_ctx_w,
                    "ctx_struct" => t_ctx_s,
                ])
                .map_err(err)?
        } else {
            self.sense
                .run(ort::inputs![
                    "words" => t_words,
                    "cls" => t_cls,
                    "m_struct" => t_ms,
                    "points" => t_pts,
                ])
                .map_err(err)?
        };
        let (shape, logits) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        if shape.len() != 2 || shape[0] as usize != n_pts || (shape[1] as usize) < max_k {
            return Err("v4 分类头输出形状不符".into());
        }
        let out_cols = shape[1] as usize;
        let default_temp = self.temperatures[0];

        Ok(valid_rows
            .into_iter()
            .enumerate()
            .filter_map(|(ri, (p, slots, _))| {
                let temperature = p
                    .options
                    .first()?
                    .global_slot_key
                    .as_ref()?
                    .split_once("::")
                    .and_then(|(entry, _)| self.entry_temperatures.get(entry))
                    .copied()
                    .unwrap_or(default_temp);
                let row_off = ri * out_cols;
                let max = slots
                    .iter()
                    .enumerate()
                    .map(|(k, &slot)| {
                        let sb = self.slot_biases.get(slot).copied().unwrap_or(0.0);
                        logits[row_off + k] + sb
                    })
                    .fold(f32::NEG_INFINITY, f32::max);
                let mut scores: Vec<_> = p
                    .options
                    .iter()
                    .zip(&slots)
                    .enumerate()
                    .map(|(k, (v, &slot))| {
                        let sb = self.slot_biases.get(slot).copied().unwrap_or(0.0);
                        (
                            v.option_id.clone(),
                            ((logits[row_off + k] + sb - max) / temperature).exp(),
                        )
                    })
                    .collect();
                let sum = scores.iter().map(|x| x.1).sum::<f32>();
                if !sum.is_finite() || sum <= 0.0 {
                    return None;
                }
                for (_, v) in &mut scores {
                    *v /= sum;
                }
                let (id, confidence) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.clone();
                Some(DecisionOutcome {
                    decision_id: p.decision_id.clone(),
                    selected_option_id: id,
                    confidence,
                    option_scores: scores,
                    resolved_by: self.resolver.clone(),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod dylib_tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolve_dylib_checks_explicit_model_parent_and_extra() {
        let base = std::env::temp_dir().join(format!(
            "readux_ort_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let model_dir = base.join("v1");
        let extra_dir = base.join("resources");
        fs::create_dir_all(&model_dir).unwrap();
        fs::create_dir_all(&extra_dir).unwrap();

        let name = onnxruntime_lib_filename();
        let extra_lib = extra_dir.join(&name);
        fs::write(&extra_lib, b"stub").unwrap();
        assert_eq!(
            resolve_onnxruntime_dylib(Some(&model_dir), None, &[extra_dir.clone()]),
            Some(extra_lib.clone())
        );

        let parent_lib = base.join(&name);
        fs::write(&parent_lib, b"stub").unwrap();
        assert_eq!(
            resolve_onnxruntime_dylib(Some(&model_dir), None, &[extra_dir.clone()]),
            Some(parent_lib.clone())
        );

        let explicit_lib = base.join("custom_ort.dll");
        fs::write(&explicit_lib, b"stub").unwrap();
        assert_eq!(
            resolve_onnxruntime_dylib(Some(&model_dir), Some(&explicit_lib), &[extra_dir.clone()]),
            Some(explicit_lib)
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rmpack_payloads_match_directory_digest_and_reject_corrupt_entries() {
        use readux_pack::{EntryFormat, PackBuilder, PackKind, PackTier, SignatureStatus};

        let base = std::env::temp_dir().join(format!(
            "readux_rmpack_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let model_dir = base.join("dir_model");
        fs::create_dir_all(&model_dir).unwrap();

        let manifest_bytes = br#"{"schema":"readux.system1.modernbert.v2","resolver_id":"sys1:test-r4","slots":["relation.case.ni::location"],"sense_temperature":1.0,"attachment_temperature":1.0}"#.to_vec();
        let tokenizer_bytes = br#"{"version":"1.0"}"#.to_vec();
        let encoder_bytes = vec![10u8, 20, 30, 40];
        let sense_bytes = vec![50u8, 60, 70, 80];
        let attachment_bytes = vec![90u8, 100, 110, 120];

        fs::write(model_dir.join("manifest.json"), &manifest_bytes).unwrap();
        fs::write(model_dir.join("tokenizer.json"), &tokenizer_bytes).unwrap();
        fs::write(model_dir.join("encoder.onnx"), &encoder_bytes).unwrap();
        fs::write(model_dir.join("sense.onnx"), &sense_bytes).unwrap();
        fs::write(model_dir.join("attachment.onnx"), &attachment_bytes).unwrap();

        let from_dir = load_model_payloads(&model_dir).unwrap();
        assert!(from_dir.pack_summary.is_none());

        let rmpack_bytes = PackBuilder::new(PackKind::Model, "readux.system1.test")
            .tier(PackTier::Full)
            .pack_version("4.0.0-test")
            .generated_at("2026-12-22T00:00:00Z")
            .add_entry(
                "model_manifest",
                "model/manifest.json",
                EntryFormat::Json,
                manifest_bytes.clone(),
                false,
                true,
            )
            .add_entry(
                "tokenizer",
                "model/tokenizer.json",
                EntryFormat::Json,
                tokenizer_bytes.clone(),
                false,
                true,
            )
            .add_entry(
                "encoder",
                "model/encoder.onnx",
                EntryFormat::Onnx,
                encoder_bytes.clone(),
                false,
                true,
            )
            .add_entry(
                "sense",
                "model/sense.onnx",
                EntryFormat::Onnx,
                sense_bytes.clone(),
                false,
                true,
            )
            .add_entry(
                "attachment",
                "model/attachment.onnx",
                EntryFormat::Onnx,
                attachment_bytes.clone(),
                false,
                true,
            )
            .finish(None)
            .unwrap();

        let rmpack_path = base.join("active.rmpack");
        fs::write(&rmpack_path, &rmpack_bytes).unwrap();

        let from_pack = load_model_payloads(&rmpack_path).unwrap();
        assert_eq!(from_pack.digest, from_dir.digest);
        assert_eq!(from_pack.encoder_bytes, encoder_bytes);
        assert_eq!(from_pack.sense_bytes, sense_bytes);
        assert_eq!(from_pack.attachment_bytes, attachment_bytes);
        let summary = from_pack.pack_summary.expect("应提取 PackSummary");
        assert_eq!(summary.pack_id, "readux.system1.test");
        assert_eq!(summary.pack_version, "4.0.0-test");
        assert_eq!(summary.signature_status, SignatureStatus::UnsignedAllowed);

        // 缺少必需 ONNX 模型段时应报错中止
        let incomplete_bytes = PackBuilder::new(PackKind::Model, "readux.system1.bad")
            .tier(PackTier::Custom)
            .pack_version("0.0.1")
            .add_entry(
                "model_manifest",
                "model/manifest.json",
                EntryFormat::Json,
                manifest_bytes,
                false,
                true,
            )
            .add_entry(
                "tokenizer",
                "model/tokenizer.json",
                EntryFormat::Json,
                tokenizer_bytes,
                false,
                true,
            )
            .finish(None)
            .unwrap();
        let bad_path = base.join("incomplete.rmpack");
        fs::write(&bad_path, &incomplete_bytes).unwrap();
        let err = load_model_payloads(&bad_path).err().unwrap();
        assert!(err.contains("encoder") || err.contains("缺失"), "实际报错：{err}");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn v3_features_match_layout_and_boundaries() {
        let mut v0 = vec![0.0f32; 256];
        let mut v1 = vec![0.0f32; 256];
        let mut v2 = vec![0.0f32; 256];
        let mut v3 = vec![0.0f32; 256];
        let mut cls = vec![0.0f32; 256];
        v0[0] = 1.0;
        v1[0] = 2.0;
        v2[0] = 3.0;
        v3[0] = 4.0;
        cls[0] = 9.0;
        let enc = Encoded {
            start: 10,
            hidden_size: 256,
            vectors: vec![v0, v1, v2, v3],
            upos: vec![0, 4, 11, 1],
            deprel: vec![2, 5, 0, 7],
            quote_depth: vec![0, 1, 0, 0],
            cls,
            ctx_vectors: Vec::new(),
            ctx_struct: Vec::new(),
        };
        let feat = enc.build_v3_features([10, 11], Some([11, 12])).unwrap();
        assert_eq!(feat.len(), 256 * 9 + SENSE_V3_META_DIM);
        assert_eq!(feat[0], 1.0);
        assert_eq!(feat[256], 2.0);
        assert_eq!(feat[512], 2.0);
        assert_eq!(feat[768], 9.0);
        assert_eq!(feat[1024], 0.0);
        assert_eq!(feat[1280], 2.0);
        assert_eq!(feat[1536], 1.0);
        assert_eq!(feat[1792], 3.0);
        assert_eq!(feat[2048], 4.0);
        let meta = &feat[2304..2320];
        assert_eq!(meta[0], 1.0);
        assert_eq!(meta[1], 0.0);
        assert_eq!(meta[2], 1.0);
        assert_eq!(meta[3], 1.0);
        assert_eq!(meta[4], 1.0);
        assert_eq!(meta[5], 1.0);
        assert!((meta[6] - 1.0 / 16.0).abs() < 1e-6);
        assert!((meta[7] - (2.0f32.ln() / 4.0)).abs() < 1e-6);
        assert!((meta[12] - 0.0).abs() < 1e-6);
        assert!((meta[13] - 4.0 / 15.0).abs() < 1e-6);
        assert!((meta[14] - 11.0 / 15.0).abs() < 1e-6);
        assert!((meta[15] - 2.0 / 23.0).abs() < 1e-6);

        let feat_nh = enc.build_v3_features([10, 11], None).unwrap();
        assert_eq!(feat_nh[256], 9.0);
        assert_eq!(feat_nh[1792], 0.0);
        assert_eq!(feat_nh[2304], 0.0);
        assert_eq!(feat_nh[2304 + 14], 0.0);
    }

    #[test]
    fn v4_point_row_supports_dynamic_hidden_size_and_boundaries() {
        let enc = Encoded {
            start: 5,
            hidden_size: 384,
            vectors: vec![vec![0.5f32; 384]; 6],
            upos: vec![0, 4, 2, 11, 1, 0],
            deprel: vec![1, 2, 3, 4, 5, 6],
            quote_depth: vec![0, 0, 1, 1, 0, 0],
            cls: vec![1.0f32; 384],
            ctx_vectors: Vec::new(),
            ctx_struct: Vec::new(),
        };
        let row = enc
            .build_v4_point_row([6, 8], Some([9, 10]), Some(1), &[34, 35, 36])
            .unwrap();
        assert_eq!(row, vec![1, 3, 4, 5, 1, 1, 34, 35, 36]);

        let row_nh = enc
            .build_v4_point_row([5, 6], None, None, &[0, 1])
            .unwrap();
        assert_eq!(row_nh, vec![0, 1, 0, 1, 0, -1, 0, 1]);

        assert!(enc.build_v4_point_row([10, 12], None, None, &[0]).is_none());
    }

    #[test]
    fn active_entry_filter_blocks_untrained_slots_and_keeps_calibrated_entries() {
        let legacy_manifest: Manifest = serde_json::from_str(
            r#"{
                "schema": "readux.system1.modernbert.v3",
                "resolver_id": "sys1:test-r6",
                "slots": [
                    "relation.case.ni::location_exist",
                    "relation.case.ni::time_point",
                    "construction.tame::cause",
                    "construction.tame::purpose",
                    "L4.passive_potential::passive",
                    "L4.passive_potential::potential"
                ],
                "sense_temperature": 1.1,
                "attachment_temperature": 1.0,
                "entry_temperatures": {
                    "relation.case.ni": 1.05,
                    "L4.passive_potential": 1.28
                }
            }"#,
        )
        .unwrap();
        let active = resolve_active_entries(&legacy_manifest).expect("旧模型应回退到 entry_temperatures 键集");
        assert!(active.contains("relation.case.ni"));
        assert!(active.contains("L4.passive_potential"));
        assert!(!active.contains("construction.tame"));

        let make_point = |entry_id: &str, opts: &[&str]| DecisionPoint {
            decision_id: "d1".into(),
            anchor_id: "a1".into(),
            analysis_sig: "sig".into(),
            branch_id: None,
            target: DecisionTarget::L9Construction {
                occurrence_id: "occ1".into(),
                rule_id: "r1".into(),
                entry_id: entry_id.into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: 0,
            dep_morpheme_range: [0, 1],
            head_morpheme_range: None,
            target_char_range: [0, 1],
            head_char_range: None,
            candidate_heads: vec![],
            quote_depth: 0,
            options: opts
                .iter()
                .map(|o| DecisionOption {
                    option_id: (*o).into(),
                    global_slot_key: Some(format!("{entry_id}::{o}")),
                    label: (*o).into(),
                    gloss: String::new(),
                    is_fallback: false,
                })
                .collect(),
            routing: DecisionRouting::RuntimeDisambiguate,
        };

        let ni_pt = make_point("relation.case.ni", &["location_exist", "time_point"]);
        let tame_pt = make_point("construction.tame", &["cause", "purpose"]);
        assert!(point_is_active(&ni_pt, Some(&active), None));
        assert!(!point_is_active(&tame_pt, Some(&active), None));

        // 显式 supported_entries 优先于 entry_temperatures
        let explicit_manifest: Manifest = serde_json::from_str(
            r#"{
                "schema": "readux.system1.modernbert.v4",
                "resolver_id": "sys1:test-r8",
                "slots": ["construction.tame::cause", "construction.tame::purpose"],
                "sense_temperature": 1.0,
                "attachment_temperature": 1.0,
                "supported_entries": ["construction.tame"],
                "active_slots": ["construction.tame::cause", "construction.tame::purpose"],
                "entry_temperatures": {"relation.case.ni": 1.0}
            }"#,
        )
        .unwrap();
        let exp_entries = resolve_active_entries(&explicit_manifest);
        let exp_slots = resolve_active_slots(&explicit_manifest);
        assert!(point_is_active(&tame_pt, exp_entries.as_ref(), exp_slots.as_ref()));
        assert!(!point_is_active(&ni_pt, exp_entries.as_ref(), exp_slots.as_ref()));
    }

    #[test]
    fn split_token_rows_falls_back_to_zero_when_tokenizer_emits_empty_ids() {
        let tok_json = r#"{
            "version": "1.0",
            "truncation": null,
            "padding": null,
            "added_tokens": [],
            "normalizer": { "type": "Strip", "strip_left": true, "strip_right": true },
            "pre_tokenizer": { "type": "Whitespace" },
            "post_processor": null,
            "decoder": null,
            "model": {
                "type": "WordLevel",
                "vocab": { "[UNK]": 0, "猫": 5 },
                "unk_token": "[UNK]"
            }
        }"#;
        let tokenizer: Tokenizer = tok_json.parse().unwrap();

        // 全角空格在空白切分/归一化后 ids 为空，应回退为单元素 [0, upos, deprel, quote_depth]
        let blank_tok = InputToken {
            surface: "\u{3000}".to_string(),
            char_range: [0, 1],
            upos: 13,
            deprel: 22,
            quote_depth: 1,
            lemma: None,
            reading: None,
        };
        let rows = Model::split_token_rows(&tokenizer, &blank_tok).unwrap();
        assert_eq!(rows, vec![[0, 13, 22, 1]]);

        // 正常词素保持原 token id 与结构特征
        let normal_tok = InputToken {
            surface: "猫".to_string(),
            char_range: [1, 2],
            upos: 0,
            deprel: 3,
            quote_depth: 0,
            lemma: None,
            reading: None,
        };
        let normal_rows = Model::split_token_rows(&tokenizer, &normal_tok).unwrap();
        assert_eq!(normal_rows, vec![[5, 0, 3, 0]]);
    }
}
