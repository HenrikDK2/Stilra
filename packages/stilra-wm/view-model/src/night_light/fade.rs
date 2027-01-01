//! A running night light temperature change.

/// Temperature granularity of a fade; each step rebuilds the output tables.
const STEP_KELVIN: f32 = 25.;

/// Margin past a step boundary so rounding sees the new step.
const MARGIN_NS: u64 = 1_000_000;

/// A running temperature change on the monotonic clock.
#[derive(Clone, Copy)]
pub struct Fade {
    pub from: f32,
    pub start_ns: u64,
    pub duration_ns: u64,
}

impl Fade {
    /// The temperature shown at `now`, on the step grid.
    #[must_use]
    pub fn shown(&self, target: f32, now: u64) -> f32 {
        let progress = now.saturating_sub(self.start_ns) as f32 / self.duration_ns as f32;

        if progress >= 1. {
            return target;
        }

        let change = (target - self.from) * progress;
        let rounded = self.from + (change / STEP_KELVIN).round() * STEP_KELVIN;
        rounded.clamp(self.from.min(target), self.from.max(target))
    }

    /// Monotonic time the shown step next changes, or the fade ends.
    #[must_use]
    pub fn next_ns(&self, target: f32, now: u64) -> u64 {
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

#[cfg(test)]
#[test]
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
