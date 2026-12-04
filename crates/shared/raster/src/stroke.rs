use crate::{
    FillRule, Mask, Path,
    scan::{Point, contours},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Round,
    Butt,
}

#[derive(Default)]
pub(crate) struct Stroke {
    points: Vec<Point>,
    outline: Path,
    segments: Vec<Segment>,
}

#[derive(Clone, Copy)]
struct Segment {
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

fn offset(center: Point, normal: Point, radius: f64) -> (f32, f32) {
    (
        (center.0 + normal.0 * radius) as f32,
        (center.1 + normal.1 * radius) as f32,
    )
}

fn join(
    outline: &mut Path,
    center: Point,
    before: Segment,
    after: Segment,
    radius: f64,
    max_angle: f64,
) {
    let (a, b) = (before.normal, after.normal);
    let cross = a.0 * b.1 - a.1 * b.0;
    let dot = a.0 * b.0 + a.1 * b.1;
    if cross < 0. && 1. + dot > 0. {
        let distance = radius / (1. + dot);
        // Keep short segments from being consumed by the two adjacent joins.
        if -cross * distance < 0.5 * before.length.min(after.length) {
            let (x, y) = offset(center, (a.0 + b.0, a.1 + b.1), distance);
            outline.line_to(x, y);
            return;
        }
    }
    let (x, y) = offset(center, a, radius);
    outline.line_to(x, y);
    if cross < 0. {
        // An inner fold preserves the union at sharp turns and short segments.
        outline.line_to(center.0 as f32, center.1 as f32);
    } else if dot < max_angle.cos() {
        let turn = cross.atan2(dot);
        let steps = (turn / max_angle).ceil().clamp(1., 65536.) as usize;
        let start = a.1.atan2(a.0);
        for step in 1..steps {
            let (sin, cos) = (start + turn * step as f64 / steps as f64).sin_cos();
            let (x, y) = offset(center, (cos, sin), radius);
            outline.line_to(x, y);
        }
    }
    let (x, y) = offset(center, b, radius);
    outline.line_to(x, y);
}

impl Mask {
    /// Centered stroke with round joins. Closed contours ignore cap style.
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub fn stroke(&mut self, path: &Path, width: f32, cap: Cap) {
        let Stroke {
            points,
            outline,
            segments,
        } = &mut self.stroke;
        outline.clear();
        let radius = f64::from(width) * 0.5;
        if radius > 0. {
            let max_angle = 2. * (1. - 0.008 / radius).clamp(-1., 1.).acos();
            contours(path, points, |pts, closed| {
                if pts.len() < 2 {
                    return;
                }
                segments.clear();
                segments.extend(pts.windows(2).map(|p| Segment::new(p[0], p[1])));
                let last = pts.len() - 1;
                if closed {
                    segments.push(Segment::new(pts[last], pts[0]));
                }
                for reverse in [false, true] {
                    let index = |i| if reverse { last - i } else { i };
                    let segment = |i: usize| {
                        if reverse {
                            segments[(index(i) + segments.len() - 1) % segments.len()].reversed()
                        } else {
                            segments[i]
                        }
                    };
                    let first = pts[index(0)];
                    let (x, y) = offset(first, segment(0).normal, radius);
                    if !reverse || closed {
                        outline.move_to(x, y);
                    } else {
                        outline.line_to(x, y);
                    }
                    for i in 1..pts.len() {
                        if !closed && i == last {
                            let (x, y) = offset(pts[index(i)], segment(i - 1).normal, radius);
                            outline.line_to(x, y);
                        } else {
                            join(
                                outline,
                                pts[index(i)],
                                segment(i - 1),
                                segment(i),
                                radius,
                                max_angle,
                            );
                        }
                    }
                    if closed {
                        join(outline, first, segment(last), segment(0), radius, max_angle);
                        outline.close();
                    }
                }
                if !closed {
                    outline.close();
                    if cap == Cap::Round {
                        for center in [pts[0], pts[last]] {
                            outline.circle(center.0 as f32, center.1 as f32, radius as f32);
                        }
                    }
                }
            });
        }
        self.scan.fill(
            outline,
            FillRule::NonZero,
            self.width,
            self.height,
            &mut self.pixels,
        );
    }
}
