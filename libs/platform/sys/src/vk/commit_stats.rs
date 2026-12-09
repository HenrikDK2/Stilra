//! What commit-time staging reservations cost each texture, for the profiler's upload spans.
use std::collections::HashMap;

/// What the commits of one texture reserved since the stats were last taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitStats {
    pub bytes: u64,
    pub rects: u64,
    /// Reservations served by an idle pooled buffer.
    pub pool_hits: u64,
    /// Reservations that allocated a new staging buffer.
    pub pool_misses: u64,
}

#[derive(Default)]
pub(super) struct Ledger(HashMap<u32, CommitStats>);

impl Ledger {
    pub(super) fn reserved(&mut self, id: u32, bytes: usize, pooled: bool) {
        let stats = self.0.entry(id).or_default();
        stats.bytes += bytes as u64;
        stats.rects += 1;

        if pooled {
            stats.pool_hits += 1;
        } else {
            stats.pool_misses += 1;
        }
    }

    pub(super) fn take(&mut self, id: u32) -> CommitStats {
        self.0.remove(&id).unwrap_or_default()
    }
}
