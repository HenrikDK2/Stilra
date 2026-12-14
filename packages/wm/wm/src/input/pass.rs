//! Pass routing: keys an app rule claims (`global-keys`, `exclusive-keys`) go to that
//! app's surface instead of the focused one, press and matching release. Xwayland
//! rules and the drag-and-drop grab here; delivery in `wm_input::route`.

use super::{key_delivery::seat_context, *};

impl State {
    pub(super) fn release_pass(&mut self, time: u32, key: u32) {
        self.route_xrule(
            time,
            Combo {
                key,
                modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            },
            false,
            false,
        );
        let ctx = seat_context!(self);
        wm_input::route::release_pass(ctx, time, key);
        self.dnd_key(key, false);
    }

    pub(super) fn pass_press(&mut self, time: u32, combo: Combo, bound: bool) -> bool {
        let Some(exclusive) = self.seat.keys.pass_mode(combo) else {
            return false;
        };

        if bound && !exclusive {
            return false;
        }

        self.route_xrule(time, combo, true, exclusive);
        let ctx = seat_context!(self);

        if let Some(surface) = wm_input::route::pass_press(ctx, time, combo, exclusive) {
            self.seat.handlers.grab_press = Some(crate::handlers::dnd_grab::Press::new(
                surface,
                self.serial,
                crate::handlers::dnd_grab::Grab::Keyboard(combo.key),
            ));
        }

        true
    }
}
