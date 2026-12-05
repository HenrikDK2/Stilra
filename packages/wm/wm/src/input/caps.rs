//! Caps Lock feedback: each press of the key shows the new state through `osd caps`.

use super::{LOCK_MODIFIER, State};
use wm_core::keymap::{CAPS_OFF_COMMAND, CAPS_ON_COMMAND};

impl State {
    /// Seeds the locked modifier from the backend without opening a popup.
    pub(crate) fn init_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>) {
        if std::mem::replace(&mut self.caps_initialized, true) {
            return;
        }

        let Some(enabled) = read_led() else { return };
        let mut mods = self.mods;
        mods[2] = (mods[2] & !LOCK_MODIFIER) | (u32::from(enabled) * LOCK_MODIFIER);
        self.modifiers(mods);
    }

    /// Reports the same state sent to the focused client.
    pub(super) fn show_caps_lock(&mut self) {
        let command = if self.mods[2] & LOCK_MODIFIER != 0 {
            CAPS_ON_COMMAND
        } else {
            CAPS_OFF_COMMAND
        };
        let _ = self.programs.spawn(command);
    }
}
