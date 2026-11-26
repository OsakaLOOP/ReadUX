//! 分析产物按估算内存体积和条目数限制容量，避免写入时重复整包 JSON 序列化。
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

pub struct AnalysisCache<T> {
    entries: HashMap<String, (Arc<T>, usize)>,
    order: VecDeque<String>,
    bytes: usize,
    limit: usize,
}

impl<T> AnalysisCache<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            limit,
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn get(&mut self, key: &str) -> Option<Arc<T>> {
        let value = self.entries.get(key)?.0.clone();
        self.order.retain(|item| item != key);
        self.order.push_back(key.into());
        Some(value)
    }

    /// 按显式字节估算写入缓存，避免热路径中执行高开销的全量序列化。
    pub fn insert_sized(&mut self, key: String, value: Arc<T>, size: usize) {
        let size = size.max(64);
        if let Some((_, old)) = self.entries.remove(&key) {
            self.bytes -= old;
        }
        self.order.retain(|item| item != &key);
        self.bytes += size;
        self.entries.insert(key.clone(), (value, size));
        self.order.push_back(key);
        while (self.bytes > self.limit || self.entries.len() > 256) && self.entries.len() > 1 {
            let key = self.order.pop_front().unwrap();
            self.bytes -= self.entries.remove(&key).unwrap().1;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }
}
