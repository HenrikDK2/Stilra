//! Pointer acceleration profiles.

/// How speed scales motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Constant gain: the pointer moves proportionally to the hand.
    Flat,
    /// Gain grows with speed: slow moves are precise, fast moves cover distance.
    Adaptive,
}

/// Gain at rest for the adaptive profile.
const SLOW_GAIN: f64 = 0.8;
/// Gain added per pixel per millisecond of speed.
const GAIN_PER_SPEED: f64 = 0.25;
const FAST_GAIN: f64 = 2.5;

/// Turns raw motion into pointer motion.
///
/// ```text
/// use stilra_input::{Accel, Profile};
///
/// let flat = Accel::new(Profile::Flat, 0.0);
/// assert_eq!(flat.apply(3.0, -4.0, 8_000), (3.0, -4.0));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Accel {
    profile: Profile,
    /// Factor from the speed setting: `2^speed`.
    scale: f64,
}

impl Accel {
    /// `speed` runs from -1 (half gain) to 1 (double gain) and is clamped.
    pub fn new(profile: Profile, speed: f64) -> Self {
        Self {
            profile,
            scale: speed.clamp(-1.0, 1.0).exp2(),
        }
    }

    /// Scales motion of `dx`, `dy` pixels that took `dt_us` microseconds.
    pub fn apply(&self, dx: f64, dy: f64, dt_us: u64) -> (f64, f64) {
        let gain = match self.profile {
            Profile::Flat => self.scale,
            Profile::Adaptive => {
                let milliseconds = (dt_us.max(1) as f64) / 1000.0;
                let speed = dx.hypot(dy) / milliseconds;

                self.scale * (SLOW_GAIN + speed * GAIN_PER_SPEED).min(FAST_GAIN)
            }
        };

        (dx * gain, dy * gain)
    }
}
