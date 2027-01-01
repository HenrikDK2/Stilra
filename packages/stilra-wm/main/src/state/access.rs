//! Small lookups on the compositor state.

use super::*;

/// Access behaviour of the compositor.
pub trait AccessState {
    fn bounds(&self) -> Rect;
    fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface>;
}

impl AccessState for State {
    #[inline]
    fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    #[inline]
    fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }
}
