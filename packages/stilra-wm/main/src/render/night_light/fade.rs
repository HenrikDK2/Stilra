//! Night light fade: timer driven steps instead of a vblank per frame.

use crate::{state::State, trace::Event};
use stilra_color::NEUTRAL_KELVIN;

/// Temperature granularity of a fade; each step rebuilds the output tables.
pub(super) const STEP_KELVIN: f32 = 25.;

/// Margin past a step boundary so rounding sees the new step.
const MARGIN_NS: u64 = 1_000_000;

/// A running temperature change on the monotonic clock.
#[derive(Clone, Copy)]
pub(super) struct Fade {
    pub(super) from: f32,
    pub(super) start_ns: u64,
    pub(super) duration_ns: u64,
}

impl Fade {
    pub(super) fn shown(&self, target: f32, now: u64) -> f32 {
        let progress = now.saturating_sub(self.start_ns) as f32 / self.duration_ns as f32;

        if progress >= 1. {
            return target;
        }

        let mixed = self.from + (target - self.from) * progress;

        (mixed / STEP_KELVIN).round() * STEP_KELVIN
    }

    /// Monotonic time the shown step next changes, or the fade ends.
    pub(super) fn next_ns(&self, target: f32, now: u64) -> u64 {
        let end = self.start_ns + self.duration_ns;
        let shown = self.shown(target, now);
        let edge = shown + (STEP_KELVIN / 2.) * (target - self.from).signum();
        let share = (edge - self.from) / (target - self.from);
        let at = self.start_ns + (share * self.duration_ns as f32) as u64 + MARGIN_NS;

        at.clamp(now + MARGIN_NS, end.max(now + MARGIN_NS))
    }
}

impl State {
    /// Arms the timer for the earlier of the schedule switch and next fade step.
    pub(super) fn night_arm(&mut self, now: u64) {
        let night = &self.render.night;
        let step = night.fade.map(|fade| fade.next_ns(night.target, now));
        let at = [night.schedule_ns, step].into_iter().flatten().min();
        let delay = at.map_or(0, |at| at.saturating_sub(now).max(1));

        if let Err(error) = night.timer.set(delay) {
            stilra_log::warn!("app", "night light timer: {error}");
        }
    }

    /// Moves a running fade to `now`.
    pub(crate) fn advance_night(&mut self, now: u64) {
        let Some(fade) = self.render.night.fade else {
            return;
        };

        let target = self.render.night.target;
        let done = now >= fade.start_ns + fade.duration_ns;
        let shown = fade.shown(target, now);

        if done {
            self.render.night.fade = None;
        }

        if shown != self.render.night.kelvin {
            self.set_night_kelvin(shown);
        } else if done {
            // The last 25 K step already showed the target: the fade still ends here.
            self.trace.push(Event::Number("night-kelvin", shown as u64));
        }
    }

    pub(super) fn set_night_kelvin(&mut self, kelvin: f32) {
        if kelvin == self.render.night.kelvin {
            return;
        }

        self.render.night.kelvin = kelvin;
        let shown = (kelvin < NEUTRAL_KELVIN).then_some(kelvin);
        self.every_view(|state| {
            crate::render::output_color::set_temperature(state, shown);
        });

        if self.render.night.fade.is_none() {
            self.trace
                .push(Event::Number("night-kelvin", kelvin as u64));
        }
    }
}
