use std::ops::Range;

mod clipboard;
pub use clipboard::{Clipboard, ClipboardClient, CopyStatus, Paste, offer_text};

use stilra_sys::secret::SecretInput;

use crate::{
    keymap,
    ui::{EditDirection, EditSelection, EditUnit, FieldPointer, Rect, Text, TextEdit, TextStorage},
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

/// Preference order for plain text offers, with explicit UTF-8 first.
///
/// ```text
/// use stilra_app::text_field::TextMime;
/// assert!(TextMime::parse("text/plain") == Some(TextMime::Plain));
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextMime {
    Plain,
    LegacyUtf8,
    Utf8,
}

impl TextMime {
    /// Offer order, from most to least preferred.
    pub const ALL: [Self; 3] = [Self::Utf8, Self::LegacyUtf8, Self::Plain];

    /// Recognize a supported plain-text offer.
    pub fn parse(mime: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|offered| offered.name() == mime)
    }

    /// Wayland MIME name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "text/plain",
            Self::LegacyUtf8 => "UTF8_STRING",
            Self::Utf8 => "text/plain;charset=utf-8",
        }
    }
}

/// A plain-text clipboard shortcut, independent of the Wayland data device.
///
/// ```text
/// use stilra_app::{text_field::ClipboardCommand, wl::KeyMods};
/// let command = ClipboardCommand::for_key(u32::from(b'v'), KeyMods::CTRL);
/// assert!(command == Some(ClipboardCommand::Paste));
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
}

impl ClipboardCommand {
    /// Recognize Ctrl+C/X/V using the caller's key symbol and seat modifiers.
    pub fn for_key(sym: u32, mods: crate::wl::KeyMods) -> Option<Self> {
        if !mods.ctrl() || mods.alt() || mods.logo() || mods.shift() {
            return None;
        }

        match sym {
            0x43 | 0x63 => Some(Self::Copy),
            0x58 | 0x78 => Some(Self::Cut),
            0x56 | 0x76 => Some(Self::Paste),
            _ => None,
        }
    }
}

/// Route a Wayland pointer event to the last painted field bounds.
pub fn pointer(
    edit: &mut TextEdit<impl TextStorage>,
    text: &mut Text,
    event: PointerEvent,
) -> bool {
    let event = match event {
        PointerEvent::Button {
            pressed: true,
            button: BUTTON_LEFT,
            x,
            y,
        } => FieldPointer::Press {
            x: x as i32,
            y: y as i32,
        },
        PointerEvent::Button {
            pressed: false,
            button: BUTTON_LEFT,
            ..
        } => FieldPointer::Release,
        PointerEvent::Move { x, y } => FieldPointer::Moved {
            x: x as i32,
            y: y as i32,
        },
        PointerEvent::Leave => FieldPointer::Leave,
        _ => return false,
    };

    edit.pointer(text, event, crate::wl::monotonic_ns())
}

/// Fixed credential storage for a single-line text edit.
///
/// ```text
/// use stilra_app::text_field::Credential;
/// let mut answer = Credential::field(2048);
/// answer.insert('a');
/// assert_eq!(answer.value(), "a");
/// ```
pub struct Credential(SecretInput);

impl Credential {
    pub fn field(capacity: usize) -> TextEdit<Self> {
        TextEdit::with_storage(Self(SecretInput::new(capacity)), 0)
    }

    pub fn input(&mut self) -> &mut SecretInput {
        &mut self.0
    }

    #[cfg(debug_assertions)]
    pub fn is_erased(&self) -> bool {
        self.0.is_erased()
    }
}

impl TextStorage for Credential {
    fn text(&self) -> &str {
        self.0.text()
    }

    fn replace_text(&mut self, range: Range<usize>, value: &str) -> bool {
        self.0.replace(range, value)
    }

    fn erase_temporary(bytes: &mut [u8]) {
        stilra_sys::secret::erase(bytes);
    }
}

/// Schedule a focused edit with the toolkit's blink and idle times.
pub fn advance(
    edit: &mut TextEdit<impl TextStorage>,
    focused: bool,
    now: u64,
) -> (Option<u64>, Option<Rect>) {
    if focused {
        edit.advance_caret(now, stilra_os_api::time::scale())
    } else {
        edit.stop_caret();
        (None, None)
    }
}

/// Apply a single-line editing key. Returns whether the field consumed it.
///
/// ```ignore
/// if stilra_app::text_field::key(&mut edit, event) {
///     damage.add(field);
/// }
/// ```
pub fn key(edit: &mut TextEdit<impl TextStorage>, event: KeyEvent) -> bool {
    key_parts(edit, event.sym, event.text, event.mods)
}

pub fn key_parts(
    edit: &mut TextEdit<impl TextStorage>,
    sym: u32,
    text: Option<char>,
    mods: crate::wl::KeyMods,
) -> bool {
    if mods.alt() || mods.logo() {
        return false;
    }

    let control = mods.ctrl();

    let unit = if control {
        EditUnit::Word
    } else {
        EditUnit::Character
    };

    let selection = if mods.shift() {
        EditSelection::Extend
    } else {
        EditSelection::Collapse
    };

    match sym {
        keymap::HOME => edit.move_to_edge(EditDirection::Backward, selection),
        keymap::END => edit.move_to_edge(EditDirection::Forward, selection),
        keymap::LEFT => edit.move_caret(EditDirection::Backward, unit, selection),
        keymap::RIGHT => edit.move_caret(EditDirection::Forward, unit, selection),
        keymap::BACKSPACE => edit.delete_toward(EditDirection::Backward, unit),
        keymap::DELETE => edit.delete_toward(EditDirection::Forward, unit),
        0x61 | 0x41 if control => edit.select_all(),
        _ => {
            let Some(ch) = text.filter(|ch| !control && !ch.is_control()) else {
                return false;
            };

            edit.insert(ch);
        }
    }

    edit.restart_caret(crate::wl::monotonic_ns());

    true
}
