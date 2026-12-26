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

        let change = (target - self.from) * progress;
        let rounded = self.from + (change / STEP_KELVIN).round() * STEP_KELVIN;
        rounded.clamp(self.from.min(target), self.from.max(target))
    }

    /// Monotonic time the shown step next changes, or the fade ends.
    pub(super) fn next_ns(&self, target: f32, now: u64) -> u64 {
        let end = self.start_ns + self.duration_ns;
        let delta = target - self.from;
        let shown = self.shown(target, now);
        if shown == target {
            return end.max(now + MARGIN_NS);
        }

        let edge = shown - self.from + (STEP_KELVIN / 2.) * delta.signum();
        let share = edge / delta;
        let at = self.start_ns + (share * self.duration_ns as f32) as u64 + MARGIN_NS;

        at.clamp(now + MARGIN_NS, end.max(now + MARGIN_NS))
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn non_grid_fade_endpoints_are_monotonic_and_keep_the_step_deadline() {
    let start = 10_000_000;
    let duration = 1_000_000_000;
    for (from, target) in [(4002., 4064.), (4064., 4002.), (3999., 4003.)] {
        let fade = Fade {
            from,
            start_ns: start,
            duration_ns: duration,
        };
        assert_eq!(fade.shown(target, start), from);
        let mut previous = from;
        for sample in 1..=100 {
            let shown = fade.shown(target, start + duration * sample / 100);
            assert!(shown >= from.min(target) && shown <= from.max(target));
            assert!((shown - previous) * (target - from) >= 0.);
            previous = shown;
        }

        assert_eq!(previous, target);
        let next = fade.next_ns(target, start);
        assert!(next > start);
        assert_ne!(fade.shown(target, next), from);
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
