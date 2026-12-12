//! Shortcut text such as `Mod+Shift+Return` parsed into modifier bits and an evdev key code.

use crate::keymap::{
    KEY_DELETE, KEY_DOWN, KEY_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP, Mods,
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

/// Modifier and lock keys pressed alone, as config keys.
const MODIFIER_KEYS: [(&str, u32); 11] = [
    ("left-ctrl", 29),
    ("right-ctrl", 97),
    ("left-shift", 42),
    ("right-shift", 54),
    ("left-alt", 56),
    ("right-alt", 100),
    ("left-super", 125),
    ("right-super", 126),
    ("menu", 127),
    ("scroll-lock", 70),
    ("pause", 119),
];

/// Hardware media keys: short name, XF86 keysym name (both lowercase), evdev code.
const MEDIA_KEYS: [(&str, &str, u32); 6] = [
    ("volume-up", "xf86audioraisevolume", 115),
    ("volume-down", "xf86audiolowervolume", 114),
    ("mute", "xf86audiomute", 113),
    ("mic-mute", "xf86audiomicmute", 248),
    ("brightness-up", "xf86monbrightnessup", 225),
    ("brightness-down", "xf86monbrightnessdown", 224),
];

/// Evdev `KEY_RIGHTCTRL`: the default host key, as in VirtualBox.
const KEY_RIGHT_CTRL: u32 = 97;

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

/// Pointer buttons a global shortcut can name (`linux/input-event-codes.h`).
const BUTTONS: [(&str, u32); 8] = [
    ("btn_left", 0x110),
    ("btn_right", 0x111),
    ("btn_middle", 0x112),
    ("btn_side", 0x113),
    ("btn_extra", 0x114),
    ("btn_forward", 0x115),
    ("btn_back", 0x116),
    ("btn_task", 0x117),
];

/// Left and right button: no global trigger without a modifier.
const PRIMARY_BUTTONS: [u32; 2] = [0x110, 0x111];

/// A key (or pointer button) with the exact set of modifiers that must be held.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(test, derive(Debug))]
pub struct Combo {
    pub modifiers: Mods,
    pub key: u32,
}

impl Combo {
    /// Parses case-insensitive shortcut text; `mod` stands for `binding_mod`.
    /// Returns `None` for unknown or repeated modifiers and unknown keys.
    pub fn parse(text: &str, binding_mod: Mods) -> Option<Self> {
        Self::parse_with(text, binding_mod, key_code)
    }

    /// Like `parse`, with a pointer button (`BTN_EXTRA`, `ctrl+BTN_SIDE`) in
    /// place of the key; `key` holds its evdev code. Left and right need a
    /// modifier: alone they would take over the pointer.
    pub fn parse_button(text: &str, binding_mod: Mods) -> Option<Self> {
        Self::parse_with(text, binding_mod, button_code)
            .filter(|combo| combo.modifiers != Mods::NONE || !PRIMARY_BUTTONS.contains(&combo.key))
    }

    fn parse_with(text: &str, binding_mod: Mods, code: fn(&str) -> Option<u32>) -> Option<Self> {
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
        let mut modifiers = Mods::NONE;

        for part in parts {
            let bit = Mods::from_name(part, binding_mod)?;

            if modifiers.contains(bit) {
                return None;
            }

            modifiers |= bit;
        }

        let key = code(name)?;

        Some(Self { modifiers, key })
    }
}

/// Maps a lowercase `BTN_*` name to its evdev code.
fn button_code(name: &str) -> Option<u32> {
    BUTTONS
        .iter()
        .find(|(button, _)| *button == name)
        .map(|&(_, code)| code)
}

/// Maps a lowercase key name to its evdev code.
fn key_code(name: &str) -> Option<u32> {
    let code = match name {
        "return" | "enter" => KEY_ENTER,
        "space" => KEY_SPACE,
        "tab" => KEY_TAB,
        "escape" | "esc" => KEY_ESC,
        "backspace" => KEY_BACKSPACE,
        "home" => 102,
        "pageup" | "page-up" | "page_up" | "prior" | "pgup" => 104,
        "end" => 107,
        "pagedown" | "page-down" | "page_down" | "next" | "pgdn" => 109,
        "insert" => 110,
        "delete" => KEY_DELETE,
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
        _ => {
            return low_function_key_code(name)
                .or_else(|| media_key_code(name))
                .or_else(|| modifier_key_code(name))
                .or_else(|| raw_key_code(name));
        }
    };

    Some(code)
}

/// Maps `volume-up`, `xf86audioraisevolume` and the other `MEDIA_KEYS` names.
fn media_key_code(name: &str) -> Option<u32> {
    MEDIA_KEYS
        .iter()
        .find(|(short, xf86, _)| *short == name || *xf86 == name)
        .map(|&(_, _, code)| code)
}

/// Maps `right-ctrl`, `menu` and the other `MODIFIER_KEYS` names.
fn modifier_key_code(name: &str) -> Option<u32> {
    MODIFIER_KEYS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|&(_, code)| code)
}

/// A single key named in the config (`tile-drag-key`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKey {
    /// Evdev key code.
    pub code: u32,
    /// The name as written.
    pub name: String,
}

impl Default for HostKey {
    fn default() -> Self {
        Self {
            code: KEY_RIGHT_CTRL,
            name: "Right Ctrl".into(),
        }
    }
}

impl HostKey {
    /// Parses a key name such as `Right Ctrl`, `right-ctrl` or `F12`; spaces count as `-`.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let name = text.to_ascii_lowercase().replace(' ', "-");

        Some(Self {
            code: key_code(&name)?,
            name: text.into(),
        })
    }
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
        // A raw key must not bypass the modifier requirement for primary clicks.
        .filter(|code| *code < KEY_CODE_LIMIT && !PRIMARY_BUTTONS.contains(code))
}
