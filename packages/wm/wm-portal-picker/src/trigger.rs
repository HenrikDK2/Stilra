//! `preferred_trigger` of the XDG shortcuts spec turned into wm combo text.
//!
//! A trigger is modifiers (`CTRL`, `ALT`, `SHIFT`, `NUM`, `LOGO`) and one XKB
//! key name joined by `+`, for example `CTRL+ALT+a`, `LOGO+Return`, `F5`. The
//! key may instead be an evdev pointer button, `BTN_EXTRA` or `CTRL+BTN_SIDE`.

mod keyboard;
pub(crate) use keyboard::physical_key;

/// Maximum UTF-8 bytes per field in the portal's shortcut store.
pub const MAX_FIELD: usize = 256;

/// Pointer buttons a trigger can name instead of a key: evdev code, the
/// `BTN_*` spelling (an extension: the XDG spec only has keys) and its title.
pub const BUTTONS: [(u32, &str, &str); 8] = [
    (0x110, "BTN_LEFT", "Left Button"),
    (0x111, "BTN_RIGHT", "Right Button"),
    (0x112, "BTN_MIDDLE", "Middle Button"),
    (0x113, "BTN_SIDE", "Side Button"),
    (0x114, "BTN_EXTRA", "Extra Button"),
    (0x115, "BTN_FORWARD", "Forward Button"),
    (0x116, "BTN_BACK", "Back Button"),
    (0x117, "BTN_TASK", "Task Button"),
];

/// A parsed trigger.
#[derive(Debug, PartialEq, Eq)]
pub struct Trigger {
    /// wm combo text: `ctrl+alt+code30`, `super+code28`.
    pub combo: String,
    /// Shown to the user: `Ctrl+Alt+A`.
    pub description: String,
}

impl Trigger {
    /// `None` for an empty trigger, an unknown modifier or a missing key.
    /// Whether wm knows the key is wm's answer to `bind_shortcut`.
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_FIELD {
            return None;
        }
        let mut parts = text.split('+');
        let key = parts.next_back().filter(|key| !key.is_empty())?;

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

            if combo.iter().any(|name| name == wm_name) {
                return None;
            }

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
                let (code, title) = keyboard::resolve(key);
                combo.push(code);
                description.push(title);
            }
        }

        Some(Self {
            combo: combo.join("+"),
            description: description.join("+"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Trigger;

    #[test]
    fn trigger_limit_counts_utf8_bytes_before_parsing() {
        let limit = "é".repeat(128);
        assert!(Trigger::parse(&limit).is_some());
        assert!(Trigger::parse(&format!("{limit}x")).is_none());
        assert!(Trigger::parse(&"+".repeat(65_536)).is_none());
    }
}
