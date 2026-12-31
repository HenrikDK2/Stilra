//! `zwp_text_input_manager_v3`: a text field reports what it edits (surrounding text,
//! content type, cursor rectangle). State is double-buffered: requests fill the pending
//! side, `commit` makes it current and bumps the serial that `done` echoes back.

use super::*;
use crate::handlers::user_data::Data;

/// Field-changed bits: which parts of the state a commit touched.
pub(super) const SURROUNDING: u8 = 1;
pub(super) const CAUSE: u8 = 2;
pub(super) const CONTENT: u8 = 4;
pub(super) const RECTANGLE: u8 = 8;
pub(super) const ALL: u8 = SURROUNDING | CAUSE | CONTENT | RECTANGLE;

pub(super) struct Surrounding {
    pub(super) text: String,
    pub(super) cursor: i32,
    pub(super) anchor: i32,
}

/// What the text field told the compositor; the defaults are the protocol's.
pub(super) struct Fields {
    pub(super) surrounding: Surrounding,
    pub(super) cause: ti::ChangeCause,
    pub(super) hint: ti::ContentHint,
    pub(super) purpose: ti::ContentPurpose,
    /// Cursor rectangle in surface-local logical coordinates: x, y, width, height.
    pub(super) rectangle: (i32, i32, i32, i32),
}

impl Fields {
    fn new() -> Self {
        Self {
            surrounding: Surrounding {
                text: String::new(),
                cursor: 0,
                anchor: 0,
            },
            cause: ti::ChangeCause::InputMethod,
            hint: ti::ContentHint::None,
            purpose: ti::ContentPurpose::Normal,
            rectangle: (0, 0, 0, 0),
        }
    }

    /// Back to the defaults; the text buffer keeps its capacity.
    fn reset(&mut self) {
        self.surrounding.text.clear();
        self.surrounding.cursor = 0;
        self.surrounding.anchor = 0;
        self.cause = ti::ChangeCause::InputMethod;
        self.hint = ti::ContentHint::None;
        self.purpose = ti::ContentPurpose::Normal;
        self.rectangle = (0, 0, 0, 0);
    }
}

struct Pending {
    /// Last `enable` or `disable` since the previous commit.
    enable: Option<bool>,
    fields: Fields,
    changed: u8,
}

pub(super) struct Current {
    pub(super) enabled: bool,
    pub(super) fields: Fields,
}

pub(super) struct TextInput {
    pub(super) object: ti::ZwpTextInputV3,
    /// Surface of the last `enter`; none while the client has no text-input focus.
    pub(super) surface: Option<wl_surface::WlSurface>,
    pending: Pending,
    pub(super) current: Current,
    /// `commit` requests so far: the serial of `done`.
    pub(super) commits: u32,
}

impl TextInput {
    pub(super) fn new(object: ti::ZwpTextInputV3) -> Self {
        Self {
            object,
            surface: None,
            pending: Pending {
                enable: None,
                fields: Fields::new(),
                changed: 0,
            },
            current: Current {
                enabled: false,
                fields: Fields::new(),
            },
            commits: 0,
        }
    }

    /// Focus left: the text field has to enable itself again after the next `enter`.
    pub(super) fn disable(&mut self) {
        self.current.enabled = false;
        self.pending.enable = None;
        self.pending.changed = 0;
    }

    /// Makes the pending state current. Returns the changed-field bits.
    pub(super) fn apply_pending(&mut self) -> u8 {
        let changed = std::mem::take(&mut self.pending.changed);

        if let Some(enable) = self.pending.enable.take() {
            self.current.enabled = enable;
        }

        let (pending, current) = (&mut self.pending.fields, &mut self.current.fields);

        if changed & SURROUNDING != 0 {
            std::mem::swap(&mut pending.surrounding, &mut current.surrounding);
        }

        if changed & CAUSE != 0 {
            current.cause = pending.cause;
        }

        if changed & CONTENT != 0 {
            current.hint = pending.hint;
            current.purpose = pending.purpose;
        }

        if changed & RECTANGLE != 0 {
            current.rectangle = pending.rectangle;
        }

        changed
    }

    fn request(&mut self, request: ti::Request) -> bool {
        use ti::Request::*;

        match request {
            Enable => {
                // Enabling starts from the protocol defaults.
                self.pending.fields.reset();
                self.pending.changed = ALL;
                self.pending.enable = Some(true);
            }
            Disable => self.pending.enable = Some(false),
            SetSurroundingText {
                text,
                cursor,
                anchor,
            } => {
                let surrounding = &mut self.pending.fields.surrounding;
                surrounding.text = text;
                surrounding.cursor = cursor;
                surrounding.anchor = anchor;
                self.pending.changed |= SURROUNDING;
            }
            SetTextChangeCause { cause } => {
                self.pending.fields.cause = match cause {
                    WEnum::Value(cause) => cause,
                    WEnum::Unknown(_) => ti::ChangeCause::InputMethod,
                };
                self.pending.changed |= CAUSE;
            }
            SetContentType { hint, purpose } => {
                self.pending.fields.hint = match hint {
                    WEnum::Value(hint) => hint,
                    WEnum::Unknown(bits) => ti::ContentHint::from_bits_truncate(bits),
                };
                self.pending.fields.purpose = match purpose {
                    WEnum::Value(purpose) => purpose,
                    WEnum::Unknown(_) => ti::ContentPurpose::Normal,
                };
                self.pending.changed |= CONTENT;
            }
            SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => {
                self.pending.fields.rectangle = (x, y, width, height);
                self.pending.changed |= RECTANGLE;
            }
            Commit => return true,
            _ => {}
        }

        false
    }
}

global!(ti_manager::ZwpTextInputManagerV3);

requests!(
    ti_manager::ZwpTextInputManagerV3,
    Data<()>,
    |state, _manager, request, _data, init| {
        if let ti_manager::Request::GetTextInput { id, .. } = request {
            let object = init.init(id, Data(()));
            state.ime.text_inputs.push(TextInput::new(object));

            // A role can die during dispatch, before cleanup moves keyboard focus.
            if state.focused.as_ref().is_some_and(|focused| {
                state
                    .surfaces
                    .iter()
                    .any(|surface| surface.obj == *focused && !surface.gone())
            }) {
                state.ime_focus();
            }
        }
    }
);

impl Dispatch<ti::ZwpTextInputV3, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ti::ZwpTextInputV3,
        request: ti::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(input) = state
            .ime
            .text_inputs
            .iter_mut()
            .find(|input| input.object == *object)
        else {
            return;
        };

        if input.request(request) {
            state.ime_text_input_commit(object);
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &ti::ZwpTextInputV3,
        _: &Data<()>,
    ) {
        state.ime.text_input_gone(object);
        state.position_input_popups();
    }
}
