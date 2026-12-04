//! Integer screen rectangles.

/// Window border width in pixels on each side of a tile.
pub const BORDER: i32 = 2;

/// Axis-aligned rectangle in screen pixels.
///
/// `w` or `h` at or below zero makes the rectangle empty. Edge arithmetic
/// saturates, so rectangles near `i32` limits never overflow.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// True when the rectangle covers no pixels.
    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// Intersection with `bounds`. No overlap gives a zero width or height
    /// at the clamped origin.
    pub fn clip(self, bounds: Self) -> Self {
        let x = self.x.max(bounds.x);
        let y = self.y.max(bounds.y);
        let right = self.right().min(bounds.right());
        let bottom = self.bottom().min(bounds.bottom());

        Self::new(
            x,
            y,
            right.saturating_sub(x).max(0),
            bottom.saturating_sub(y).max(0),
        )
    }

    /// Shrinks the rectangle by the border width on every side.
    pub fn inset(self) -> Self {
        Self::new(
            self.x + BORDER,
            self.y + BORDER,
            (self.w - 2 * BORDER).max(0),
            (self.h - 2 * BORDER).max(0),
        )
    }

    fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }
}
