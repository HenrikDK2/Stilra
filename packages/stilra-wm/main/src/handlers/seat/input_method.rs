//! Input methods: `zwp_text_input_manager_v3` (text fields, `text_input.rs`) and
//! `zwp_input_method_manager_v2` (the seat's single input method, `method.rs`, with its popup
//! surface in `popup.rs` and keyboard grab in `grab.rs`). The compositor relays between them:
//! a text field gets `enter`/`leave` with keyboard focus; once it enables itself, the input
//! method is activated with its state; the input method's preedit and commit go back to
//! that text field.

use crate::handlers::user_data::Data;
mod grab;
mod method;
mod popup;
mod text_input;

use crate::capture::policy::access::can_use_method;
use crate::handlers::*;
use text_input::{ALL, CAUSE, CONTENT, SURROUNDING, TextInput};
use wayland_protocols::wp::text_input::zv3::server::{
    zwp_text_input_manager_v3 as ti_manager, zwp_text_input_v3 as ti,
};

use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_keyboard_grab_v2 as grab_object,
    zwp_input_method_manager_v2 as method_manager, zwp_input_method_v2 as method_object,
    zwp_input_popup_surface_v2 as popup_object,
};

pub(crate) use popup::PopupRole;

/// Cursor rectangle in surface-local logical coordinates: x, y, width, height.
pub(crate) type CursorRectangle = (i32, i32, i32, i32);

/// Text fields, the input method and its grab.
#[derive(Default)]
pub(crate) struct InputMethod {
    text_inputs: Vec<TextInput>,
    method: Option<method::Method>,
    /// The text field the input method works for.
    active: Option<ti::ZwpTextInputV3>,
    grab: grab::Grab,
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ti_manager::ZwpTextInputManagerV3, _>(1, Data(()));
    display.create_global::<State, method_manager::ZwpInputMethodManagerV2, _>(1, Data(()));
}

impl InputMethod {
    /// Cursor rectangle of the active text field and the surface it belongs to.
    pub(crate) fn cursor(&self) -> Option<(&wl_surface::WlSurface, CursorRectangle)> {
        let active = self.active.as_ref()?;
        let input = self
            .text_inputs
            .iter()
            .find(|input| input.object == *active)?;

        Some((input.surface.as_ref()?, input.current.fields.rectangle))
    }

    /// Keyboard focus moved: text fields of the old surface's client get `leave` and are
    /// disabled, those of the new client get `enter`.
    fn focus(&mut self, focused: Option<&wl_surface::WlSurface>) {
        for input in &mut self.text_inputs {
            if !input.object.is_alive() {
                continue;
            }

            let wanted = focused.filter(|surface| surface.id().same_client_as(&input.object.id()));

            if input.surface.as_ref() == wanted {
                continue;
            }

            if let Some(old) = input.surface.take() {
                if old.is_alive() {
                    input.object.leave(&old);
                }

                input.disable();
                Self::deactivate(&mut self.method, &mut self.active, &input.object);
            }

            if let Some(new) = wanted {
                input.object.enter(new);
                input.surface = Some(new.clone());
            }
        }
    }

    /// Deactivates the input method if it works for `object`.
    fn deactivate(
        method: &mut Option<method::Method>,
        active: &mut Option<ti::ZwpTextInputV3>,
        object: &ti::ZwpTextInputV3,
    ) {
        if active.as_ref() != Some(object) {
            return;
        }

        *active = None;

        if let Some(method) = method.as_mut().filter(|method| method.object.is_alive()) {
            method.object.deactivate();
            method.send_done();
            method.reset();
        }
    }

    /// A text field committed. Enabled: the input method works for it and learns what
    /// changed. Disabled: the input method is released.
    fn commit(&mut self, object: &ti::ZwpTextInputV3) {
        let Some(index) = self
            .text_inputs
            .iter()
            .position(|input| input.object == *object)
        else {
            return;
        };

        let input = &mut self.text_inputs[index];
        input.commits = input.commits.wrapping_add(1);
        let changed = input.apply_pending();

        // Without text-input focus there is nothing to enable.
        if input.surface.is_none() {
            input.current.enabled = false;
        }

        if input.current.enabled {
            self.activate(index, changed);
        } else {
            Self::deactivate(&mut self.method, &mut self.active, object);
        }
    }

    /// Sends the input method the fields in `changed`; all of them when the text field is
    /// new to it.
    fn activate(&mut self, index: usize, changed: u8) {
        let input = &self.text_inputs[index];

        let Some(method) = self
            .method
            .as_mut()
            .filter(|m| m.object.is_alive() && can_use_method(&m.object))
        else {
            return;
        };

        let fresh = self.active.as_ref() != Some(&input.object);

        if fresh {
            if self.active.is_some() {
                method.object.deactivate();
            }

            method.reset();
            method.object.activate();
            self.active = Some(input.object.clone());
        }

        let changed = if fresh { ALL } else { changed };
        let fields = &input.current.fields;

        if changed & SURROUNDING != 0 {
            let surrounding = &fields.surrounding;
            method.object.surrounding_text(
                surrounding.text.clone(),
                clamp_utf8_offset(&surrounding.text, surrounding.cursor),
                clamp_utf8_offset(&surrounding.text, surrounding.anchor),
            );
        }

        if changed & CAUSE != 0 {
            method.object.text_change_cause(fields.cause);
        }

        if changed & CONTENT != 0 {
            method.object.content_type(fields.hint, fields.purpose);
        }

        method.send_done();
    }

    /// A text field went away.
    fn text_input_gone(&mut self, object: &ti::ZwpTextInputV3) {
        Self::deactivate(&mut self.method, &mut self.active, object);
        self.text_inputs.retain(|input| input.object != *object);
    }

    /// The input method went away; its grab and popups die with it.
    fn method_gone(&mut self, object: &method_object::ZwpInputMethodV2) {
        if !self.is_method(object) {
            return;
        }

        self.method = None;
        self.active = None;
        self.grab = Default::default();
    }

    /// A new input method starts with the state of the text field already enabled.
    fn method_bound(&mut self) {
        let enabled = self
            .text_inputs
            .iter()
            .position(|input| input.current.enabled && input.surface.is_some());

        if let Some(index) = enabled {
            self.activate(index, ALL);
        }
    }
}

impl State {
    /// Keyboard focus changed: text-input `enter` and `leave`.
    pub(crate) fn ime_focus(&mut self) {
        let focused = self
            .focused
            .as_ref()
            .filter(|_| !self.session.greeter && !self.session.lock.locked());
        self.ime.focus(focused);
        self.position_input_popups();
    }

    /// Send the final leave while the Wayland surface can still be named.
    pub(crate) fn ime_surface_destroying(&mut self, surface: &wl_surface::WlSurface) {
        if self.focused.as_ref() == Some(surface) {
            self.ime.focus(None);
            self.position_input_popups();
        }
    }

    fn ime_text_input_commit(&mut self, object: &ti::ZwpTextInputV3) {
        self.ime.commit(object);
        self.position_input_popups();
    }

    fn ime_method_bound(&mut self) {
        self.ime.method_bound();
        self.position_input_popups();
    }
}

/// Clamp a byte offset into `text` and snap down to a valid UTF-8 character boundary.
fn clamp_utf8_offset(text: &str, offset: i32) -> u32 {
    let mut index = (offset.max(0) as usize).min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index as u32
}

/// Clamp preedit cursor endpoints while preserving the `(-1, -1)` hidden-cursor sentinel.
fn clamp_preedit_cursor(text: &str, begin: i32, end: i32) -> (i32, i32) {
    if begin == -1 && end == -1 {
        return (-1, -1);
    }
    (
        clamp_utf8_offset(text, begin) as i32,
        clamp_utf8_offset(text, end) as i32,
    )
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn ime_offsets_clamp_to_len_and_utf8_boundaries() {
        // "a" (1 byte) + "é" (2 bytes: 1..3) + "€" (3 bytes: 3..6)
        let text = "aé€";
        assert_eq!(clamp_utf8_offset(text, -5), 0);
        assert_eq!(clamp_utf8_offset(text, 2), 1);
        assert_eq!(clamp_utf8_offset(text, 4), 3);
        assert_eq!(clamp_utf8_offset(text, 5), 3);
        assert_eq!(clamp_utf8_offset(text, 999), 6);

        assert_eq!(clamp_preedit_cursor(text, -1, -1), (-1, -1));
        assert_eq!(clamp_preedit_cursor(text, -1, 4), (0, 3));
        assert_eq!(clamp_preedit_cursor("", 10, 20), (0, 0));
    }
}
