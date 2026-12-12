//! Wheel and touchpad scroll as image navigation.

/// Pixels a touchpad swipe has to travel before it flips an image.
const SWIPE: f64 = 40.0;

#[derive(Default)]
pub(super) struct Scroll {
    wheel: i32,
    swipe: f64,
}

impl Scroll {
    /// Signed image steps. A wheel frame can contain part of a detent or several
    /// detents. Touchpad swipes flip once until a stop or reversal.
    pub fn steps(&mut self, vertical: f64, notches: f64, stopped: bool) -> i32 {
        if stopped {
            *self = Self::default();
            return 0;
        }

        if notches != 0.0 {
            self.swipe = 0.0;
            // Keep Wayland axis_value120 units so fractional steps sum exactly.
            let total = self.wheel.saturating_add((notches * 120.0).round() as i32);
            self.wheel = total % 120;
            return total / 120;
        }

        if vertical == 0.0 {
            return 0;
        }

        self.wheel = 0;
        if self.swipe.signum() != vertical.signum() {
            self.swipe = 0.0;
        }

        if self.swipe.abs() >= SWIPE {
            return 0;
        }

        self.swipe += vertical;

        if self.swipe.abs() >= SWIPE {
            self.swipe.signum() as i32
        } else {
            0
        }
    }
}
