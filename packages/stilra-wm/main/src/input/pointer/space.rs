//! Pointer in the global logical space; the geometry is `wm_input::space`.

use crate::state::State;
use wm_core::layout::Rect;
use wm_input::space;

pub(crate) trait PointerSpaceState {
    /// Logical point in the canvas: through the output that holds it, else
    /// clamped into the nearest output.
    fn logical_to_canvas(&self, point: (f64, f64)) -> (f64, f64);

    /// Canvas position after a logical motion delta from the pointer.
    fn pointer_moved_by(&self, delta: (f64, f64)) -> (f64, f64);

    /// Canvas delta between two canvas points in logical units of the output under `from`.
    fn logical_delta(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64);

    /// Bounding box of every output in the global logical space.
    fn logical_bounds(&self) -> Rect;
}

impl PointerSpaceState for State {
    fn logical_to_canvas(&self, point: (f64, f64)) -> (f64, f64) {
        space::logical_to_canvas(&self.outputs, point)
    }

    fn pointer_moved_by(&self, delta: (f64, f64)) -> (f64, f64) {
        space::pointer_moved_by(&self.outputs, self.pointer.hover.position, delta)
    }

    fn logical_delta(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        space::logical_delta(&self.outputs, from, to)
    }

    fn logical_bounds(&self) -> Rect {
        space::logical_bounds(&self.outputs)
    }
}
