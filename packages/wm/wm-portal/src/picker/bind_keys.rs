//! Trigger capture: a pressed key with its modifiers as XDG trigger text.
//!
//! Only keys wm's combo parser knows qualify, so every captured trigger can
//! bind: letters, digits, punctuation, Return, space, Tab, BackSpace, Print,
//! the arrows and F1 to F24.
use super::ui::input::Key;

use stilra_keymap::keysyms::{BACKSPACE, DOWN, F1, LEFT, RETURN, RIGHT, SPACE, TAB, UP};

/// Print key keysym.
const PRINT: u32 = 0xff61;

/// Shift_L to Hyper_R: modifier keys pressed alone.
const MODIFIER_SYMS: std::ops::RangeInclusive<u32> = 0xffe1..=0xffee;

/// Punctuation characters and their XKB names.
const PUNCTUATION: [(char, &str); 11] = [
    ('-', "minus"),
    ('=', "equal"),
    (',', "comma"),
    ('.', "period"),
    ('/', "slash"),
    (';', "semicolon"),
    ('\'', "apostrophe"),
    ('`', "grave"),
    ('\\', "backslash"),
    ('[', "bracketleft"),
    (']', "bracketright"),
];

/// Trigger text for a pressed key, such as `CTRL+ALT+a`; `None` for a
/// modifier alone or a key no trigger can use.
pub fn capture(key: &Key) -> Option<String> {
    if MODIFIER_SYMS.contains(&key.sym) {
        return None;
    }

    let name = key_name(key)?;
    let mut parts = Vec::new();

    for (held, modifier) in [
        (key.mods.ctrl(), "CTRL"),
        (key.mods.alt(), "ALT"),
        (key.mods.shift(), "SHIFT"),
        (key.mods.logo(), "LOGO"),
    ] {
        if held {
            parts.push(modifier.to_owned());
        }
    }

    parts.push(name);

    Some(parts.join("+"))
}

fn key_name(key: &Key) -> Option<String> {
    let named = match key.sym {
        RETURN => Some("Return"),
        SPACE => Some("space"),
        TAB => Some("Tab"),
        BACKSPACE => Some("BackSpace"),
        PRINT => Some("Print"),
        UP => Some("Up"),
        DOWN => Some("Down"),
        LEFT => Some("Left"),
        RIGHT => Some("Right"),
        _ => None,
    };

    if let Some(name) = named {
        return Some(name.to_owned());
    }

    if (F1..F1 + 24).contains(&key.sym) {
        return Some(format!("F{}", key.sym - F1 + 1));
    }

    let character = key.text?;

    if character.is_ascii_alphanumeric() {
        return Some(character.to_ascii_lowercase().to_string());
    }

    PUNCTUATION
        .iter()
        .find(|(punctuation, _)| *punctuation == character)
        .map(|(_, name)| (*name).to_owned())
}
