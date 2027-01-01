//! Mouse buttons for X11 input hooks. Xwayland turns `wl_pointer.button` into X events,
//! XInput2 raw ones included, but only gets them while its own surface is under the pointer.
//! Hooks such as Discord's keybind recorder listen on the root for raw buttons whichever window
//! has focus, so a non-primary button pressed over a Wayland-native window is also sent to
//! Xwayland's pointer (`--xwayland-keys none` never forwards). Buttons only: no motion, no
//! position, no left or right button, which would click whatever X window Xwayland last saw.

use super::{Keys, Peer};
use crate::handlers::input_lock::SeatInputLockState as _;
use crate::input::pointer::PointerEventStateApi as _;
use stilra_input::keys::{BTN_MIDDLE, BTN_TASK};
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};

/// Whether a button press over a native window also goes to Xwayland.
fn forwards(keys: Keys, button: u32, locked: bool) -> bool {
    keys != Keys::None && !locked && (BTN_MIDDLE..=BTN_TASK).contains(&button)
}

pub(crate) trait XButtonState {
    /// A button we sent to Xwayland is released with it, wherever the pointer is by then.
    fn release_xbutton(&mut self, time: u32, button: u32);

    /// Sends a freshly pressed non-primary button to Xwayland while another client is under
    /// the pointer.
    fn pass_xbutton(&mut self, time: u32, button: u32);
}

impl XButtonState for crate::State {
    fn release_xbutton(&mut self, time: u32, button: u32) {
        let bit = 1u8 << (button.wrapping_sub(BTN_MIDDLE) & 7);

        if !(BTN_MIDDLE..=BTN_TASK).contains(&button) || self.x.buttons & bit == 0 {
            return;
        }

        self.x.buttons &= !bit;

        // Over an X11 window the regular delivery sends the release.
        if !self.xwayland_under_pointer() {
            self.send_xbutton(time, button, ButtonState::Released);
        }
    }

    fn pass_xbutton(&mut self, time: u32, button: u32) {
        if !forwards(self.x.keys, button, self.shortcuts_inhibited())
            || self.xwayland_under_pointer()
        {
            return;
        }

        self.x.buttons |= 1u8 << (button - BTN_MIDDLE);
        self.send_xbutton(time, button, ButtonState::Pressed);
    }
}

trait XButtonStateLocal {
    fn xpointers(&self) -> impl Iterator<Item = &wayland_server::protocol::wl_pointer::WlPointer>;

    fn xwayland_under_pointer(&self) -> bool;

    fn send_xbutton(&mut self, time: u32, button: u32, state: ButtonState);
}

impl XButtonStateLocal for crate::State {
    fn xpointers(&self) -> impl Iterator<Item = &wayland_server::protocol::wl_pointer::WlPointer> {
        self.seat
            .pointers
            .iter()
            .filter(|p| p.client().is_some_and(|c| c.get_data::<Peer>().is_some()))
    }

    fn xwayland_under_pointer(&self) -> bool {
        self.pointer_targets()
            .any(|p| p.client().is_some_and(|c| c.get_data::<Peer>().is_some()))
    }

    fn send_xbutton(&mut self, time: u32, button: u32, state: ButtonState) {
        self.serial = self.serial.wrapping_add(1);

        for p in self.xpointers() {
            p.button(self.serial, time, button, state);

            if p.version() >= 5 {
                p.frame();
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn forwards_only_non_primary_buttons_unless_none_or_locked() {
        for keys in [Keys::Rules, Keys::All] {
            assert!(!forwards(keys, 272, false) && !forwards(keys, 273, false));
            assert!((274..=279).all(|button| forwards(keys, button, false)));
            assert!(!forwards(keys, 275, true) && !forwards(keys, 280, false));
        }

        assert!((272..=279).all(|button| !forwards(Keys::None, button, false)));
    }
}
