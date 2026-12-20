//! Least-recently-used cache of rasterized glyphs, bounded by count and bytes.

use crate::{Bitmap, Face, bitmap::SUBPIXEL_STEPS};

use std::collections::HashMap;
use std::sync::Arc;

/// Most coverage bytes kept, so large or scaled text cannot grow the cache
/// past the budget the entry count implies for UI sizes.
const BYTE_BUDGET: usize = 1 << 20;

/// Everything that changes a rasterized glyph, apart from the font itself.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    /// Address of the font data; the entry holds the `Arc`, so it stays unique.
    font: usize,
    id: u16,
    /// Bit pattern of the pixel size, so equal sizes compare equal.
    px_bits: u32,
    weight: u16,
    quarter: u8,
    darken: bool,
}

struct Entry {
    font: Arc<crate::Bytes>,
    key: CacheKey,
    bitmap: Bitmap,
    /// `GlyphCache::clock` at the last hit; the smallest is evicted first.
    used: u64,
}

/// Each entry retains its font identity. Lookups hash; only an eviction
/// scans for the least recently used entry.
/// ```text
/// let cache = stilra_font::GlyphCache::new(256);
/// assert_eq!(cache.retained_bytes(), 0);
/// ```
pub struct GlyphCache {
    capacity: usize,
    entries: Vec<Entry>,
    index: HashMap<CacheKey, u32>,
    bytes: usize,
    clock: u64,
}

impl Bitmap {
    fn bytes(&self) -> usize {
        self.mask.pixels.capacity() + self.color.as_ref().map_or(0, |tile| tile.bytes())
    }
}

impl GlyphCache {
    /// Bytes reserved for cached coverage masks.
    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }

    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: Vec::new(),
            index: HashMap::new(),
            bytes: 0,
            clock: 0,
        }
    }

    /// Drop all cached glyph bitmaps and release their storage and font references.
    pub fn clear(&mut self) {
        // PERF: allow idle/hidden Text caches to drop up to 1 MiB of glyph masks and font refs.
        self.entries.clear();
        self.entries.shrink_to_fit();
        self.index.clear();
        self.index.shrink_to_fit();
        self.bytes = 0;
    }

    pub fn get(&mut self, face: &Face<'_>, id: u16, quarter: u8, darken: bool) -> Option<&Bitmap> {
        if self.capacity == 0 {
            return None;
        }

        let key = CacheKey {
            font: face.font.inner.data.as_ptr() as usize,
            id,
            px_bits: face.px.to_bits(),
            weight: face.weight,
            quarter: if face.font.inner.color.is_some() {
                0
            } else {
                quarter % SUBPIXEL_STEPS
            },
            darken,
        };

        self.clock += 1;

        let slot = match self.index.get(&key) {
            Some(&slot) => slot as usize,
            None => {
                let bitmap = face.raster(id, quarter, darken)?;
                let size = bitmap.bytes();

                while !self.entries.is_empty()
                    && (self.entries.len() >= self.capacity || self.bytes + size > BYTE_BUDGET)
                {
                    self.evict();
                }

                self.bytes += size;
                self.index.insert(key, self.entries.len() as u32);
                self.entries.push(Entry {
                    font: face.font.inner.data.clone(),
                    key,
                    bitmap,
                    used: 0,
                });
                self.entries.len() - 1
            }
        };

        let entry = &mut self.entries[slot];
        debug_assert_eq!(entry.font.as_ptr(), face.font.inner.data.as_ptr());
        entry.used = self.clock;

        Some(&entry.bitmap)
    }

    /// Removes the least recently used entry.
    fn evict(&mut self) {
        let Some(oldest) = (0..self.entries.len()).min_by_key(|&slot| self.entries[slot].used)
        else {
            return;
        };

        let entry = self.entries.swap_remove(oldest);
        self.index.remove(&entry.key);
        self.bytes -= entry.bitmap.bytes();

        if let Some(moved) = self.entries.get(oldest) {
            self.index.insert(moved.key, oldest as u32);
        }
    }
}
