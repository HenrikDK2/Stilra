//! A queued dma-buf commit that nothing observes is replaced by the next one.

use super::super::commit::{Commit, CopyState};
use super::*;

impl Commit {
    /// A commit that only swaps the buffer, with its damage and scale. Anything else
    /// it carries (callbacks, feedback, timing, a tree, or a state change) must still
    /// apply in order.
    fn replaceable(&self) -> bool {
        self.tree.is_none()
            && !self.roleless
            && !self.timing_blocked
            && !self.explicit
            && self.callbacks.is_empty()
            && self.presentation.is_empty()
            && self.shm_lease.is_none()
            && self.copy != CopyState::Ready
            && !self.timing.set
            && !self.timing.wait
            && self.timing.at.is_none()
            && self.drag_offset.is_none()
            && self.geometry.is_none()
            && self.hint.is_none()
            && self.blur.is_none()
            && self.alpha.is_none()
            && self.content.is_none()
            && self.color.description.is_preserved()
            && self.color.pending.is_none()
            && self.color.cached.is_none()
            && self.opaque.is_none()
            && matches!(self.input_region, crate::state::InputRegionUpdate::Preserve)
            && self.serial.is_none()
            && self
                .buffer
                .as_set()
                .is_some_and(|buffer| buffer.data::<Image>().is_some() && buffer.is_alive())
    }

    /// `next` leaves in place everything `self` would have left in place.
    fn superseded_by(&self, next: &Self) -> bool {
        next.tree.is_none()
            && !next.roleless
            && next.buffer.as_set().is_some()
            && next.scale == self.scale
            && next.limits.min == self.limits.min
            && next.limits.max == self.limits.max
            && next.layer == self.layer
    }
}

impl Pending {
    /// Merges `next` into the commit at the tail of the queue when that commit has
    /// not started and nothing it carries is observable. The superseded buffer is
    /// released at once; its damage joins the newer commit.
    pub(in crate::handlers::surface::linux_dmabuf) fn coalesce(
        &mut self,
        next: &mut Commit,
    ) -> bool {
        let busy = self.queue.len() == 1 && self.active_copy.is_some();

        if busy
            || !self
                .queue
                .back()
                .is_some_and(|tail| tail.replaceable() && tail.superseded_by(next))
        {
            return false;
        }

        let tail = self.queue.pop_back().expect("checked tail");
        stilra_trace::profile::instant!(
            "surface-superseded",
            [0, tail.profile_received_ns, next.profile_received_ns, 1]
        );
        next.damage.extend(tail.damage);

        if let Some(old) = tail.buffer.into_set() {
            old.release();
        }

        true
    }
}
