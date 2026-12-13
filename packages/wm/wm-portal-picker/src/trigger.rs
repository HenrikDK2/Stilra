//! `preferred_trigger` of the XDG shortcuts spec turned into wm combo text.
//!
//! A trigger is modifiers (`CTRL`, `ALT`, `SHIFT`, `NUM`, `LOGO`) and one XKB
//! key name joined by `+`, for example `CTRL+ALT+a`, `LOGO+Return`, `F5`. The
//! key may instead be an evdev pointer button, `BTN_EXTRA` or `CTRL+BTN_SIDE`.

mod keyboard;
mod modifiers;
pub(crate) use keyboard::physical_key;
pub(crate) use modifiers::{MODIFIERS, Modifiers};

/// Maximum UTF-8 bytes per field in the portal's shortcut store.
pub const MAX_FIELD: usize = 256;

/// Pointer buttons a trigger can name instead of a key: evdev code, the
/// `BTN_*` spelling (an extension: the XDG spec only has keys) and its title.
pub const BUTTONS: [(u32, &str, &str); 8] = [
    (0x110, "BTN_LEFT", "Left Button"),
    (0x111, "BTN_RIGHT", "Right Button"),
    (0x112, "BTN_MIDDLE", "Middle Button"),
    (0x113, "BTN_SIDE", "Mouse 4"),
    (0x114, "BTN_EXTRA", "Mouse 5"),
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
        let (mods, key) = Self::parts(text)?;
        Some(Self::from_parts(mods, key))
    }

    /// Keep a matching policy separate from the keys the user must press.
    pub(crate) fn keycap_text(text: &str) -> Option<(String, Option<&'static str>)> {
        let (mut mods, key) = Self::parts(text)?;
        let policy = mods.any.then_some(if mods.required.contains(&true) {
            "Extras allowed"
        } else {
            "Any modifiers"
        });
        mods.any = false;
        Some((Self::from_parts(mods, key).description, policy))
    }

    fn parts(text: &str) -> Option<(Modifiers, &str)> {
        if text.len() > MAX_FIELD {
            return None;
        }
        Modifiers::parse(text)
    }

    fn from_parts(mods: Modifiers, key: &str) -> Self {
        let (mut combo, mut description) = mods.describe();
        let key = match key.to_ascii_lowercase().as_str() {
            "mouse4" | "mouse 4" => "BTN_SIDE",
            "mouse5" | "mouse 5" => "BTN_EXTRA",
            _ => key,
        };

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

        Self {
            combo: combo.join("+"),
            description: description.join("+"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Trigger;

    #[test]
    fn extra_modifier_policy_is_not_a_keycap() {
        assert_eq!(
            Trigger::keycap_text("ANY+Next"),
            Some(("Page Down".into(), Some("Any modifiers")))
        );
        assert_eq!(
            Trigger::keycap_text("CTRL+ANY+BTN_EXTRA"),
            Some(("Ctrl+Mouse 5".into(), Some("Extras allowed")))
        );
        assert_eq!(
            Trigger::keycap_text("BTN_SIDE"),
            Some(("Mouse 4".into(), None))
        );
        assert_eq!(
            Trigger::parse("ANY+BTN_EXTRA").unwrap().combo,
            "any+btn_extra"
        );
    }

    #[test]
    fn trigger_limit_counts_utf8_bytes_before_parsing() {
        let limit = "é".repeat(128);
        assert!(Trigger::parse(&limit).is_some());
        assert!(Trigger::parse(&format!("{limit}x")).is_none());
        assert!(Trigger::parse(&"+".repeat(65_536)).is_none());
    }
}
