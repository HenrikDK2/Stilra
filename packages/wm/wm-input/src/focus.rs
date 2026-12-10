//! Focus-follows-mouse state.

/// Focus-follows-mouse state kept in the seat.
pub struct PointerFocus {
    /// `focus-follows-mouse` setting.
    pub follows_mouse: bool,
    /// Pointer buttons currently pressed; focus stays put while any is held.
    pub buttons_held: u32,
}

impl Default for PointerFocus {
    fn default() -> Self {
        Self {
            follows_mouse: true,
            buttons_held: 0,
        }
    }
}
