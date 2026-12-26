//! Pointer in the global logical space: motion deltas are logical and the
//! pointer moves inside the union of output rectangles, so it crosses
//! where outputs face each other and slides along edges where they do not. Hit tests
//! keep using the canvas position (`hover.position`).

use wm_core_api::layout::Rect;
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

/// Canvas position after the pointer at `from` (canvas) moves by the logical `delta`.
///
/// Outputs need not touch. A pointer pushed against an edge jumps the gap to the output
/// that faces it there. An output no edge faces, such as one placed diagonally, is
/// entered at its nearest point, so that every output can be reached.
pub fn pointer_moved_by(outputs: &[Output], from: (f64, f64), delta: (f64, f64)) -> (f64, f64) {
    let origin = index_at(outputs, from);
    let (x, y) = outputs[origin].to_logical(from);
    let target = (x + delta.0, y + delta.1);
    let holds = |output: &Output| contains(output.logical_rect(), target);

    if outputs.len() < 2 || outputs.iter().any(holds) {
        return logical_to_canvas(outputs, target);
    }

    let index = across(outputs, origin, target, delta).unwrap_or(origin);

    outputs[index].to_canvas_inside(target)
}

fn contains(rect: Rect, (x, y): (f64, f64)) -> bool {
    (f64::from(rect.x)..f64::from(rect.x + rect.w)).contains(&x)
        && (f64::from(rect.y)..f64::from(rect.y + rect.h)).contains(&y)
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
                f64::from(from.x + from.w),
                f64::from(other.x),
                target.0,
            ),
            (
                delta.1 > 0.,
                f64::from(from.y + from.h),
                f64::from(other.y),
                target.1,
            ),
            (
                delta.0 < 0.,
                -f64::from(from.x),
                -f64::from(other.x + other.w),
                -target.0,
            ),
            (
                delta.1 < 0.,
                -f64::from(from.y),
                -f64::from(other.y + other.h),
                -target.1,
            ),
        ];

        gaps.into_iter()
            .filter(|&(pushed, edge, start, at)| pushed && at >= edge && start >= edge)
            .map(|(_, edge, start, _)| start - edge)
            .min_by(f64::total_cmp)
    };
    let beside = |rect: Rect| {
        contains(
            Rect {
                x: rect.x,
                w: rect.w,
                ..EVERYWHERE
            },
            target,
        ) || contains(
            Rect {
                y: rect.y,
                h: rect.h,
                ..EVERYWHERE
            },
            target,
        )
    };
    let reached = reachable(outputs, origin);

    outputs
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != origin)
        .filter_map(|(index, output)| {
            let rect = output.logical_rect();
            let gap = ahead(rect)?;

            (beside(rect) || !reached.contains(&index)).then_some((!beside(rect), gap, index))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, index)| index)
}

const EVERYWHERE: Rect = Rect {
    x: i32::MIN / 2,
    y: i32::MIN / 2,
    w: i32::MAX,
    h: i32::MAX,
};

/// Outputs the pointer gets to from `origin` by crossing edges that face each other.
fn reachable(outputs: &[Output], origin: usize) -> Vec<usize> {
    let mut reached = vec![origin];
    let mut next = 0;

    while let Some(&index) = reached.get(next) {
        next += 1;
        let from = outputs[index].logical_rect();

        for (other, output) in outputs.iter().enumerate() {
            let to = output.logical_rect();
            let shares_rows = from.y < to.y + to.h && to.y < from.y + from.h;
            let shares_columns = from.x < to.x + to.w && to.x < from.x + from.w;

            // perf-ok: at most ten outputs
            if (shares_rows || shares_columns) && !reached.contains(&other) {
                reached.push(other);
            }
        }
    }

    reached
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

    fn desk(rects: &[(i32, i32, i32, i32)], scales: &[u32]) -> Vec<Output> {
        let mut outputs: Vec<_> = (1..)
            .zip(rects.iter().zip(scales.iter().cycle()))
            .map(|(id, (&(x, y, w, h), &scale))| {
                let scale = Scale::from_120(scale);
                let (w, h) = scale.size_to_physical((w, h));
                let mut output = Output::new(id, w, h);
                output.position = (x, y);
                output.scale = scale;
                output
            })
            .collect();
        pack(&mut outputs);
        outputs
    }

    #[test]
    fn the_pointer_jumps_a_gap_at_its_height_and_slides_where_nothing_is_ahead() {
        let outputs = desk(&[(0, 0, 800, 600), (1000, 200, 800, 600)], &[120]);
        let on = |point| index_at(&outputs, point);
        let edge = (799., 300.);
        let there = pointer_moved_by(&outputs, edge, (5., 0.));
        assert_eq!((on(there), there), (1, (800., 100.)));
        let back = pointer_moved_by(&outputs, there, (-5., 0.));
        assert_eq!((on(back), back), (0, (799., 300.)));
        // Above the other one's top edge nothing is ahead: the pointer slides.
        let above = pointer_moved_by(&outputs, (799., 100.), (5., 7.));
        assert_eq!(above, (799., 107.));
    }

    #[test]
    fn every_output_is_reached_from_every_other_wherever_they_stand() {
        let layouts: [&[(i32, i32, i32, i32)]; 6] = [
            &[(0, 0, 800, 600), (800, 0, 640, 360)],
            &[(0, 0, 800, 600), (3000, 100, 640, 360)],
            &[(0, 0, 800, 600), (2000, 2000, 640, 360)],
            &[
                (0, 0, 800, 600),
                (-900, -700, 640, 360),
                (2000, 900, 400, 400),
            ],
            &[
                (0, 0, 800, 600),
                (800, 550, 640, 360),
                (1440, 910, 640, 360),
            ],
            &[
                (500, 5000, 800, 600),
                (0, 0, 640, 360),
                (800, 500, 100, 100),
            ],
        ];

        for rects in layouts {
            let outputs = desk(rects, &[120, 180, 240]);

            for start in 0..outputs.len() {
                let mut seen = vec![start];
                let mut state = 0x2545_f491_4f6c_dd1d_u64;
                let canvas = outputs[start].canvas;
                let mut position = (f64::from(canvas.x + 5), f64::from(canvas.y + 5));
                let mut delta = (0., 0.);

                // A hand that moves in long strokes in changing directions.
                for step in 0..20_000 {
                    if step % 60 == 0 {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        let part = |shift: u32| ((state >> shift) % 61) as f64 - 30.;
                        delta = (part(3), part(23));
                    }

                    position = pointer_moved_by(&outputs, position, delta);
                    let index = index_at(&outputs, position);
                    let canvas = outputs[index].canvas;
                    assert!(position.0 >= f64::from(canvas.x) && position.1 >= 0.);
                    assert!(position.0 < f64::from(canvas.x + canvas.w));
                    assert!(position.1 < f64::from(canvas.h));

                    if !seen.contains(&index) {
                        seen.push(index);
                    }
                }

                assert_eq!(seen.len(), outputs.len(), "{rects:?} from {start}");
            }
        }
    }
}
