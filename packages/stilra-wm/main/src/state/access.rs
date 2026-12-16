//! Small lookups on the compositor state.

use super::*;

impl State {
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    pub fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }
}
