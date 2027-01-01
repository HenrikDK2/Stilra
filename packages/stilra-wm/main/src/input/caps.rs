//! Initial Caps Lock state from the keyboard or console LED.

use super::State;
use crate::input::keymap::KeymapStateApi as _;

pub(crate) trait SeatCapsState {
    /// Seeds the locked modifier once from the backend.
    fn init_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>);
}

impl SeatCapsState for State {
    fn init_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>) {
        if let Some(mods) = self.seat.seed_caps_lock(read_led) {
            self.modifiers(mods);
        }
    }
}
