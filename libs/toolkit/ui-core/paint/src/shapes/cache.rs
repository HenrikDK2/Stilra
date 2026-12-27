//! Shared byte budget for retained rounded, stacked and arc coverage.

use super::{Mask, Rect};
use std::{collections::HashMap, ops::Deref};

/// A surface can keep its usual panel masks, but not every animation geometry.
/// This bounds retained coverage, not the current raster's working memory.
const BYTE_BUDGET: usize = 8 << 20;
const MAX_ENTRIES: usize = 512;
const MAX_STACKED: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MaskKey {
    Corners {
        width: i32,
        height: i32,
        radius: i32,
    },
    Rounded {
        width: i32,
        height: i32,
        radius: i32,
        ring: i32,
    },
    Stacked {
        size: (usize, usize),
        rows: [Rect; 3],
        radius: i32,
        ring: i32,
    },
    Arc {
        size: i32,
        width: i32,
        percent: u16,
    },
}

impl MaskKey {
    fn stacked(self) -> bool {
        matches!(self, Self::Stacked { .. })
    }
}

struct Entry {
    mask: Mask,
    used: u64,
}

/// A large mask is needed for this paint, but must not stay in the cache afterward.
pub enum Coverage<'a> {
    Cached(&'a Mask),
    Temporary(Box<Mask>),
}

impl Deref for Coverage<'_> {
    type Target = Mask;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Cached(mask) => mask,
            Self::Temporary(mask) => mask,
        }
    }
}

#[derive(Default)]
pub(super) struct MaskCache {
    entries: HashMap<MaskKey, Entry>,
    bytes: usize,
    stacked: usize,
    clock: u64,
}

impl MaskCache {
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
        self.bytes = 0;
        self.stacked = 0;
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn get_or_insert_with(
        &mut self,
        key: MaskKey,
        make: impl FnOnce() -> Mask,
    ) -> Coverage<'_> {
        self.clock += 1;

        if !self.entries.contains_key(&key) {
            let mask = make();
            let bytes = mask.pixels.capacity();

            if bytes > BYTE_BUDGET {
                return Coverage::Temporary(Box::new(mask));
            }

            if key.stacked() && self.stacked >= MAX_STACKED {
                self.evict(true);
            }

            while self.bytes + bytes > BYTE_BUDGET || self.entries.len() >= MAX_ENTRIES {
                self.evict(false);
            }

            self.bytes += bytes;
            self.stacked += usize::from(key.stacked());
            self.entries.insert(key, Entry { mask, used: 0 });
        }

        let entry = self.entries.get_mut(&key).expect("mask inserted");
        entry.used = self.clock;
        Coverage::Cached(&entry.mask)
    }

    fn evict(&mut self, only_stacked: bool) {
        let Some(key) = self
            .entries
            .iter()
            .filter(|(key, _)| !only_stacked || key.stacked())
            .min_by_key(|(_, entry)| entry.used)
            .map(|(&key, _)| key)
        else {
            return;
        };

        let entry = self.entries.remove(&key).expect("oldest entry exists");
        self.bytes -= entry.mask.pixels.capacity();
        self.stacked -= usize::from(key.stacked());
    }
}

#[cfg(test)]
mod tests;
