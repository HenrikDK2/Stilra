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
