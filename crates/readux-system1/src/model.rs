use ort::{session::Session, value::Tensor};
use readux_nlp::disambiguation::*;
use readux_pack::{PackArchive, PackSummary, VerifyPolicy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path};
use tokenizers::Tokenizer;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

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
    slot_biases: Vec<f32>,
    #[serde(default)]
    cls_id: Option<i64>,
    #[serde(default)]
    sep_id: Option<i64>,
    #[serde(default)]
    max_seq_len: Option<usize>,
}

pub struct Model {
    pub digest: String,
    pub resolver: String,
    pub repair: bool,
    pub pack_summary: Option<PackSummary>,
    tokenizer: Tokenizer,
    slots: HashMap<String, usize>,
    temperatures: [f32; 2],
    entry_temperatures: HashMap<String, f32>,
    slot_biases: Vec<f32>,
    cls_id: i64,
    sep_id: Option<i64>,
    max_seq_len: usize,
    encoder: Session,
    sense: Session,
    attachment: Session,
}

pub(super) struct Encoded {
    start: usize,
    vectors: Vec<[f32; 256]>,
    cls: [f32; 256],
}

impl Encoded {
    fn pool(&self, [a, b]: [usize; 2]) -> Option<[f32; 256]> {
        let rows = self
            .vectors
            .get(a.checked_sub(self.start)?..b.checked_sub(self.start)?)?;
        if rows.is_empty() {
            return None;
        }
        let mut out = [0.; 256];
        for row in rows {
            for (v, x) in out.iter_mut().zip(row) {
                *v += x / rows.len() as f32;
            }
        }
        Some(out)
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
        let temperatures = [manifest.sense_temperature, manifest.attachment_temperature];
        let count = manifest.slots.len();
        let slots: HashMap<_, _> = manifest
            .slots
            .into_iter()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        let modern = manifest.schema == "readux.system1.modernbert.v2";
        if (!modern && manifest.schema != "readux.system1.rope8.v1")
            || (!manifest.slot_biases.is_empty() && manifest.slot_biases.len() != count)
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
        Ok(Self {
            resolver: manifest.resolver_id,
            digest: digest_hex,
            repair,
            pack_summary,
            slots,
            temperatures,
            entry_temperatures: manifest.entry_temperatures,
            slot_biases: manifest.slot_biases,
            cls_id,
            sep_id,
            max_seq_len,
            tokenizer,
            encoder,
            sense,
            attachment,
        })
    }

    pub(super) fn supports_bidirectional(&self) -> bool {
        self.sep_id.is_some()
    }

    pub(super) fn encode(&mut self, s: &SentenceInput) -> Result<Encoded> {
        let split = |t: &InputToken| -> Result<Vec<[i64; 4]>> {
            let enc = self
                .tokenizer
                .encode(t.surface.as_str(), false)
                .map_err(err)?;
            Ok(enc
                .get_ids()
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
        };
        let (input, spans, offset) = if self.sep_id.is_none() && self.max_seq_len <= 128 {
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
            (input, spans, offset)
        } else {
            // v2 双向窗口：[CLS] prev <sep> curr <sep> next，保证本句优先（至多 160 子词），余量分给前后句（各至多 48）
            let sep_slots = if self.sep_id.is_some() { 2 } else { 0 };
            let usable = self.max_seq_len.saturating_sub(1 + sep_slots);
            let has_ctx = !s.previous_tokens.is_empty() || !s.next_tokens.is_empty();
            let curr_cap = if has_ctx { 160.min(usable) } else { usable };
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
            let (prev_lim, next_lim) = match (!s.previous_tokens.is_empty(), !s.next_tokens.is_empty()) {
                (true, true) => {
                    let half = rem / 2;
                    (48.min(half), 48.min(rem - 48.min(half)))
                }
                (true, false) => (48.min(rem), 0),
                (false, true) => (0, 48.min(rem)),
                (false, false) => (0, 0),
            };
            let mut prefix = Vec::new();
            if prev_lim > 0 {
                for token in s.previous_tokens.iter().rev() {
                    let ids = split(token)?;
                    if prefix.len() + ids.len() > prev_lim {
                        break;
                    }
                    prefix.extend(ids.into_iter().rev());
                }
            }
            let mut suffix = Vec::new();
            if next_lim > 0 {
                for token in &s.next_tokens {
                    let ids = split(token)?;
                    if suffix.len() + ids.len() > next_lim {
                        break;
                    }
                    suffix.extend(ids);
                }
            }
            let mut seq: Vec<[i64; 4]> = Vec::with_capacity(1 + sep_slots + prefix.len() + pieces.len() + suffix.len());
            seq.push([self.cls_id, 0, 0, 0]);
            seq.extend(prefix.into_iter().rev());
            if let Some(sid) = self.sep_id {
                seq.push([sid, 0, 0, 0]);
            }
            let offset = seq.len();
            seq.extend(pieces);
            if let Some(sid) = self.sep_id {
                seq.push([sid, 0, 0, 0]);
            }
            seq.extend(suffix);
            let input: Vec<i64> = seq.into_iter().flatten().collect();
            (input, spans, offset)
        };
        let len = input.len() / 4;
        let tensor = Tensor::from_array(([1, len, 4], input)).map_err(err)?;
        let out = self.encoder.run(ort::inputs![tensor]).map_err(err)?;
        let (shape, hidden) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        if **shape != [1, len as i64, 256] {
            return Err("编码器输出维度不符".into());
        }
        let mut vectors = Vec::new();
        for span in spans {
            let mut vec = [0.; 256];
            let n = span.len() as f32;
            for j in span {
                for k in 0..256 {
                    vec[k] += hidden[(offset + j) * 256 + k] / n;
                }
            }
            vectors.push(vec);
        }
        Ok(Encoded {
            start: s.morpheme_start,
            vectors,
            cls: hidden[..256].try_into().unwrap(),
        })
    }

    pub(super) fn score(
        &mut self,
        enc: &Encoded,
        points: &[&DecisionPoint],
    ) -> Result<Vec<DecisionOutcome>> {
        let attachment = points[0].kind == DecisionKind::RepairAttachment;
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
                let start = data.len() / 512;
                rows.push((p, None, (start..start + heads.len()).collect::<Vec<_>>()));
                for head in heads {
                    data.extend(dep);
                    data.extend(head);
                }
            } else {
                let Some(slots) = p
                    .options
                    .iter()
                    .map(|v| self.slots.get(v.global_slot_key.as_ref()?).copied())
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let head = match p.head_morpheme_range {
                    Some(r) => match enc.pool(r) {
                        Some(v) => v,
                        None => continue,
                    },
                    None => enc.cls,
                };
                let row_idx = rows.len();
                rows.push((p, Some(row_idx), slots));
                data.extend(dep);
                data.extend(head);
                data.extend((0..256).map(|i| dep[i] * head[i]));
                data.extend(enc.cls);
            }
        }
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let (session, width) = if attachment {
            (&mut self.attachment, 512)
        } else {
            (&mut self.sense, 1024)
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
                let logit = |j: usize| {
                    if attachment || self.slot_biases.is_empty() {
                        logits[j]
                    } else {
                        logits[j] + self.slot_biases[j % cols]
                    }
                };
                let indices: Vec<usize> = match row_idx {
                    Some(ri) => slots.into_iter().map(|slot| ri * cols + slot).collect(),
                    None => slots,
                };
                // 仅取合法槽位，减去局部最大值后归一化。
                let max = indices
                    .iter()
                    .map(|&j| logit(j))
                    .fold(f32::NEG_INFINITY, f32::max);
                let mut scores: Vec<_> = p
                    .options
                    .iter()
                    .zip(indices)
                    .map(|(v, j)| (v.option_id.clone(), ((logit(j) - max) / temperature).exp()))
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
}
