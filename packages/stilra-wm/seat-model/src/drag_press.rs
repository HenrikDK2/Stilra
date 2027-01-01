//! The press a client may still start a drag or grab a popup with.

use crate::grab::Grab;
use wayland_server::protocol::wl_surface::WlSurface;

pub struct Press {
    surface: WlSurface,
    serial: u32,
    grab: Grab,
    held: bool,
    used_for_drag: bool,
}

impl Press {
    /// A press on `surface`, still held and not yet used.
    #[inline]
    pub fn new(surface: WlSurface, serial: u32, grab: Grab) -> Self {
        Self {
            surface,
            serial,
            grab,
            held: true,
            used_for_drag: false,
        }
    }

    #[inline]
    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    #[inline]
    pub fn serial(&self) -> u32 {
        self.serial
    }

    #[inline]
    pub fn grab(&self) -> Grab {
        self.grab
    }

    #[inline]
    pub fn held(&self) -> bool {
        self.held
    }

    #[inline]
    pub fn used_for_drag(&self) -> bool {
        self.used_for_drag
    }

    #[inline]
    pub fn release(&mut self) {
        self.held = false;
    }

    #[inline]
    pub fn use_for_drag(&mut self) {
        self.used_for_drag = true;
    }

    /// Follows the touch contact that made the press.
    #[inline]
    pub fn retarget(&mut self, grab: Grab) {
        self.grab = grab;
    }
}
