//! What commit-time staging reservations cost each texture, for the profiler's upload spans.
use std::collections::HashMap;

pub use stilra_sys_vulkan_api::vk::CommitStats;

/// Commit reservations live until their texture uploads; `frame` holds the composition-time
/// writes of the current frame only (cleared on rewind, so unobserved textures never pile up).
#[derive(Default)]
pub struct Ledger {
    commits: HashMap<u32, CommitStats>,
    frame: HashMap<u32, CommitStats>,
}

impl Ledger {
    pub fn reserved(&mut self, id: u32, bytes: usize, pooled: bool) {
        Self::add(self.commits.entry(id).or_default(), bytes, pooled);
    }

    /// A composition-time staged write; `pooled` when frame staging already had room.
    pub fn written(&mut self, id: u32, bytes: usize, pooled: bool) {
        Self::add(self.frame.entry(id).or_default(), bytes, pooled);
    }

    pub fn pinned(&mut self, id: u32, bytes: usize) {
        let stats = self.frame.entry(id).or_default();
        stats.pinned_bytes += bytes as u64;
        stats.rects += 1;
    }

    fn add(stats: &mut CommitStats, bytes: usize, pooled: bool) {
        stats.bytes += bytes as u64;
        stats.rects += 1;

        if pooled {
            stats.pool_hits += 1;
        } else {
            stats.pool_misses += 1;
        }
    }

    pub fn take(&mut self, id: u32) -> CommitStats {
        self.commits.remove(&id).unwrap_or_default()
    }

    pub fn take_frame(&mut self, id: u32) -> CommitStats {
        self.frame.remove(&id).unwrap_or_default()
    }

    pub fn end_frame(&mut self) {
        self.frame.clear();
    }
}
