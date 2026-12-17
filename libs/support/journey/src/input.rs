//! Key names and text as evdev codes on the default US layout, and pointer input.

use crate::Journey;
use stilra_wm_control::Compositor;
use stilra_wm_control::Input;

pub(crate) const LEFTCTRL: u32 = 29;
pub(crate) const LEFTSHIFT: u32 = 42;
pub(crate) const LEFTALT: u32 = 56;
/// evdev KEY_LEFTMETA, the default WM modifier.
pub const LEFTMETA: u32 = 125;

/// Left pointer button.
pub const BUTTON_LEFT: u32 = 272;
/// Right pointer button.
pub const BUTTON_RIGHT: u32 = 273;

const LETTERS: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";
const LETTER_CODES: [u32; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44,
];
/// `1..9, 0`.
const DIGIT_CODES: [u32; 10] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// Modifier codes and the key code of a combination such as `Super+t` or `Ctrl+2`.
pub(crate) fn combo(text: &str) -> (Vec<u32>, u32) {
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop().filter(|key| !key.is_empty()).unwrap_or("+");
    let modifiers = parts
        .into_iter()
        .map(|name| match name {
            "Super" | "Mod" => LEFTMETA,
            "Ctrl" => LEFTCTRL,
            "Shift" => LEFTSHIFT,
            "Alt" => LEFTALT,
            other => panic!("unknown modifier {other} in {text}"),
        })
        .collect();

    (
        modifiers,
        named(key).unwrap_or_else(|| panic!("unknown key {key} in {text}")),
    )
}

fn named(key: &str) -> Option<u32> {
    let code = match key {
        "Escape" => 1,
        "BackSpace" => 14,
        "Tab" => 15,
        "Return" => 28,
        "space" => 57,
        "F2" => 60,
        "F11" => 87,
        "Home" => 102,
        "Up" => 103,
        "Left" => 105,
        "Right" => 106,
        "End" => 107,
        "Down" => 108,
        "Delete" => 111,
        key => {
            return character(key.chars().next()?)
                .filter(|_| key.len() == 1)
                .map(|(_, code)| code);
        }
    };

    Some(code)
}

/// `(shift, code)` that types `symbol`.
pub(crate) fn character(symbol: char) -> Option<(bool, u32)> {
    let byte = u8::try_from(symbol).ok()?;

    if let Some(index) = LETTERS
        .iter()
        .position(|&letter| letter == byte.to_ascii_lowercase())
    {
        return Some((byte.is_ascii_uppercase(), LETTER_CODES[index]));
    }

    if byte.is_ascii_digit() {
        return Some((false, digit(byte)));
    }

    let (shift, code) = match symbol {
        ' ' => (false, 57),
        '-' => (false, 12),
        '_' => (true, 12),
        '=' => (false, 13),
        '+' => (true, 13),
        '.' => (false, 52),
        ',' => (false, 51),
        '/' => (false, 53),
        '*' => (true, 9),
        '(' => (true, 10),
        ')' => (true, 11),
        '%' => (true, 6),
        '^' => (true, 7),
        _ => return None,
    };

    Some((shift, code))
}

fn digit(byte: u8) -> u32 {
    match byte {
        b'0' => DIGIT_CODES[9],
        byte => DIGIT_CODES[usize::from(byte - b'1')],
    }
}

impl<C: Compositor> Journey<C> {
    /// Moves the pointer to `(x, y)` in output pixels.
    pub fn pointer_to(&mut self, x: impl Into<f64>, y: impl Into<f64>) {
        self.input(Input::PointerTo {
            x: x.into(),
            y: y.into(),
        });
    }

    /// Presses (`down`) or releases the pointer button `code`.
    pub fn button(&mut self, code: u32, down: bool) {
        self.input(Input::Button { code, down });
    }

    /// Moves the pointer to `(x, y)`, then presses and releases the left button.
    pub fn click(&mut self, x: impl Into<f64>, y: impl Into<f64>) {
        self.pointer_to(x, y);
        self.button(BUTTON_LEFT, true);
        self.button(BUTTON_LEFT, false);
    }
}
