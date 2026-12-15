//! One axis of a pointer scroll frame, applied to a [`Scroller`](super::Scroller).

use super::Scroller;

/// Detent size assumed for wheels that report pixels only (Wayland's customary 10 px per notch).
const LEGACY_PX_PER_NOTCH: f64 = 10.0;

/// One axis of a `wl_pointer.frame`, positive down or right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AxisFrame {
    /// Logical pixels.
    pub pixels: f64,
    /// Wheel detents; zero when the compositor sent none.
    pub notches: f64,
    /// The fingers left the pad on this axis.
    pub stop: bool,
    /// A wheel rather than fingers. Wheels become animated notches with acceleration.
    pub wheel: bool,
    /// Compositor timestamp, milliseconds.
    pub time: u32,
}

/// Translates axis frames into [`Scroller`] calls. Touchpads follow the fingers pixel for
/// pixel and fling after the stop. Compositor timestamps drive the finger velocity
/// estimate, so dispatch batching does not distort it.
#[derive(Default)]
pub struct Feed {
    /// Compositor milliseconds and the monotonic nanoseconds they were first seen at.
    anchor: Option<(u32, u64)>,
}

impl Feed {
    /// Wheel travel in detents, from the notches or from legacy pixels.
    pub fn detents(frame: AxisFrame) -> f64 {
        if frame.notches != 0.0 {
            frame.notches
        } else {
            frame.pixels / LEGACY_PX_PER_NOTCH
        }
    }

    /// Apply `frame` at monotonic time `now`.
    pub fn apply(&mut self, scroller: &mut Scroller, frame: AxisFrame, now: u64) {
        if frame.wheel {
            self.anchor = None;
            scroller.wheel(now, Self::detents(frame));
            return;
        }

        let at = self.stamp(frame.time, now);

        if frame.pixels != 0.0 {
            scroller.pan(at, frame.pixels);
        }

        if frame.stop {
            scroller.stop(at);
            self.anchor = None;
        }
    }

    /// Compositor time mapped onto the monotonic clock, anchored at the gesture's first frame.
    fn stamp(&mut self, time: u32, now: u64) -> u64 {
        let (ms, base) = *self.anchor.get_or_insert((time, now));
        base + u64::from(time.wrapping_sub(ms)) * 1_000_000
    }
}
