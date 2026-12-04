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
}
// Both the strip and its outer join have positive winding. Their union
// stays filled through acute turns and self-intersections.
fn round_join(outline: &mut Path, before: Point, center: Point, after: Point, radius: f32) {
    let direction = |from: Point, to: Point| (to.1 - from.1).atan2(to.0 - from.0);
    let incoming = direction(before, center);
    let outgoing = direction(center, after);
    let turn = (outgoing - incoming + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
        - std::f64::consts::PI;
    if turn.abs() < 1e-10 {
        return;
    }
    let start = if turn > 0. {
        incoming - std::f64::consts::FRAC_PI_2
    } else {
        outgoing + std::f64::consts::FRAC_PI_2
    };
    let max_angle = 2. * (1. - 0.008 / f64::from(radius)).clamp(-1., 1.).acos();
    let steps = (turn.abs() / max_angle).ceil().clamp(1., 65536.) as usize;
    outline.move_to(center.0 as f32, center.1 as f32);
    for step in 0..=steps {
        let angle = start + turn.abs() * step as f64 / steps as f64;
        let (sin, cos) = angle.sin_cos();
        outline.line_to(
            center.0 as f32 + radius * cos as f32,
            center.1 as f32 + radius * sin as f32,
        );
    }
    outline.close();
}

impl Mask {
    /// Centered stroke with round joins. Closed contours ignore cap style.
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub fn stroke(&mut self, path: &Path, width: f32, cap: Cap) {
        let Stroke { points, outline } = &mut self.stroke;
        outline.clear();
        let r = width * 0.5;
        if r > 0. {
            contours(path, points, |pts, closed| {
                if pts.len() < 2 {
                    return;
                }
                let count = pts.len() - usize::from(!closed);
                for (i, &(x, y)) in pts.iter().enumerate() {
                    if closed || (i > 0 && i < count) {
                        let previous = pts[(i + pts.len() - 1) % pts.len()];
                        let next = pts[(i + 1) % pts.len()];
                        if previous != (x, y) && next != (x, y) {
                            round_join(outline, previous, (x, y), next, r);
                        }
                    } else if cap == Cap::Round {
                        outline.circle(x as f32, y as f32, r);
                    }
                    if i >= count {
                        continue;
                    }
                    let (u, v) = pts[(i + 1) % pts.len()];
                    let (dx, dy) = (u - x, v - y);
                    let len = dx.hypot(dy);
                    if len == 0. {
                        continue;
                    }
                    let (nx, ny) = (-dy / len * r as f64, dx / len * r as f64);
                    outline.move_to((x - nx) as f32, (y - ny) as f32);
                    for (a, b) in [(u - nx, v - ny), (u + nx, v + ny), (x + nx, y + ny)] {
                        outline.line_to(a as f32, b as f32);
                    }
                    outline.close();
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
