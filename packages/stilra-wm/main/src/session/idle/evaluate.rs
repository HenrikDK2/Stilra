//! Idle state machine: input and inhibit changes, stage and notification deadlines, the timer.

use crate::session::idle::stages::IdleStagesState as _;
use crate::session::idle::supply::IdleSupplyState as _;
use crate::state::access::AccessState as _;
use std::io;

use wayland_server::Resource;
use wm_core::config::Idle as IdleConfig;

use crate::state::State;
use crate::trace::Event;
use wm_session::idle::battery;
use wm_session::idle::stage::{
    Stage, {self},
};

/// Keeps the earlier of two deadlines.
fn earliest(next: &mut Option<u64>, due: u64) {
    *next = Some(next.map_or(due, |current| current.min(due)));
}

/// Idle evaluate behaviour of the compositor.
pub(crate) trait IdleEvaluateState {
    /// Registers the timers that wake the main loop on their own.
    fn watch_timers(&self, poll: &stilra_sys::event::Poll) -> io::Result<()>;
    /// Applies the `idle { }` settings at startup and on reload.
    fn idle_configure(&mut self, config: IdleConfig);
    /// The timer reached a deadline: run what is due and re-arm for the rest.
    fn idle_timer_fired(&mut self) -> io::Result<()>;
    /// Records a key, button, motion or scroll; costs one store per event.
    fn note_input(&mut self);
    /// Suppress client idle watch transitions while locked or in the greeter so
    /// background clients cannot observe password keystroke timing.
    fn idle_watches_suppressed(&self) -> bool;
    /// Session lock state changed: disarm watch deadlines on lock, and wake/re-arm on unlock.
    fn idle_session_lock_changed(&mut self);
    /// Whether the session is currently in an away/idle state that input must wake.
    fn is_idle_away(&self) -> bool;
    /// Consumes pending `input_seen`, updating `last_input_ns`/`reidle_after_ns`
    /// and waking idle state when away. Returns `true` if idle state woke.
    fn consume_idle_input(&mut self, now: u64) -> bool;
    /// Once per main-loop pass: reads the clock when input arrived and watches inhibitors.
    fn idle_after_dispatch(&mut self);
    #[cfg(feature = "testing")]
    fn idle_was_inhibited(&self) -> bool;
    /// An inhibitor with a visible surface, a portal inhibit, or a fullscreen window when
    /// configured keeps the session awake.
    fn idle_inhibited(&self) -> bool;
    fn fullscreen_visible(&self) -> bool;
    /// Ends idle states: stages undo, notifications resume. Input resumes every notification;
    /// a new inhibitor resumes only those that respect inhibitors.
    fn idle_wake(&mut self, input: bool);
    /// Runs every stage and notification whose deadline passed and arms the timer for the next.
    fn idle_evaluate(&mut self, now: u64);
    fn run_due_stages(&mut self, now: u64, held: u64, inhibited: bool, next: &mut Option<u64>);
    fn arm_idle_timer(&mut self, next: Option<u64>);
}

impl IdleEvaluateState for State {
    #[inline]
    fn watch_timers(&self, poll: &stilra_sys::event::Poll) -> io::Result<()> {
        self.render.night.watch(poll)?;
        self.session.idle.watch(poll)
    }

    fn idle_configure(&mut self, config: IdleConfig) {
        // `WM_TEST_IDLE=off`: flows that are not about idle never dim, lock or blank.
        let stages_off =
            stilra_sys::fixture_var!("WM_TEST_IDLE").is_some_and(|value| value == "off");

        self.session.idle.config = if stages_off {
            IdleConfig {
                dim: None,
                lock: None,
                screen_off: None,
                suspend: None,
                ..config
            }
        } else {
            config
        };

        self.watch_supplies();
        self.idle_evaluate(stilra_sys::time::monotonic_ns());
    }

    fn idle_timer_fired(&mut self) -> io::Result<()> {
        if !self.session.idle.timer.expired()? {
            return Ok(());
        }

        self.idle_evaluate(stilra_sys::time::monotonic_ns());

        Ok(())
    }

    #[inline]
    fn note_input(&mut self) {
        self.session.idle.input_seen = true;
    }

    #[inline]
    fn idle_watches_suppressed(&self) -> bool {
        self.session.lock.locked() || self.session.greeter
    }

    fn idle_session_lock_changed(&mut self) {
        let now = stilra_sys::time::monotonic_ns();

        if !self.idle_watches_suppressed() {
            self.session.idle.last_input_ns = now;
            self.session.idle.reidle_after_ns = now.saturating_add(super::NANOS_PER_MILLISECOND);
            if self.session.idle.away(true) {
                self.idle_wake(true);
            }
        }

        self.idle_evaluate(now);
    }

    #[inline]
    fn is_idle_away(&self) -> bool {
        self.session.idle.away(!self.idle_watches_suppressed())
    }

    fn consume_idle_input(&mut self, now: u64) -> bool {
        if !self.session.idle.input_seen {
            return false;
        }

        self.session.idle.input_seen = false;
        self.session.idle.last_input_ns = now;
        self.session.idle.reidle_after_ns = now.saturating_add(super::NANOS_PER_MILLISECOND);

        // Awake with a timer armed: the timer finds the new input time when it fires.
        if self.session.idle.away(!self.idle_watches_suppressed()) {
            self.pointer.motion.note_client_event();
            self.idle_wake(true);
            return true;
        }

        false
    }

    fn idle_after_dispatch(&mut self) {
        if self.session.idle.input_seen {
            let now = stilra_sys::time::monotonic_ns();

            if self.consume_idle_input(now) {
                self.idle_evaluate(now);
            }
        }

        if !self.session.idle.active_inhibitor_surfaces.is_empty()
            || !self.session.idle.portal_inhibits.is_empty()
            || self.session.idle.screensaver_inhibited
            || self.session.idle.was_inhibited
            || (self.session.idle.config.inhibit_fullscreen && self.model.has_fullscreen())
        {
            let inhibited = self.idle_inhibited();

            if inhibited != self.session.idle.was_inhibited {
                self.pointer.motion.note_client_event();
                let now = stilra_sys::time::monotonic_ns();
                self.idle_evaluate(now);
            }
        }
    }

    #[cfg(feature = "testing")]
    #[inline]
    fn idle_was_inhibited(&self) -> bool {
        self.session.idle.was_inhibited
    }

    fn idle_inhibited(&self) -> bool {
        !self.session.idle.portal_inhibits.is_empty()
            || self.session.idle.screensaver_inhibited
            || (!self.session.idle.active_inhibitor_surfaces.is_empty()
                && self.surfaces.iter().any(|s| {
                    s.rect.is_some()
                        && self
                            .session
                            .idle
                            .active_inhibitor_surfaces
                            .contains(&s.obj.id())
                }))
            || self.session.idle.config.inhibit_fullscreen
                && self.model.has_fullscreen()
                && self.fullscreen_visible()
    }

    fn fullscreen_visible(&self) -> bool {
        // A hidden fullscreen window would otherwise trigger a complete workspace
        // search per placed surface on every event, including pointer motion.
        if let Some(id) = self.model.sole_fullscreen() {
            return self.surfaces.iter().any(|s| s.id == id && s.rect.is_some());
        }

        self.surfaces
            .iter()
            .any(|s| s.rect.is_some() && self.model.fullscreen(s.id))
    }

    fn idle_wake(&mut self, input: bool) {
        let dimmed = self.session.idle.veil.active();
        let mut resumed = dimmed || !self.session.idle.outputs_off.is_empty();

        self.set_all_output_power(true);

        if dimmed {
            self.session.idle.veil.set(0);
            self.dirty.add(self.bounds());
        }

        self.session.idle.fired = [false; stage::COUNT];

        let mut woke_inhibitor = false;
        for inhibitor in &mut self.session.idle.inhibitors {
            if inhibitor.waiting_for_wake {
                inhibitor.waiting_for_wake = false;
                woke_inhibitor = true;
            }
        }
        if woke_inhibitor {
            self.session.idle.rebuild_active_inhibitor_surfaces();
        }

        if !self.idle_watches_suppressed() {
            for watch in &mut self.session.idle.watches {
                if watch.idled && (input || watch.respects_inhibitors) {
                    watch.object.resumed();
                    watch.idled = false;
                    resumed = true;
                    self.trace.push(Event::Text(
                        format!("idle notify {} resumed", watch.timeout_ms).into(),
                    ));
                }
            }
        }

        if resumed {
            self.trace.push(Event::Text("idle resume".into()));
        }
    }

    fn idle_evaluate(&mut self, now: u64) {
        self.session.idle.cleanup();
        self.consume_idle_input(now);

        let inhibited = self.idle_inhibited();

        if inhibited != self.session.idle.was_inhibited {
            self.session.idle.was_inhibited = inhibited;

            if inhibited {
                self.idle_wake(false);
            } else {
                self.session.idle.released_ns = now;
            }
        }

        let held = self
            .session
            .idle
            .last_input_ns
            .max(self.session.idle.released_ns);
        let mut next = None;

        self.run_due_stages(now, held, inhibited, &mut next);

        if !self.idle_watches_suppressed() {
            for watch in &mut self.session.idle.watches {
                if watch.idled || watch.respects_inhibitors && inhibited {
                    continue;
                }

                let base = if watch.respects_inhibitors {
                    held
                } else {
                    self.session.idle.last_input_ns
                };
                let mut due = base.max(watch.created_ns).saturating_add(watch.timeout_ns);
                if watch.timeout_ns == 0 {
                    due = due.max(self.session.idle.reidle_after_ns);
                }

                if now >= due {
                    watch.idled = true;
                    watch.object.idled();
                    self.trace.push(Event::Text(
                        format!("idle notify {} idled", watch.timeout_ms).into(),
                    ));
                } else {
                    earliest(&mut next, due);
                }
            }
        }

        self.arm_idle_timer(next);
    }

    fn run_due_stages(&mut self, now: u64, held: u64, inhibited: bool, next: &mut Option<u64>) {
        if inhibited {
            return;
        }

        // Read sysfs at most once, only for a stage that still needs a deadline.
        let multiplier = self.session.idle.config.on_battery;
        let factor = std::cell::LazyCell::new(|| {
            if multiplier < 1.0 && battery::on_battery() {
                f64::from(multiplier)
            } else {
                1.0
            }
        });

        for stage in Stage::ALL {
            let Some(timeout) = stage.timeout(&self.session.idle.config) else {
                continue;
            };

            if self.session.idle.fired[stage.index()] {
                continue;
            }

            let timeout_ns =
                (timeout.as_nanos() as f64 * *factor) as u64 / u64::from(self.session.idle.scale);
            let due = held.saturating_add(timeout_ns);

            if now >= due {
                self.session.idle.fired[stage.index()] = true;
                self.run_idle_stage(stage, now);
            } else {
                earliest(next, due);
            }
        }
    }

    fn arm_idle_timer(&mut self, next: Option<u64>) {
        let result = match next {
            Some(due) => self.session.idle.timer.set_at(due),
            None if self.session.idle.deadline.is_some() => self.session.idle.timer.set(0),
            None => Ok(()),
        };

        if let Err(error) = result {
            stilra_log::warn!("app", "idle timer: {error}");
        }

        self.session.idle.deadline = next;
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::super::test_client::Pair;
    use super::super::{NANOS_PER_MILLISECOND, stage};
    use crate::session::idle::evaluate::IdleEvaluateState as _;
    use std::time::Duration;

    #[stilra_unit::test]
    fn long_stage_deadline_stays_in_the_future() {
        let mut pair = Pair::new();
        // This is the largest whole-millisecond duration accepted by the config parser.
        pair.state.session.idle.config.dim =
            Some(Duration::from_millis(u64::MAX / NANOS_PER_MILLISECOND));
        pair.state.session.idle.config.on_battery = 1.;
        let now = 2 * NANOS_PER_MILLISECOND;
        let mut next = None;
        pair.state.run_due_stages(now, now, false, &mut next);
        assert_eq!(next, Some(u64::MAX));
        assert_eq!(pair.state.session.idle.fired, [false; stage::COUNT]);
        assert!(!pair.state.session.idle.veil.active());
    }
}
