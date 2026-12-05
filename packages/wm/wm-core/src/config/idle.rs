//! Idle policy: the stages the compositor runs as the user stays away.

use std::time::Duration;

/// Settings from the `idle { }` block. Each stage is `None` when `off`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Idle {
    /// Dim the screen.
    pub dim: Option<Duration>,
    /// Run the session lock program.
    pub lock: Option<Duration>,
    /// Power the output off.
    pub screen_off: Option<Duration>,
    /// Suspend the machine; off by default.
    pub suspend: Option<Duration>,
    /// Multiplies every timeout while running on battery; 1.0 changes nothing.
    pub on_battery: f32,
    /// Count a fullscreen window as an idle inhibitor.
    pub inhibit_fullscreen: bool,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            dim: Some(Duration::from_secs(4 * 60)),
            lock: Some(Duration::from_secs(5 * 60)),
            screen_off: Some(Duration::from_secs(10 * 60)),
            suspend: None,
            on_battery: 1.0,
            inhibit_fullscreen: false,
        }
    }
}

/// Range of the `on-battery` multiplier.
pub const BATTERY_RANGE: std::ops::RangeInclusive<f32> = 0.1..=1.0;
