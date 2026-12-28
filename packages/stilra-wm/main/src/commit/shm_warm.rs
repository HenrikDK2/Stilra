//! Releases the wm's page-table entries for client SHM pools that went quiet,
//! and drops the CPU row-diff scratch buffer once CPU row-diffing goes idle.
//!
//! Reading a commit through the pool mapping leaves the client's pages in the wm's RSS
//! and PSS. While a client keeps committing they stay mapped, so no commit pays a
//! refault. One timer period after the first read, and each period while reads go on,
//! pools not read for a whole period are unmapped here; the file keeps its contents.

use std::sync::{Arc, Weak};

use stilra_sys::{event::Timer, memory::Mapping};

use crate::commit::PixelStorage;
use crate::state::State;

pub(crate) const TOKEN: u64 = 20;
const _: () = assert!(TOKEN == crate::capture::IDLE_PAGES + 1);
/// A pool is released between one and two periods after its last read.
// PERF: Evict quiet client SHM page-table entries after 1–2 s instead of 3–6 s
// so one-shot and idle SHM windows drop compositor private PSS promptly while
// active >=1 Hz surfaces stay warm without refaults.
const PERIOD_NS: u64 = 1_000_000_000;
/// Small pools (panels, notifications, cursors) stay mapped to avoid periodic refaults.
const MIN_DISCARD_BYTES: usize = 1 << 20;
/// Keep a small allocation for ordinary pool turnover.
const TRACKED_RESERVE: usize = 32;

#[derive(Default)]
pub(crate) struct WarmPools {
    /// Every live pool mapping, and whether its pages may be resident here.
    pools: Vec<(Weak<Mapping>, bool)>,
    timer: Option<Timer>,
    armed: bool,
}

impl WarmPools {
    /// Mapped spans and the subset read since the last sweep. Neither is RSS;
    /// observing them must not consume read flags or retire a mapping.
    pub(crate) fn memory_spans(&self) -> (usize, usize) {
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

    pub(crate) fn track(&mut self, map: &Arc<Mapping>) {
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
    fn sweep(&mut self) -> bool {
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

impl State {
    /// End of a loop turn: retire abandoned pools and time the release of quiet ones.
    pub(crate) fn settle_shm(&mut self) {
        self.shm.retirement.submit();

        if !self.shm.warm.armed
            && (stilra_sys::memory::take_pool_read() || self.shm.row_scratch_used)
        {
            self.arm_pool_release();
        }
    }

    /// A timer that releases idle pages fired: quiet SHM pools here, or the capture
    /// targets' (`capture::IDLE_PAGES`). The main loop matches the two as one range.
    pub(crate) fn idle_pages(&mut self, token: u64) -> std::io::Result<()> {
        if token == TOKEN {
            self.release_quiet_pools();
            return Ok(());
        }

        self.capture_idle_pages_ready()
    }

    /// Sweeps quiet pools and drops `row_scratch` after one idle period without CPU row-diffing.
    /// Returns whether another sweep is needed.
    fn sweep_quiet_shm(&mut self) -> bool {
        let warm_pools = self.shm.warm.sweep();
        let scratch_active = if std::mem::take(&mut self.shm.row_scratch_used) {
            !self.shm.row_scratch.is_empty()
        } else {
            if !self.shm.row_scratch.is_empty() {
                self.shm.row_scratch = PixelStorage::default();
            }
            false
        };

        warm_pools || scratch_active
    }

    fn release_quiet_pools(&mut self) {
        let warm = &mut self.shm.warm;
        warm.armed = false;

        if let Some(timer) = &warm.timer
            && let Err(error) = timer.consume_shared()
        {
            stilra_log::warn!("shm", "cannot read the pool release timer: {error}");
        }

        // Reads during the period are counted by the sweep, not by the next turn.
        stilra_sys::memory::take_pool_read();

        if self.sweep_quiet_shm() {
            self.arm_pool_release();
        }
    }

    fn arm_pool_release(&mut self) {
        let warm = &mut self.shm.warm;

        let armed = match &warm.timer {
            Some(timer) => timer.set(PERIOD_NS),
            None => Timer::registered(&self.sync.poll, TOKEN).and_then(|timer| {
                timer.set(PERIOD_NS)?;
                warm.timer = Some(timer);
                Ok(())
            }),
        };

        self.finish_arm_pool_release(armed);
    }

    fn finish_arm_pool_release(&mut self, armed: std::io::Result<()>) {
        match armed {
            Ok(()) => self.shm.warm.armed = true,
            // Pools stay mapped, as before this release existed; consume the row-scratch
            // trigger too so quiet turns do not retry and spam warnings.
            Err(error) => {
                self.shm.row_scratch_used = false;
                stilra_log::warn!("shm", "cannot time the pool release: {error}");
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
