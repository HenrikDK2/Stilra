use crate::{Rect, Rgba, Scale};
use stilra_raster::{Canvas, Color, Mask};

/// One shaped line: coverage mask with a one pixel margin left and right and the
/// baseline `px` rows below its top.
pub struct Label {
    pub(super) mask: Mask,
    pub(super) px: i32,
    pub(super) advance: i32,
}

impl Label {
    pub(crate) fn horizontal_ink(&self, minimum: u8) -> Option<std::ops::Range<i32>> {
        self.mask.horizontal_ink(minimum)
    }

    /// Bounding box of the drawn pixels within the mask, in buffer pixels.
    pub fn ink_bounds(&self) -> Rect {
        let mut left = self.width();
        let mut right = 0;
        let mut top = self.mask.height as i32;
        let mut bottom = 0;

        for (y, row) in self.mask.pixels.chunks(self.mask.width).enumerate() {
            if let Some(first) = row.iter().position(|&pixel| pixel != 0) {
                let last = row.iter().rposition(|&pixel| pixel != 0).unwrap();
                left = left.min(first as i32);
                right = right.max(last as i32 + 1);
                top = top.min(y as i32);
                bottom = y as i32 + 1;
            }
        }

        Rect::new(left, top, right - left, bottom - top)
    }

    pub(crate) fn draw_pixels(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, rgba: Rgba) {
        canvas.composite(&self.mask, x, y, Color::from(rgba));
    }

    /// Mask width in buffer pixels, margins included.
    pub fn width(&self) -> i32 {
        self.mask.width as i32
    }

    /// Advance width of the text in buffer pixels, rounded up.
    pub fn advance(&self) -> i32 {
        self.advance
    }

    /// Draws centered in the logical `rect`, baseline at its optical middle.
    pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, rgba: Rgba, scale: impl Into<Scale>) {
        let scale = scale.into();
        let (x, width) = scale.physical_span(rect.x, rect.width);
        let (y, height) = scale.physical_span(rect.y, rect.height);
        let left = x + (width - self.width()) / 2;
        let baseline = y + (height + self.px * 3 / 4) / 2;

        canvas.composite(&self.mask, left, baseline - self.px, Color::from(rgba));
    }

    /// Draws with the mask's top-left corner at buffer pixel `(x, y)`, for callers placing by ink.
    pub fn draw_at_mask(&self, canvas: &mut Canvas<'_>, (x, y): (i32, i32), rgba: Rgba) {
        canvas.composite(&self.mask, x, y, Color::from(rgba));
    }

    /// Draws with the top-left corner of its line box at buffer pixel `(x, y)`.
    pub fn draw_at(&self, canvas: &mut Canvas<'_>, (x, y): (i32, i32), rgba: Rgba) {
        canvas.composite(&self.mask, x, y + self.px / 8, Color::from(rgba));
    }

    pub(crate) fn draw_left(
        &self,
        canvas: &mut Canvas<'_>,
        rect: Rect,
        scroll: i32,
        rgba: Rgba,
        scale: Scale,
    ) {
        let (y, height) = scale.physical_span(rect.y, rect.height);
        canvas.composite(
            &self.mask,
            scale.physical(rect.x) - scroll,
            y + (height + self.px * 3 / 4) / 2 - self.px,
            Color::from(rgba),
        );
    }
}
