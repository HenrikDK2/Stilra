//! Keysym values clients commonly match, and name/character conversion.

pub const BACKSPACE: u32 = 0xff08;
pub const TAB: u32 = 0xff09;
pub const RETURN: u32 = 0xff0d;
pub const ESCAPE: u32 = 0xff1b;
pub const DELETE: u32 = 0xffff;
pub const HOME: u32 = 0xff50;
pub const LEFT: u32 = 0xff51;
pub const UP: u32 = 0xff52;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_UP: u32 = 0xff55;
pub const PAGE_DOWN: u32 = 0xff56;
pub const END: u32 = 0xff57;
pub const INSERT: u32 = 0xff63;
pub const MENU: u32 = 0xff67;
pub const KP_ENTER: u32 = 0xff8d;
pub const F1: u32 = 0xffbe;
pub const ISO_LEFT_TAB: u32 = 0xfe20;
pub const SPACE: u32 = 0x20;

/// Function key `F<number>` for number 1..=35.
pub fn function_key(number: u32) -> Option<u32> {
    (1..=35).contains(&number).then(|| F1 + number - 1)
}

/// Keysym for an XKB name such as `Return`, `adiaeresis`, `U20AC` or `0xff0d`.
pub fn from_name(name: &str) -> Option<u32> {
    crate::keysym::from_name(name)
}

/// Character a keysym types, as libxkbcommon's `xkb_keysym_to_utf32`.
pub fn to_char(keysym: u32) -> Option<char> {
    crate::keysym::to_char(keysym)
}

/// An XKB name for this symbol, if the table has one. Aliases share a name.
pub fn name(keysym: u32) -> Option<&'static str> {
    crate::keysym::name(keysym)
}
