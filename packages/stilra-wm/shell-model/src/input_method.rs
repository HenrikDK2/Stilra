//! Input methods: `zwp_text_input_manager_v3` (text fields, `text_input.rs`) and
//! `zwp_input_method_manager_v2` (the seat's single input method, `method.rs`, with its popup
//! surface in `popup.rs` and keyboard grab in `grab.rs`). The compositor relays between them:
//! a text field gets `enter`/`leave` with keyboard focus; once it enables itself, the input
//! method is activated with its state; the input method's preedit and commit go back to
//! that text field.

mod grab;
mod method;
mod popup;
mod text_input;

use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3 as ti;
use wayland_protocols_misc::zwp_input_method_v2::server::zwp_input_method_v2 as method_object;
use wayland_server::{Resource, protocol::wl_surface};
use wm_capture::policy::access::can_use_method;

pub use grab::Grab;
pub use method::{Method, Pending};
pub use popup::PopupRole;
use text_input::{ALL, CAUSE, CONTENT, SURROUNDING};
pub use text_input::{Current, Fields, Surrounding, TextInput};

/// Cursor rectangle in surface-local logical coordinates: x, y, width, height.
pub type CursorRectangle = (i32, i32, i32, i32);

/// Text fields, the input method and its grab.
#[derive(Default)]
pub struct InputMethod {
    pub text_inputs: Vec<TextInput>,
    pub method: Option<method::Method>,
    /// The text field the input method works for.
    pub active: Option<ti::ZwpTextInputV3>,
    pub grab: grab::Grab,
}

impl InputMethod {
    /// Cursor rectangle of the active text field and the surface it belongs to.
    pub fn cursor(&self) -> Option<(&wl_surface::WlSurface, CursorRectangle)> {
        let active = self.active.as_ref()?;
        let input = self
            .text_inputs
            .iter()
            .find(|input| input.object == *active)?;

        Some((input.surface.as_ref()?, input.current.fields.rectangle))
    }

    /// Keyboard focus moved: text fields of the old surface's client get `leave` and are
    /// disabled, those of the new client get `enter`.
    pub fn focus(&mut self, focused: Option<&wl_surface::WlSurface>) {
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
    pub fn commit(&mut self, object: &ti::ZwpTextInputV3) {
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
    pub fn text_input_gone(&mut self, object: &ti::ZwpTextInputV3) {
        Self::deactivate(&mut self.method, &mut self.active, object);
        self.text_inputs.retain(|input| input.object != *object);
    }

    /// The input method went away; its grab and popups die with it.
    pub fn method_gone(&mut self, object: &method_object::ZwpInputMethodV2) {
        if !self.is_method(object) {
            return;
        }

        self.method = None;
        self.active = None;
        self.grab = Default::default();
    }

    /// A new input method starts with the state of the text field already enabled.
    pub fn method_bound(&mut self) {
        let enabled = self
            .text_inputs
            .iter()
            .position(|input| input.current.enabled && input.surface.is_some());

        if let Some(index) = enabled {
            self.activate(index, ALL);
        }
    }
}

impl InputMethod {
    /// Sends the pending preedit, commit and delete to the active text field.
    ///
    /// The protocol order is fixed: preedit replaces the old one, delete and commit edit the
    /// text, `done` makes the text field apply all of it at once. Absent parts are sent
    /// empty so a vanished preedit is cleared.
    pub fn method_commit(&mut self) {
        let Some(method) = self.method.as_mut() else {
            return;
        };

        let pending = &mut method.pending;
        let input = self.active.as_ref().and_then(|active| {
            self.text_inputs
                .iter()
                .find(|input| input.object == *active)
        });

        if let Some(input) = input.filter(|input| input.object.is_alive()) {
            let object = &input.object;
            let (begin, end) = clamp_preedit_cursor(
                &pending.preedit,
                pending.preedit_cursor.0,
                pending.preedit_cursor.1,
            );
            let preedit = (!pending.preedit.is_empty()).then(|| pending.preedit.clone());
            let commit = (!pending.commit.is_empty()).then(|| pending.commit.clone());
            object.preedit_string(preedit, begin, end);
            object.commit_string(commit);
            object.delete_surrounding_text(pending.delete.0, pending.delete.1);
            object.done(input.commits);
        }

        pending.clear();
    }

    pub fn is_method(&self, object: &method_object::ZwpInputMethodV2) -> bool {
        self.method
            .as_ref()
            .is_some_and(|method| method.object == *object)
    }

    /// Whether this resource belongs to the input method's client (its virtual keyboard).
    pub fn is_method_client(&self, id: &wayland_server::backend::ObjectId) -> bool {
        self.method
            .as_ref()
            .is_some_and(|method| method.object.id().same_client_as(id))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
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
