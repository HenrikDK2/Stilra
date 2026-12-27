//! When the popups draw next. Card transitions follow frame callbacks; the remaining-time
//! bar alone steps on its own timer.

use std::time::Duration;
use stilra_wlclient::{
    FrameClock, FrameTicket, monotonic_ns,
    wayland_client::{Dispatch, QueueHandle, protocol::wl_callback::WlCallback},
};
use wayland_client::protocol::wl_surface::WlSurface;

/// Retry cadence while a paced frame waits on a buffer release, and the lost-callback
/// timeout of the remaining-time bar (hidden or occluded toasts get no callbacks).
const TICK_NS: u64 = 250_000_000;
/// The remaining-time bar steps at most this often (10 per second). Each step commit
/// costs the daemon two wakes: its timer and the compositor's buffer release.
const STEP_NS: u64 = 100_000_000;
/// A frame callback for a card transition that has not fired by now is presumed lost.
const FRAME_TIMEOUT_NS: u64 = 120_000_000;

#[derive(Default)]
pub struct Pacing {
    clock: FrameClock,
    /// Whether card transitions were running at the last update.
    pub running: bool,
    /// When the outstanding frame callback was requested.
    requested_ns: u64,
    /// When a repaint was last asked for.
    repainted_ns: u64,
    /// When the remaining-time bar is next due a step; `None` when no step is pending.
    step_ns: Option<u64>,
}

impl Pacing {
    /// Forgets everything about a hidden surface.
    pub fn reset(&mut self) {
        self.new_surface();
        self.running = false;
        self.repainted_ns = 0;
        self.step_ns = None;
    }

    /// No callback of the previous surface is awaited any more.
    pub fn new_surface(&mut self) {
        self.requested_ns = 0;
        self.clock.reset();
    }

    /// Whether the last requested frame callback has fired.
    pub fn ready(&self) -> bool {
        self.clock.ready()
    }

    pub fn request<D>(&mut self, surface: &WlSurface, queue: &QueueHandle<D>, now: u64)
    where
        D: Dispatch<WlCallback, FrameTicket> + 'static,
    {
        if self.clock.ready() {
            self.clock.request(surface, queue);
            self.requested_ns = now;
        }
    }

    pub fn repainted(&mut self) {
        self.repainted_ns = monotonic_ns();
    }

    /// Lost-callback timeout: short for card transitions, a bar tick for the bar alone.
    fn frame_timeout(&self) -> u64 {
        if self.running {
            FRAME_TIMEOUT_NS
        } else {
            TICK_NS
        }
    }

    pub fn give_up_lost_callback(&mut self, now: u64) {
        if !self.clock.ready() && now.saturating_sub(self.requested_ns) >= self.frame_timeout() {
            self.clock.reset();
        }
    }

    /// Next monotonic wakeup the view needs. Card transitions are paced by frame
    /// callbacks, so the timer only covers a lost callback (from when it was requested)
    /// or a declined paint (no released buffer yet). The countdown bar alone has no
    /// callback loop: it wakes when its next step is due, none while held or settled.
    /// Release and configure events wake the loop by themselves.
    pub fn wake(&self, animating: bool, ticking: bool) -> Option<u64> {
        if animating {
            if self.clock.ready() {
                Some(self.repainted_ns + TICK_NS)
            } else {
                Some(self.requested_ns + self.frame_timeout())
            }
        } else if ticking {
            self.step_ns
        } else {
            None
        }
    }

    /// Whether the countdown alone draws a step now; animation frames carry it otherwise.
    pub fn countdown_due(
        &mut self,
        now: u64,
        ticking: bool,
        animating: bool,
        relayout: bool,
    ) -> bool {
        if relayout || animating || !ticking {
            self.step_ns = None;
        }
        ticking && !animating && self.step_ns.is_none_or(|due| now >= due)
    }

    pub fn schedule_step(&mut self, now: u64, wait: Option<Duration>) {
        self.step_ns = wait.map(|wait| {
            (now + wait.as_nanos() as u64 + 1_000_000).max(self.repainted_ns + STEP_NS)
        });
    }
}

#[cfg(test)]
mod tests;
