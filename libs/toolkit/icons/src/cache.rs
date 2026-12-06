//! Bounded cache of scaled icon rasters, one entry per icon, size and scale.

use super::load::Raster;

/// Retained pixel bytes above which least recently used rasters are dropped.
const MAX_BYTES: usize = 4 << 20;
/// Entries, including icons known to be missing, above which old ones are dropped.
const MAX_ENTRIES: usize = 128;

/// What identifies a raster: application, logical size and output scale.
#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    pub app_id: String,
    pub size: u32,
    pub scale: u32,
}

struct Entry {
    key: Key,
    /// `None` records that no icon was found, so the lookup is not repeated.
    raster: Option<Raster>,
    last_used: u64,
}

#[derive(Default)]
pub struct Cache {
    entries: Vec<Entry>,
    bytes: usize,
    clock: u64,
}

pub enum Lookup<'a> {
    Hit(&'a Raster),
    Missing,
    Unknown,
}

impl Cache {
    pub fn remove(&mut self, app_id: &str) {
        self.entries.retain(|entry| {
            if entry.key.app_id != app_id {
                return true;
            }

            self.bytes -= entry.raster.as_ref().map_or(0, Raster::bytes);
            false
        });
    }

    pub fn get(&mut self, app_id: &str, size: u32, scale: u32) -> Lookup<'_> {
        self.clock += 1;
        let clock = self.clock;
        let found = self.entries.iter_mut().find(|entry| {
            entry.key.size == size && entry.key.scale == scale && entry.key.app_id == app_id
        });

        match found {
            Some(entry) => {
                entry.last_used = clock;

                entry.raster.as_ref().map_or(Lookup::Missing, Lookup::Hit)
            }
            None => Lookup::Unknown,
        }
    }

    pub fn insert(&mut self, key: Key, raster: Option<Raster>) {
        self.clock += 1;
        self.bytes += raster.as_ref().map_or(0, Raster::bytes);
        self.entries.push(Entry {
            key,
            raster,
            last_used: self.clock,
        });

        while (self.bytes > MAX_BYTES || self.entries.len() > MAX_ENTRIES) && self.entries.len() > 1
        {
            self.evict_oldest();
        }
    }

    fn evict_oldest(&mut self) {
        let Some(index) = self
            .entries
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(index, _)| index)
        else {
            return;
        };

        let entry = self.entries.swap_remove(index);
        self.bytes -= entry.raster.as_ref().map_or(0, Raster::bytes);
    }

    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}
