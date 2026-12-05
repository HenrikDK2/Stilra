//! Caps Lock feedback: each press of the key shows the new state through `osd caps`.

use crate::state::State;
use wm_core::keymap::{CAPS_OFF_COMMAND, CAPS_ON_COMMAND};

/// Evdev `KEY_CAPSLOCK`.
const KEY_CAPS_LOCK: u32 = 58;

impl State {
    /// A Caps Lock press toggles the tracked state and starts `osd caps on|off`.
    ///
    /// The key itself still reaches the focused client. A missing `osd` is silent: the
    /// indicator is optional.
    pub(super) fn track_caps_lock(&mut self, key: u32, down: bool) {
        if key != KEY_CAPS_LOCK || !down {
            return;
        }

        self.caps_lock = !self.caps_lock;

        let command = if self.caps_lock {
            CAPS_ON_COMMAND
        } else {
            CAPS_OFF_COMMAND
        };
        let _ = self.programs.spawn(command);
    }
}
