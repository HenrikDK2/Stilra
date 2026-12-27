use crate::{
    FillRule, Mask, Path,
    path::Scratch,
    scan::{MAX_CURVE_POINTS, Point, contours},
};

/// Shape added at both ends of an open stroked contour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Round,
    Butt,
    Square,
}

/// Scratch buffers reused across `Mask::stroke` calls.
#[derive(Default)]
pub(crate) struct Stroke {
    points: Vec<Point>,
    pub(crate) outline: Path,
    segments: Vec<Segment>,
}

/// One straight piece of a flattened contour.
#[derive(Clone, Copy)]
struct Segment {
    /// Unit normal perpendicular to the travel direction; the forward side of
    /// the stroke is offset along it.
    normal: Point,
    length: f64,
}

impl Segment {
    fn new(start: Point, end: Point) -> Self {
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let length = (dx * dx + dy * dy).sqrt();

        Self {
            normal: (dy / length, -dx / length),
            length,
        }
    }

    fn reversed(self) -> Self {
        Self {
            normal: (-self.normal.0, -self.normal.1),
            ..self
        }
    }
}

/// Largest distance, in pixels, between a flattened round join and the true arc.
const JOIN_TOLERANCE: f64 = 0.008;

/// Upper bound on line segments per round join, guarding against huge radii.
const MAX_JOIN_STEPS: f64 = 1024.;

/// Outline commands after which round joins degrade to a single corner point.
const MAX_OUTLINE_COMMANDS: usize = 1 << 20;

/// Settings shared by every contour of one `Mask::stroke` call.
#[derive(Clone, Copy)]
struct StrokeStyle {
    /// Half the stroke width, in pixels.
    radius: f64,
    /// Largest angle one line segment of a round join may span.
    max_angle: f64,
    cap: Cap,
    command_end: usize,
}

/// Order in which one side of a contour's outline is traced.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// From the first point to the last, offset along the segment normals.
    Forward,
    /// From the last point back to the first, offset along reversed normals.
    Backward,
}

/// One flattened contour with its precomputed segments.
struct Contour<'a> {
    points: &'a [Point],
    /// `segments[i]` runs from `points[i]` to the next point. A closed contour
    /// has one extra segment from the last point back to the first.
    segments: &'a [Segment],
    closed: bool,
}

impl Contour<'_> {
    fn last(&self) -> usize {
        self.points.len() - 1
    }

    /// The `step`th point when walking in `direction`.
    #[inline]
    fn point(&self, step: usize, direction: Direction) -> Point {
        match direction {
            Direction::Forward => self.points[step],
            Direction::Backward => self.points[self.last() - step],
        }
    }

    /// The segment leaving the `step`th point when walking in `direction`.
    #[inline]
    fn segment(&self, step: usize, direction: Direction) -> Segment {
        match direction {
            Direction::Forward => self.segments[step],
            Direction::Backward => {
                let count = self.segments.len();
                let index = (self.last() - step + count - 1) % count;
                self.segments[index].reversed()
            }
        }
    }
}

/// Point `radius` away from `center` along `normal`.
fn offset(center: Point, normal: Point, radius: f64) -> (f32, f32) {
    (
        (center.0 + normal.0 * radius) as f32,
        (center.1 + normal.1 * radius) as f32,
    )
}

/// Connect the offset end of `before` to the offset start of `after` around
/// `center`: a miter on the inner side, a flattened round join on the outer.
fn join(outline: &mut Path, center: Point, before: Segment, after: Segment, style: StrokeStyle) {
    let radius = style.radius;
    let before_normal = before.normal;
    let after_normal = after.normal;
    let cross = before_normal.0 * after_normal.1 - before_normal.1 * after_normal.0;
    let dot = before_normal.0 * after_normal.0 + before_normal.1 * after_normal.1;

    if cross < 0. && 1. + dot > 0. {
        let distance = radius / (1. + dot);

        // Keep short segments from being consumed by the two adjacent joins.
        if -cross * distance < 0.5 * before.length.min(after.length) {
            let miter_direction = (
                before_normal.0 + after_normal.0,
                before_normal.1 + after_normal.1,
            );
            let (x, y) = offset(center, miter_direction, distance);
            outline.line_to(x, y);
            return;
        }
    }

    let (x, y) = offset(center, before_normal, radius);
    outline.line_to(x, y);

    if cross < 0. {
        // An inner fold preserves the union at sharp turns and short segments.
        outline.line_to(center.0 as f32, center.1 as f32);
    } else if dot < style.max_angle.cos() {
        round_join_arc(outline, center, before_normal, cross.atan2(dot), style);
    }

    let (x, y) = offset(center, after_normal, radius);
    outline.line_to(x, y);
}

/// Interior points of the arc turning `turn` radians from `start_normal`.
/// The caller emits both end points.
fn round_join_arc(
    outline: &mut Path,
    center: Point,
    start_normal: Point,
    turn: f64,
    style: StrokeStyle,
) {
    let steps = if outline.commands.len() > MAX_OUTLINE_COMMANDS {
        1
    } else {
        (turn / style.max_angle).ceil().clamp(1., MAX_JOIN_STEPS) as usize
    };
    let start_angle = start_normal.1.atan2(start_normal.0);

    for step in 1..steps.min(style.command_end.saturating_sub(outline.commands.len())) {
        let angle = start_angle + turn * step as f64 / steps as f64;
        let (sin, cos) = angle.sin_cos();
        let (x, y) = offset(center, (cos, sin), style.radius);
        outline.line_to(x, y);
    }
}

/// Trace one side of the stroke outline along `contour` in `direction`.
fn trace_side(outline: &mut Path, contour: &Contour<'_>, direction: Direction, style: StrokeStyle) {
    let first = contour.point(0, direction);
    let normal = contour.segment(0, direction).normal;
    let square = !contour.closed && style.cap == Cap::Square;
    let start = if square {
        (normal.0 + normal.1, normal.1 - normal.0)
    } else {
        normal
    };

    let (x, y) = offset(first, start, style.radius);

    // The backward side of an open contour continues the forward subpath.
    if direction == Direction::Backward && !contour.closed {
        outline.line_to(x, y);
    } else {
        outline.move_to(x, y);
    }

    let last = contour.last();

    for step in 1..contour.points.len() {
        if outline.commands.len() >= style.command_end {
            return;
        }
        let center = contour.point(step, direction);
        let before = contour.segment(step - 1, direction);

        if !contour.closed && step == last {
            // Open end: stop square; a round cap is added separately.
            let n = before.normal;
            let end = if square { (n.0 - n.1, n.1 + n.0) } else { n };
            let (x, y) = offset(center, end, style.radius);
            outline.line_to(x, y);
        } else {
            let after = contour.segment(step, direction);
            join(outline, center, before, after, style);
        }
    }

    if contour.closed {
        let before = contour.segment(last, direction);
        let after = contour.segment(0, direction);
        join(outline, first, before, after, style);
        outline.close();
    }
}

/// Append the stroke outline of one flattened contour to `outline`.
fn stroke_contour(
    outline: &mut Path,
    segments: &mut Vec<Segment>,
    points: &[Point],
    closed: bool,
    style: StrokeStyle,
) {
    if points.len() < 2 {
        return;
    }

    let last = points.len() - 1;
    segments.clear();
    segments.extend(points.windows(2).map(|pair| Segment::new(pair[0], pair[1])));

    if closed {
        segments.push(Segment::new(points[last], points[0]));
    }

    let contour = Contour {
        points,
        segments,
        closed,
    };

    trace_side(outline, &contour, Direction::Forward, style);
    trace_side(outline, &contour, Direction::Backward, style);

    if !closed {
        outline.close();

        if style.cap == Cap::Round {
            for center in [points[0], points[last]] {
                outline.circle(center.0 as f32, center.1 as f32, style.radius as f32);
            }
        }
    }
}

/// Largest angle a round-join step may span so that its chord stays within
/// `JOIN_TOLERANCE` of the arc of `radius`.
fn max_join_angle(radius: f64) -> f64 {
    2. * (1. - JOIN_TOLERANCE / radius).clamp(-1., 1.).acos()
}

impl Mask {
    /// Centered stroke with round joins. Closed contours ignore cap style. Returns the
    /// columns that can have coverage; the others are clear.
    pub fn stroke(&mut self, path: &Path, width: f32, cap: Cap) -> std::ops::Range<usize> {
        self.stroke_mapped(path, width, cap, |x, y| (x, y), |x, y| (x, y))
    }

    /// Flatten in device pixels, trace in the original coordinate system,
    /// then map the completed outline back to the device.
    pub fn stroke_mapped(
        &mut self,
        path: &Path,
        width: f32,
        cap: Cap,
        to_local: impl Fn(f64, f64) -> (f64, f64),
        to_device: impl Fn(f32, f32) -> (f32, f32),
    ) -> std::ops::Range<usize> {
        let Scratch { stroke, scan, .. } = &mut **self.scratch.get_or_insert_default();
        let Stroke {
            points,
            outline,
            segments,
        } = stroke;
        outline.clear();

        if scan.allowance == Some(0) {
            self.pixels.fill(0);
            return 0..0;
        }

        let radius = f64::from(width) * 0.5;

        if radius > 0. && radius.is_finite() {
            let limited = scan.allowance.is_some();
            let mut budget = scan.allowance.unwrap_or(MAX_CURVE_POINTS);
            contours(path, points, &mut budget, |contour, closed, remaining| {
                if limited {
                    *remaining = remaining.saturating_sub(contour.len());
                    if *remaining == 0 {
                        return false;
                    }
                }

                for point in contour.iter_mut() {
                    *point = to_local(point.0, point.1);
                }

                let before = outline.commands.len();
                let command_end = if limited {
                    before.saturating_add(*remaining)
                } else {
                    usize::MAX
                };

                let style = StrokeStyle {
                    radius,
                    max_angle: max_join_angle(radius),
                    cap,
                    command_end,
                };
                stroke_contour(outline, segments, contour, closed, style);
                if limited {
                    *remaining = remaining.saturating_sub(outline.commands.len() - before);
                }
                !limited || *remaining > 0
            });
            if limited {
                scan.allowance = Some(budget);
            }

            if scan.allowance == Some(0) {
                outline.clear();
            } else {
                outline.map_points(to_device);
            }
        }

        let size = (self.width, self.height);
        scan.fill(outline, FillRule::NonZero, size, size, &mut self.pixels)
    }
}
