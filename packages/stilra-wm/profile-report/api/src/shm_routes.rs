//! Failed shm GPU-import attempts, counted per (step, errno) with the buffer's size, format
//! and the Vulkan driver. Counting only: the import path decides nothing from this table.
use std::{collections::BTreeMap, sync::Mutex};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub step: &'static str,
    pub errno: u16,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub format: &'static str,
    pub driver: String,
}

static TABLE: Mutex<BTreeMap<Key, u64>> = Mutex::new(BTreeMap::new());

/// Distinct rows kept; further new keys are not counted.
const MAX_ROWS: usize = 512;

fn table() -> std::sync::MutexGuard<'static, BTreeMap<Key, u64>> {
    TABLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Clear failure counts when a new recording starts.
pub fn reset() {
    table().clear();
}

/// Counts one failure.
pub fn record(key: Key) {
    let mut table = table();
    if table.len() < MAX_ROWS || table.contains_key(&key) {
        *table.entry(key).or_insert(0) += 1;
    }
}

/// The counted rows, ordered by key.
pub fn rows() -> Vec<(Key, u64)> {
    table()
        .iter()
        .map(|(key, count)| (key.clone(), *count))
        .collect()
}
