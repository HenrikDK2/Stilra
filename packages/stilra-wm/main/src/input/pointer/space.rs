//! Pointer in the global logical space; the geometry is `wm_input::space`.

use crate::state::State;
use wm_core::layout::Rect;
use wm_input::space;

impl State {
    /// Canvas point in the global logical space, through the output under it.
    pub(crate) fn canvas_to_logical(&self, point: (f64, f64)) -> (f64, f64) {
        space::canvas_to_logical(&self.outputs, point)
    }

    /// Logical point in the canvas: through the output that holds it, else
    /// clamped into the nearest output.
    pub(crate) fn logical_to_canvas(&self, point: (f64, f64)) -> (f64, f64) {
        space::logical_to_canvas(&self.outputs, point)
    }

    /// Canvas position after a logical motion delta from the pointer.
    pub(crate) fn pointer_moved_by(&self, (dx, dy): (f64, f64)) -> (f64, f64) {
        let (x, y) = self.canvas_to_logical(self.pointer.hover.position);

        self.logical_to_canvas((x + dx, y + dy))
    }

    /// Canvas delta between two canvas points in logical units of the output under `from`.
    pub(crate) fn logical_delta(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        space::logical_delta(&self.outputs, from, to)
    }

    /// Bounding box of every output in the global logical space.
    pub(crate) fn logical_bounds(&self) -> Rect {
        space::logical_bounds(&self.outputs)
    }
}
