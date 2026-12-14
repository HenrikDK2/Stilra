//! Focus-follows-mouse state.

use wayland_server::protocol::wl_surface::WlSurface;

/// Focus-follows-mouse state kept in the seat.
pub struct PointerFocus {
    /// `focus-follows-mouse` setting.
    pub follows_mouse: bool,
    /// Pointer buttons currently pressed; focus stays put while any is held.
    pub buttons_held: u32,
    /// Client delivery remains paired even when an implicit grab is cancelled.
    pub grab: PointerGrab,
}

impl Default for PointerFocus {
    fn default() -> Self {
        Self {
            follows_mouse: true,
            buttons_held: 0,
            grab: PointerGrab::default(),
        }
    }
}

/// Ordinary pointer delivery, independent of device ownership and DND serials.
#[derive(Default)]
pub struct PointerGrab {
    target: Option<WlSurface>,
    buttons: Vec<u32>,
    cancelled: Vec<u32>,
}

impl PointerGrab {
    pub fn target(&self) -> Option<&WlSurface> {
        self.target.as_ref()
    }

    /// Records a press that actually reached the client.
    pub fn press(&mut self, target: &WlSurface, button: u32) {
        self.target.get_or_insert_with(|| target.clone());
        self.buttons.push(button);
    }

    /// Retires releases and suppresses input belonging to a cancelled grab.
    pub fn event(&mut self, button: u32, down: bool) -> bool {
        if let Some(index) = self.cancelled.iter().position(|code| *code == button) {
            if down {
                self.cancelled.push(button);
            } else {
                self.cancelled.swap_remove(index);
            }
            return true;
        }

        if !down && let Some(index) = self.buttons.iter().position(|code| *code == button) {
            self.buttons.swap_remove(index);
            if self.buttons.is_empty() {
                self.target = None;
            }
        }
        false
    }

    /// A takeover or vanished surface cannot donate its releases to the next client.
    pub fn cancel(&mut self) {
        self.target = None;
        self.cancelled.append(&mut self.buttons);
    }
}
