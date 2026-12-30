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

    fn serialize_imported_book_js(
        imported: readux_core::import::ImportedEpub,
    ) -> Result<JsValue, JsValue> {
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

    /// 供 `MountedKdict::parse_from_reader` 扫描 OPFS `.kdict` 头部与块索引的 `Read + Seek` 适配器。
    /// 直接按需读取精确字节长度（不套 `BufReader`），避免扫描块表时因 `Seek` 导致 64KiB 预读全部丢弃。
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
            // 单次跨 JS 边界读取上限 4 MiB，减少大 metadata 流的回调次数。
            let to_read = (buf.len() as u64).min(remaining).min(4 * 1024 * 1024) as u32;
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
            readux_pack_embedded::ensure_registered();
            Self {
                inner: WasmCoreEngine::new(),
            }
        }

        pub fn status_json(&self) -> Result<String, JsValue> {
            to_json_string(&serde_json::json!({
                "unidic_cwj_loaded": self.inner.has_unidic(Register::Cwj),
                "unidic_csj_loaded": self.inner.has_unidic(Register::Csj),
                "mounted_dicts": self.inner.mounted_dict_names(),
                "knowledge_pack": readux_core::knowledge_pack::active_pack_summary(),
                "section_digests": readux_core::knowledge_pack::active_section_digests(),
            }))
        }

        /// 从标准 ZIP `.rkpack` 字节流装载运行期语言知识包（校验 ABI、签名与分段 SHA-256）。
        pub fn load_knowledge_pack(&self, bytes: &[u8]) -> Result<String, JsValue> {
            let summary = readux_core::knowledge_pack::install_knowledge_pack_bytes(
                bytes.to_vec(),
                readux_core::readux_pack::VerifyPolicy::AllowUnsignedCustom,
                "wasm_loaded",
                None,
            )
            .map_err(|e| JsValue::from_str(&e))?;
            to_json_string(&serde_json::json!({
                "summary": summary,
                "section_digests": readux_core::knowledge_pack::active_section_digests(),
            }))
        }

        /// 恢复为内嵌基线语言知识包并返回状态与前端展示水合包 JSON。
        pub fn reset_knowledge_pack_to_default(&self) -> Result<String, JsValue> {
            let summary = readux_core::knowledge_pack::reset_to_default_knowledge_pack()
                .map_err(|e| JsValue::from_str(&e))?;
            let frontend_bundle_json =
                readux_core::knowledge_pack::export_frontend_knowledge_bundle_json()
                    .map_err(|e| JsValue::from_str(&e))?;
            to_json_string(&serde_json::json!({
                "summary": summary,
                "section_digests": readux_core::knowledge_pack::active_section_digests(),
                "frontendBundleJson": frontend_bundle_json,
            }))
        }

        /// 导出当前已装载知识包的前端展示段水合 JSON（`l9_entries` + `morphology_frontend` + `grammar_frontend`）。
        pub fn export_frontend_knowledge_bundle(&self) -> Result<String, JsValue> {
            readux_core::knowledge_pack::export_frontend_knowledge_bundle_json()
                .map_err(|e| JsValue::from_str(&e))
        }

        /// 返回当前知识包正交分段摘要 JSON（供浏览器 IndexedDB 缓存键使用）。
        pub fn knowledge_pack_digests_json(&self) -> Result<String, JsValue> {
            to_json_string(&readux_core::knowledge_pack::active_section_digests())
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

        pub fn unload_unidic(&mut self, register: Option<String>) -> Result<(), JsValue> {
            let reg = match register.as_deref() {
                Some(name) if !name.trim().is_empty() => Some(parse_register(name)?),
                _ => None,
            };
            self.inner.unload_unidic(reg);
            Ok(())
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
            let mut slice_reader = HostSliceReader::new(file_len as u64, read_slice_fn);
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

        /// 从 OPFS 二进制索引快照（`.kidx.bin`）秒级恢复已挂载词典索引，跳过 Zlib 解压与哈希表构建。
        pub fn mount_kdict_opfs_cached(
            &mut self,
            cache_bytes: &[u8],
            expected_signature: &str,
            read_block_fn: Function,
            display_name_override: Option<String>,
            defer_rebuild: Option<bool>,
        ) -> Result<String, JsValue> {
            let mounted = MountedKdict::from_index_cache_bytes(
                cache_bytes,
                expected_signature,
                display_name_override.as_deref(),
            )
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

        /// 导出指定已挂载词典的紧凑二进制索引快照（`.kidx.bin`），用于持久化至 OPFS。
        pub fn export_kdict_index_cache(
            &self,
            bundle_id: &str,
            source_signature: &str,
        ) -> Result<Uint8Array, JsValue> {
            let bytes = self
                .inner
                .export_mounted_kdict_cache_bytes(bundle_id, source_signature)
                .map_err(js_err)?;
            Ok(Uint8Array::from(bytes.as_slice()))
        }

        pub fn finalize_dict_mounts(&mut self) {
            self.inner.finalize_dict_mounts();
        }

        /// 使用可选的预加载 `exact-index.v1.bin` 完成联合词典挂载，返回是否命中缓存。
        pub fn finalize_dict_mounts_with_exact_index(
            &mut self,
            exact_index_bytes: Option<Vec<u8>>,
            expected_signature: Option<String>,
        ) -> bool {
            self.inner.finalize_dict_mounts_with_exact_index(
                exact_index_bytes.as_deref(),
                expected_signature.as_deref(),
            )
        }

        pub fn export_exact_index(&self, signature: &str) -> Option<Uint8Array> {
            self.inner
                .export_exact_index_bytes(signature)
                .map(|bytes| Uint8Array::from(bytes.as_slice()))
        }

        pub fn load_target_meta_warm(
            &self,
            bytes: &[u8],
            expected_signature: &str,
        ) -> Result<u32, JsValue> {
            self.inner
                .load_target_meta_warm_bytes(bytes, expected_signature)
                .map(|n| n as u32)
                .map_err(js_err)
        }

        pub fn export_target_meta_warm(
            &self,
            signature: &str,
            max_entries: Option<u32>,
        ) -> Result<Uint8Array, JsValue> {
            let bytes = self
                .inner
                .export_target_meta_warm_bytes(signature, max_entries.map(|n| n as usize))
                .map_err(js_err)?;
            Ok(Uint8Array::from(bytes.as_slice()))
        }

        pub fn dirty_target_meta_inserts(&self) -> u32 {
            self.inner.dirty_target_meta_inserts() as u32
        }

        pub fn trim_dict_caches(&self, max_blocks: u32) {
            self.inner.trim_dict_caches(max_blocks as usize);
        }

        /// Dict Worker 专用：批量解析词形元数据并返回紧凑 MessagePack 字节流。
        pub fn resolve_target_meta_batch(&self, words_json: &str) -> Result<Uint8Array, JsValue> {
            let words: Vec<String> = serde_json::from_str(words_json).map_err(js_err)?;
            let bytes = self
                .inner
                .resolve_target_meta_batch_bytes(&words)
                .map_err(js_err)?;
            Ok(Uint8Array::from(bytes.as_slice()))
        }

        /// Analysis Worker 专用：配置轻量 `ExactExistenceIndex`，不挂载任何 `.kdict`。
        pub fn configure_light_target_source(
            &mut self,
            dict_names_json: &str,
            exact_index_bytes: Option<Vec<u8>>,
            expected_signature: Option<String>,
        ) -> Result<u32, JsValue> {
            let dict_names: Vec<String> = serde_json::from_str(dict_names_json).map_err(js_err)?;
            self.inner
                .configure_light_target_source(
                    dict_names,
                    exact_index_bytes.as_deref(),
                    expected_signature.as_deref(),
                )
                .map(|n| n as u32)
                .map_err(js_err)
        }

        pub fn load_light_target_meta_warm(
            &self,
            bytes: &[u8],
            expected_signature: &str,
        ) -> Result<u32, JsValue> {
            self.inner
                .load_light_target_meta_warm_bytes(bytes, expected_signature)
                .map(|n| n as u32)
                .map_err(js_err)
        }

        pub fn import_light_target_meta_batch(&self, bytes: &[u8]) -> Result<u32, JsValue> {
            self.inner
                .import_light_target_meta_batch_bytes(bytes)
                .map(|n| n as u32)
                .map_err(js_err)
        }

        pub fn unmount_dict(&mut self, bundle_id: &str) -> Result<(), JsValue> {
            self.inner.unmount_dict(bundle_id).map_err(js_err)
        }

        pub fn unmount_all_dicts(&mut self) -> Result<(), JsValue> {
            self.inner.unmount_all_dicts().map_err(js_err)
        }

        /// 解析用户导入的任意电子书或文本字节流（EPUB / MOBI / AZW3 / AZW / PRC / FB2 / HTML / MD / TXT），
        /// 返回 `{ metadataJson, resources: [{ href, mediaType, width, height, bytes }] }`。
        pub fn import_book(&self, source_name: &str, bytes: &[u8]) -> Result<JsValue, JsValue> {
            let imported = self
                .inner
                .import_book_bytes(source_name, bytes)
                .map_err(js_err)?;
            serialize_imported_book_js(imported)
        }

        /// 解析用户导入的 EPUB 字节流，返回 `{ metadataJson, resources: [{ href, mediaType, width, height, bytes }] }`。
        pub fn import_epub(&self, source_name: &str, bytes: &[u8]) -> Result<JsValue, JsValue> {
            let imported = self
                .inner
                .import_epub_bytes(source_name, bytes)
                .map_err(js_err)?;
            serialize_imported_book_js(imported)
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

        pub fn open_plan(
            &mut self,
            document_id: Option<String>,
            analysis_text: &str,
            policy_json: Option<String>,
        ) -> Result<String, JsValue> {
            let policy = parse_policy(policy_json)?;
            let bundle = self
                .inner
                .open_plan(document_id, analysis_text, policy)
                .map_err(js_err)?;
            to_json_string(&bundle)
        }

        pub fn close_plan(&mut self, plan_handle: &str) {
            self.inner.close_plan(plan_handle);
        }

        /// 两阶段单元分析：热态直出 `{"status":"ready","bundle":...}`；冷态返回 `{"status":"need_meta","token":...,"missing_words":[...]}`。
        pub fn begin_plan_unit_analysis(
            &mut self,
            plan_handle: &str,
            unit_index: usize,
            frozen_unidic_bytes: Option<Vec<u8>>,
            frozen_external_bytes: Option<Vec<u8>>,
            fallback_unidic_json: Option<String>,
        ) -> Result<String, JsValue> {
            let step = self
                .inner
                .begin_plan_unit_analysis(
                    plan_handle,
                    unit_index,
                    frozen_unidic_bytes.as_deref(),
                    frozen_external_bytes.as_deref(),
                    fallback_unidic_json.as_deref(),
                )
                .map_err(js_err)?;
            to_json_string(&step)
        }

        pub fn finish_plan_unit_analysis(
            &mut self,
            token: f64,
            meta_batch_bytes: Option<Vec<u8>>,
        ) -> Result<String, JsValue> {
            if !token.is_finite() || token < 0.0 {
                return Err(JsValue::from_str("分析令牌无效"));
            }
            let bundle = self
                .inner
                .finish_plan_unit_analysis(token as u64, meta_batch_bytes.as_deref())
                .map_err(js_err)?;
            to_json_string(&bundle)
        }

        pub fn analyze_plan_unit(
            &mut self,
            plan_handle: &str,
            unit_index: usize,
            frozen_unidic_bytes: Option<Vec<u8>>,
            frozen_external_bytes: Option<Vec<u8>>,
            fallback_unidic_json: Option<String>,
        ) -> Result<String, JsValue> {
            let result = self
                .inner
                .analyze_plan_unit(
                    plan_handle,
                    unit_index,
                    frozen_unidic_bytes.as_deref(),
                    frozen_external_bytes.as_deref(),
                    fallback_unidic_json.as_deref(),
                )
                .map_err(js_err)?;
            to_json_string(&result)
        }

        pub fn query_plan_unit_lookup(
            &self,
            plan_handle: &str,
            unit_index: usize,
            target_id: &str,
            selected_form: Option<String>,
            priority_json: Option<String>,
        ) -> Result<String, JsValue> {
            let priority: Vec<String> = match priority_json.as_deref() {
                Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw).map_err(js_err)?,
                _ => Vec::new(),
            };
            let lookup = self
                .inner
                .query_plan_unit_lookup_ordered(
                    plan_handle,
                    unit_index,
                    target_id,
                    selected_form.as_deref(),
                    &priority,
                )
                .map_err(js_err)?;
            to_json_string(&lookup)
        }

        pub fn query_target_lookup(
            &self,
            target_json: &str,
            selected_form: Option<String>,
            priority_json: Option<String>,
        ) -> Result<String, JsValue> {
            let target: readux_core::dictionary::targets::LookupTarget =
                serde_json::from_str(target_json).map_err(js_err)?;
            let priority: Vec<String> = match priority_json.as_deref() {
                Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw).map_err(js_err)?,
                _ => Vec::new(),
            };
            let lookup = self
                .inner
                .query_target_lookup(&target, selected_form.as_deref(), &priority)
                .map_err(js_err)?;
            to_json_string(&lookup)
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
