//! Initial Caps Lock state from the keyboard or console LED.

use super::State;

impl State {
    /// Seeds the locked modifier once from the backend.
    pub(crate) fn init_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>) {
        if let Some(mods) = self.seat.seed_caps_lock(read_led) {
            self.modifiers(mods);
        }
    }
}
