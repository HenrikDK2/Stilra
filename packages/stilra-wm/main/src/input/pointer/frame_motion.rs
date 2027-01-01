//! Held motion that leaves with a frame callback.
//!
//! A client that draws on frame callbacks reads the pointer position when it starts a frame.
//! Motion held by [`super::coalesce`] would reach it after that, in a wakeup of its own, so the
//! frame shows an older position. Sending it ahead of the callback saves both.

use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::coalesce::CoalesceStateParent as _;
use crate::state::{State, Surface};
use stilra_sys::time::monotonic_ns;
use wayland_server::Resource;

pub(crate) trait FrameMotionState {
    /// Sends the held motion if at least half its interval passed and its client is about to
    /// get one of the callbacks `sends` counts. Call before sending those callbacks.
    fn flush_motion_with_callbacks(&mut self, sends: impl Fn(&Surface) -> usize);
}

impl FrameMotionState for State {
    fn flush_motion_with_callbacks(&mut self, sends: impl Fn(&Surface) -> usize) {
        let Some((surface, last_ns)) = self.pointer.motion.held_since() else {
            return;
        };
        let interval = self.motion_interval();
        let now = monotonic_ns();

        if now.saturating_sub(last_ns) < interval / 2 {
            return;
        }

        let client = surface.client();
        let wakes = |other: &Surface| sends(other) > 0 && other.obj.client() == client;

        if client.is_none() || !self.surfaces.iter().any(wakes) {
            return;
        }

        // opt-switch: owner=lead since=2026-12-21
        if stilra_sys::opt!("motion-with-callbacks") {
            stilra_sys::opt_active!("motion-with-callbacks");
            self.flush_motion();
            // The next motion keeps its place, so a client gets no more events than before.
            self.pointer.motion.sent_at(now.max(last_ns + interval));
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
