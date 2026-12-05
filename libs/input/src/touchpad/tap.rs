//! Tap detection: a short touch without travel is a click.

use crate::codes::*;

/// Longest touch that still taps.
const TAP_MAX_US: u64 = 200_000;
/// Travel beyond this is a move, not a tap.
const TAP_MAX_TRAVEL_MM: f64 = 2.0;

/// One touch sequence, from the first finger down to the last up.
#[derive(Debug, Default)]
pub(super) struct Tap {
    start_us: u64,
    most_fingers: usize,
    travel_mm: f64,
    /// A click, scroll or gesture already used this sequence.
    spent: bool,
}

impl Tap {
    /// Fingers went up to `count`; `first` starts a new sequence.
    pub fn fingers(&mut self, first: bool, count: usize, time_us: u64) {
        if first {
            *self = Self {
                start_us: time_us,
                ..Self::default()
            };
        }

        self.most_fingers = self.most_fingers.max(count);
    }

    pub fn travel(&mut self, millimetres: f64) {
        self.travel_mm += millimetres;
    }

    pub fn spend(&mut self) {
        self.spent = true;
    }

    /// All fingers are up: the button a tap clicks, if it was one.
    pub fn lifted(&mut self, enabled: bool, time_us: u64) -> Option<u16> {
        let quick = time_us.saturating_sub(self.start_us) <= TAP_MAX_US;
        let still = self.travel_mm <= TAP_MAX_TRAVEL_MM;
        let spent = std::mem::replace(&mut self.spent, true);

        if !enabled || spent || !quick || !still {
            return None;
        }

        match self.most_fingers {
            1 => Some(BTN_LEFT),
            2 => Some(BTN_RIGHT),
            3 => Some(BTN_MIDDLE),
            _ => None,
        }
    }
}
