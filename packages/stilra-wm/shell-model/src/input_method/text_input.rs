//! `zwp_text_input_manager_v3`: a text field reports what it edits (surrounding text,
//! content type, cursor rectangle). State is double-buffered: requests fill the pending
//! side, `commit` makes it current and bumps the serial that `done` echoes back.

use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3 as ti;
use wayland_server::{WEnum, protocol::wl_surface};

/// Field-changed bits: which parts of the state a commit touched.
pub const SURROUNDING: u8 = 1;
pub const CAUSE: u8 = 2;
pub const CONTENT: u8 = 4;
pub const RECTANGLE: u8 = 8;
pub const ALL: u8 = SURROUNDING | CAUSE | CONTENT | RECTANGLE;

pub struct Surrounding {
    pub text: String,
    pub cursor: i32,
    pub anchor: i32,
}

/// What the text field told the compositor; the defaults are the protocol's.
pub struct Fields {
    pub surrounding: Surrounding,
    pub cause: ti::ChangeCause,
    pub hint: ti::ContentHint,
    pub purpose: ti::ContentPurpose,
    /// Cursor rectangle in surface-local logical coordinates: x, y, width, height.
    pub rectangle: (i32, i32, i32, i32),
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

pub struct Current {
    pub enabled: bool,
    pub fields: Fields,
}

pub struct TextInput {
    pub object: ti::ZwpTextInputV3,
    /// Surface of the last `enter`; none while the client has no text-input focus.
    pub surface: Option<wl_surface::WlSurface>,
    pending: Pending,
    pub current: Current,
    /// `commit` requests so far: the serial of `done`.
    pub commits: u32,
}

impl TextInput {
    pub fn new(object: ti::ZwpTextInputV3) -> Self {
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
    pub fn disable(&mut self) {
        self.current.enabled = false;
        self.pending.enable = None;
        self.pending.changed = 0;
    }

    /// Makes the pending state current. Returns the changed-field bits.
    pub fn apply_pending(&mut self) -> u8 {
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

    pub fn request(&mut self, request: ti::Request) -> bool {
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
