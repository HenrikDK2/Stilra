//! Flattening of path commands into polygon contours.

use crate::{Path, path::Command};

/// A device-space point as `(x, y)`.
pub(crate) type Point = (f64, f64);

/// Curves are subdivided until both control points lie this close to the chord, in pixels.
const FLATNESS_TOLERANCE: f64 = 0.008;

/// Subdivision stops at this depth even when the curve is not yet flat.
const MAX_SUBDIVISION_DEPTH: u8 = 16;

/// Curve segments a `contours` call may emit when no shared allowance is set; later curves
/// flatten to their chord.
pub(crate) const MAX_CURVE_POINTS: usize = 1 << 20;

/// Whether every coordinate of `command` is finite.
fn is_finite(command: Command) -> bool {
    match command {
        Command::Move(x, y) | Command::Line(x, y) => all_finite(&[x, y]),
        Command::Quad(x1, y1, x, y) => all_finite(&[x1, y1, x, y]),
        Command::Cubic(x1, y1, x2, y2, x, y) => all_finite(&[x1, y1, x2, y2, x, y]),
        Command::Close => true,
    }
}

fn all_finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

fn midpoint(start: Point, end: Point) -> Point {
    ((start.0 + end.0) * 0.5, (start.1 + end.1) * 0.5)
}

/// Whether `point` lies within `FLATNESS_TOLERANCE` of the segment from `start` to `end`.
fn is_near_segment(point: Point, start: Point, end: Point) -> bool {
    let segment_x = end.0 - start.0;
    let segment_y = end.1 - start.1;
    let offset_x = point.0 - start.0;
    let offset_y = point.1 - start.1;

    // Project onto the segment; a degenerate segment yields NaN and projects onto `start`.
    let squared_length = segment_x * segment_x + segment_y * segment_y;
    let projection = ((offset_x * segment_x + offset_y * segment_y) / squared_length).clamp(0., 1.);
    let projection = if projection.is_nan() { 0. } else { projection };

    let distance_x = offset_x - projection * segment_x;
    let distance_y = offset_y - projection * segment_y;

    distance_x * distance_x + distance_y * distance_y < FLATNESS_TOLERANCE * FLATNESS_TOLERANCE
}

/// Emits the end points of line segments approximating a cubic Bézier, using recursive
/// midpoint subdivision. The start point is not emitted.
fn flatten_cubic(
    [start, control1, control2, end]: [Point; 4],
    depth: u8,
    budget: &mut usize,
    line_to: &mut impl FnMut(Point),
) {
    if depth == MAX_SUBDIVISION_DEPTH
        || *budget == 0
        || is_near_segment(control1, start, end) && is_near_segment(control2, start, end)
    {
        *budget = budget.saturating_sub(1);
        line_to(end);
        return;
    }

    // De Casteljau split at the curve's parametric midpoint.
    let start_side = midpoint(start, control1);
    let control_middle = midpoint(control1, control2);
    let end_side = midpoint(control2, end);
    let left_control = midpoint(start_side, control_middle);
    let right_control = midpoint(control_middle, end_side);
    let split = midpoint(left_control, right_control);

    flatten_cubic(
        [start, start_side, left_control, split],
        depth + 1,
        budget,
        line_to,
    );
    flatten_cubic(
        [split, right_control, end_side, end],
        depth + 1,
        budget,
        line_to,
    );
}

/// Flattens `path` into polygon contours and calls `visit(points, closed)` for each one.
///
/// `points` is scratch storage reused across contours. Consecutive duplicate points are
/// removed, and a closed contour does not repeat its first point at the end. A contour
/// that does not start with a move begins at the previous pen position.
pub(crate) fn contours(
    path: &Path,
    points: &mut Vec<Point>,
    budget: &mut usize,
    mut visit: impl FnMut(&mut [Point], bool, &mut usize) -> bool,
) {
    points.clear();
    let mut pen = (0., 0.);

    for &command in path.commands.iter().filter(|&&command| is_finite(command)) {
        if points.is_empty() {
            points.push(pen);
        }

        match command {
            Command::Move(x, y) => {
                points.dedup();
                if !visit(points, false, budget) {
                    return;
                }
                points.clear();
                points.push((x.into(), y.into()));
            }
            Command::Line(x, y) => points.push((x.into(), y.into())),
            Command::Quad(control_x, control_y, end_x, end_y) => {
                let control = (control_x as f64, control_y as f64);
                let end = (end_x as f64, end_y as f64);

                // Degree elevation: cubic controls sit two thirds of the way to the quad control.
                let cubic_control = |anchor: Point| {
                    (
                        (anchor.0 + 2. * control.0) / 3.,
                        (anchor.1 + 2. * control.1) / 3.,
                    )
                };

                let control1 = cubic_control(pen);
                let control2 = cubic_control(end);
                flatten_cubic([pen, control1, control2, end], 0, budget, &mut |point| {
                    points.push(point)
                });
            }
            Command::Cubic(control1_x, control1_y, control2_x, control2_y, end_x, end_y) => {
                flatten_cubic(
                    [
                        pen,
                        (control1_x.into(), control1_y.into()),
                        (control2_x.into(), control2_y.into()),
                        (end_x.into(), end_y.into()),
                    ],
                    0,
                    budget,
                    &mut |point| points.push(point),
                )
            }
            Command::Close => {
                pen = points[0];
                points.dedup();

                if points.len() > 1 && points.last() == points.first() {
                    points.pop();
                }

                if !visit(points, true, budget) {
                    return;
                }
                points.clear();
                continue;
            }
        }

        pen = *points.last().expect("a curve ends in a point");
    }

    points.dedup();
    visit(points, false, budget);
}
