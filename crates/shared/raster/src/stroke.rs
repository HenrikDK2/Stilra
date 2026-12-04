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
impl Mask {
    /// Centered stroke with round joins. Closed contours ignore cap style.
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
                    if closed || cap == Cap::Round || (i > 0 && i < count) {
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
