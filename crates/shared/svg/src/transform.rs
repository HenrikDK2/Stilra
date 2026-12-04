//! Affine matrices and the SVG `transform` attribute.

use crate::scanner::numbers;

/// Affine matrix `[a b c d e f]` mapping `(x, y)` to `(a x + c y + e, b x + d y + f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub scale_x: f32,
    pub skew_y: f32,
    pub skew_x: f32,
    pub scale_y: f32,
    pub shift_x: f32,
    pub shift_y: f32,
}

impl Matrix {
    pub const IDENTITY: Self = Self::new(1., 0., 0., 1., 0., 0.);

    pub const fn new(
        scale_x: f32,
        skew_y: f32,
        skew_x: f32,
        scale_y: f32,
        shift_x: f32,
        shift_y: f32,
    ) -> Self {
        Self {
            scale_x,
            skew_y,
            skew_x,
            scale_y,
            shift_x,
            shift_y,
        }
    }

    pub const fn translate(x: f32, y: f32) -> Self {
        Self::new(1., 0., 0., 1., x, y)
    }

    pub const fn scale(x: f32, y: f32) -> Self {
        Self::new(x, 0., 0., y, 0., 0.)
    }

    /// Applies `other` first, then `self`.
    pub fn then_after(self, other: Self) -> Self {
        Self::new(
            self.scale_x * other.scale_x + self.skew_x * other.skew_y,
            self.skew_y * other.scale_x + self.scale_y * other.skew_y,
            self.scale_x * other.skew_x + self.skew_x * other.scale_y,
            self.skew_y * other.skew_x + self.scale_y * other.scale_y,
            self.scale_x * other.shift_x + self.skew_x * other.shift_y + self.shift_x,
            self.skew_y * other.shift_x + self.scale_y * other.shift_y + self.shift_y,
        )
    }

    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.scale_x * x + self.skew_x * y + self.shift_x,
            self.skew_y * x + self.scale_y * y + self.shift_y,
        )
    }

    pub fn determinant(self) -> f32 {
        self.scale_x * self.scale_y - self.skew_y * self.skew_x
    }

    /// Linear scale factor, used to scale stroke widths.
    pub fn mean_scale(self) -> f32 {
        self.determinant().abs().sqrt()
    }

    pub fn invert(self) -> Option<Self> {
        let determinant = self.determinant();

        if determinant.abs() < 1e-12 {
            return None;
        }

        let scale_x = self.scale_y / determinant;
        let skew_y = -self.skew_y / determinant;
        let skew_x = -self.skew_x / determinant;
        let scale_y = self.scale_x / determinant;

        Some(Self::new(
            scale_x,
            skew_y,
            skew_x,
            scale_y,
            -(scale_x * self.shift_x + skew_x * self.shift_y),
            -(skew_y * self.shift_x + scale_y * self.shift_y),
        ))
    }

    fn rotate(degrees: f32, center_x: f32, center_y: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let rotation = Self::new(cos, sin, -sin, cos, 0., 0.);

        Self::translate(center_x, center_y)
            .then_after(rotation)
            .then_after(Self::translate(-center_x, -center_y))
    }
}

/// Parses a transform list; `None` when any function is unknown or malformed.
pub fn parse(text: &str) -> Option<Matrix> {
    let mut matrix = Matrix::IDENTITY;
    let mut rest = text.trim();

    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        let values = numbers(rest.get(open + 1..close)?);
        let step = function(rest[..open].trim(), &values)?;
        matrix = matrix.then_after(step);
        rest = rest[close + 1..].trim_start_matches([' ', ',', '\t', '\n', '\r']);
    }

    Some(matrix)
}

fn function(name: &str, values: &[f32]) -> Option<Matrix> {
    match (name, values) {
        ("matrix", &[sx, hy, hx, sy, tx, ty]) => Some(Matrix::new(sx, hy, hx, sy, tx, ty)),
        ("translate", &[x]) => Some(Matrix::translate(x, 0.)),
        ("translate", &[x, y]) => Some(Matrix::translate(x, y)),
        ("scale", &[s]) => Some(Matrix::scale(s, s)),
        ("scale", &[x, y]) => Some(Matrix::scale(x, y)),
        ("rotate", &[angle]) => Some(Matrix::rotate(angle, 0., 0.)),
        ("rotate", &[angle, x, y]) => Some(Matrix::rotate(angle, x, y)),
        ("skewX", &[angle]) => Some(Matrix::new(1., 0., angle.to_radians().tan(), 1., 0., 0.)),
        ("skewY", &[angle]) => Some(Matrix::new(1., angle.to_radians().tan(), 0., 1., 0., 0.)),
        _ => None,
    }
}
