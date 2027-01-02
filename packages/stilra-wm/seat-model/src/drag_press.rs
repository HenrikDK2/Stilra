//! The press a client may still start a drag or grab a popup with.

use crate::grab::Grab;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_input::keyboard::Keyboard;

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

    /// The grab a drag from `origin` under request `serial` starts with, if this press allows one.
    pub fn drag_grab(
        &self,
        origin: &WlSurface,
        serial: u32,
        focused: Option<&WlSurface>,
        keyboards: &[Keyboard],
    ) -> Option<Grab> {
        if self.surface != *origin || self.serial != serial || !self.held || self.used_for_drag {
            return None;
        }

        let held = match self.grab {
            // The press remains valid when a motion crosses the origin's edge
            // before the client's start_drag request reaches the compositor.
            Grab::Pointer(_) | Grab::Touch { .. } => true,
            Grab::Keyboard(key) => {
                focused == Some(origin)
                    && keyboards.iter().any(|keyboard| keyboard.holds(key, origin))
            }
        };

        held.then_some(self.grab)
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
