use crate::{
    ui::scroll::{Scroller, Tuning},
    wl::seat::{PointerEvent, ScrollSource},
};

use stilra_sys::time::monotonic_ns;

/// Detent size assumed for wheels that report pixels only (Wayland's customary 10 px per notch).
const LEGACY_PX_PER_NOTCH: f64 = 10.0;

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
    /// Compositor milliseconds and the monotonic nanoseconds they were first seen at.
    anchor: Option<(u32, u64)>,
}

impl ScrollFeed {
    /// Applies a scroll frame to `scroller`. Returns whether `event` was a scroll frame.
    pub fn apply(&mut self, scroller: &mut Scroller, event: PointerEvent) -> bool {
        let PointerEvent::Scroll {
            vertical,
            source,
            notches,
            stop,
            time,
            ..
        } = event
        else {
            return false;
        };

        let now = monotonic_ns();
        // Compositors that name no source are almost always plain wheels.
        let wheel = notches.1 != 0.0
            || matches!(
                source,
                ScrollSource::Wheel | ScrollSource::WheelTilt | ScrollSource::Unknown
            );

        if wheel {
            self.anchor = None;

            let detents = if notches.1 != 0.0 {
                notches.1
            } else {
                vertical / LEGACY_PX_PER_NOTCH
            };
            scroller.wheel(now, detents);
            return true;
        }

        let at = self.stamp(time, now);

        if vertical != 0.0 {
            scroller.pan(at, vertical);
        }

        if stop.1 {
            scroller.stop(at);
            self.anchor = None;
        }

        true
    }

    /// Compositor time mapped onto the monotonic clock, anchored at the gesture's first frame.
    fn stamp(&mut self, time: u32, now: u64) -> u64 {
        let (ms, base) = *self.anchor.get_or_insert((time, now));
        base + u64::from(time.wrapping_sub(ms)) * 1_000_000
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
