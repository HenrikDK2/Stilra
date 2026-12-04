//! Shortcut text such as `Mod+Shift+Return` parsed into modifier bits and an evdev key code.

use crate::keymap::{
    ALT, CTRL, KEY_DOWN, KEY_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP, SHIFT, SUPER,
};

// Evdev key codes for named keys the default keymap does not bind.
const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
/// Print Screen (`KEY_SYSRQ`).
const KEY_PRINT: u32 = 99;
const KEY_F1: u32 = 59;
const KEY_F11: u32 = 87;
const KEY_F12: u32 = 88;
const KEY_F13: u32 = 183;

/// Function keys F1 to F10 have consecutive codes; F11 and F12 sit elsewhere.
const LOW_FUNCTION_KEYS: std::ops::RangeInclusive<u32> = 1..=10;

/// Raw `code<N>` keys must stay below this evdev code limit.
const KEY_CODE_LIMIT: u32 = 768;

/// US keyboard rows with the evdev code of each row's first key.
const KEY_ROWS: [(&str, u32); 5] = [
    ("1234567890-=", 2),
    ("qwertyuiop[]", 16),
    ("asdfghjkl;'`", 30),
    ("zxcvbnm,./", 44),
    ("\\", 43),
];

/// A key with the exact set of modifiers that must be held.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Combo {
    pub modifiers: u32,
    pub key: u32,
}

impl Combo {
    /// Parses case-insensitive shortcut text; `mod` stands for `binding_mod`.
    /// Returns `None` for unknown or repeated modifiers and unknown keys.
    pub(super) fn parse(text: &str, binding_mod: u32) -> Option<Self> {
        let lowercase;

        let lower = if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            lowercase = text.to_ascii_lowercase();
            &lowercase
        } else {
            text
        };

        // The key comes last; every earlier part is a modifier.
        let mut parts = lower.rsplit('+');
        let name = parts.next().unwrap();
        let mut modifiers = 0;

        for part in parts {
            let bit = modifier_bit(part, binding_mod)?;

            if modifiers & bit != 0 {
                return None;
            }

            modifiers |= bit;
        }

        let key = key_code(name)?;

        Some(Self { modifiers, key })
    }
}

fn modifier_bit(name: &str, binding_mod: u32) -> Option<u32> {
    match name {
        "mod" => Some(binding_mod),
        "super" => Some(SUPER),
        "alt" => Some(ALT),
        "shift" => Some(SHIFT),
        "ctrl" => Some(CTRL),
        _ => None,
    }
}

/// Maps a lowercase key name to its evdev code.
fn key_code(name: &str) -> Option<u32> {
    let code = match name {
        "return" | "enter" => KEY_ENTER,
        "space" => KEY_SPACE,
        "tab" => KEY_TAB,
        "escape" | "esc" => KEY_ESC,
        "backspace" => KEY_BACKSPACE,
        "print" => KEY_PRINT,
        "up" => KEY_UP,
        "down" => KEY_DOWN,
        "left" => KEY_LEFT,
        "right" => KEY_RIGHT,
        "f11" => KEY_F11,
        "f12" => KEY_F12,
        "f13" | "f14" | "f15" | "f16" | "f17" | "f18" | "f19" | "f20" | "f21" | "f22" | "f23"
        | "f24" => KEY_F13 + name[1..].parse::<u32>().unwrap() - 13,
        _ if name.len() == 1 => return printable_key_code(name),
        _ => return low_function_key_code(name).or_else(|| raw_key_code(name)),
    };

    Some(code)
}

/// Looks up a single printable character on the US keyboard rows.
fn printable_key_code(name: &str) -> Option<u32> {
    KEY_ROWS.iter().find_map(|&(row, first_code)| {
        let column = row.find(name)?;
        Some(first_code + column as u32)
    })
}

/// Maps `f1` to `f10`, also accepting forms such as `f01`.
fn low_function_key_code(name: &str) -> Option<u32> {
    name.strip_prefix('f')?
        .parse::<u32>()
        .ok()
        .filter(|number| LOW_FUNCTION_KEYS.contains(number))
        .map(|number| KEY_F1 + number - 1)
}

/// Parses `code<N>` for keys without a name.
fn raw_key_code(name: &str) -> Option<u32> {
    name.strip_prefix("code")?
        .parse()
        .ok()
        .filter(|code| *code < KEY_CODE_LIMIT)
}
