//! Pointer in the global logical space: motion deltas are logical and the
//! pointer moves inside the union of output rectangles, so it crosses
//! where outputs touch and slides along edges where they do not. Hit tests
//! keep using the canvas position (`hover.position`).

use crate::state::{Output, State};
use wm_core::layout::Rect;

impl State {
    /// Canvas point in the global logical space, through the output under it.
    pub(crate) fn canvas_to_logical(&self, point: (f64, f64)) -> (f64, f64) {
        self.outputs[self.output_at(point)].to_logical(point)
    }

    /// The output holding logical point `(x, y)`, else the nearest one.
    fn nearest_logical(&self, (x, y): (f64, f64)) -> &Output {
        let distance = |rect: Rect| {
            let dx = (f64::from(rect.x) - x)
                .max(x - f64::from(rect.x + rect.w))
                .max(0.);
            let dy = (f64::from(rect.y) - y)
                .max(y - f64::from(rect.y + rect.h))
                .max(0.);
            dx * dx + dy * dy
        };

        self.outputs
            .iter()
            .min_by(|a, b| distance(a.logical_rect()).total_cmp(&distance(b.logical_rect())))
            .expect("outputs are never empty")
    }

    /// Logical point in the canvas: through the output that holds it, else
    /// clamped into the nearest output.
    pub(crate) fn logical_to_canvas(&self, point: (f64, f64)) -> (f64, f64) {
        self.nearest_logical(point).to_canvas_inside(point)
    }

    /// Canvas position after a logical motion delta from the pointer.
    pub(crate) fn pointer_moved_by(&self, (dx, dy): (f64, f64)) -> (f64, f64) {
        let (x, y) = self.canvas_to_logical(self.hover.position);

        self.logical_to_canvas((x + dx, y + dy))
    }

    /// Canvas delta between two canvas points in logical units of the output
    /// under `from`: what relative pointer clients receive.
    pub(crate) fn logical_delta(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        let factor = self.outputs[self.output_at(from)].scale.factor();

        ((to.0 - from.0) / factor, (to.1 - from.1) / factor)
    }

    /// Bounding box of every output in the global logical space.
    pub(crate) fn logical_bounds(&self) -> Rect {
        let mut bounds = self.outputs[0].logical_rect();

        for output in &self.outputs[1..] {
            let rect = output.logical_rect();
            let right = (bounds.x + bounds.w).max(rect.x + rect.w);
            let bottom = (bounds.y + bounds.h).max(rect.y + rect.h);
            bounds.x = bounds.x.min(rect.x);
            bounds.y = bounds.y.min(rect.y);
            bounds.w = right - bounds.x;
            bounds.h = bottom - bounds.y;
        }

        bounds
    }
}
