//! Remembers the last payload sent to each topic so that an unchanged value
//! is not published again.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Topic and payload are kept as 64 bit hashes: a collision only costs one
/// skipped publish, and the cache stays small however large the payloads are.
#[derive(Default)]
pub struct KeyValueDeduplicationCache {
    cache: HashMap<u64, u64>,
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

impl KeyValueDeduplicationCache {
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Stores the value and says whether it differs from the one stored before.
    pub fn update(&mut self, key: &str, value: &[u8]) -> bool {
        self.cache.insert(hash(key.as_bytes()), hash(value)) != Some(hash(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_changes_only() {
        let mut cache = KeyValueDeduplicationCache::default();
        assert!(cache.update("a", b"1"));
        assert!(!cache.update("a", b"1"));
        assert!(cache.update("a", b"2"));
        assert!(cache.update("b", b"2"));
        assert!(cache.update("a", b""));
        assert!(!cache.update("a", b""));
        cache.clear();
        assert!(cache.update("a", b""));
    }
}
