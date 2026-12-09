//! Per-device settings shared by every pointing device.

use crate::accel::Profile;

/// How scrolling starts on a touchpad or a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollMethod {
    /// Two fingers on a touchpad.
    TwoFinger,
    /// One finger on the right edge strip of a touchpad.
    Edge,
    /// Motion while the middle button is held, for mice.
    OnButtonDown,
    /// Only wheels scroll.
    None,
}

/// Scrolling direction and trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scroll {
    /// Content follows the fingers.
    pub natural: bool,
    pub method: ScrollMethod,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            natural: false,
            method: ScrollMethod::TwoFinger,
        }
    }
}

/// What `input` blocks configure.
///
/// ```text
/// use stilra_input::{Profile, Settings};
///
/// let settings = Settings { tap: false, ..Settings::default() };
/// assert_eq!(settings.profile, Profile::Adaptive);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "independent device options")]
pub struct Settings {
    pub profile: Profile,
    /// -1 (slowest) to 1 (fastest).
    pub speed: f64,
    pub tap: bool,
    pub tap_drag: bool,
    pub drag_lock: bool,
    pub thumb_detection: bool,
    pub button_areas: bool,
    pub left_handed: bool,
    pub scroll: Scroll,
    pub disable_while_typing: bool,
}

impl Settings {
    /// Defaults for a mouse: constant gain, wheel scrolling only.
    pub fn mouse() -> Self {
        Self {
            profile: Profile::Flat,
            scroll: Scroll {
                natural: false,
                method: ScrollMethod::None,
            },
            ..Self::default()
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profile: Profile::Adaptive,
            speed: 0.0,
            tap: true,
            tap_drag: false,
            drag_lock: false,
            thumb_detection: false,
            button_areas: false,
            left_handed: false,
            scroll: Scroll::default(),
            disable_while_typing: true,
        }
    }
}
