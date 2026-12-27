//! Image change presentation: the configured style and one reversible transition.

use super::Frame;

/// How a newly decoded image replaces the current one.
///
/// ```text
/// use stilra_ui_previews::widgets::TransitionStyle;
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
}

/// Style and duration shared by every view of a loader.
///
/// ```text
/// use stilra_ui_previews::widgets::ImageMotion;
/// use stilra_ui_previews::widgets::TransitionStyle;
/// let motion = ImageMotion::new(TransitionStyle::Fade, 220_000_000);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageMotion {
    pub(super) style: TransitionStyle,
    pub(super) duration: u64,
    /// Nanoseconds a zoom glide takes; zero zooms instantly.
    pub(super) zoom: u64,
}

/// A zoom glides briefly, shorter than an image change.
const ZOOM_NS: u64 = 140_000_000;

impl ImageMotion {
    /// `style` over `duration` nanoseconds; no motion at zero.
    pub fn new(style: TransitionStyle, duration: u64) -> Self {
        let style = if duration == 0 {
            TransitionStyle::None
        } else {
            style
        };

        Self {
            style,
            duration,
            zoom: if duration == 0 { 0 } else { ZOOM_NS },
        }
    }

    /// A view that switches images in place, such as the Files preview. It still glides
    /// between zoom levels unless `animate` is false (reduced motion).
    pub fn embedded(animate: bool) -> Self {
        Self {
            zoom: if animate { ZOOM_NS } else { 0 },
            ..Self::new(TransitionStyle::None, 0)
        }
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
