//! Who gets the mouse wheel over the detail card: its list or a slider row inside it.
//!
//! A wheel notch scrolls the list. A volume slider row takes the notch only when the list
//! has nothing to scroll, or when the pointer has rested on that row for `DWELL` and no
//! list scroll happened within `GESTURE`. Rows glide under a still pointer while the list
//! scrolls, so a scroll gesture never turns into a volume change half way through.

const MS: u64 = 1_000_000;
/// Wheel events closer than this belong to one scroll gesture.
const GESTURE: u64 = 300 * MS;
/// The pointer has to rest on a slider row this long before the wheel adjusts it.
const DWELL: u64 = 500 * MS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    List,
    Slider,
}

#[derive(Default)]
pub struct Wheel {
    /// Time of the latest wheel notch that scrolled the list.
    scrolled: Option<u64>,
    /// Time the part under the pointer last changed.
    entered: u64,
}

impl Wheel {
    /// The part of the card under the pointer changed at `now` (nanoseconds).
    pub fn entered(&mut self, now: u64) {
        self.entered = now;
    }

    /// Routes a wheel notch at `now` over a slider row (`over_slider`) or another row.
    pub fn route(&mut self, now: u64, overflow: bool, over_slider: bool) -> Route {
        let gesture = self
            .scrolled
            .is_some_and(|last| now.saturating_sub(last) < GESTURE);
        let rested = now.saturating_sub(self.entered) >= DWELL;

        if over_slider && (!overflow || !gesture && rested) {
            return Route::Slider;
        }

        self.scrolled = Some(now);

        Route::List
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 10_000 * MS;

    #[test]
    fn wheel_over_a_slider_row_keeps_scrolling_a_long_list() {
        let mut wheel = Wheel::default();
        wheel.entered(START);

        // The pointer rests on the slider row, then the wheel starts.
        let mut now = START + 2_000 * MS;
        assert_eq!(wheel.route(now, true, false), Route::List);

        // Rows slide under the pointer; the slider row arrives under it mid-gesture.
        for _ in 0..40 {
            now += 30 * MS;
            wheel.entered(now);
            assert_eq!(wheel.route(now, true, true), Route::List);
        }
    }

    #[test]
    fn slider_takes_the_wheel_after_the_pointer_rests() {
        let mut wheel = Wheel::default();
        wheel.entered(START);

        assert_eq!(wheel.route(START + 100 * MS, true, true), Route::List);
        assert_eq!(wheel.route(START + 2_000 * MS, true, true), Route::Slider);
    }

    #[test]
    fn short_list_gives_the_wheel_to_the_slider() {
        let mut wheel = Wheel::default();
        wheel.entered(START);

        assert_eq!(wheel.route(START + MS, false, true), Route::Slider);
    }

    #[test]
    fn scroll_gesture_blocks_the_slider_even_after_a_rest() {
        let mut wheel = Wheel::default();
        wheel.entered(START);

        assert_eq!(wheel.route(START + 2_000 * MS, true, false), Route::List);
        assert_eq!(wheel.route(START + 2_200 * MS, true, true), Route::List);
    }
}
