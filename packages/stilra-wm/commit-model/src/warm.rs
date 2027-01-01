//! Releases the wm's page-table entries for client SHM pools that went quiet.
//!
//! Reading a commit through the pool mapping leaves the client's pages in the wm's RSS
//! and PSS. While a client keeps committing they stay mapped, so no commit pays a
//! refault. One timer period after the first read, and each period while reads go on,
//! pools not read for a whole period are unmapped here; the file keeps its contents.

use std::sync::{Arc, Weak};

use stilra_sys::{event::Timer, memory::Mapping};

/// Epoll token of the pool release timer.
pub const TOKEN: u64 = 20;
/// A pool is released between one and two periods after its last read.
// PERF: Evict quiet client SHM page-table entries after 1–2 s instead of 3–6 s
// so one-shot and idle SHM windows drop compositor private PSS promptly while
// active >=1 Hz surfaces stay warm without refaults.
pub const PERIOD_NS: u64 = 1_000_000_000;
/// Small pools (panels, notifications, cursors) stay mapped to avoid periodic refaults.
pub const MIN_DISCARD_BYTES: usize = 1 << 20;
/// Keep a small allocation for ordinary pool turnover.
pub const TRACKED_RESERVE: usize = 32;

#[derive(Default)]
pub struct WarmPools {
    /// Every live pool mapping, and whether its pages may be resident here.
    pub pools: Vec<(Weak<Mapping>, bool)>,
    pub timer: Option<Timer>,
    pub armed: bool,
}

impl WarmPools {
    /// Mapped spans and the subset read since the last sweep. Neither is RSS;
    /// observing them must not consume read flags or retire a mapping.
    pub fn memory_spans(&self) -> (usize, usize) {
        self.pools
            .iter()
            .filter_map(|(pool, _)| pool.upgrade())
            .fold((0, 0), |(total, recent), map| {
                let bytes = map.mapped_bytes();
                (
                    total + bytes,
                    recent + if map.recently_read() { bytes } else { 0 },
                )
            })
    }

    #[inline]
    pub fn track(&mut self, map: &Arc<Mapping>) {
        // A pool that was never read does not arm the timer. Remove dead
        // mappings before growing the list even in those workloads.
        if self.pools.len() == self.pools.capacity() {
            self.pools.retain(|(pool, _)| pool.strong_count() != 0);
            // Leave headroom when most entries are live so a small amount of
            // churn after a large load cannot rescan the list on every pool.
            if self.pools.len() > self.pools.capacity() / 2 || self.pools.capacity() == 0 {
                self.pools.reserve(self.pools.len().max(TRACKED_RESERVE));
            }
        }
        self.pools.push((Arc::downgrade(map), false));
    }

    /// Unmaps pools not read since the previous sweep. Returns whether any pool is still
    /// warm, which needs another sweep.
    pub fn sweep(&mut self) -> bool {
        let mut warm = false;

        self.pools.retain_mut(|(pool, resident)| {
            let Some(map) = pool.upgrade() else {
                return false;
            };

            if map.mapped_bytes() < MIN_DISCARD_BYTES {
                map.take_read();
                *resident = false;
            } else if map.take_read() {
                *resident = true;
            } else if std::mem::take(resident) {
                map.discard_idle_pages();
            }

            warm |= *resident;
            true
        });

        if self.pools.capacity() > self.pools.len().max(TRACKED_RESERVE) * 4 {
            self.pools
                .shrink_to((self.pools.len() * 2).max(TRACKED_RESERVE));
        }

        warm
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests;
