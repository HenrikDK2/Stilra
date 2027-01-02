//! Replays the keys held while Xwayland applied a focus change.

use crate::input::key_delivery::KeyDeliveryState as _;

pub(crate) trait XKeyFocusState {
    fn finish_xfocus(&mut self, window: u32);
}

impl XKeyFocusState for crate::State {
    fn finish_xfocus(&mut self, window: u32) {
        if self.x.focus.window != Some(window) {
            return;
        }

        if !self.surfaces.iter().any(|surface| {
            surface.x.window == Some(window)
                && surface.mapped
                && surface.rect.is_some()
                && Some(&surface.obj) == self.focused.as_ref()
        }) {
            self.change_xfocus(None);
            return;
        }

        let overflowed = self.x.focus.overflowed();
        let keys = std::mem::take(&mut self.x.focus.keys);
        self.x.focus.finish();
        for event in keys {
            self.replay_xkey(event);
        }
        // Lost queue history may include an up for an earlier delivered press.
        // Retire only client delivery; physical/source ownership remains intact.
        if overflowed {
            self.release_delivered_keys();
        }
        self.seat.send_modifiers(self.serial, self.focused.as_ref());
    }
}
