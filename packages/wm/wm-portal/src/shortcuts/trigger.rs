//! `preferred_trigger` of the XDG shortcuts spec turned into wm combo text.
//!
//! A trigger is modifiers (`CTRL`, `ALT`, `SHIFT`, `NUM`, `LOGO`) and one XKB
//! key name joined by `+`, for example `CTRL+ALT+a`, `LOGO+Return`, `F5`. The
//! key may instead be an evdev pointer button, `BTN_EXTRA` or `CTRL+BTN_SIDE`.

/// XKB names of punctuation keys and the character wm's combo parser knows.
const PUNCTUATION: [(&str, &str); 11] = [
    ("minus", "-"),
    ("equal", "="),
    ("comma", ","),
    ("period", "."),
    ("slash", "/"),
    ("semicolon", ";"),
    ("apostrophe", "'"),
    ("grave", "`"),
    ("backslash", "\\"),
    ("bracketleft", "["),
    ("bracketright", "]"),
];

/// Pointer buttons a trigger can name instead of a key: evdev code, the
/// `BTN_*` spelling (an extension: the XDG spec only has keys) and its title.
pub(crate) const BUTTONS: [(u32, &str, &str); 8] = [
    (0x110, "BTN_LEFT", "Left Button"),
    (0x111, "BTN_RIGHT", "Right Button"),
    (0x112, "BTN_MIDDLE", "Middle Button"),
    (0x113, "BTN_SIDE", "Side Button"),
    (0x114, "BTN_EXTRA", "Extra Button"),
    (0x115, "BTN_FORWARD", "Forward Button"),
    (0x116, "BTN_BACK", "Back Button"),
    (0x117, "BTN_TASK", "Task Button"),
];

/// The trigger spelling of a pointer button the dialog may record: every
/// button but left and right, which are clicks.
pub(crate) fn recordable_button(code: u32) -> Option<&'static str> {
    BUTTONS
        .iter()
        .find(|(button, _, _)| *button == code && !(0x110..=0x111).contains(button))
        .map(|&(_, name, _)| name)
}

/// A parsed trigger.
#[derive(Debug, PartialEq, Eq)]
pub struct Trigger {
    /// wm combo text: `ctrl+alt+a`, `super+return`.
    pub combo: String,
    /// Shown to the user: `Ctrl+Alt+A`.
    pub description: String,
}

impl Trigger {
    /// `None` for an empty trigger, an unknown modifier or a missing key.
    /// Whether wm knows the key is wm's answer to `bind_shortcut`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = parts.pop().filter(|key| !key.is_empty())?;

        let mut combo = Vec::new();
        let mut description = Vec::new();

        for part in parts {
            // NUM is Num Lock being on.
            let (wm_name, shown) = match part.to_ascii_uppercase().as_str() {
                "CTRL" => ("ctrl", "Ctrl"),
                "ALT" => ("alt", "Alt"),
                "SHIFT" => ("shift", "Shift"),
                "LOGO" => ("super", "Super"),
                "NUM" => ("num", "Num"),
                _ => return None,
            };

            combo.push(wm_name.to_owned());
            description.push(shown.to_owned());
        }

        match BUTTONS
            .iter()
            .find(|(_, name, _)| name.eq_ignore_ascii_case(key))
        {
            // wm refuses bare left and right buttons.
            Some((_, name, title)) => {
                combo.push(name.to_ascii_lowercase());
                description.push((*title).to_owned());
            }
            None => {
                combo.push(key_name(key));
                description.push(key_title(key));
            }
        }

        Some(Self {
            combo: combo.join("+"),
            description: description.join("+"),
        })
    }
}

/// The wm spelling of an XKB key name.
fn key_name(key: &str) -> String {
    let lowercase = key.to_ascii_lowercase();

    PUNCTUATION
        .iter()
        .find(|(xkb, _)| *xkb == lowercase)
        .map_or(lowercase, |(_, character)| (*character).to_owned())
}

/// A single letter in capitals, any other name as written.
fn key_title(key: &str) -> String {
    if key.chars().count() == 1 {
        key.to_uppercase()
    } else {
        key.to_owned()
    }
}
