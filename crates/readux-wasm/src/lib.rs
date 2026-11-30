//! `readux-wasm`：面向浏览器 Web Worker 的 WASM 绑定与 OPFS 零整包拷贝词典适配器。

pub mod engine;

#[cfg(target_arch = "wasm32")]
mod wasm_api {
    use crate::engine::WasmCoreEngine;
    use js_sys::{Function, Object, Reflect, Uint8Array};
    use readux_core::dictionary::kdict::{KdictBlockReader, MountedKdict};
    use readux_nlp::{model::Register, routing::RegisterPolicy};
    use serde::Serialize;
    use std::{
        io::{self, Read, Seek, SeekFrom},
        sync::Arc,
    };
    use wasm_bindgen::prelude::*;

    fn js_err<E: std::fmt::Display>(err: E) -> JsValue {
        JsValue::from_str(&err.to_string())
    }

    fn to_json_string<T: Serialize>(value: &T) -> Result<String, JsValue> {
        serde_json::to_string(value).map_err(js_err)
    }

    fn parse_register(name: &str) -> Result<Register, JsValue> {
        match name {
            "cwj" | "Cwj" | "CWJ" => Ok(Register::Cwj),
            "csj" | "Csj" | "CSJ" => Ok(Register::Csj),
            _ => Err(JsValue::from_str(&format!("未知语域：{name}"))),
        }
    }

    fn parse_policy(policy_json: Option<String>) -> Result<RegisterPolicy, JsValue> {
        match policy_json.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(RegisterPolicy::default()),
            Some(raw) => serde_json::from_str(raw).map_err(js_err),
        }
    }

    /// 供 `MountedKdict::parse_from_reader` 顺序扫描 OPFS `.kdict` 头部与块索引的 `Read + Seek` 适配器。
    /// 通过 JS 回调 `(offset: number, length: number) => Uint8Array` 按切片读取，避免把整本 100MB+ 词典拷入 WASM 内存。
    struct HostSliceReader {
        total_len: u64,
        pos: u64,
        read_fn: Function,
    }

    impl HostSliceReader {
        fn new(total_len: u64, read_fn: Function) -> Self {
            Self {
                total_len,
                pos: 0,
                read_fn,
            }
        }
    }

    impl Read for HostSliceReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.pos >= self.total_len || buf.is_empty() {
                return Ok(0);
            }
            let remaining = self.total_len - self.pos;
            let to_read = (buf.len() as u64).min(remaining) as u32;
            let val = self
                .read_fn
                .call2(
                    &JsValue::NULL,
                    &JsValue::from_f64(self.pos as f64),
                    &JsValue::from_f64(to_read as f64),
                )
                .map_err(|e| io::Error::other(format!("OPFS 回调读取失败：{e:?}")))?;
            let arr = Uint8Array::new(&val);
            let n = (arr.length() as usize).min(buf.len());
            arr.subarray(0, n as u32).copy_to(&mut buf[..n]);
            self.pos += n as u64;
            Ok(n)
        }
    }

    impl Seek for HostSliceReader {
        fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
            let next: i128 = match style {
                SeekFrom::Start(offset) => offset as i128,
                SeekFrom::End(delta) => (self.total_len as i128) + (delta as i128),
                SeekFrom::Current(delta) => (self.pos as i128) + (delta as i128),
            };
            if next < 0 {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "Seek 越界"));
            }
            self.pos = next as u64;
            Ok(self.pos)
        }
    }

    /// 供 `KdictEngine` 按需解压单个 `definition_block` 的 OPFS 回调读取器。
    struct OpfsBlockReader {
        read_block_fn: Function,
    }

    // WASM 单线程 Worker 环境安全标记。
    unsafe impl Send for OpfsBlockReader {}
    unsafe impl Sync for OpfsBlockReader {}

    impl KdictBlockReader for OpfsBlockReader {
        fn read_compressed_block(
            &self,
            bundle_id: &str,
            file_offset: u64,
            compressed_size: u32,
        ) -> Result<Vec<u8>, String> {
            let val = self
                .read_block_fn
                .call3(
                    &JsValue::NULL,
                    &JsValue::from_str(bundle_id),
                    &JsValue::from_f64(file_offset as f64),
                    &JsValue::from_f64(compressed_size as f64),
                )
                .map_err(|e| format!("OPFS 读取词典块失败：{e:?}"))?;
            let arr = Uint8Array::new(&val);
            let mut out = vec![0u8; arr.length() as usize];
            arr.copy_to(&mut out);
            Ok(out)
        }
    }

    #[wasm_bindgen]
    pub struct ReaduxWasm {
        inner: WasmCoreEngine,
    }

    #[wasm_bindgen]
    impl ReaduxWasm {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                inner: WasmCoreEngine::new(),
            }
        }

        pub fn status_json(&self) -> Result<String, JsValue> {
            to_json_string(&serde_json::json!({
                "unidic_cwj_loaded": self.inner.has_unidic(Register::Cwj),
                "unidic_csj_loaded": self.inner.has_unidic(Register::Csj),
                "mounted_dicts": self.inner.mounted_dict_names(),
            }))
        }

        pub fn load_unidic(
            &mut self,
            register: &str,
            bytes: &[u8],
            verify_digest: bool,
        ) -> Result<String, JsValue> {
            let reg = parse_register(register)?;
            let meta = self
                .inner
                .load_unidic_bytes(reg, bytes, verify_digest)
                .map_err(js_err)?;
            to_json_string(&meta)
        }

        pub fn mount_kdict_bytes(
            &mut self,
            bytes: &[u8],
            display_name_override: Option<String>,
        ) -> Result<String, JsValue> {
            let info = self
                .inner
                .mount_kdict_bytes(bytes.to_vec(), display_name_override.as_deref())
                .map_err(js_err)?;
            to_json_string(&info)
        }

        pub fn mount_kdict_opfs(
            &mut self,
            file_len: f64,
            read_slice_fn: Function,
            read_block_fn: Function,
            display_name_override: Option<String>,
            defer_rebuild: Option<bool>,
        ) -> Result<String, JsValue> {
            if !file_len.is_finite() || file_len < 0.0 {
                return Err(JsValue::from_str("词典文件长度无效"));
            }
            let mut slice_reader = std::io::BufReader::with_capacity(
                64 * 1024,
                HostSliceReader::new(file_len as u64, read_slice_fn),
            );
            let mounted =
                MountedKdict::parse_from_reader(&mut slice_reader, display_name_override.as_deref())
                    .map_err(js_err)?;
            let info = self
                .inner
                .mount_kdict_with_reader_opts(
                    mounted,
                    Arc::new(OpfsBlockReader { read_block_fn }),
                    defer_rebuild.unwrap_or(false),
                )
                .map_err(js_err)?;
            to_json_string(&info)
        }

        pub fn finalize_dict_mounts(&mut self) {
            self.inner.finalize_dict_mounts();
        }

        pub fn unmount_dict(&mut self, bundle_id: &str) -> Result<(), JsValue> {
            self.inner.unmount_dict(bundle_id).map_err(js_err)
        }

        pub fn unmount_all_dicts(&mut self) -> Result<(), JsValue> {
            self.inner.unmount_all_dicts().map_err(js_err)
        }

        /// 解析用户导入的 EPUB 字节流，返回 `{ metadataJson, resources: [{ href, mediaType, width, height, bytes }] }`。
        pub fn import_epub(&self, source_name: &str, bytes: &[u8]) -> Result<JsValue, JsValue> {
            let imported = self
                .inner
                .import_epub_bytes(source_name, bytes)
                .map_err(js_err)?;
            let metadata_json = to_json_string(&imported)?;
            let resources = js_sys::Array::new();
            for res in imported.resources {
                let obj = Object::new();
                Reflect::set(&obj, &"href".into(), &JsValue::from_str(&res.href))?;
                Reflect::set(&obj, &"mediaType".into(), &JsValue::from_str(&res.media_type))?;
                Reflect::set(
                    &obj,
                    &"width".into(),
                    &res.width.map(JsValue::from).unwrap_or(JsValue::NULL),
                )?;
                Reflect::set(
                    &obj,
                    &"height".into(),
                    &res.height.map(JsValue::from).unwrap_or(JsValue::NULL),
                )?;
                let arr = Uint8Array::from(res.bytes.as_slice());
                Reflect::set(&obj, &"bytes".into(), &arr)?;
                resources.push(&obj);
            }
            let out = Object::new();
            Reflect::set(&out, &"metadataJson".into(), &JsValue::from_str(&metadata_json))?;
            Reflect::set(&out, &"resources".into(), &resources)?;
            Ok(out.into())
        }

        pub fn compile_analysis_text(&self, markdown: &str) -> String {
            self.inner.compile_analysis_text(markdown)
        }

        pub fn plan_document(
            &self,
            document_id: Option<String>,
            analysis_text: &str,
            policy_json: Option<String>,
        ) -> Result<String, JsValue> {
            let policy = parse_policy(policy_json)?;
            let plan = self
                .inner
                .plan_document(document_id, analysis_text, policy);
            to_json_string(&plan)
        }

        pub fn compute_paragraph_fingerprints(&self, text: &str) -> Result<String, JsValue> {
            let fps = self.inner.compute_paragraph_fingerprints(text);
            to_json_string(&fps)
        }

        pub fn normalize_paragraph(&self, raw_para: &str) -> String {
            readux_core::fingerprint::normalize_paragraph_for_fingerprint(raw_para)
        }

        pub fn analyze_unit(
            &self,
            text: &str,
            policy_json: Option<String>,
            frozen_unidic_json: Option<String>,
            frozen_external_bytes: Option<Vec<u8>>,
            anchor_start: Option<u32>,
            anchor_end: Option<u32>,
        ) -> Result<String, JsValue> {
            let policy = parse_policy(policy_json)?;
            let anchor = match (anchor_start, anchor_end) {
                (Some(s), Some(e)) => Some([s as usize, e as usize]),
                _ => None,
            };
            let result = self
                .inner
                .analyze_unit(
                    text,
                    policy,
                    frozen_unidic_json.as_deref(),
                    frozen_external_bytes.as_deref(),
                    anchor,
                )
                .map_err(js_err)?;
            to_json_string(&result)
        }

        pub fn analyze_selection(
            &self,
            text: &str,
            policy_json: Option<String>,
        ) -> Result<String, JsValue> {
            let policy = parse_policy(policy_json)?;
            let doc = self.inner.analyze_selection(text, policy).map_err(js_err)?;
            to_json_string(&doc)
        }

        pub fn query_lookup_group(
            &self,
            group_json: &str,
            target_id: &str,
            selected_form: Option<String>,
        ) -> Result<String, JsValue> {
            let group: readux_core::dictionary::targets::LookupTargetGroup =
                serde_json::from_str(group_json).map_err(js_err)?;
            let lookup = self
                .inner
                .query_lookup_group(&group, target_id, selected_form.as_deref())
                .map_err(js_err)?;
            to_json_string(&lookup)
        }

        pub fn search(
            &self,
            word: &str,
            selected_form: Option<String>,
            priority_json: Option<String>,
        ) -> Result<String, JsValue> {
            let priority: Vec<String> = match priority_json.as_deref() {
                Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw).map_err(js_err)?,
                _ => Vec::new(),
            };
            let out = self.inner.search(word, selected_form.as_deref(), &priority);
            to_json_string(&out)
        }

        pub fn load_dict_entry(&self, entry_key: &str) -> Result<String, JsValue> {
            let entries = self.inner.load_dict_entry(entry_key).map_err(js_err)?;
            to_json_string(&entries)
        }
    }
}
