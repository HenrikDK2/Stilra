//! Graph cycles: publication of the queued frame, buffers the consumer
//! hands back, paced retries and keepalive resends.
//!
//! A cycle runs only when it can make progress: a publish the consumer
//! would refuse (last buffer not taken, no consumer linked) waits for a
//! retry one refresh period on, so an asynchronous consumer that finishes
//! its cycle at once never drives a busy loop.
use super::{
    session::{Buffers, Stream},
    slots::SlotState,
};

use stilra_pipewire::link::Wake;
use wm_portal_core::capture::{WmRequest, reason};

const NSEC_PER_SEC: u64 = 1_000_000_000;

/// The graph refused a cycle. Only `reclaim_cycle` arms a retry for it; the
/// other callers try again when something next publishes.
fn cycle_refused(error: &dyn std::fmt::Display) {
    stilra_log::warn!("app", "wm-portal: PipeWire cycle refused: {error}");
}

impl Stream {
    /// Publishes the queued frame with a driver cycle when this node
    /// drives, no cycle is in flight and the consumer took the last
    /// buffer; a follower publishes on wake. With every slot in the graph
    /// it runs an empty cycle instead, so the consumer can hand one back.
    pub(super) fn publish(&mut self, now_ns: u64) {
        let Some(node) = &mut self.node else {
            return;
        };

        if !node.is_driving() {
            // A cycle cut off by a driver change never completes.
            self.cycle_in_flight = false;
            return;
        }

        if !self.running || self.buffers != Buffers::Ready || self.cycle_in_flight {
            return;
        }

        // No consumer linked: a cycle would publish nothing.
        let Some(recycle) = node.recycle_state() else {
            return;
        };

        let Some(slot) = self.slots.queued() else {
            return self.reclaim_cycle(now_ns);
        };

        if recycle.has_data() {
            // The consumer has not taken the last buffer yet.
            self.retry_at
                .get_or_insert(now_ns + self.refresh_period_ns());
            return;
        }

        let outcome = node
            .driver_cycle(now_ns, Some(slot))
            .inspect_err(|error| cycle_refused(error));

        if let Ok(outcome) = outcome {
            self.cycle_in_flight = true;

            if outcome.published() {
                self.slots.published(slot, outcome.released());
                self.retry_at = None;

                // A cursor-only buffer is no picture: keepalive never resends it.
                if !self.pointer.published(slot) {
                    self.profile_published(slot);
                    self.last_published = Some(slot);
                    self.last_publish_ns = now_ns;
                }
            }
        }
    }

    /// Every slot is in the graph, so nothing can be armed until the
    /// consumer hands a buffer back, which it does only in a cycle. Runs
    /// an empty driver cycle, at most one per refresh period.
    fn reclaim_cycle(&mut self, now_ns: u64) {
        if !self.slots.all_in_graph() || self.retry_at.is_some_and(|at| at > now_ns) {
            return;
        }

        let Some(node) = &mut self.node else {
            return;
        };

        match node.driver_cycle(now_ns, None) {
            Ok(_) => self.cycle_in_flight = true,
            Err(error) => cycle_refused(&error),
        }

        self.retry_at = Some(now_ns + self.refresh_period_ns());
    }

    /// Frees the buffer the consumer handed back in its last cycle. The
    /// last published slot stays in the graph: the next publish releases
    /// it and the keepalive may resend it.
    fn take_returned(&mut self) {
        let Some(node) = &mut self.node else {
            return;
        };

        let Some(recycle) = node.recycle_state() else {
            return;
        };

        let handed_back = recycle.needs_data() && !recycle.has_data();

        if handed_back && self.last_published != Some(recycle.buffer_id) {
            self.slots.returned(recycle.buffer_id);
        }
    }

    /// The Transport eventfd fired: a driver cycle ended, or another
    /// driver woke this follower.
    pub fn cycle_ready(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        match node.on_cycle_wake(now_ns) {
            Ok(Wake::Completed) => {
                self.cycle_in_flight = false;
                self.take_returned();
                self.publish(now_ns);
            }
            Ok(Wake::Follower) => {
                // A driver cycle cut off by a driver change never completes.
                self.cycle_in_flight = false;
                self.take_returned();
                self.follower_publish(now_ns);
            }
            Ok(Wake::Spurious) => {}
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: PipeWire cycle failed: {error}");
                self.end(Some(reason::ERROR), requests);
            }
        }

        self.arm(now_ns, requests);
    }

    /// Another driver woke this node: publish the queued frame, if any.
    fn follower_publish(&mut self, now_ns: u64) {
        let Some(node) = &mut self.node else {
            return;
        };

        let queued = self
            .slots
            .queued()
            .filter(|_| self.running && self.buffers == Buffers::Ready);

        let outcome = node
            .follower_cycle(now_ns, queued)
            .inspect_err(|error| cycle_refused(error));

        if let Ok(Some(outcome)) = outcome
            && let Some(slot) = queued
            && outcome.published()
        {
            self.slots.published(slot, outcome.released());

            if !self.pointer.published(slot) {
                self.profile_published(slot);
                self.last_published = Some(slot);
                self.last_publish_ns = now_ns;
            }
        }
    }

    /// Retry, pacing or keepalive deadline passed.
    pub fn timer(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        if self.retry_at.is_some_and(|at| at <= now_ns) {
            self.retry_at = None;
            self.take_returned();
            self.publish(now_ns);
        }

        if self
            .keepalive_at()
            .is_some_and(|deadline| deadline <= now_ns)
        {
            self.resend(now_ns);
        }

        self.pointer_moved(now_ns);
        self.arm(now_ns, requests);
    }

    /// When the timer must fire for this stream, if at all.
    pub fn deadline(&mut self, now_ns: u64) -> Option<u64> {
        let live = self.running && self.buffers == Buffers::Ready;
        let pacing = (live && !self.slots.any_armed())
            .then(|| self.pacer.arm_at(now_ns))
            .flatten();

        [
            pacing,
            self.retry_at,
            self.keepalive_at(),
            self.pointer.deadline().filter(|_| live),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Policy keepalive: when the last frame goes out again if nothing
    /// new arrives, while the graph still holds it and no cycle runs.
    fn keepalive_at(&self) -> Option<u64> {
        let keepalive_ns = u64::from(self.offer.keepalive_ms) * 1_000_000 / self.time_scale;
        let idle = self.running
            && self.buffers == Buffers::Ready
            && !self.cycle_in_flight
            && self.slots.queued().is_none();

        if keepalive_ns == 0 || !idle || self.last_publish_ns == 0 {
            return None;
        }

        self.resend_slot()?;

        Some(self.last_publish_ns.saturating_add(keepalive_ns))
    }

    /// The last published frame, while the graph holds it.
    fn resend_slot(&self) -> Option<u32> {
        self.last_published
            .filter(|slot| self.slots.state(*slot) == Some(SlotState::InGraph))
    }

    /// Publishes the last frame once more.
    fn resend(&mut self, now_ns: u64) {
        let Some(slot) = self.resend_slot() else {
            return;
        };

        let Some(node) = &mut self.node else {
            return;
        };

        // Skipped or refused resends retry one interval on, never at once.
        self.last_publish_ns = now_ns;

        if !node.is_driving() {
            self.cycle_in_flight = false;
            return;
        }

        // In flight, no consumer linked, or the frame not yet taken.
        let taken = node.recycle_state().is_some_and(|state| !state.has_data());

        if self.cycle_in_flight || !taken {
            return;
        }

        match node.driver_cycle(now_ns, Some(slot)) {
            Ok(outcome) => {
                self.cycle_in_flight = true;

                if outcome.published() {
                    self.slots.published(slot, outcome.released());
                }
            }
            Err(error) => cycle_refused(&error),
        }
    }

    /// One refresh period of the shared output.
    fn refresh_period_ns(&self) -> u64 {
        let refresh_hz = self
            .resolved
            .as_ref()
            .map_or(1, |resolved| resolved.refresh_hz);

        NSEC_PER_SEC / u64::from(refresh_hz.max(1))
    }
}
