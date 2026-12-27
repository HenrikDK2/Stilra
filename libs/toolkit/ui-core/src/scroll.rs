//! One scroll animator for every scrollable surface: wheel, touchpad, keyboard and reveal.
//!
//! Pure logic on a caller-supplied monotonic clock (`now`, nanoseconds), so it is
//! deterministic under test and idle surfaces cost nothing: ask [`Scroller::animating`]
//! after each event or [`Scroller::tick`], and request a frame callback only while it is
//! true.
//!
//! ```
//! use stilra_ui_core::scroll::{Scroller, Tuning};
//!
//! let mut scroller = Scroller::new(Tuning::default());
//! scroller.set_range(2000.0);
//! scroller.wheel(0, 1.0); // one notch down
//! while scroller.tick(scroller.clock() + 8_000_000) {}
//! assert_eq!(scroller.offset(), 72);
//! ```
//!
//! # Model and constants
//!
//! * **Wheel / keys / reveal**: a critically damped spring toward a retargetable goal,
//!   `d(t) = (d0 + (v0 + ωd0)·t)·e^(-ωt)`. It is an ease-out, keeps position *and* velocity
//!   continuous when a notch retargets mid-flight, and is exact for any frame step.
//!   `ω = 50/s` settles below 0.25 px in ≈180 ms (Firefox's wheel animation lasts 50–200 ms on
//!   new profiles, 200–400 ms before; Chromium eases wheel ticks with a velocity-matched
//!   curve). A notch is 72 px; Chromium uses 100 px, Firefox about three lines.
//! * **Flywheel**: notches of the same direction within 150 ms accumulate a streak; the step
//!   multiplier is `1 + 0.25·streak` capped at 4×. A pause or reversal resets it.
//! * **Touchpad**: position follows the fingers 1:1. At `axis_stop` the velocity of the last
//!   100 ms becomes a fling that decays as `v·e^(-k·t)` with `k = 4/s` (GTK's
//!   `DECELERATION_FRICTION` is 4; fling length is `v/k`). Gestures that rest 80 ms before lifting
//!   do not fling. macOS momentum is also a near-exponential decay; its constants are
//!   not published and were not measured here.
//! * **Edges**: hard clamp, velocity zeroed. Rubber-banding needs paint outside the content
//!   rect, which the retained row cache and layout-stability rules do not allow; GTK's
//!   `OVERSHOOT_FRICTION` (20) and iOS bounce are consequently not used.
//! * **Reduced motion**: wheel, keys and reveal jump; no fling. Touchpad stays 1:1.
//! * **Snapping**: [`Scroller::offset`] rounds; the animation settles on an integer.

mod feed;
pub use stilra_ui_core_paint::thumb;
mod tuning;
pub use feed::{AxisFrame, Feed};
pub use tuning::Tuning;

#[cfg(test)]
mod tests;

const NS: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Idle,
    /// Spring toward a goal.
    Spring(f64),
    /// Fingers on the pad.
    Pan,
    /// Decaying velocity after the fingers left.
    Fling,
}

/// Scroll position of one axis.
#[derive(Clone, Debug)]
pub struct Scroller {
    tuning: Tuning,
    mode: Mode,
    position: f64,
    velocity: f64,
    max: f64,
    clock: u64,
    streak: f64,
    last_notch: Option<(u64, f64)>,
    samples: [(u64, f64); 8],
    sample_count: usize,
}

impl Default for Scroller {
    fn default() -> Self {
        Self::new(Tuning::default())
    }
}

impl Scroller {
    pub fn new(tuning: Tuning) -> Self {
        Self {
            tuning,
            mode: Mode::Idle,
            position: 0.0,
            velocity: 0.0,
            max: 0.0,
            clock: 0,
            streak: 0.0,
            last_notch: None,
            samples: [(0, 0.0); 8],
            sample_count: 0,
        }
    }

    pub fn tuning(&self) -> Tuning {
        self.tuning
    }

    /// Change the tuning, for example when the motion preference changes.
    pub fn set_tuning(&mut self, tuning: Tuning) {
        self.tuning = tuning;

        if !tuning.animate {
            self.finish();
        }
    }

    /// Time of the last event or tick.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Largest offset. Shrinking clamps position and goal in place; growing never moves content.
    pub fn set_range(&mut self, max: f64) {
        self.max = max.max(0.0);
        self.position = self.position.clamp(0.0, self.max);

        if let Mode::Spring(goal) = &mut self.mode {
            *goal = goal.clamp(0.0, self.max);
        }
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    /// Pixel-snapped offset to paint.
    pub fn offset(&self) -> i32 {
        self.position.round() as i32
    }

    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    /// True while another frame is needed. Idle and finger-held states cost no frames.
    pub fn animating(&self) -> bool {
        matches!(self.mode, Mode::Spring(_) | Mode::Fling)
    }

    /// Where the motion is heading, or the resting offset.
    pub fn goal(&self) -> f64 {
        match self.mode {
            Mode::Spring(goal) => goal,
            Mode::Fling => {
                (self.position + self.velocity / self.tuning.friction).clamp(0.0, self.max)
            }
            _ => self.position,
        }
    }

    /// Jump without animation, for navigation or layout changes.
    pub fn jump(&mut self, position: f64) {
        self.position = position.clamp(0.0, self.max);
        self.finish();
    }

    fn finish(&mut self) {
        self.mode = Mode::Idle;
        self.velocity = 0.0;
        self.position = self.position.round().clamp(0.0, self.max);
    }

    /// Stop motion where it is, for a button press or new finger contact.
    pub fn grab(&mut self, now: u64) {
        self.advance(now);

        if self.animating() {
            self.mode = Mode::Idle;
            self.velocity = 0.0;
        }
    }

    /// Wheel travel in notches (`axis_value120 / 120`), positive down.
    /// Fine events share the gain of their detent. A batch of whole
    /// notches at one timestamp uses the gain at the start of the batch.
    pub fn wheel(&mut self, now: u64, notches: f64) {
        self.advance(now);

        if !notches.is_finite() || notches == 0.0 {
            return;
        }

        let tuning = self.tuning;
        let continued = self.last_notch.is_some_and(|(at, sign)| {
            sign == notches.signum() && now.saturating_sub(at) as f64 * NS <= tuning.flywheel_window
        });
        // Only completed detents of the burst accelerate the next one.
        if !continued {
            self.streak = 0.0;
        }

        let completed = self.streak.floor();
        let boost = |count: f64| (1.0 + tuning.flywheel_gain * count).min(tuning.flywheel_cap);
        let distance = notches.abs();
        let remaining = 1.0 - self.streak.fract();
        let boosted = if distance <= 1.0 && distance > remaining {
            remaining * boost(completed) + (distance - remaining) * boost(completed + 1.0)
        } else {
            distance * boost(completed)
        };

        self.streak += distance;
        self.last_notch = Some((now, notches.signum()));

        self.scroll_by(now, boosted.copysign(notches) * tuning.notch);
    }

    /// Animate by a relative distance from the current goal, for keys and paging.
    pub fn scroll_by(&mut self, now: u64, delta: f64) {
        self.advance(now);

        let goal = if self.tuning.animate {
            self.goal()
        } else {
            self.position
        };
        self.scroll_to(now, goal + delta);
    }

    /// Animate to an absolute offset, for reveal and Home/End.
    pub fn scroll_to(&mut self, now: u64, goal: f64) {
        self.advance(now);
        let goal = goal.clamp(0.0, self.max);

        let arrived = (goal - self.position).abs() < 0.5 && self.velocity.abs() < 1.0;

        if !self.tuning.animate || arrived {
            self.jump(goal);
        } else {
            if self.mode == Mode::Pan {
                self.velocity = 0.0;
            }

            let travel = self.tuning.max_travel;

            if (goal - self.position).abs() > travel {
                self.position = goal - travel.copysign(goal - self.position);
                self.velocity = 0.0;
            }

            self.mode = Mode::Spring(goal);
        }
    }

    /// Finger movement in pixels, positive down. Follows 1:1.
    pub fn pan(&mut self, now: u64, delta: f64) {
        self.advance(now);

        if self.mode != Mode::Pan {
            self.mode = Mode::Pan;
            self.velocity = 0.0;
            self.sample_count = 0;
        }

        let moved = (self.position + delta).clamp(0.0, self.max);
        let delta = moved - self.position;
        self.position = moved;

        if delta == 0.0 && (moved == 0.0 || moved == self.max) {
            self.sample_count = 0;
            return;
        }

        let slot = self.sample_count % self.samples.len();
        self.samples[slot] = (now, delta);
        self.sample_count += 1;
    }

    /// Fingers left the pad (`axis_stop`): start a fling from the recent velocity.
    pub fn stop(&mut self, now: u64) {
        self.advance(now);

        if self.mode != Mode::Pan {
            return;
        }

        let velocity = self.release_velocity(now);
        self.velocity = velocity;
        self.mode = if self.tuning.animate && velocity.abs() >= self.tuning.fling_min {
            Mode::Fling
        } else {
            self.velocity = 0.0;
            self.position = self.position.round();
            Mode::Idle
        };
    }

    fn release_velocity(&self, now: u64) -> f64 {
        let window = (self.tuning.velocity_window / NS) as u64;
        let rest = (self.tuning.rest_cutoff / NS) as u64;
        let mut count = 0usize;
        let mut earliest = u64::MAX;
        let mut latest = 0u64;
        let mut sum = 0.0;

        for &(at, delta) in &self.samples[..self.sample_count.min(self.samples.len())] {
            if now.saturating_sub(at) <= window {
                count += 1;
                earliest = earliest.min(at);
                latest = latest.max(at);
                sum += delta;
            }
        }

        if count == 0 || now.saturating_sub(latest) > rest {
            return 0.0;
        }

        // n samples cover n intervals but their timestamps span only n - 1.
        let n = count as f64;

        let span = if n > 1.0 && latest > earliest {
            (latest - earliest) as f64 * NS * n / (n - 1.0)
        } else {
            self.tuning.velocity_window * 0.5
        };

        if span <= 0.0 || !span.is_finite() {
            return 0.0;
        }

        let velocity = sum / span;

        if !velocity.is_finite() {
            return 0.0;
        }

        velocity.clamp(-self.tuning.fling_max, self.tuning.fling_max)
    }

    /// Advance to `now`; returns whether another frame is needed.
    pub fn tick(&mut self, now: u64) -> bool {
        self.advance(now);
        self.animating()
    }

    fn advance(&mut self, now: u64) {
        let dt = now.saturating_sub(self.clock) as f64 * NS;
        self.clock = self.clock.max(now);

        if dt == 0.0 {
            return;
        }

        match self.mode {
            Mode::Spring(goal) => self.spring(goal, dt),
            Mode::Fling => self.fling(dt),
            Mode::Idle | Mode::Pan => {}
        }
    }

    fn spring(&mut self, goal: f64, dt: f64) {
        let w = self.tuning.omega;
        let d0 = self.position - goal;
        let b = self.velocity + w * d0;
        let decay = (-w * dt).exp();
        let d = (d0 + b * dt) * decay;
        self.velocity = (self.velocity - w * b * dt) * decay;
        self.position = goal + d;

        if !(0.0..=self.max).contains(&self.position) {
            self.position = self.position.clamp(0.0, self.max);
            self.velocity = 0.0;
        }

        if d.abs() < 0.25 && self.velocity.abs() < self.tuning.settle_speed {
            self.position = goal;
            self.finish();
        }
    }

    fn fling(&mut self, dt: f64) {
        let k = self.tuning.friction;
        let travelled = self.velocity * (1.0 - (-k * dt).exp()) / k;
        let target = self.position + travelled;
        self.velocity *= (-k * dt).exp();
        self.position = target.clamp(0.0, self.max);

        if self.position != target || self.velocity.abs() < self.tuning.settle_speed {
            self.finish();
        }
    }
}
