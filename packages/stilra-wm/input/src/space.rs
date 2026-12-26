//! Pointer in the global logical space: motion deltas are logical and the
//! pointer moves inside the union of output rectangles, so it crosses
//! where outputs face each other and slides along edges where they do not. Hit tests
//! keep using the canvas position (`hover.position`).

mod routes;

use wm_core_api::layout::Rect;
use wm_output::outputs::{Output, index_at};

/// Canvas point in the global logical space, through the output under it.
pub fn canvas_to_logical(outputs: &[Output], point: (f64, f64)) -> (f64, f64) {
    outputs
        .get(index_at(outputs, point))
        .map_or(point, |output| output.pointer_logical(point))
}

/// The output holding logical point `(x, y)`, else the nearest one.
fn nearest_logical(outputs: &[Output], (x, y): (f64, f64)) -> Option<&Output> {
    let mut nearest = None;
    let mut best = f64::INFINITY;

    for output in outputs {
        let rect = output.logical_rect();
        if rect.w <= 0 || rect.h <= 0 {
            continue;
        }

        let horizontal = f64::from(rect.x)..(f64::from(rect.x) + f64::from(rect.w));
        let vertical = f64::from(rect.y)..(f64::from(rect.y) + f64::from(rect.h));

        // Both outputs have zero distance at a shared edge. Only one owns it.
        if horizontal.contains(&x) && vertical.contains(&y) {
            return Some(output);
        }

        let dx = (horizontal.start - x).max(x - horizontal.end).max(0.);
        let dy = (vertical.start - y).max(y - vertical.end).max(0.);
        let distance = dx * dx + dy * dy;

        if distance < best {
            nearest = Some(output);
            best = distance;
        }
    }

    nearest
}

/// Logical point in the canvas: through the output that holds it, else
/// clamped into the nearest output.
pub fn logical_to_canvas(outputs: &[Output], point: (f64, f64)) -> (f64, f64) {
    nearest_logical(outputs, point).map_or(point, |output| output.to_canvas_inside(point))
}

/// Canvas position after the pointer at `from` (canvas) moves by the logical `delta`.
///
/// Outputs need not touch. A pointer pushed against an edge jumps the gap to the output
/// that faces it there. An output no edge faces, such as one placed diagonally, is
/// entered at its nearest point, so that every output can be reached.
pub fn pointer_moved_by(outputs: &[Output], from: (f64, f64), delta: (f64, f64)) -> (f64, f64) {
    if outputs.is_empty() || !delta.0.is_finite() || !delta.1.is_finite() {
        return from;
    }

    let origin = index_at(outputs, from);
    let canvas = outputs[origin].canvas;
    if canvas.w <= 0 || canvas.h <= 0 {
        return from;
    }

    let (x, y) = outputs[origin].pointer_logical(from);
    let target = (x + delta.0, y + delta.1);
    if let Some(output) = outputs
        .iter()
        .find(|output| contains(output.logical_rect(), target))
    {
        return output.to_canvas_inside(target);
    }

    if let Some(index) = across(outputs, origin, target, delta) {
        return outputs[index].to_canvas_inside(target);
    }

    // Keep a fractional position already inside the last pixel. Repeated
    // outward pressure must not move the cursor back by part of a pixel.
    let output = &outputs[origin];
    let (mut left, mut top) = output.to_canvas_inside(target);
    let rect = output.canvas;
    if delta.0 > 0. && from.0 < f64::from(rect.x) + f64::from(rect.w) {
        left = left.max(from.0);
    }
    if delta.1 > 0. && from.1 < f64::from(rect.y) + f64::from(rect.h) {
        top = top.max(from.1);
    }
    (left, top)
}

fn contains(rect: Rect, (x, y): (f64, f64)) -> bool {
    (f64::from(rect.x)..(f64::from(rect.x) + f64::from(rect.w))).contains(&x)
        && (f64::from(rect.y)..(f64::from(rect.y) + f64::from(rect.h))).contains(&y)
}

/// The output a pointer that leaves `origin` towards `target` lands on, if any.
fn across(
    outputs: &[Output],
    origin: usize,
    target: (f64, f64),
    delta: (f64, f64),
) -> Option<usize> {
    let from = outputs[origin].logical_rect();
    // Distance to `other` past the edge the pointer pushes against, when it lies there.
    let ahead = |other: Rect| {
        let gaps = [
            (
                delta.0 > 0.,
                (f64::from(from.x) + f64::from(from.w)),
                f64::from(other.x),
                target.0,
            ),
            (
                delta.1 > 0.,
                (f64::from(from.y) + f64::from(from.h)),
                f64::from(other.y),
                target.1,
            ),
            (
                delta.0 < 0.,
                -f64::from(from.x),
                -(f64::from(other.x) + f64::from(other.w)),
                -target.0,
            ),
            (
                delta.1 < 0.,
                -f64::from(from.y),
                -(f64::from(other.y) + f64::from(other.h)),
                -target.1,
            ),
        ];

        gaps.into_iter()
            .filter(|&(pushed, edge, start, at)| pushed && at >= edge && start >= edge)
            .map(|(_, edge, start, _)| start - edge)
            .min_by(f64::total_cmp)
    };
    let mut direct = None;
    let mut diagonal = None;
    for (index, output) in outputs.iter().enumerate() {
        let rect = output.logical_rect();
        if index == origin || rect.w <= 0 || rect.h <= 0 {
            continue;
        }

        let Some(gap) = ahead(rect) else {
            continue;
        };

        let same_row = (0.0..f64::from(rect.h)).contains(&(target.1 - f64::from(rect.y)));
        let same_column = (0.0..f64::from(rect.w)).contains(&(target.0 - f64::from(rect.x)));
        if same_row || same_column {
            if direct.is_none_or(|(best, _)| gap < best) {
                direct = Some((gap, index));
            }
        } else if direct.is_none()
            && diagonal.is_none_or(|(best, _)| gap < best)
            && !routes::connected(outputs, origin, index)
        {
            diagonal = Some((gap, index));
        }
    }

    direct.or(diagonal).map(|(_, index)| index)
}

/// Canvas delta between two canvas points in logical units of the output
/// under `from`: what relative pointer clients receive.
pub fn logical_delta(outputs: &[Output], from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let factor = outputs
        .get(index_at(outputs, from))
        .map_or(1., |output| output.scale.factor());

    ((to.0 - from.0) / factor, (to.1 - from.1) / factor)
}

/// Bounding box of every output in the global logical space.
pub fn logical_bounds(outputs: &[Output]) -> Rect {
    let mut rects = outputs
        .iter()
        .map(Output::logical_rect)
        .filter(|rect| rect.w > 0 && rect.h > 0);
    let Some(mut bounds) = rects.next() else {
        return Rect::new(0, 0, 0, 0);
    };

    for rect in rects {
        let right =
            (i64::from(bounds.x) + i64::from(bounds.w)).max(i64::from(rect.x) + i64::from(rect.w));
        let bottom =
            (i64::from(bounds.y) + i64::from(bounds.h)).max(i64::from(rect.y) + i64::from(rect.h));
        bounds.x = bounds.x.min(rect.x);
        bounds.y = bounds.y.min(rect.y);
        bounds.w = i32::try_from(right - i64::from(bounds.x)).unwrap_or(i32::MAX);
        bounds.h = i32::try_from(bottom - i64::from(bounds.y)).unwrap_or(i32::MAX);
    }

    bounds
}

#[cfg(test)]
mod tests;
