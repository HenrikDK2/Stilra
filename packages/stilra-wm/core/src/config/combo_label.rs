//! A combo written the way keyboards name it, for messages: `Super+Shift+F12`.

use super::combo::{Combo, KEY_ROWS};
use crate::keymap::Mods;
use stilra_input::keys::{
    KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_F1, KEY_F11, KEY_F12, KEY_F13,
    KEY_LEFT, KEY_PRINT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
};

const NAMED: [(u32, &str); 12] = [
    (KEY_ENTER, "Enter"),
    (KEY_SPACE, "Space"),
    (KEY_TAB, "Tab"),
    (KEY_ESC, "Esc"),
    (KEY_BACKSPACE, "Backspace"),
    (KEY_DELETE, "Delete"),
    (KEY_PRINT, "Print"),
    (KEY_UP, "Up"),
    (KEY_DOWN, "Down"),
    (KEY_LEFT, "Left"),
    (KEY_RIGHT, "Right"),
    (104, "Page Up"),
];

impl Combo {
    /// `Super+Shift+F12`: modifiers as Super, Ctrl, Alt and Shift (the main modifier is whichever
    /// the combo resolved to), then the key.
    pub fn label(&self) -> String {
        let mut text = String::new();

        for (bit, name) in [
            (Mods::SUPER, "Super"),
            (Mods::CTRL, "Ctrl"),
            (Mods::ALT, "Alt"),
            (Mods::SHIFT, "Shift"),
        ] {
            if self.modifiers.contains(bit) {
                text += name;
                text.push('+');
            }
        }

        text + &key_label(self.key)
    }
}

/// What the profile key's start notice says; without a binding only the CLI stops it.
pub(super) fn profile_notice(combo: Option<Combo>) -> String {
    match combo {
        Some(combo) => format!(
            "Profiling with GPU timing… press {} again to stop and save",
            combo.label()
        ),
        None => "Profiling with GPU timing… run `stilra-profile stop` to stop and save".into(),
    }
}

fn key_label(key: u32) -> String {
    if let Some((_, name)) = NAMED.iter().find(|(code, _)| *code == key) {
        return (*name).into();
    }

    match key {
        KEY_F11 => return "F11".into(),
        KEY_F12 => return "F12".into(),
        59..=68 => return format!("F{}", key - KEY_F1 + 1),
        _ if (KEY_F13..KEY_F13 + 12).contains(&key) => return format!("F{}", key - KEY_F13 + 13),
        _ => {}
    }

    for &(row, first) in &KEY_ROWS {
        if let Some(letter) = row.chars().nth(key.wrapping_sub(first) as usize)
            && key >= first
        {
            return letter.to_ascii_uppercase().to_string();
        }
    }

    format!("key {key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str) -> String {
        Combo::parse(text, Mods::SUPER).unwrap().label()
    }

    #[test]
    fn modifiers_and_keys_read_like_a_keyboard() {
        assert_eq!(label("Mod+Shift+F12"), "Super+Shift+F12");
        assert_eq!(label("ctrl+alt+Print"), "Ctrl+Alt+Print");
        assert_eq!(label("Mod+space"), "Super+Space");
        assert_eq!(label("Shift+Return"), "Shift+Enter");
        assert_eq!(label("Mod+p"), "Super+P");
        assert_eq!(label("f5"), "F5");
    }

    #[test]
    fn notice_names_the_bound_combo() {
        let combo = |text| Combo::parse(text, Mods::SUPER);

        assert_eq!(
            profile_notice(combo("Mod+Shift+F12")),
            "Profiling with GPU timing… press Super+Shift+F12 again to stop and save"
        );
        assert!(profile_notice(combo("ctrl+Print")).contains("press Ctrl+Print again"));
        assert!(profile_notice(None).contains("stilra-profile stop"));
    }
}
