//! Timing and motion preferences for shell surfaces.

use std::time::Duration;

/// Motion speed for a shell surface, with zero duration under reduced motion.
///
/// ```
/// use stilra_app_surfaces::motion::MotionPreference;
/// let preference = MotionPreference::session();
/// let duration = preference.duration_ns(140);
/// ```
pub struct MotionPreference(f32);

impl MotionPreference {
    /// Use the session's active setting or the XDG config for standalone runs.
    pub fn session() -> Self {
        if Self::test_off() {
            return Self(0.0);
        }

        if let Ok(value) = std::env::var("STILRA_MOTION_SPEED")
            && let Some(preference) = Self::override_speed(
                &value,
                stilra_sys::test_string!("WM_TEST_TIME_SCALE")
                    .and_then(|scale| scale.parse().ok())
                    .unwrap_or(1),
            )
        {
            return preference;
        }

        let config = stilra_config::default_source().unwrap_or_default();

        Self::from_sources([config.as_str()])
    }

    pub fn from_sources<'a>(sources: impl IntoIterator<Item = &'a str>) -> Self {
        if Self::test_off() {
            return Self(0.0);
        }

        let mut enabled = true;
        let mut speed = 1.0;

        for source in sources {
            let mut depth = 0usize;
            let mut animations = false;

            for line in source.lines() {
                let line = stilra_config::uncomment(line).trim();

                if let Some(header) = stilra_config::block_header(line) {
                    if depth == 0 {
                        animations = header.trim() == "animations";
                    }

                    depth += usize::from(!line.ends_with('}'));
                    continue;
                }

                if line == "}" {
                    depth = depth.saturating_sub(1);
                    continue;
                }

                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };

                match (depth, animations, key.trim(), value.trim()) {
                    (0, _, "animations", "off") | (1, true, "enabled", "no") => enabled = false,
                    (0, _, "animations", "on") | (1, true, "enabled", "yes") => enabled = true,
                    (1, true, "speed", value) => {
                        if let Ok(multiplier) = value.parse::<f32>()
                            && (0.1..=10.0).contains(&multiplier)
                        {
                            speed = multiplier;
                        }
                    }
                    _ => {}
                }
            }
        }

        Self(if enabled { speed } else { 0.0 })
    }

    fn override_speed(value: &str, time_scale: u32) -> Option<Self> {
        let speed = value.parse::<f32>().ok()?;
        (speed == 0.0 || (0.1..=10.0 * time_scale.max(1) as f32).contains(&speed))
            .then_some(Self(speed))
    }

    fn test_off() -> bool {
        stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off")
    }

    /// False when the setting makes every transition immediate.
    pub fn enabled(&self) -> bool {
        self.0 != 0.0
    }

    pub fn duration_ns(&self, millis: u64) -> u64 {
        self.scaled_ns(Duration::from_millis(millis))
    }

    pub(crate) fn scaled_ns(&self, base: Duration) -> u64 {
        if !self.enabled() {
            return 0;
        }

        u64::try_from(base.div_f32(self.0).as_nanos())
            .unwrap_or(u64::MAX)
            .max(u64::from(!base.is_zero()))
    }
}

/// A finite transition sampled against a monotonic clock.
///
/// ```text
/// use stilra_app_surfaces::motion::Transition;
/// let transition = Transition::new(0, 100_000_000);
/// assert!(transition.ease(50_000_000) > 0.0);
/// ```
#[derive(Clone, Copy)]
pub struct Transition {
    start: u64,
    duration: u64,
}

impl Transition {
    pub fn new(start: u64, duration: u64) -> Self {
        Self { start, duration }
    }

    pub fn active(self, now: u64) -> bool {
        now.saturating_sub(self.start) < self.duration
    }

    pub fn progress(self, now: u64) -> f32 {
        if !self.active(now) {
            return 1.0;
        }

        now.saturating_sub(self.start) as f32 / self.duration as f32
    }

    pub fn ease(self, now: u64) -> f32 {
        let progress = self.progress(now);
        progress * progress * (3.0 - 2.0 * progress)
    }

    pub fn ease_out(self, now: u64) -> f32 {
        1.0 - (1.0 - self.progress(now)).powi(2)
    }

    /// Fast start with a long, soft landing; the card settles without overshoot.
    pub fn ease_out_quart(self, now: u64) -> f32 {
        1.0 - (1.0 - self.progress(now)).powi(4)
    }

    pub fn ease_out_cubic(self, now: u64) -> f32 {
        1.0 - (1.0 - self.progress(now)).powi(3)
    }

    pub fn ease_in_cubic(self, now: u64) -> f32 {
        self.progress(now).powi(3)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod curve_tests {
    use super::Transition;

    #[test]
    fn curves_run_from_zero_to_one_and_stay_ordered() {
        let t = Transition::new(0, 100);
        for curve in [
            Transition::ease_out_quart,
            Transition::ease_out_cubic,
            Transition::ease_in_cubic,
        ] {
            assert_eq!(curve(t, 0), 0.0);
            assert_eq!(curve(t, 100), 1.0);
            assert!(curve(t, 50) > 0.0 && curve(t, 50) < 1.0);
        }
        assert!(t.ease_out_quart(30) > t.ease_out_cubic(30));
        assert!(t.ease_out_cubic(30) > t.ease_out(30));
        assert!(t.ease_in_cubic(50) < 0.5);
    }
}
