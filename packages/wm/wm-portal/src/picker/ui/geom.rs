//! Integer rectangles for layout and hit testing.
use stilra_raster::Rect as RasterRect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(self, amount: i32) -> Self {
        Self::new(
            self.x + amount,
            self.y + amount,
            (self.width - 2 * amount).max(0),
            (self.height - 2 * amount).max(0),
        )
    }

    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    pub fn center(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// Keeps `inner`-sized content inside this rectangle, aligned by `fraction` (0..1) per axis.
    pub fn place(self, width: i32, height: i32, fx: f32, fy: f32) -> Self {
        let x = self.x + ((self.width - width) as f32 * fx) as i32;
        let y = self.y + ((self.height - height) as f32 * fy) as i32;

        Self::new(x, y, width, height)
    }

    pub fn raster(self) -> RasterRect {
        RasterRect::new(
            self.x,
            self.y,
            self.width.max(0) as u32,
            self.height.max(0) as u32,
        )
    }
}
