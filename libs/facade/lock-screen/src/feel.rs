//! The sign-in screens' motion state: entrance, exit, wrong-password shake and keystroke pop.

use crate::{
    motion::{Frame, Pop, Reveal},
    shake,
};

/// Timelines of one sign-in screen, sampled once per update.
///
/// ```
/// use stilra_lock_screen::feel::Feel;
/// let mut feel = Feel::new(|ms| ms * 1_000_000);
/// assert!(!feel.sample(0, 0).moving);
/// assert!(feel.begin(0));
/// ```
pub struct Feel {
    reveal: Reveal,
    pop: Pop,
    shake: Option<u64>,
    shake_ns: u64,
}

/// What one update paints and whether it must come back soon.
pub struct Sample {
    pub frame: Frame,
    pub shake: i32,
    pub pop: f32,
    /// Another frame is due: an entrance, exit, shake or dot is still moving.
    pub moving: bool,
}

impl Feel {
    /// `scale` converts nominal milliseconds to nanoseconds, or to 0 under reduced motion.
    pub fn new(scale: impl Fn(u64) -> u64) -> Self {
        Self {
            reveal: Reveal::new(&scale),
            pop: Pop::new(&scale),
            shake: None,
            shake_ns: scale(shake::DURATION_NS / 1_000_000),
        }
    }

    /// Reduced motion keeps the red field and the note, and skips the wobble.
    pub fn start_shake(&mut self, now: u64) {
        self.shake = (self.shake_ns != 0).then_some(now);
    }

    pub fn stop_shake(&mut self) {
        self.shake = None;
    }

    pub fn shaking(&self) -> bool {
        self.shake.is_some()
    }

    /// Start the entrance after the first paint. True when motion follows and another frame is due.
    pub fn begin(&mut self, now: u64) -> bool {
        self.reveal.begin(now)
    }

    /// Begin the exit; false when motion is off and the caller should finish at once.
    pub fn leave(&mut self, now: u64) -> bool {
        self.reveal.leave(now)
    }

    pub fn left(&self, now: u64) -> bool {
        self.reveal.left(now)
    }

    pub fn sample(&mut self, now: u64, typed: usize) -> Sample {
        self.pop.observe(typed, now);

        let offset = match self
            .shake
            .map(|started| shake::scaled_offset(started, now, self.shake_ns))
        {
            Some(Some(offset)) => offset,
            Some(None) => {
                self.shake = None;
                0
            }
            None => 0,
        };
        let frame = self.reveal.frame(now);

        Sample {
            moving: frame.moving || self.shake.is_some() || self.pop.moving(now),
            frame,
            shake: offset,
            pop: self.pop.amount(now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn everything_settles_and_stops_asking_for_frames() {
        let mut feel = Feel::new(|ms| ms * MS);
        feel.begin(0);
        feel.start_shake(0);
        assert!(feel.sample(0, 1).moving);
        let end = feel.sample(2_000 * MS, 1);
        assert!(!end.moving && end.shake == 0 && end.frame.levels.settled());
        assert!(!feel.shaking());
        assert!(!feel.sample(2_100 * MS, 1).moving);
    }

    #[test]
    fn reduced_motion_never_shakes_or_animates() {
        let mut feel = Feel::new(|_| 0);
        feel.start_shake(0);
        assert!(!feel.shaking());
        let sample = feel.sample(0, 3);
        assert!(!sample.moving && sample.pop == 1.0 && sample.frame.levels.settled());
        assert!(!feel.leave(0) && feel.left(0));
    }
}

#[test]
fn shake_respects_the_scaled_duration() {
    for duration in [190, 760] {
        let mut feel = Feel::new(|ms| ms * duration * 1_000_000 / 380);
        feel.start_shake(0);
        feel.sample(duration * 1_000_000 - 1, 0);
        assert!(feel.shaking());
        feel.sample(duration * 1_000_000, 0);
        assert!(!feel.shaking());
    }
}
