//! `.kdict` 引擎使用的均摊 O(1) 有界缓存（用于正文解压块与展示项缓存）。

use std::collections::{HashMap, VecDeque};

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
