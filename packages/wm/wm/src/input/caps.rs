//! Initial Caps Lock state from the keyboard or console LED.

use super::{LOCK_MODIFIER, State};

impl State {
    /// Seeds the locked modifier once from the backend.
    pub(crate) fn init_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>) {
        if std::mem::replace(&mut self.seat.caps_initialized, true) {
            return;
        }

        let Some(enabled) = read_led() else { return };
        let mut mods = self.seat.mods;
        mods[2] = (mods[2] & !LOCK_MODIFIER) | (u32::from(enabled) * LOCK_MODIFIER);
        self.modifiers(mods);
    }
}
