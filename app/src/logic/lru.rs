//! 带容量上限的 LRU 缓存与图标 data URL 复用（对应 `apps/src/lib/lru-cache.ts`
//! 与 `apps/src/lib/icon-data-url.ts`）。
//!
//! 条目按最久未使用到最新使用顺序存放；权重与条目数双重限制，`set` 刷新最近使用顺序，
//! `has` 不刷新。TS 的 `Map` 保序，这里用 `Vec` 维护顺序。
//! ponytail: 线性扫描，容量上限（图标 128 条、图片按字节）较小，需要更大容量再换索引表。

use std::sync::{Mutex, OnceLock};

pub struct LruCache<K, V> {
    entries: Vec<(K, V, f64)>,
    max_entries: usize,
    max_weight: f64,
    total_weight: f64,
}

impl<K: PartialEq, V> LruCache<K, V> {
    pub fn new(max_entries: usize) -> Self {
        Self::with_max_weight(max_entries, f64::INFINITY)
    }

    pub fn with_max_weight(max_entries: usize, max_weight: f64) -> Self {
        Self {
            entries: Vec::new(),
            max_entries,
            max_weight,
            total_weight: 0.0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn weight(&self) -> f64 {
        self.total_weight
    }

    pub fn has(&self, key: &K) -> bool {
        self.entries.iter().any(|(existing, _, _)| existing == key)
    }

    /// 命中后把条目移到最新端。
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let position = self
            .entries
            .iter()
            .position(|(existing, _, _)| existing == key)?;
        let entry = self.entries.remove(position);
        self.entries.push(entry);
        self.entries.last().map(|(_, value, _)| value)
    }

    pub fn set(&mut self, key: K, value: V) {
        self.set_weight(key, value, 0.0);
    }

    pub fn set_weight(&mut self, key: K, value: V, weight: f64) {
        let safe_weight = if weight.is_nan() {
            0.0
        } else {
            weight.max(0.0)
        };
        if let Some(position) = self
            .entries
            .iter()
            .position(|(existing, _, _)| existing == &key)
        {
            let (_, _, old_weight) = self.entries.remove(position);
            self.total_weight -= old_weight;
        }
        self.entries.push((key, value, safe_weight));
        self.total_weight += safe_weight;
        while self.entries.len() > self.max_entries || self.total_weight > self.max_weight {
            let (_, _, oldest_weight) = self.entries.remove(0);
            self.total_weight -= oldest_weight;
        }
    }

    pub fn delete(&mut self, key: &K) -> bool {
        let Some(position) = self
            .entries
            .iter()
            .position(|(existing, _, _)| existing == key)
        else {
            return false;
        };
        let (_, _, weight) = self.entries.remove(position);
        self.total_weight -= weight;
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_weight = 0.0;
    }
}

pub const MAX_ICON_ENTRIES: usize = 128;
pub const MAX_ICON_CHARS: f64 = (4 * 1024 * 1024) as f64;

fn icon_cache() -> &'static Mutex<LruCache<String, String>> {
    static CACHE: OnceLock<Mutex<LruCache<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::with_max_weight(MAX_ICON_ENTRIES, MAX_ICON_CHARS)))
}

/// 把 Rust 返回的 PNG base64 转成 data URL，并对相同 base64 复用结果。
pub fn app_icon_src(base64: Option<&str>) -> Option<String> {
    let base64 = base64.filter(|value| !value.is_empty())?;
    let mut cache = icon_cache()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if let Some(cached) = cache.get(&base64.to_owned()) {
        return Some(cached.clone());
    }
    let src = format!("data:image/png;base64,{base64}");
    let weight = (base64.len() + src.len()) as f64;
    cache.set_weight(base64.to_owned(), src.clone(), weight);
    Some(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_cache_evicts_by_entry_limit() {
        let mut cache = LruCache::new(2);
        cache.set("a", 1);
        cache.set("b", 2);
        assert_eq!(cache.get(&"a"), Some(&1));
        cache.set("c", 3);
        assert!(cache.has(&"a"));
        assert!(!cache.has(&"b"));
        assert!(cache.has(&"c"));
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn lru_cache_evicts_by_weight() {
        let mut cache = LruCache::with_max_weight(10, 5.0);
        cache.set_weight("a", "123", 3.0);
        cache.set_weight("b", "456", 3.0);
        assert!(!cache.has(&"a"));
        assert_eq!(cache.get(&"b").copied(), Some("456"));
        assert_eq!(cache.weight(), 3.0);
        assert!(cache.delete(&"b"));
        assert_eq!(cache.weight(), 0.0);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn app_icon_src_data_url_and_reuse() {
        assert_eq!(app_icon_src(None), None);
        assert_eq!(app_icon_src(Some("")), None);
        let first = app_icon_src(Some("QUJD"));
        assert_eq!(first.as_deref(), Some("data:image/png;base64,QUJD"));
        assert_eq!(app_icon_src(Some("QUJD")), first);
    }
}
