//! Motion coalescing: `wl_pointer.motion` reaches a client at most once per half
//! refresh period. A 1000 Hz mouse otherwise wakes the hovered client about eight
//! times per 120 Hz frame for positions it never draws; Mutter compresses motion per
//! frame the same way (clutter motion event compression).
//!
//! The first motion on a surface or after a quiet interval goes out at once. Later ones within the
//! interval replace a single pending position, which a timer sends at the interval's
//! end. Every other pointer event (enter, leave, button, axis, frame) first flushes the
//! pending motion, so clients see the same event order with fewer intermediate
//! positions. Clients holding a relative pointer (games) get every motion: their
//! relative events share the absolute motion's frame.
//! A held motion also leaves early with a frame callback (`input/pointer/frame_motion.rs`).

use crate::state::State;
use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::WlSurface;

/// Poll token of the timer that sends a held motion.
pub(crate) const TOKEN: u64 = (1 << 57) + 20;

/// Bounds of the coalescing interval: never above 8 ms (a frame at 125 Hz), never
/// below 2 ms (the 500 Hz a fast output still draws).
const MIN_INTERVAL_NS: u64 = 2_000_000;
const MAX_INTERVAL_NS: u64 = 8_000_000;

#[derive(Default)]
pub(crate) struct Coalesce {
    held: Option<Held>,
    /// Monotonic time the last motion went out.
    sent_ns: u64,
    timer: Option<Timer>,
    armed: bool,
    /// True when the current event-loop turn updated a held motion in place.
    pub(crate) coalesced_in_place: bool,
    /// True when any non-coalesced client-event path (touch, tablet, scroll,
    /// button, key, gesture, idle resume) ran on the current turn.
    pub(crate) client_events_queued: bool,
    /// During client dispatch, the first pending absolute deadline, or zero if flushed.
    deferred: Option<u64>,
    /// O(1) pointer hit-test cache (`input/pointer/hit.rs`).
    pub(super) hit_cache: super::hit::HitCacheState,
    /// Debounced hover-focus state (`input/pointer/follow.rs`).
    pub(super) hover_focus: super::follow::HoverFocusDebounce,
}

impl Coalesce {
    pub(crate) fn clear_coalesced_in_place(&mut self) {
        self.coalesced_in_place = false;
        self.client_events_queued = false;
    }

    /// Whether a coalesced pointer motion is currently held waiting for delivery.
    #[inline]
    pub(crate) fn has_held(&self) -> bool {
        self.held.is_some()
    }

    /// The surface a motion is held for, and when the motion before it went out.
    pub(super) fn held_since(&self) -> Option<(WlSurface, u64)> {
        let held = self.held.as_ref()?;

        Some((held.surface.clone(), self.sent_ns))
    }

    /// Counts the interval of the next motion from `ns`.
    pub(super) fn sent_at(&mut self, ns: u64) {
        self.sent_ns = ns;
    }

    #[cfg(feature = "unit-tests")]
    pub(super) fn last_sent(&self) -> u64 {
        self.sent_ns
    }

    pub(crate) fn take_coalesced_in_place(&mut self) -> bool {
        std::mem::take(&mut self.coalesced_in_place)
    }

    #[inline]
    pub(crate) fn note_client_event(&mut self) {
        self.client_events_queued = true;
    }

    pub(crate) fn take_client_events_queued(&mut self) -> bool {
        std::mem::take(&mut self.client_events_queued)
    }

    #[inline]
    pub(crate) fn invalidate_hit_cache(&self) {
        self.hit_cache.invalidate();
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn set_coalesced_in_place_for_test(&mut self) {
        self.coalesced_in_place = true;
    }
}

struct Held {
    surface: WlSurface,
    time: u32,
    local: (f64, f64),
    dispatch_ns: u64,
}

/// Coalescing interval for a refresh period: half of it, within the bounds.
pub(crate) fn interval(refresh_period_ns: u64) -> u64 {
    (refresh_period_ns / 2).clamp(MIN_INTERVAL_NS, MAX_INTERVAL_NS)
}

/// Whether a motion at `now` goes out at once: nothing held and the interval since the
/// last motion passed.
fn due(held: bool, sent_ns: u64, now: u64, interval: u64) -> bool {
    !held && now.saturating_sub(sent_ns) >= interval
}

impl State {
    /// Delivers motion to the currently hovered surface, updating a held motion in place
    /// when the coalescing timer is already armed to avoid clock/timer/clone overhead.
    pub(crate) fn deliver_hovered_motion(&mut self, time: u32, local: (f64, f64), at_ns: u64) {
        let Some(over) = self.pointer.hover.over.as_ref() else {
            return;
        };

        if self.pointer.motion.armed
            && let Some(held) = &mut self.pointer.motion.held
            && !self.pointer.lock.has_relative(over)
        {
            if held.surface != *over {
                held.surface = over.clone();
            }

            held.time = time;
            held.local = local;
            held.dispatch_ns = at_ns;
            self.pointer.motion.coalesced_in_place = true;
            return;
        }

        // The hovered surface is cloned only when the motion is held.
        let now = monotonic_ns();
        match self.hold_deadline(over, now) {
            None => self.send_motion_now(time, local, at_ns, now),
            Some(deadline) => {
                let surface = over.clone();
                self.hold_motion(surface, time, local, at_ns, deadline);
            }
        }
    }

    /// Delivers motion at `local` on the hovered `surface`, at once or coalesced.
    #[cfg(feature = "unit-tests")]
    fn deliver_motion(&mut self, surface: WlSurface, time: u32, local: (f64, f64), at_ns: u64) {
        let now = monotonic_ns();
        match self.hold_deadline(&surface, now) {
            None => self.send_motion_now(time, local, at_ns, now),
            Some(deadline) => self.hold_motion(surface, time, local, at_ns, deadline),
        }
    }

    /// When motion on `surface` must wait: `None` sends it at once, else the deadline to hold it to.
    fn hold_deadline(&self, surface: &WlSurface, now: u64) -> Option<u64> {
        let interval = self.motion_interval();
        let out = &self.pointer.motion;

        if self.pointer.lock.has_relative(surface)
            || due(out.held.is_some(), out.sent_ns, now, interval)
        {
            return None;
        }

        Some(out.sent_ns + interval)
    }

    fn send_motion_now(&mut self, time: u32, local: (f64, f64), dispatch_ns: u64, now: u64) {
        self.flush_motion();
        self.send_motion(time, local, dispatch_ns);
        self.pointer.motion.sent_ns = now;
    }

    fn hold_motion(
        &mut self,
        surface: WlSurface,
        time: u32,
        local: (f64, f64),
        dispatch_ns: u64,
        deadline: u64,
    ) {
        self.pointer.motion.held = Some(Held {
            surface,
            time,
            local,
            dispatch_ns,
        });
        self.arm_motion(deadline);
    }

    /// Sends the held motion, if any, while its surface is still hovered. Call before
    /// any other event to the hovered client's pointers.
    pub(crate) fn flush_motion(&mut self) {
        let Some(held) = self.pointer.motion.held.take() else {
            return;
        };

        if held.surface.is_alive() && self.pointer.hover.over.as_ref() == Some(&held.surface) {
            self.send_motion(held.time, held.local, held.dispatch_ns);
            self.pointer.motion.sent_ns = monotonic_ns();
        }

        self.arm_motion(0);
    }

    /// Finish the old surface's motion before leave. The next surface
    /// should not wait for the previous surface's coalescing deadline.
    pub(super) fn finish_surface_motion(&mut self) {
        self.flush_motion();
        self.pointer.motion.sent_ns = 0;
    }

    /// Sends the held motion if its coalescing interval has already elapsed,
    /// piggybacking on an existing frame pass to avoid a separate timer wakeup.
    pub(crate) fn flush_due_motion(&mut self) {
        if self.pointer.motion.held.is_none() {
            return;
        }

        // PERF: piggyback due motion flush on an already-awake event-loop pass.
        if monotonic_ns().saturating_sub(self.pointer.motion.sent_ns) >= self.motion_interval() {
            self.flush_motion();
        }
    }

    /// The hold timer fired.
    pub(crate) fn motion_timer_fired(&mut self) {
        if let Some(timer) = &mut self.pointer.motion.timer {
            let _ = timer.consume();
        }

        self.pointer.motion.armed = false;
        // PERF: count real coalesced motion deliveries as work so the timer
        // does not inflate `no_work_dispatches`.
        if self.pointer.motion.held.is_some() {
            stilra_sys::event::note_work();
            self.flush_motion();
        }
    }

    /// A virtual pointer frame often flushes motion in the same dispatch.
    /// Keep delivery synchronous but only arm a timer for a surviving hold.
    pub(crate) fn batch_motion<R>(&mut self, dispatch: impl FnOnce(&mut Self) -> R) -> R {
        self.pointer.motion.deferred = Some(0);
        let result = dispatch(self);

        if let Some(deadline) = self.pointer.motion.deferred.take()
            && deadline != 0
        {
            self.arm_motion(deadline);
        }

        result
    }

    /// Arms the timer at `deadline`, or disarms it for 0; touches it only on change.
    fn arm_motion(&mut self, deadline: u64) {
        let out = &mut self.pointer.motion;

        // An existing timer still needs immediate cancellation on flush.
        if !out.armed
            && let Some(pending) = &mut out.deferred
        {
            if *pending == 0 || deadline == 0 {
                *pending = deadline;
            }
            return;
        }

        if (deadline != 0) == out.armed {
            return;
        }

        if out.timer.is_none() {
            out.timer = Timer::registered(&self.sync.poll, TOKEN).ok();
        }

        match &out.timer {
            Some(timer) if timer.set_at(deadline).is_ok() => out.armed = deadline != 0,
            // Without a timer nothing could send a held motion later: send it now.
            _ if deadline != 0 => {
                if let Some(held) = out.held.take() {
                    self.send_motion(held.time, held.local, held.dispatch_ns);
                    self.pointer.motion.sent_ns = monotonic_ns();
                }
            }
            _ => {}
        }
    }

    fn send_motion(&self, time: u32, (x, y): (f64, f64), dispatch_ns: u64) {
        for p in self.pointer_targets() {
            p.motion(time, x, y);
            stilra_trace::profile::instant!(
                "pointer-delivery",
                [u64::from(time), 0, 0, dispatch_ns]
            );
            self.profile_pointer_delivery(0, dispatch_ns);

            self.finish_pointer_frame(p);
        }
    }

    /// Half the shortest refresh period of the outputs.
    pub(super) fn motion_interval(&self) -> u64 {
        let period = self
            .outputs
            .iter()
            .map(|output| output.refresh_period_ns())
            .filter(|&ns| ns > 0)
            .min()
            .unwrap_or(16_666_667);

        interval(period)
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn interval_is_half_a_frame_within_bounds() {
        assert_eq!(interval(8_335_000), 4_167_500);
        assert_eq!(interval(16_666_667), MAX_INTERVAL_NS);
        assert_eq!(interval(2_000_000), MIN_INTERVAL_NS);
    }

    #[stilra_unit::test]
    fn leaving_flushes_the_old_position_and_starts_a_fresh_interval() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let old = state.surfaces[0].obj.clone();
        let next = state.surfaces[1].obj.clone();
        state.pointer.hover.over = Some(old.clone());
        state.pointer.motion.held = Some(Held {
            surface: old,
            time: 1,
            local: (4.0, 5.0),
            dispatch_ns: 0,
        });
        state.pointer_leave();
        assert!(state.pointer.motion.held.is_none());
        assert_eq!(state.pointer.motion.sent_ns, 0);
        state.pointer.hover.over = Some(next.clone());
        state.deliver_motion(next, 2, (6.0, 7.0), 0);
        assert!(state.pointer.motion.held.is_none());
        assert_ne!(state.pointer.motion.sent_ns, 0);
    }

    #[stilra_unit::test]
    fn client_batch_only_arms_a_surviving_motion_deadline() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = state.surfaces[0].obj.clone();
        state.pointer.hover.over = Some(surface.clone());
        let motion = |state: &mut State, time| {
            state.pointer.motion.sent_ns = monotonic_ns() + 1_000_000_000;
            state.deliver_motion(surface.clone(), time, (4., 5.), 0);
        };

        state.batch_motion(|state| {
            motion(state, 1);
            state.flush_motion();
        });
        assert!(state.pointer.motion.timer.is_none());
        assert!(state.pointer.motion.held.is_none());

        // A missing frame still needs the original timer, even on a dispatch error.
        let result = state.batch_motion(|state| {
            motion(state, 2);
            let deadline = state.pointer.motion.deferred;
            motion(state, 3);
            assert_eq!(state.pointer.motion.deferred, deadline);
            Err::<(), _>(std::io::ErrorKind::Interrupted)
        });
        assert!(result.is_err());
        assert!(state.pointer.motion.deferred.is_none());
        assert!(state.pointer.motion.armed);
        assert_eq!(state.pointer.motion.held.as_ref().unwrap().time, 3);

        state.batch_motion(|state| {
            motion(state, 4);
            assert_eq!(state.pointer.motion.deferred, Some(0));
            state.flush_motion();
        });
        assert!(!state.pointer.motion.armed);
        motion(&mut state, 5);
        assert!(state.pointer.motion.armed);
    }

    #[stilra_unit::test]
    fn only_a_quiet_interval_sends_at_once() {
        assert!(due(false, 0, 5_000_000, 4_000_000));
        assert!(!due(false, 2_000_000, 5_000_000, 4_000_000));
        assert!(!due(true, 0, 5_000_000, 4_000_000));
    }
}
