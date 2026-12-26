//! Sign-in motion shared by the lock screen and the greeter: a staggered entrance, a short exit
//! and the pop of a freshly typed password dot. Timelines hold no timers: callers sample them
//! with the monotonic clock, repaint while `moving` and stop once settled.

/// Nominal entrance length in milliseconds, including the stagger between groups.
pub const ENTER_MS: u64 = 340;
/// Nominal exit length in milliseconds.
pub const LEAVE_MS: u64 = 160;
/// Nominal length of a keystroke's dot growth.
pub const POP_MS: u64 = 110;
/// Time between animation frames when the compositor offers no pacing.
pub const FRAME_NS: u64 = 16_666_667;
/// Stall fallback when a Wayland frame callback is already in flight, so 60Hz/30Hz
/// outputs are paced by the compositor rather than woken early by a timer.
pub const PACED_FALLBACK_NS: u64 = 50_000_000;

/// How far into view each group of the sign-in surface is: 0 hidden, 1 settled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub clock: f32,
    pub card: f32,
    /// Session and power controls; they fade without moving.
    pub chrome: f32,
    pub leaving: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Self::SETTLED
    }
}

impl Levels {
    pub const SETTLED: Self = Self {
        clock: 1.0,
        card: 1.0,
        chrome: 1.0,
        leaving: false,
    };

    pub const HIDDEN: Self = Self {
        clock: 0.0,
        card: 0.0,
        chrome: 0.0,
        leaving: false,
    };

    pub fn settled(self) -> bool {
        self == Self::SETTLED
    }

    /// How far the backdrop's blur has cleared: it clears with the exit, so the last frame
    /// shows the sharp backdrop the desktop starts on.
    pub fn unblur(self) -> f32 {
        if self.leaving { 1.0 - self.card } else { 0.0 }
    }

    /// Paint-only vertical offsets of the clock and the card: they rise into place and lift
    /// away on exit.
    pub fn offsets(self, travel: impl Fn(i32) -> i32) -> (i32, i32) {
        let (clock, card) = if self.leaving {
            (-travel(8), -travel(12))
        } else {
            (travel(20), travel(28))
        };

        (
            (clock as f32 * (1.0 - self.clock)).round() as i32,
            (card as f32 * (1.0 - self.card)).round() as i32,
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Entering,
    Resting,
    Leaving,
}

/// One frame of the entrance or exit.
#[derive(Clone, Copy)]
pub struct Frame {
    pub levels: Levels,
    /// Ask for another frame.
    pub moving: bool,
    /// Repaint now, including the final frame of a motion.
    pub repaint: bool,
}

/// Entrance on the first frame, exit on request. Motion that is off (reduced motion) rests at
/// once and exits immediately.
///
/// ```
/// use stilra_lock_screen::motion::Reveal;
/// let mut reveal = Reveal::new(|ms| ms * 1_000_000);
/// reveal.begin(0);
/// assert!(reveal.frame(0).moving);
/// assert!(!reveal.frame(400_000_000).moving);
/// ```
pub struct Reveal {
    phase: Phase,
    start: Option<u64>,
    enter: u64,
    leave: u64,
    live: bool,
    origin: Levels,
}

// Each group's delay and span within the entrance, in milliseconds.
const CLOCK: (u64, u64) = (0, 260);
const CARD: (u64, u64) = (60, 280);
const CHROME: (u64, u64) = (120, 220);

fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress).powi(3)
}

impl Reveal {
    /// `scale` converts nominal milliseconds to nanoseconds, or to 0 under reduced motion.
    pub fn new(scale: impl Fn(u64) -> u64) -> Self {
        let (enter, leave) = (scale(ENTER_MS), scale(LEAVE_MS));

        Self {
            phase: if enter == 0 {
                Phase::Resting
            } else {
                Phase::Entering
            },
            start: None,
            enter,
            leave,
            live: true,
            origin: Levels::SETTLED,
        }
    }

    /// Start the exit. Returns false when there is nothing to animate.
    pub fn leave(&mut self, now: u64) -> bool {
        if self.leave == 0 {
            return false;
        }

        if self.phase == Phase::Leaving {
            return !self.left(now);
        }

        self.origin = self.frame(now).levels;
        self.phase = Phase::Leaving;
        self.start = Some(now);
        self.live = true;
        true
    }

    /// The exit has run its course (or never ran, with reduced motion).
    pub fn left(&self, now: u64) -> bool {
        self.leave == 0
            || (self.phase == Phase::Leaving
                && self
                    .start
                    .is_some_and(|start| now.saturating_sub(start) >= self.leave))
    }

    fn group(&self, (delay, span): (u64, u64), elapsed: u64) -> f32 {
        let unit = self.enter as f32 / (ENTER_MS * 1_000_000) as f32;
        let begin = delay as f32 * 1_000_000.0 * unit;
        let length = span as f32 * 1_000_000.0 * unit;

        ease_out(((elapsed as f32 - begin) / length).clamp(0.0, 1.0))
    }

    /// Start the entrance, normally right after the first paint, so the clock runs from the
    /// first visible frame. Returns whether motion follows.
    pub fn begin(&mut self, now: u64) -> bool {
        if self.start.is_some() || self.phase != Phase::Entering {
            return false;
        }

        self.start = Some(now);
        self.live = true;
        true
    }

    pub fn frame(&mut self, now: u64) -> Frame {
        let Some(start) = self.start else {
            // Before the first paint the content waits, hidden, over the backdrop.
            let waiting = self.phase == Phase::Entering;
            let levels = if waiting {
                Levels::HIDDEN
            } else {
                Levels::SETTLED
            };
            let repaint = std::mem::replace(&mut self.live, false);

            return Frame {
                levels,
                moving: false,
                repaint: repaint && !waiting,
            };
        };
        let elapsed = now.saturating_sub(start);

        let (levels, moving) = match self.phase {
            Phase::Resting => (Levels::SETTLED, false),
            Phase::Entering if elapsed >= self.enter => {
                self.phase = Phase::Resting;
                (Levels::SETTLED, false)
            }
            Phase::Entering => (
                Levels {
                    clock: self.group(CLOCK, elapsed),
                    card: self.group(CARD, elapsed),
                    chrome: self.group(CHROME, elapsed),
                    leaving: false,
                },
                true,
            ),
            Phase::Leaving => {
                let t = (elapsed as f32 / self.leave as f32).min(1.0);
                let level = 1.0 - t * t;

                (
                    Levels {
                        clock: self.origin.clock * level,
                        card: self.origin.card * level,
                        chrome: self.origin.chrome * level,
                        // Reverse an unfinished rise along its original path.
                        leaving: self.origin.settled() || elapsed >= self.leave,
                    },
                    elapsed < self.leave,
                )
            }
        };

        let repaint = self.live;
        self.live = moving;

        Frame {
            levels,
            moving,
            repaint,
        }
    }
}

/// Growth of the newest password dot after each added character.
///
/// ```
/// use stilra_lock_screen::motion::Pop;
/// let mut pop = Pop::new(|ms| ms * 1_000_000);
/// pop.observe(1, 0);
/// assert!(pop.amount(0) < 1.0 && pop.moving(0));
/// assert_eq!(pop.amount(200_000_000), 1.0);
/// ```
pub struct Pop {
    count: usize,
    start: u64,
    duration: u64,
}

impl Pop {
    pub fn new(scale: impl Fn(u64) -> u64) -> Self {
        Self {
            count: 0,
            start: 0,
            duration: scale(POP_MS),
        }
    }

    /// Note the number of typed characters; a longer answer restarts the growth.
    pub fn observe(&mut self, count: usize, now: u64) {
        if count > self.count {
            self.start = now;
        }

        self.count = count;
    }

    pub fn moving(&self, now: u64) -> bool {
        self.count > 0 && now.saturating_sub(self.start) < self.duration
    }

    /// 0 to 1, with 1 meaning settled.
    pub fn amount(&self, now: u64) -> f32 {
        if self.duration == 0 {
            return 1.0;
        }

        ease_out((now.saturating_sub(self.start) as f32 / self.duration as f32).min(1.0))
    }
}

#[cfg(test)]
mod tests;
