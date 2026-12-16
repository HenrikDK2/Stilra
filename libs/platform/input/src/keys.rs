//! `linux/input-event-codes.h` key and button codes as the `u32` Wayland carries.
//!
//! Only codes some program names are listed; `codes` holds the raw-record values the
//! device logic reads.

pub const KEY_ESC: u32 = 1;
pub const KEY_1: u32 = 2;
pub const KEY_0: u32 = 11;
pub const KEY_BACKSPACE: u32 = 14;
pub const KEY_TAB: u32 = 15;
pub const KEY_W: u32 = 17;
pub const KEY_E: u32 = 18;
pub const KEY_T: u32 = 20;
pub const KEY_P: u32 = 25;
pub const KEY_ENTER: u32 = 28;
pub const KEY_S: u32 = 31;
pub const KEY_D: u32 = 32;
pub const KEY_F: u32 = 33;
pub const KEY_L: u32 = 38;
pub const KEY_X: u32 = 45;
pub const KEY_N: u32 = 49;
pub const KEY_M: u32 = 50;
pub const KEY_SPACE: u32 = 57;
pub const KEY_CAPS_LOCK: u32 = 58;
pub const KEY_F1: u32 = 59;
pub const KEY_F4: u32 = 62;
pub const KEY_F10: u32 = 68;
pub const KEY_F11: u32 = 87;
pub const KEY_F12: u32 = 88;
pub const KEY_KEYPAD_ENTER: u32 = 96;
pub const KEY_RIGHT_CTRL: u32 = 97;
/// Print Screen (evdev `KEY_SYSRQ`).
pub const KEY_PRINT: u32 = 99;
pub const KEY_RIGHT_ALT: u32 = 100;
pub const KEY_HOME: u32 = 102;
pub const KEY_UP: u32 = 103;
pub const KEY_PAGE_UP: u32 = 104;
pub const KEY_LEFT: u32 = 105;
pub const KEY_RIGHT: u32 = 106;
pub const KEY_END: u32 = 107;
pub const KEY_DOWN: u32 = 108;
pub const KEY_PAGE_DOWN: u32 = 109;
pub const KEY_DELETE: u32 = 111;
pub const KEY_COMPOSE: u32 = 127;
pub const KEY_MENU: u32 = 139;
pub const KEY_F13: u32 = 183;
pub const KEY_F14: u32 = 184;

pub const BTN_MIDDLE: u32 = 0x112;
pub const BTN_SIDE: u32 = 0x113;
pub const BTN_EXTRA: u32 = 0x114;
pub const BTN_TASK: u32 = 0x117;
