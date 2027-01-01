//! Releases the wm's page-table entries for client SHM pools that went quiet,
//! and drops the CPU row-diff scratch buffer once CPU row-diffing goes idle.
//! The pool list itself is `wm_commit_model::warm`.

use crate::capture::IdlePagesReady as _;
#[cfg(feature = "unit-tests")]
use std::sync::Arc;
use stilra_sys::event::Timer;
#[cfg(feature = "unit-tests")]
use stilra_sys::memory::Mapping;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::MIN_DISCARD_BYTES;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::TRACKED_RESERVE;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::WarmPools;

use crate::commit::PixelStorage;
use crate::state::State;
pub(crate) use wm_commit_model::warm::PERIOD_NS;
pub(crate) use wm_commit_model::warm::TOKEN;

const _: () = assert!(TOKEN == crate::capture::IDLE_PAGES + 1);

/// `State` operations of this module.
pub(crate) trait ShmWarmStateOps {
    /// End of a loop turn: retire abandoned pools and time the release of quiet ones.
    fn settle_shm(&mut self);

    /// A timer that releases idle pages fired: quiet SHM pools here, or the capture
    /// targets' (`capture::IDLE_PAGES`). The main loop matches the two as one range.
    fn idle_pages(&mut self, token: u64) -> std::io::Result<()>;
}

impl ShmWarmStateOps for State {
    fn settle_shm(&mut self) {
        self.shm.retirement.submit();

        if !self.shm.warm.armed
            && (stilra_sys::memory::take_pool_read() || self.shm.row_scratch_used)
        {
            self.arm_pool_release();
        }
    }

    fn idle_pages(&mut self, token: u64) -> std::io::Result<()> {
        if token == TOKEN {
            self.release_quiet_pools();
            return Ok(());
        }

        self.capture_idle_pages_ready()
    }
}

trait ShmWarmStateLocal {
    /// Sweeps quiet pools and drops `row_scratch` after one idle period without CPU row-diffing.
    /// Returns whether another sweep is needed.
    fn sweep_quiet_shm(&mut self) -> bool;

    fn release_quiet_pools(&mut self);

    fn arm_pool_release(&mut self);

    fn finish_arm_pool_release(&mut self, armed: std::io::Result<()>);
}

impl ShmWarmStateLocal for State {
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
