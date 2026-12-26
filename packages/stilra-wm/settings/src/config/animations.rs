//! Animation settings: easing curves, per-kind motions, and a global speed.

use std::{ops::RangeInclusive, time::Duration};

/// Easing curve with the same shape as the CSS timing function of the same name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Curve {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// Newton steps before the solver falls back to bisection.
const NEWTON_STEPS: usize = 6;
const BISECTION_STEPS: usize = 30;
/// Largest accepted distance between the solved and the wanted x.
const SOLVE_TOLERANCE: f32 = 1e-5;
/// Smallest slope Newton's method divides by.
const MIN_SLOPE: f32 = 1e-6;

impl Curve {
    /// Configuration names of the curves.
    pub(super) const NAMES: &'static [&'static str] =
        &["linear", "ease", "ease-in", "ease-out", "ease-in-out"];

    pub(super) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "linear" => Self::Linear,
            "ease" => Self::Ease,
            "ease-in" => Self::EaseIn,
            "ease-out" => Self::EaseOut,
            "ease-in-out" => Self::EaseInOut,
            _ => return None,
        })
    }

    /// Control points `(x1, y1, x2, y2)` of the cubic bezier; `None` for linear.
    fn control_points(self) -> Option<[f32; 4]> {
        match self {
            Self::Linear => None,
            Self::Ease => Some([0.25, 0.1, 0.25, 1.0]),
            Self::EaseIn => Some([0.42, 0.0, 1.0, 1.0]),
            Self::EaseOut => Some([0.0, 0.0, 0.58, 1.0]),
            Self::EaseInOut => Some([0.42, 0.0, 0.58, 1.0]),
        }
    }

    /// Eased progress for linear progress `t`, clamped to 0 through 1.
    ///
    /// ```text
    /// use wm_settings::config::Curve;
    ///
    /// assert_eq!(Curve::Linear.apply(0.25), 0.25);
    /// assert!(Curve::EaseOut.apply(0.5) > 0.5);
    /// assert!((Curve::EaseInOut.apply(1.0) - 1.0).abs() < 1e-4);
    /// ```
    pub fn apply(self, progress: f32) -> f32 {
        let progress = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };

        let Some([x1, y1, x2, y2]) = self.control_points() else {
            return progress;
        };

        bezier(y1, y2, solve(x1, x2, progress))
    }
}

/// One coordinate of the bezier curve from 0 to 1 with control values `first` and `second`.
fn bezier(first: f32, second: f32, step: f32) -> f32 {
    let inverse = 1.0 - step;

    3.0 * inverse * inverse * step * first
        + 3.0 * inverse * step * step * second
        + step * step * step
}

/// Slope of [`bezier`] at `step`.
fn bezier_slope(first: f32, second: f32, step: f32) -> f32 {
    let inverse = 1.0 - step;

    3.0 * inverse * inverse * first
        + 6.0 * inverse * step * (second - first)
        + 3.0 * step * step * (1.0 - second)
}

/// Finds the curve parameter whose target equals `target`: Newton'step method, then bisection.
fn solve(x1: f32, x2: f32, target: f32) -> f32 {
    let mut step = target;

    for _ in 0..NEWTON_STEPS {
        let error = bezier(x1, x2, step) - target;

        if error.abs() < SOLVE_TOLERANCE {
            return step;
        }

        let slope = bezier_slope(x1, x2, step);

        if slope.abs() < MIN_SLOPE {
            break;
        }

        step = (step - error / slope).clamp(0.0, 1.0);
    }

    let mut low = 0.0;
    let mut high = 1.0;
    step = target;

    for _ in 0..BISECTION_STEPS {
        let error = bezier(x1, x2, step) - target;

        if error.abs() < SOLVE_TOLERANCE {
            break;
        }

        if error < 0.0 {
            low = step;
        } else {
            high = step;
        }

        step = (low + high) / 2.0;
    }

    step
}

/// One animation kind: its curve and duration. A zero duration means off.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Motion {
    pub curve: Curve,
    pub duration: Duration,
}

impl Motion {
    const fn ease_out(milliseconds: u64) -> Self {
        Self {
            curve: Curve::EaseOut,
            duration: Duration::from_millis(milliseconds),
        }
    }
}

/// Smallest and largest accepted `speed`.
pub(super) const SPEED_RANGE: RangeInclusive<f32> = 0.1..=10.0;

/// The `animations` block.
///
/// ```text
/// use std::time::Duration;
/// use wm_settings::config::Animations;
///
/// let mut animations = Animations::default();
/// animations.speed = 2.0;
/// assert_eq!(animations.duration(animations.open), Duration::from_millis(80));
/// animations.enabled = false;
/// assert_eq!(animations.duration(animations.open), Duration::ZERO);
/// ```
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Animations {
    pub enabled: bool,
    /// Multiplier; durations are divided by it.
    pub speed: f32,
    pub open: Motion,
    pub close: Motion,
    pub retile: Motion,
    pub workspace: Motion,
    /// Border color fade on focus change.
    pub focus: Motion,
}

impl Default for Animations {
    fn default() -> Self {
        Self {
            enabled: true,
            speed: 1.0,
            open: Motion::ease_out(160),
            close: Motion::ease_out(140),
            retile: Motion::ease_out(180),
            workspace: Motion::ease_out(200),
            focus: Motion {
                curve: Curve::Ease,
                duration: Duration::from_millis(150),
            },
        }
    }
}

impl Animations {
    /// Effective duration of `motion`: zero when disabled or off, else duration over speed.
    pub fn duration(&self, motion: Motion) -> Duration {
        if !self.enabled || motion.duration.is_zero() {
            return Duration::ZERO;
        }

        self.scaled(motion.duration)
    }

    /// `duration` divided by the configured `speed`, whether or not animations are enabled.
    pub fn scaled(&self, duration: Duration) -> Duration {
        let speed = if self.speed.is_nan() {
            1.0
        } else {
            self.speed.clamp(*SPEED_RANGE.start(), *SPEED_RANGE.end())
        };

        duration.div_f32(speed)
    }
}
