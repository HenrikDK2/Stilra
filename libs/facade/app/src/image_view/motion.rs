//! Image change presentation: the configured style and one reversible transition.

use std::fs;

use crate::motion::MotionPreference;

use super::Frame;

const DURATION_MS: u64 = 220;

/// How a newly decoded image replaces the current one.
///
/// ```
/// use stilra_app::image_view::TransitionStyle;
/// assert_eq!(TransitionStyle::parse("fade"), Some(TransitionStyle::Fade));
/// assert_eq!(TransitionStyle::parse("wipe"), None);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransitionStyle {
    None,
    Fade,
    Slide,
}

impl TransitionStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "fade" => Some(Self::Fade),
            "slide" => Some(Self::Slide),
            _ => None,
        }
    }

    /// The `image-viewer { transition = ... }` setting; slide when absent or invalid.
    pub(super) fn from_source(source: &str) -> Self {
        stilra_config::block_settings(source, "image-viewer")
            .filter(|(key, _)| *key == "transition")
            .filter_map(|(_, value)| Self::parse(value.trim()))
            .last()
            .unwrap_or(Self::Slide)
    }
}

/// Style and duration shared by every view of a loader.
///
/// ```
/// use stilra_app::image_view::{ImageMotion, TransitionStyle};
/// let motion = ImageMotion::from_config("image-viewer {\n transition = none\n}\n");
/// assert_eq!(motion, ImageMotion::from_config("image-viewer {\n transition = none\n}\n"));
/// let _ = TransitionStyle::Slide;
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageMotion {
    pub(super) style: TransitionStyle,
    pub(super) duration: u64,
}

impl ImageMotion {
    /// The settings in a config text the host already read, such as an explicit `--config`.
    pub fn from_config(source: &str) -> Self {
        Self::from_source(source, &MotionPreference::from_sources([source]))
    }

    /// The session's config at the default path, for hosts without a config of their own.
    pub fn session() -> Self {
        let source = stilra_config::default_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();

        Self::from_source(&source, &MotionPreference::session())
    }

    pub fn from_source(source: &str, motion: &MotionPreference) -> Self {
        let duration = motion.duration_ns(DURATION_MS);

        let style = if duration == 0 {
            TransitionStyle::None
        } else {
            TransitionStyle::from_source(source)
        };

        Self { style, duration }
    }
}

/// Direction of travel for a slide: Next enters from the right, Previous from the left.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Heading {
    Next,
    Previous,
}

/// An incoming frame with progress that can run back to the frame it replaces.
pub(super) struct Motion {
    pub frame: Frame,
    pub heading: Heading,
    start: u64,
    from: f64,
    forward: bool,
    duration: u64,
}

impl Motion {
    pub fn new(frame: Frame, heading: Heading, now: u64, duration: u64) -> Self {
        Self {
            frame,
            heading,
            start: now,
            from: 0.0,
            forward: true,
            duration,
        }
    }

    pub fn forward(&self) -> bool {
        self.forward
    }

    /// Linear progress of the incoming frame, from 0 (hidden) to 1 (settled).
    pub fn amount(&self, now: u64) -> f64 {
        let progress = now.saturating_sub(self.start) as f64 / self.duration as f64;

        if self.forward {
            (self.from + progress).min(1.0)
        } else {
            (self.from - progress).max(0.0)
        }
    }

    /// Eased progress used for drawing.
    pub fn eased(&self, now: u64) -> f64 {
        let rest = 1.0 - self.amount(now);

        1.0 - rest * rest * rest
    }

    pub fn finished(&self, now: u64) -> bool {
        let amount = self.amount(now);

        if self.forward {
            amount == 1.0
        } else {
            amount == 0.0
        }
    }

    /// Run toward the settled (`forward`) or replaced frame from the current position.
    pub fn direct(&mut self, now: u64, forward: bool) {
        if self.forward != forward {
            self.from = self.amount(now);
            self.start = now;
            self.forward = forward;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_defaults_to_slide_and_takes_the_last_valid_value() {
        assert_eq!(TransitionStyle::from_source(""), TransitionStyle::Slide);
        let source = "image-viewer {\n transition = fade\n transition = bogus\n}\n";
        assert_eq!(TransitionStyle::from_source(source), TransitionStyle::Fade);
        let none = "image-viewer { }\nimage-viewer {\n transition = none\n}\n";
        assert_eq!(TransitionStyle::from_source(none), TransitionStyle::None);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let off = MotionPreference::from_sources(["animations = off"]);
        let settings = ImageMotion::from_source("image-viewer {\n transition = slide\n}\n", &off);
        assert_eq!(settings.style, TransitionStyle::None);
        assert_eq!(settings.duration, 0);
    }
}
