//! Pointer in the global logical space: motion deltas are logical and the
//! pointer moves inside the union of output rectangles, so it crosses
//! where outputs touch and slides along edges where they do not. Hit tests
//! keep using the canvas position (`hover.position`).

use wm_core::layout::Rect;
use wm_output::outputs::{Output, index_at};

/// Canvas point in the global logical space, through the output under it.
pub fn canvas_to_logical(outputs: &[Output], point: (f64, f64)) -> (f64, f64) {
    outputs[index_at(outputs, point)].to_logical(point)
}

/// The output holding logical point `(x, y)`, else the nearest one.
fn nearest_logical(outputs: &[Output], (x, y): (f64, f64)) -> &Output {
    let mut nearest = &outputs[0];
    let mut best = f64::INFINITY;

    for output in outputs {
        let rect = output.logical_rect();
        let horizontal = f64::from(rect.x)..f64::from(rect.x + rect.w);
        let vertical = f64::from(rect.y)..f64::from(rect.y + rect.h);

        // Both outputs have zero distance at a shared edge. Only one owns it.
        if horizontal.contains(&x) && vertical.contains(&y) {
            return output;
        }

        let dx = (horizontal.start - x).max(x - horizontal.end).max(0.);
        let dy = (vertical.start - y).max(y - vertical.end).max(0.);
        let distance = dx * dx + dy * dy;

        if distance < best {
            nearest = output;
            best = distance;
        }
    }

    nearest
}

/// Logical point in the canvas: through the output that holds it, else
/// clamped into the nearest output.
pub fn logical_to_canvas(outputs: &[Output], point: (f64, f64)) -> (f64, f64) {
    nearest_logical(outputs, point).to_canvas_inside(point)
}

/// Canvas delta between two canvas points in logical units of the output
/// under `from`: what relative pointer clients receive.
pub fn logical_delta(outputs: &[Output], from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let factor = outputs[index_at(outputs, from)].scale.factor();

    ((to.0 - from.0) / factor, (to.1 - from.1) / factor)
}

/// Bounding box of every output in the global logical space.
pub fn logical_bounds(outputs: &[Output]) -> Rect {
    let mut bounds = outputs[0].logical_rect();

    for output in &outputs[1..] {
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

#[cfg(test)]
mod tests {
    use super::*;
    use wm_output::{outputs::pack, scale::Scale};

    #[test]
    fn one_pixel_motion_crosses_a_shared_output_edge() {
        for (position, start, step, expected) in [
            ((800, 0), (799., 10.), (1., 0.), (800., 15.)),
            ((0, 600), (10., 599.), (0., 1.), (815., 0.)),
        ] {
            let mut outputs = [Output::new(1, 800, 600), Output::new(2, 1200, 900)];
            outputs[1].position = position;
            outputs[1].scale = Scale::from_120(180);
            pack(&mut outputs);

            let (x, y) = canvas_to_logical(&outputs, start);
            let target = (x + step.0, y + step.1);
            assert_eq!(logical_to_canvas(&outputs, target), expected);
            outputs.reverse();
            assert_eq!(logical_to_canvas(&outputs, target), expected);
        }
    }
}
