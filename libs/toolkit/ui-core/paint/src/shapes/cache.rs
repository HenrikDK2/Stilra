//! Shared byte budget for retained rounded, stacked and arc coverage.

use super::{Mask, Rect};
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    ops::Deref,
};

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

/// Fast non-cryptographic hasher for internal bounded geometry keys (`MAX_ENTRIES = 512`).
#[derive(Default)]
struct MaskHasher(u64);

impl MaskHasher {
    const SEED: u64 = 0x517c_c1b7_2722_0a95;

    #[inline]
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::SEED);
    }
}

impl Hasher for MaskHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let (head, tail) = bytes.split_at(8);
            self.mix(u64::from_ne_bytes(head.try_into().expect("8 bytes")));
            bytes = tail;
        }

        if bytes.len() >= 4 {
            let (head, tail) = bytes.split_at(4);
            self.mix(u64::from(u32::from_ne_bytes(
                head.try_into().expect("4 bytes"),
            )));
            bytes = tail;
        }

        if bytes.len() >= 2 {
            let (head, tail) = bytes.split_at(2);
            self.mix(u64::from(u16::from_ne_bytes(
                head.try_into().expect("2 bytes"),
            )));
            bytes = tail;
        }

        if let Some(&byte) = bytes.first() {
            self.mix(u64::from(byte));
        }
    }

    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_u16(&mut self, value: u16) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_i32(&mut self, value: i32) {
        self.mix(u64::from(value as u32));
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
}

#[derive(Default)]
pub(super) struct MaskCache {
    entries: HashMap<MaskKey, Entry, BuildHasherDefault<MaskHasher>>,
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
            let entry = self.entries.entry(key).or_insert(Entry {
                mask,
                used: self.clock,
            });
            return Coverage::Cached(&entry.mask);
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
