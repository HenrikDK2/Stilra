//! Account transition timing and the greeter's system motion preference.

use std::time::Duration;

/// Account row position and frame scheduling for one paint.
///
/// ```text
/// use stilra_app::lock_screen::sign_in::AccountMotion;
/// let mut motion = AccountMotion::new(0);
/// let frame = motion.frame(0);
/// assert_eq!(frame.position, 0.0);
/// assert!(!frame.moving);
/// ```
pub struct AccountFrame {
    pub position: f32,
    /// Request another compositor frame.
    pub moving: bool,
    /// Repaint this frame, including the final frame of a transition.
    pub changed: bool,
}

/// Tracks an account row selection using the shell animation preference.
/// ```no_run
/// use stilra_app::lock_screen::sign_in::AccountMotion;
/// let mut motion = AccountMotion::new(0);
/// motion.select(2, 0, true);
/// let frame = motion.frame(16_000_000);
/// ```
pub struct AccountMotion {
    duration: u64,
    origin: f32,
    target: usize,
    started: u64,
    moving: bool,
}

impl AccountMotion {
    pub fn enabled(&self) -> bool {
        self.duration != 0
    }

    pub fn new(target: usize) -> Self {
        Self {
            duration: crate::animations::duration(Duration::from_millis(220)),
            origin: target as f32,
            target,
            started: 0,
            moving: false,
        }
    }

    pub fn select(&mut self, target: usize, now: u64, animate: bool) {
        self.origin = self.position(now).0;
        self.target = target;
        self.started = now;
        let distance = (self.origin - target as f32).abs();
        self.moving = animate && self.duration > 0 && distance > 0.0;
    }

    pub fn frame(&mut self, now: u64) -> AccountFrame {
        let (position, active) = self.position(now);
        let changed = self.moving;
        self.moving = active;

        AccountFrame {
            position,
            moving: active,
            changed,
        }
    }

    fn position(&self, now: u64) -> (f32, bool) {
        let elapsed = now.saturating_sub(self.started);
        let target = self.target as f32;

        if !self.moving || elapsed >= self.duration {
            return (target, false);
        }

        let progress = elapsed as f32 / self.duration as f32;
        let eased = progress * progress * (3.0 - 2.0 * progress);

        (self.origin + (target - self.origin) * eased, true)
    }
}
