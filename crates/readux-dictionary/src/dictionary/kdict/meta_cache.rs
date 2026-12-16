//! `.kdict` 引擎使用的有界缓存与词形目标元数据热身快照。

use crate::dictionary::target_source::TargetMetaEntry;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::Arc;

const TARGET_META_WARM_MAGIC: &[u8; 8] = b"RDXTMW01";
const TARGET_META_WARM_VERSION: u32 = 1;

/// 均摊 O(1) 有界缓存（以代次标记替代 `VecDeque::iter().position()` 的 O(N) 扫描）。
pub(super) struct BoundedCache<K, V> {
    cap: usize,
    seq: u64,
    order: VecDeque<(K, u64)>,
    items: HashMap<K, (V, u64)>,
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> BoundedCache<K, V> {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            seq: 0,
            order: VecDeque::new(),
            items: HashMap::new(),
        }
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        let entry = self.items.get_mut(key)?;
        self.seq = self.seq.wrapping_add(1);
        entry.1 = self.seq;
        // 仅当队列未膨胀至 2 倍容量时记录刷新，均摊 O(1)。
        if self.order.len() < self.cap.saturating_mul(2) {
            self.order.push_back((key.clone(), self.seq));
        }
        Some(entry.0.clone())
    }

    pub fn insert(&mut self, key: K, val: V) {
        self.seq = self.seq.wrapping_add(1);
        let gen = self.seq;
        self.items.insert(key.clone(), (val, gen));
        self.order.push_back((key, gen));
        self.evict_to(self.cap);
    }

    pub fn evict_to(&mut self, max_items: usize) {
        while self.items.len() > max_items {
            let Some((candidate, gen)) = self.order.pop_front() else {
                // 极端情况下队列已耗尽，直接截断。
                if let Some(any_key) = self.items.keys().next().cloned() {
                    self.items.remove(&any_key);
                } else {
                    break;
                }
                continue;
            };
            let is_live = self
                .items
                .get(&candidate)
                .is_some_and(|(_, cur_gen)| *cur_gen == gen);
            if is_live {
                self.items.remove(&candidate);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct CachedEntryOccurrenceMeta {
    pub occurrence_suffix: String,
    pub lexical: bool,
    pub normalized_match_forms: Vec<String>,
    pub normalized_reading_lookup: Option<String>,
    pub normalized_reading_identity: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct TargetMetaWarmSnapshot {
    version: u32,
    signature: String,
    entries: Vec<(String, u32, Vec<TargetMetaEntry>)>,
}

/// 词形级 `TargetMetaEntry` 内存缓存（支持高频热身快照序列化与跨 Worker 增量同步）。
pub struct TargetMetaCache {
    cap: usize,
    entries: HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    hits: HashMap<String, u32>,
    order: VecDeque<String>,
    dirty_inserts: usize,
}

impl TargetMetaCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(64),
            entries: HashMap::with_capacity(4096),
            hits: HashMap::with_capacity(4096),
            order: VecDeque::with_capacity(4096),
            dirty_inserts: 0,
        }
    }

    #[inline]
    pub fn get(&mut self, key: &str) -> Option<Arc<Vec<TargetMetaEntry>>> {
        let value = self.entries.get(key)?.clone();
        if let Some(count) = self.hits.get_mut(key) {
            *count = count.saturating_add(1);
        }
        Some(value)
    }

    #[inline]
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn insert(&mut self, key: String, value: Arc<Vec<TargetMetaEntry>>, mark_dirty: bool) {
        if !self.entries.contains_key(&key) {
            self.order.push_back(key.clone());
            if mark_dirty {
                self.dirty_inserts += 1;
            }
        }
        self.entries.insert(key.clone(), value);
        *self.hits.entry(key).or_insert(0) += 1;
        while self.entries.len() > self.cap {
            if let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
                self.hits.remove(&expired);
            } else {
                break;
            }
        }
    }

    pub fn dirty_inserts(&self) -> usize {
        self.dirty_inserts
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.hits.clear();
        self.order.clear();
        self.dirty_inserts = 0;
    }

    /// 导出高频词热身快照（`RDXTMW01` + Gzip 压缩 MessagePack）。
    pub fn export_warm_bytes(
        &mut self,
        signature: &str,
        max_entries: usize,
    ) -> Result<Vec<u8>, String> {
        let mut ranked: Vec<(&String, u32, &Arc<Vec<TargetMetaEntry>>)> = self
            .entries
            .iter()
            .map(|(k, v)| (k, self.hits.get(k).copied().unwrap_or(1), v))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        ranked.truncate(max_entries.max(1));
        let entries = ranked
            .into_iter()
            .map(|(k, h, v)| (k.clone(), h, (**v).clone()))
            .collect();
        let snapshot = TargetMetaWarmSnapshot {
            version: TARGET_META_WARM_VERSION,
            signature: signature.to_string(),
            entries,
        };
        let raw = rmp_serde::to_vec(&snapshot).map_err(|e| format!("序列化热身快照失败：{e}"))?;
        let mut encoder = GzEncoder::new(Vec::with_capacity(raw.len() / 2 + 16), Compression::fast());
        encoder
            .write_all(&raw)
            .map_err(|e| format!("压缩热身快照失败：{e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("完成热身快照压缩失败：{e}"))?;
        let mut out = Vec::with_capacity(8 + compressed.len());
        out.extend_from_slice(TARGET_META_WARM_MAGIC);
        out.extend_from_slice(&compressed);
        self.dirty_inserts = 0;
        Ok(out)
    }

    /// 加载高频词热身快照，返回载入词条数。
    pub fn load_warm_bytes(
        &mut self,
        bytes: &[u8],
        expected_signature: &str,
    ) -> Result<usize, String> {
        if bytes.len() < 10 || &bytes[..8] != TARGET_META_WARM_MAGIC {
            return Err("热身快照魔数无效".into());
        }
        let mut decoder = GzDecoder::new(&bytes[8..]);
        let mut raw = Vec::new();
        decoder
            .read_to_end(&mut raw)
            .map_err(|e| format!("解压热身快照失败：{e}"))?;
        let snapshot: TargetMetaWarmSnapshot =
            rmp_serde::from_slice(&raw).map_err(|e| format!("解析热身快照失败：{e}"))?;
        if snapshot.version != TARGET_META_WARM_VERSION
            || snapshot.signature != expected_signature
        {
            return Err("热身快照版本或词典签名不匹配".into());
        }
        let mut loaded = 0usize;
        for (word, hit_count, list) in snapshot.entries {
            if self.entries.len() >= self.cap {
                break;
            }
            if !self.entries.contains_key(&word) {
                self.order.push_back(word.clone());
            }
            self.entries.insert(word.clone(), Arc::new(list));
            self.hits.insert(word, hit_count.max(1));
            loaded += 1;
        }
        Ok(loaded)
    }

    /// 编码一批词形元数据为紧凑 MessagePack 字节流，供跨 Worker 直连传输。
    pub fn encode_batch_bytes(
        batch: &HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    ) -> Result<Vec<u8>, String> {
        let items: Vec<(&str, &[TargetMetaEntry])> = batch
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        rmp_serde::to_vec(&items).map_err(|e| format!("编码元数据批次失败：{e}"))
    }

    /// 将跨 Worker 传回的 MessagePack 批次导入本地缓存。
    pub fn import_batch_bytes(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let items: Vec<(String, Vec<TargetMetaEntry>)> =
            rmp_serde::from_slice(bytes).map_err(|e| format!("解码元数据批次失败：{e}"))?;
        let count = items.len();
        for (word, list) in items {
            self.insert(word, Arc::new(list), false);
        }
        Ok(count)
    }
}
