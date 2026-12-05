//! Account transition timing and the greeter's system motion preference.

use std::{fs, time::Duration};

/// Account row position and frame scheduling for one paint.
///
/// ```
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
    pub fn new(target: usize) -> Self {
        Self {
            duration: duration(),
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

fn duration() -> u64 {
    if std::env::var_os("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off") {
        return 0;
    }

    let system = fs::read_to_string("/etc/stilra/config").unwrap_or_default();
    let defaults = std::env::var_os("STILRA_DEFAULT_CONFIG")
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let mut enabled = true;
    let mut speed = 1.0;

    for (key, value) in stilra_config::block_settings(&defaults, "animations")
        .chain(stilra_config::block_settings(&system, "animations"))
    {
        match (key, value) {
            ("enabled", "no") => enabled = false,
            ("enabled", "yes") => enabled = true,
            ("speed", value) => {
                if let Ok(multiplier) = value.parse::<f32>()
                    && (0.1..=10.0).contains(&multiplier)
                {
                    speed = multiplier;
                }
            }
            _ => {}
        }
    }

    if enabled {
        Duration::from_millis(220).div_f32(speed).as_nanos() as u64
    } else {
        0
    }
}
