//! The times captures report, and the time the loop loses to their copies.
use super::Content;
use stilra_sys::{memory::pixel_lease_waits, time::monotonic_ns};

/// CLOCK_MONOTONIC times of the last composed frame; 0 before the first.
#[derive(Default)]
pub(crate) struct Times {
    composed_ns: u64,
    /// When that frame reaches the screen, or its compose time where no refresh is known.
    shown_ns: u64,
    /// The refresh the frame being composed aims for; 0 when unknown.
    target_ns: u64,
    /// `pixel_lease_waits` when the trace last heard of it.
    lease_waits: (u64, u64),
}

impl Times {
    /// The frame composed next is to reach the screen at `ns`; 0 when that is unknown.
    pub(crate) fn aims_for(&mut self, ns: u64) {
        self.target_ns = ns;
    }

    /// A frame that captures follow is being composed.
    pub(super) fn composed(&mut self) {
        self.composed_ns = monotonic_ns();
        self.shown_ns = std::mem::take(&mut self.target_ns).max(self.composed_ns);
    }

    /// The presentation time of a screen copy of `content`.
    pub(super) fn shown(&self, content: Content, moved_ns: u64) -> u64 {
        let base = known(self.shown_ns);

        // Frames showing the cursor are at least as new as its last move.
        if matches!(content, Content::Output { cursor: true } | Content::Cursor) {
            base.max(moved_ns)
        } else {
            base
        }
    }

    /// The `pts` of a portal stream's frame: when its content was composed.
    pub(super) fn pts(&self, is_window: bool) -> u64 {
        known(if is_window { 0 } else { self.composed_ns })
    }

    /// Traces how long this thread stood still for copies that read pixels it wanted to write.
    pub(super) fn note_lease_waits(&mut self) {
        let now = pixel_lease_waits();
        let last = std::mem::replace(&mut self.lease_waits, now);

        if now != last {
            stilra_trace::profile::instant!(
                "pixel-lease-wait",
                [now.1 - last.1, now.0 - last.0, 0, 0]
            );
        }
    }

    /// When the last frame was composed and when it is shown.
    #[cfg(feature = "unit-tests")]
    pub(crate) fn last(&self) -> (u64, u64) {
        (self.composed_ns, self.shown_ns)
    }
}

/// `ns`, or now where nothing was composed yet.
fn known(ns: u64) -> u64 {
    if ns == 0 { monotonic_ns() } else { ns }
}
