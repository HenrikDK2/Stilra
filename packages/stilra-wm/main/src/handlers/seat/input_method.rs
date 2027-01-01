//! Input methods: `zwp_text_input_manager_v3` (text fields, `text_input.rs`) and
//! `zwp_input_method_manager_v2` (the seat's single input method, `method.rs`, with its popup
//! surface in `popup.rs` and keyboard grab in `grab.rs`). The compositor relays between them:
//! a text field gets `enter`/`leave` with keyboard focus; once it enables itself, the input
//! method is activated with its state; the input method's preedit and commit go back to
//! that text field.

use crate::handlers::input_method::popup::InputMethodPopupState as _;
use crate::user_data::Data;
mod grab;
pub(crate) use grab::ImeGrab;
use grab::ImeGrabBind as _;
pub(crate) mod method;
pub(crate) mod popup;
mod text_input;

use crate::handlers::*;
use wayland_protocols::wp::text_input::zv3::server::{
    zwp_text_input_manager_v3 as ti_manager, zwp_text_input_v3 as ti,
};
use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_keyboard_grab_v2 as grab_object,
    zwp_input_method_manager_v2 as method_manager, zwp_input_method_v2 as method_object,
    zwp_input_popup_surface_v2 as popup_object,
};
pub(crate) use wm_shell_model::input_method::InputMethod;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ti_manager::ZwpTextInputManagerV3, _>(1, Data(()));
    display.create_global::<State, method_manager::ZwpInputMethodManagerV2, _>(1, Data(()));
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SeatInputMethodState: Sized {
    /// Keyboard focus changed: text-input `enter` and `leave`.
    fn ime_focus(&mut self);

    /// Send the final leave while the Wayland surface can still be named.
    fn ime_surface_destroying(&mut self, surface: &wl_surface::WlSurface);
}

impl SeatInputMethodState for State {
    /// Keyboard focus changed: text-input `enter` and `leave`.
    fn ime_focus(&mut self) {
        let focused = self
            .focused
            .as_ref()
            .filter(|_| !self.session.greeter && !self.session.lock.locked());
        self.ime.focus(focused);
        self.position_input_popups();
    }

    /// Send the final leave while the Wayland surface can still be named.
    fn ime_surface_destroying(&mut self, surface: &wl_surface::WlSurface) {
        if self.focused.as_ref() == Some(surface) {
            self.ime.focus(None);
            self.position_input_popups();
        }
    }
}

/// Private helpers of [`State`] for this module.
trait SeatInputMethodLocalState: Sized {
    fn ime_text_input_commit(&mut self, object: &ti::ZwpTextInputV3);

    fn ime_method_bound(&mut self);
}

impl SeatInputMethodLocalState for State {
    fn ime_text_input_commit(&mut self, object: &ti::ZwpTextInputV3) {
        self.ime.commit(object);
        self.position_input_popups();
    }

    fn ime_method_bound(&mut self) {
        self.ime.method_bound();
        self.position_input_popups();
    }
}
