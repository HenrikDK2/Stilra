//! Path construction in user space, emitted in device space with a bounding box.

use crate::transform::Matrix;
use stilra_raster::Path;

/// Axis-aligned box in user space.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// A finished outline in device pixels plus its user-space bounds.
pub struct Geometry {
    pub path: Path,
    pub bounds: Bounds,
}

/// Quarter-circle cubic control distance for a unit radius.
const KAPPA: f32 = 0.552_284_8;

pub struct Builder {
    path: Path,
    matrix: Matrix,
    pen: (f32, f32),
    start: (f32, f32),
    low: (f32, f32),
    high: (f32, f32),
}

impl Builder {
    pub fn new(matrix: Matrix) -> Self {
        Self {
            path: Path::new(),
            matrix,
            pen: (0., 0.),
            start: (0., 0.),
            low: (f32::MAX, f32::MAX),
            high: (f32::MIN, f32::MIN),
        }
    }

    fn device(&mut self, x: f32, y: f32) -> (f32, f32) {
        self.pen = (x, y);
        self.low = (self.low.0.min(x), self.low.1.min(y));
        self.high = (self.high.0.max(x), self.high.1.max(y));

        self.matrix.apply(x, y)
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.start = (x, y);
        let (x, y) = self.device(x, y);
        self.path.move_to(x, y);
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.device(x, y);
        self.path.line_to(x, y);
    }

    pub fn quad_to(&mut self, control: (f32, f32), end: (f32, f32)) {
        self.extrema(control, None, end);
        let control = self.matrix.apply(control.0, control.1);
        let end = self.device(end.0, end.1);
        self.path.quad_to(control.0, control.1, end.0, end.1);
    }

    pub fn cubic_to(&mut self, first: (f32, f32), second: (f32, f32), end: (f32, f32)) {
        self.extrema(first, Some(second), end);
        let first = self.matrix.apply(first.0, first.1);
        let second = self.matrix.apply(second.0, second.1);
        let end = self.device(end.0, end.1);
        self.path
            .cubic_to(first.0, first.1, second.0, second.1, end.0, end.1);
    }

    fn extrema(&mut self, first: (f32, f32), second: Option<(f32, f32)>, end: (f32, f32)) {
        for (start, p, q, last, low, high) in [
            (
                self.pen.0,
                first.0,
                second.map(|v| v.0),
                end.0,
                &mut self.low.0,
                &mut self.high.0,
            ),
            (
                self.pen.1,
                first.1,
                second.map(|v| v.1),
                end.1,
                &mut self.low.1,
                &mut self.high.1,
            ),
        ] {
            let [start, p, last] = [start, p, last].map(f64::from);
            // Power basis relative to the starting point. Only roots of
            // the derivative inside the segment can extend the endpoint box.
            let (a, b, c) = if let Some(q) = q.map(f64::from) {
                (
                    last - start + 3. * (p - q),
                    3. * (start - 2. * p + q),
                    3. * (p - start),
                )
            } else {
                (0., start - 2. * p + last, 2. * (p - start))
            };

            let mut include = |t: f64| {
                if t > 0. && t < 1. {
                    let value = (((a * t + b) * t + c) * t + start) as f32;
                    *low = low.min(value);
                    *high = high.max(value);
                }
            };
            if a == 0. {
                if b != 0. {
                    include(-c / (2. * b));
                }
            } else {
                let discriminant = b * b - 3. * a * c;
                if discriminant >= 0. {
                    let root = -b - discriminant.sqrt().copysign(b);
                    include(root / (3. * a));
                    if root != 0. {
                        include(c / root);
                    }
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.pen = self.start;
        self.path.close();
    }

    pub fn ellipse(&mut self, center_x: f32, center_y: f32, radius_x: f32, radius_y: f32) {
        let (kx, ky) = (radius_x * KAPPA, radius_y * KAPPA);
        let (left, right) = (center_x - radius_x, center_x + radius_x);
        let (top, bottom) = (center_y - radius_y, center_y + radius_y);

        self.move_to(right, center_y);
        self.cubic_to(
            (right, center_y + ky),
            (center_x + kx, bottom),
            (center_x, bottom),
        );
        self.cubic_to(
            (center_x - kx, bottom),
            (left, center_y + ky),
            (left, center_y),
        );
        self.cubic_to((left, center_y - ky), (center_x - kx, top), (center_x, top));
        self.cubic_to(
            (center_x + kx, top),
            (right, center_y - ky),
            (right, center_y),
        );
        self.close();
    }

    /// Rectangle whose corners are quarter ellipses of radii `rx` and `ry`.
    pub fn rounded_rect(&mut self, rect: Bounds, rx: f32, ry: f32) {
        let Bounds {
            x,
            y,
            width,
            height,
        } = rect;
        let rx = rx.min(width / 2.);
        let ry = ry.min(height / 2.);
        let (right, bottom) = (x + width, y + height);
        let (kx, ky) = (rx * (1. - KAPPA), ry * (1. - KAPPA));

        self.move_to(x + rx, y);
        self.line_to(right - rx, y);
        self.cubic_to((right - kx, y), (right, y + ky), (right, y + ry));
        self.line_to(right, bottom - ry);
        self.cubic_to(
            (right, bottom - ky),
            (right - kx, bottom),
            (right - rx, bottom),
        );
        self.line_to(x + rx, bottom);
        self.cubic_to((x + kx, bottom), (x, bottom - ky), (x, bottom - ry));
        self.line_to(x, y + ry);
        self.cubic_to((x, y + ky), (x + kx, y), (x + rx, y));
        self.close();
    }

    pub fn finish(self) -> Geometry {
        let empty = self.low.0 > self.high.0;

        let bounds = if empty {
            Bounds::default()
        } else {
            Bounds {
                x: self.low.0,
                y: self.low.1,
                width: self.high.0 - self.low.0,
                height: self.high.1 - self.low.1,
            }
        };

        Geometry {
            path: self.path,
            bounds,
        }
    }
}
