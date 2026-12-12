//! Idle state machine: input and inhibit changes, stage and notification deadlines, the timer.

use std::io;

use wayland_server::Resource;
use wm_core::config::Idle as IdleConfig;

use super::{battery, stages::Stage};
use crate::{state::State, trace::Event};

/// Keeps the earlier of two deadlines.
fn earliest(next: &mut Option<u64>, due: u64) {
    *next = Some(next.map_or(due, |current| current.min(due)));
}

impl State {
    /// Registers the timers that wake the main loop on their own.
    pub(crate) fn watch_timers(&self, poll: &stilra_sys::event::Poll) -> io::Result<()> {
        self.render.night.watch(poll)?;
        self.idle.watch(poll)
    }

    /// Applies the `idle { }` settings at startup and on reload.
    pub(crate) fn idle_configure(&mut self, config: IdleConfig) {
        // `WM_TEST_IDLE=off`: flows that are not about idle never dim, lock or blank.
        let stages_off =
            stilra_sys::fixture_var!("WM_TEST_IDLE").is_some_and(|value| value == "off");

        self.idle.config = if stages_off {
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

        self.idle_evaluate(stilra_sys::time::monotonic_ns());
    }

    /// The timer reached a deadline: run what is due and re-arm for the rest.
    pub(crate) fn idle_timer_fired(&mut self) -> io::Result<()> {
        self.idle.timer.consume()?;
        self.idle_evaluate(stilra_sys::time::monotonic_ns());

        Ok(())
    }

    /// Records a key, button, motion or scroll; costs one store per event.
    #[inline]
    pub(crate) fn note_input(&mut self) {
        self.idle.input_seen = true;
    }

    /// Once per main-loop pass: reads the clock when input arrived and watches inhibitors.
    pub(crate) fn idle_after_dispatch(&mut self) {
        if self.idle.input_seen {
            self.idle.input_seen = false;
            let now = stilra_sys::time::monotonic_ns();
            self.idle.last_input_ns = now;

            // Awake with a timer armed: the timer finds the new input time when it fires.
            if self.idle.away() {
                self.idle_wake(true);
                self.idle_evaluate(now);
            }
        }

        if !self.idle.inhibitors.is_empty()
            || !self.idle.portal_inhibits.is_empty()
            || self.idle.screensaver_inhibited
            || self.idle.was_inhibited
            || (self.idle.config.inhibit_fullscreen && self.model.has_fullscreen())
        {
            let inhibited = self.idle_inhibited();

            if inhibited != self.idle.was_inhibited {
                let now = stilra_sys::time::monotonic_ns();

                if inhibited {
                    self.idle_wake(false);
                }

                self.idle_evaluate(now);
            }
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn idle_was_inhibited(&self) -> bool {
        self.idle.was_inhibited
    }

    /// An inhibitor with a visible surface, a portal inhibit, or a fullscreen window when
    /// configured keeps the session awake.
    fn idle_inhibited(&self) -> bool {
        let visible = |surface: &_| {
            self.surfaces
                .iter()
                .any(|s| s.obj == *surface && s.rect.is_some())
        };

        !self.idle.portal_inhibits.is_empty()
            || self.idle.screensaver_inhibited
            || self
                .idle
                .inhibitors
                .iter()
                .any(|i| i.object.is_alive() && visible(&i.surface))
            || self.idle.config.inhibit_fullscreen
                && self.model.has_fullscreen()
                && self
                    .surfaces
                    .iter()
                    .any(|s| s.rect.is_some() && self.model.fullscreen(s.id))
    }

    /// Ends idle states: stages undo, notifications resume. Input resumes every notification;
    /// a new inhibitor resumes only those that respect inhibitors.
    fn idle_wake(&mut self, input: bool) {
        let dimmed = self.idle.veil.active();
        let mut resumed = dimmed || !self.idle.outputs_off.is_empty();

        self.set_all_output_power(true);

        if dimmed {
            self.idle.veil.set(0);
            self.dirty.add(self.bounds());
        }

        self.idle.fired = [false; super::stages::COUNT];

        for watch in &mut self.idle.watches {
            if watch.idled && (input || watch.respects_inhibitors) {
                watch.object.resumed();
                watch.idled = false;
                resumed = true;
                self.trace.push(Event::Text(
                    format!("idle notify {} resumed", watch.timeout_ms).into(),
                ));
            }
        }

        if resumed {
            self.trace.push(Event::Text("idle resume".into()));
        }
    }

    /// Runs every stage and notification whose deadline passed and arms the timer for the next.
    pub(crate) fn idle_evaluate(&mut self, now: u64) {
        self.idle.watches.retain(|watch| watch.object.is_alive());
        self.idle
            .inhibitors
            .retain(|inhibitor| inhibitor.object.is_alive());

        let inhibited = self.idle_inhibited();

        if self.idle.was_inhibited && !inhibited {
            self.idle.released_ns = now;
        }

        self.idle.was_inhibited = inhibited;

        let held = self.idle.last_input_ns.max(self.idle.released_ns);
        let mut next = None;

        self.run_due_stages(now, held, inhibited, &mut next);

        for watch in &mut self.idle.watches {
            if watch.idled || watch.respects_inhibitors && inhibited {
                continue;
            }

            let base = if watch.respects_inhibitors {
                held
            } else {
                self.idle.last_input_ns
            };
            let due = base + watch.timeout_ns;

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

        self.arm_idle_timer(next);
    }

    fn run_due_stages(&mut self, now: u64, held: u64, inhibited: bool, next: &mut Option<u64>) {
        if inhibited {
            return;
        }

        // Reading sysfs only matters when the multiplier changes something.
        let factor = if self.idle.config.on_battery < 1.0 && battery::on_battery() {
            f64::from(self.idle.config.on_battery)
        } else {
            1.0
        };

        for stage in Stage::ALL {
            let Some(timeout) = stage.timeout(&self.idle.config) else {
                continue;
            };

            if self.idle.fired[stage.index()] {
                continue;
            }

            let timeout_ns =
                (timeout.as_nanos() as f64 * factor) as u64 / u64::from(self.idle.scale);
            let due = held + timeout_ns;

            if now >= due {
                self.idle.fired[stage.index()] = true;
                self.run_idle_stage(stage, now);
            } else {
                earliest(next, due);
            }
        }
    }

    fn arm_idle_timer(&mut self, next: Option<u64>) {
        let result = match next {
            Some(due) => self.idle.timer.set_at(due),
            None if self.idle.armed => self.idle.timer.set(0),
            None => Ok(()),
        };

        if let Err(error) = result {
            stilra_log::warn!("app", "idle timer: {error}");
        }

        self.idle.armed = next.is_some();
    }
}
