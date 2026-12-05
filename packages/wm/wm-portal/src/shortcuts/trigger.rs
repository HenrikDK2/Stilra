//! `preferred_trigger` of the XDG shortcuts spec turned into wm combo text.
//!
//! A trigger is modifiers (`CTRL`, `ALT`, `SHIFT`, `NUM`, `LOGO`) and one XKB
//! key name joined by `+`, for example `CTRL+ALT+a`, `LOGO+Return`, `F5`.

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
            // NUM is Num Lock being on; wm tracks the lock from its key presses.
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

        combo.push(key_name(key));
        description.push(key_title(key));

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
