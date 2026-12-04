//! Scheduling transitions of a single activation: `do_node_prepare`,
//! `do_node_unprepare` (`src/pipewire/impl-node.c`) and
//! `trigger_target_v1` (`src/pipewire/private.h`).

use super::Activation;
use crate::Result;
use crate::abi::activation;
use crate::shm::SharedWords;

impl<M: SharedWords + ?Sized> Activation<'_, M> {
    /// `do_node_prepare`: marks the own node schedulable (`FINISHED`).
    /// Drain the own eventfd before.
    pub fn activate(&mut self) -> Result<()> {
        self.store_u32(activation::STATUS, activation::STATUS_FINISHED)
    }

    /// `do_node_unprepare`: marks the own node `INACTIVE`. Returns `true`
    /// when a cycle was in flight; then [`trigger`](Self::trigger) every
    /// target with the current time so the graph does not stall.
    pub fn deactivate(&mut self) -> Result<bool> {
        let old_status = self.swap_u32(activation::STATUS, activation::STATUS_INACTIVE)?;
        Ok(old_status <= activation::STATUS_AWAKE)
    }

    /// `trigger_target_v1`: decrements `pending`; when it reaches zero,
    /// moves the status `NOT_TRIGGERED -> TRIGGERED` and records
    /// `signal_time`. Returns `true` when the caller must write 1 to this
    /// target's eventfd. Requires `server_version >= 1` (see
    /// [`check_version`](Self::check_version)).
    pub fn trigger(&mut self, nsec: u64) -> Result<bool> {
        let old_pending = self.fetch_sub_u32(activation::STATE0_PENDING, 1)?;

        if old_pending != 1 {
            return Ok(false);
        }

        let triggered = self.compare_exchange_u32(
            activation::STATUS,
            activation::STATUS_NOT_TRIGGERED,
            activation::STATUS_TRIGGERED,
        )?;

        if triggered {
            self.store_u64(activation::SIGNAL_TIME, nsec)?;
        }

        Ok(triggered)
    }
}
