//! Integer rectangles for layout, hit testing, clipping and damage.

use stilra_raster::Rect as RasterRect;
use stilra_scale::Scale;

/// Axis-aligned rectangle in logical pixels. Width and height may be zero
/// (empty); operations that shrink a rectangle saturate at zero instead of
/// producing negative sizes, and edges saturate at the `i32` range.
///
/// ```text
/// use stilra_ui_core_paint::Rect;
///
/// let button = Rect::new(10, 10, 40, 20);
/// assert!(button.contains(12, 15));
/// assert_eq!(button.inset(4), Rect::new(14, 14, 32, 12));
/// assert_eq!(button.inset(30).width, 0);
/// assert_eq!(button.inset(-2), Rect::new(8, 8, 44, 24));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Rectangle spanning the corners `(left, top)` to `(right, bottom)`;
    /// empty when the corners are inverted.
    pub fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self::new(
            left,
            top,
            right.saturating_sub(left).max(0),
            bottom.saturating_sub(top).max(0),
        )
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Shrinks every edge by `amount`; a negative amount grows the rectangle.
    /// Width and height stop at zero.
    pub fn inset(self, amount: i32) -> Self {
        let twice = amount.saturating_mul(2);

        Self::new(
            self.x.saturating_add(amount),
            self.y.saturating_add(amount),
            self.width.saturating_sub(twice).max(0),
            self.height.saturating_sub(twice).max(0),
        )
    }

    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.width,
            self.height,
        )
    }

    pub fn center(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x.max(other.x) < self.right().min(other.right())
            && self.y.max(other.y) < self.bottom().min(other.bottom())
    }

    /// Overlap of both rectangles; empty (zero width or height) when they miss.
    pub fn intersection(self, other: Self) -> Self {
        Self::from_edges(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        )
    }

    /// Smallest rectangle covering both; an empty side is ignored.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }

        if other.is_empty() {
            return self;
        }

        Self::from_edges(
            self.x.min(other.x),
            self.y.min(other.y),
            self.right().max(other.right()),
            self.bottom().max(other.bottom()),
        )
    }

    /// A `width` x `height` box inside this rectangle, aligned by a fraction
    /// per axis: `0.0` start, `0.5` center, `1.0` end.
    pub fn place(self, width: i32, height: i32, fx: f32, fy: f32) -> Self {
        let x = self.x + ((self.width - width) as f32 * fx) as i32;
        let y = self.y + ((self.height - height) as f32 * fy) as i32;

        Self::new(x, y, width, height)
    }

    /// Logical to buffer pixels at an output scale; edges round, so rectangles
    /// that touch in logical space still touch.
    pub fn scaled(self, scale: impl Into<Scale>) -> Self {
        let scale = scale.into();
        let (x, width) = scale.physical_span(self.x, self.width);
        let (y, height) = scale.physical_span(self.y, self.height);

        Self::new(x, y, width, height)
    }

    /// The `stilra-raster` rectangle with the same pixels; empty sizes become zero.
    pub fn raster(self) -> RasterRect {
        RasterRect::new(
            self.x,
            self.y,
            self.width.max(0) as u32,
            self.height.max(0) as u32,
        )
    }
}

impl From<Rect> for RasterRect {
    fn from(rect: Rect) -> Self {
        rect.raster()
    }
}

impl From<RasterRect> for Rect {
    fn from(rect: RasterRect) -> Self {
        Self::new(
            rect.x,
            rect.y,
            rect.width.min(i32::MAX as u32) as i32,
            rect.height.min(i32::MAX as u32) as i32,
        )
    }
}

#[test]
fn intersection_agrees_for_empty_extents() {
    let outer = Rect::new(0, 0, 10, 10);
    for extent in [-1, 0, 1] {
        for inner in [Rect::new(5, 5, extent, 1), Rect::new(5, 5, 1, extent)] {
            let hit = !inner.intersection(outer).is_empty();
            assert_eq!(inner.intersects(outer), hit);
            assert_eq!(outer.intersects(inner), hit);
        }
    }
}
