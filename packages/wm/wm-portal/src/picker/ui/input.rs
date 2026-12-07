//! Input events in toolkit-neutral form.

/// A pressed key after keymap lookup.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub sym: u32,
    pub text: Option<char>,
    pub mods: stilra_wlclient::KeyMods,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    Pointer,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Move(i32, i32),
    Down(i32, i32),
    Up(i32, i32),
    /// Vertical scroll in pixels, positive down.
    Scroll(i32),
    Leave,
}
