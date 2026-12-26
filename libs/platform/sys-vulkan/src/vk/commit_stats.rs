//! What commit-time staging reservations cost each texture, for the profiler's upload spans.
use super::Uploads;
use std::collections::HashMap;

impl Uploads<'_> {
    /// Staged bytes, frame-staging pool hit/miss and pinned bytes of this frame's
    /// composition-time writes to texture `id`, since the last call.
    pub fn write_stats_take(&mut self, id: u32) -> CommitStats {
        self.canvas.commits.stats.take_frame(id)
    }
}

pub use stilra_sys_vulkan_api::vk::CommitStats;

/// Commit reservations live until their texture uploads; `frame` holds the composition-time
/// writes of the current frame only (cleared on rewind, so unobserved textures never pile up).
#[derive(Default)]
pub(super) struct Ledger {
    commits: HashMap<u32, CommitStats>,
    frame: HashMap<u32, CommitStats>,
}

impl Ledger {
    pub(super) fn reserved(&mut self, id: u32, bytes: usize, pooled: bool) {
        Self::add(self.commits.entry(id).or_default(), bytes, pooled);
    }

    /// A composition-time staged write; `pooled` when frame staging already had room.
    pub(super) fn written(&mut self, id: u32, bytes: usize, pooled: bool) {
        Self::add(self.frame.entry(id).or_default(), bytes, pooled);
    }

    pub(super) fn pinned(&mut self, id: u32, bytes: usize) {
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

    pub(super) fn take(&mut self, id: u32) -> CommitStats {
        self.commits.remove(&id).unwrap_or_default()
    }

    pub(super) fn take_frame(&mut self, id: u32) -> CommitStats {
        self.frame.remove(&id).unwrap_or_default()
    }

    pub(super) fn end_frame(&mut self) {
        self.frame.clear();
    }
}
