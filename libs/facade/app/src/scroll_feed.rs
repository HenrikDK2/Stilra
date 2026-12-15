use crate::{
    ui::scroll::{AxisFrame, Feed, Scroller, Tuning},
    wl::seat::{PointerEvent, ScrollSource},
};

use stilra_sys::time::monotonic_ns;

/// Translates `wl_pointer` scroll frames into [`Scroller`] calls, so every surface
/// scrolls the same way.
///
/// Wheels (`axis_value120`, `axis_discrete`, `axis_source` wheel or no source) become animated
/// notches with acceleration. Touchpads follow the fingers pixel for pixel and fling after
/// `axis_stop`. Compositor
/// timestamps drive the finger velocity estimate, so dispatch batching does not distort it.
///
/// ```
/// use stilra_app::{ScrollFeed, ui::scroll::{Scroller, Tuning}};
/// let mut scroller = Scroller::new(Tuning::default());
/// let mut feed = ScrollFeed::default();
/// # let _ = (&mut scroller, &mut feed);
/// ```
#[derive(Default)]
pub struct ScrollFeed {
    feed: Feed,
}

impl ScrollFeed {
    /// The horizontal and vertical axes of a scroll frame, for surfaces that scroll both.
    pub fn axes(event: PointerEvent) -> Option<(AxisFrame, AxisFrame)> {
        let PointerEvent::Scroll {
            vertical,
            horizontal,
            source,
            notches,
            stop,
            time,
            ..
        } = event
        else {
            return None;
        };

        // Compositors that name no source are almost always plain wheels.
        let named = matches!(
            source,
            ScrollSource::Wheel | ScrollSource::WheelTilt | ScrollSource::Unknown
        );
        let axis = |pixels, notches, stop| AxisFrame {
            pixels,
            notches,
            stop,
            wheel: notches != 0.0 || named,
            time,
        };

        Some((
            axis(horizontal, notches.0, stop.0),
            axis(vertical, notches.1, stop.1),
        ))
    }

    /// Applies a scroll frame to `scroller`. Returns whether `event` was a scroll frame.
    pub fn apply(&mut self, scroller: &mut Scroller, event: PointerEvent) -> bool {
        let Some((_, vertical)) = Self::axes(event) else {
            return false;
        };
        self.feed.apply(scroller, vertical, monotonic_ns());

        true
    }

    /// Whether the session's motion preference allows scroll animation. Reads the config:
    /// call when a surface opens, not per event.
    pub fn session_animates() -> bool {
        crate::motion::MotionPreference::session().duration_ns(1000) != 0
    }

    /// Reduced-motion aware tuning from the session's motion preference.
    pub fn tuning(animate: bool) -> Tuning {
        if animate {
            Tuning::default()
        } else {
            Tuning::reduced()
        }
    }
}
