use std::{collections::HashMap, hash::Hash};

use super::Tile;

struct Entry {
    tile: Option<Tile>,
    used: u64,
}

/// Byte- and entry-bounded thumbnail LRU. An absent tile records a failed decode.
///
/// ```text
/// use stilra_image::thumbnail::TileCache;
/// let mut cache = TileCache::default();
/// cache.resize(10, 1024);
/// cache.insert("unsupported", None);
/// assert!(cache.touch("unsupported"));
/// assert!(cache.get("unsupported").is_none());
/// ```
pub struct TileCache<K> {
    entries: HashMap<K, Entry>,
    tick: u64,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl<K> Default for TileCache<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
            bytes: 0,
            max_entries: 0,
            max_bytes: 0,
        }
    }
}

impl<K: Copy + Eq + Hash> TileCache<K> {
    /// Retained decoded tile payload.
    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }

    pub fn resize(&mut self, max_entries: usize, max_bytes: usize) {
        self.max_entries = max_entries;
        self.max_bytes = max_bytes;
        self.evict();
    }

    pub fn get(&self, key: K) -> Option<&Tile> {
        self.entries.get(&key)?.tile.as_ref()
    }

    pub fn has_tiles(&self) -> bool {
        self.bytes != 0
    }

    pub fn touch(&mut self, key: K) -> bool {
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };

        self.tick += 1;
        entry.used = self.tick;

        true
    }

    /// Mark the current recency before touching the entries for a new view.
    pub fn recency(&self) -> u64 {
        self.tick
    }

    /// Discard decoded tiles outside the set touched since the mark. Return retained bytes.
    pub fn keep_touched_tiles(&mut self, since: u64) -> usize {
        self.entries.retain(|_, entry| {
            if let Some(tile) = &entry.tile
                && entry.used <= since
            {
                self.bytes -= tile.bytes();
                return false;
            }

            true
        });
        self.bytes
    }

    pub fn insert(&mut self, key: K, tile: Option<Tile>) {
        self.remove(key);
        self.tick += 1;
        self.bytes += tile.as_ref().map_or(0, Tile::bytes);
        self.entries.insert(
            key,
            Entry {
                tile,
                used: self.tick,
            },
        );
        self.evict();
    }

    pub fn remove(&mut self, key: K) {
        if let Some(tile) = self.entries.remove(&key).and_then(|entry| entry.tile) {
            self.bytes -= tile.bytes();
        }
    }

    fn evict(&mut self) {
        while self.entries.len() > self.max_entries || self.bytes > self.max_bytes {
            let (&key, _) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .unwrap();
            self.remove(key);
        }
    }
}
