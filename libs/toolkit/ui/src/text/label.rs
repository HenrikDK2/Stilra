use crate::{Rect, Rgba, Scale};
use stilra_raster::{Canvas, Color, Mask};

/// Bound label storage even when pasting megabytes of text.
const MAX_MASK_WIDTH: usize = 16_384;

struct ColorRun {
    tile: std::sync::Arc<stilra_font::ColorTile>,
    left: i32,
    top: i32,
}

impl ColorRun {
    fn bounds(&self, minimum: u8) -> Rect {
        let mut bounds = Rect::default();
        for (row, pixels) in self.tile.pixels.chunks(self.tile.size.0).enumerate() {
            let visible = |&pixel: &u32| pixel >> 24 >= u32::from(minimum);
            if let Some(first) = pixels.iter().position(visible) {
                let last = pixels.iter().rposition(visible).unwrap();
                bounds = bounds.union(Rect::new(
                    self.left + first as i32,
                    self.top + row as i32,
                    (last - first + 1) as i32,
                    1,
                ));
            }
        }
        bounds
    }
}

/// One shaped line: coverage mask with a one pixel margin left and right and the
/// baseline `px` rows below its top.
pub struct Label {
    mask: Mask,
    colors: Vec<ColorRun>,
    px: i32,
    advance: i32,
}

impl Label {
    pub(super) fn new(width: f32, px: i32) -> Self {
        let advance = (width.ceil() as usize).min(MAX_MASK_WIDTH);
        Self {
            mask: Mask::new(advance + 2, (px * 2) as usize),
            colors: Vec::new(),
            px,
            advance: advance as i32,
        }
    }

    pub(super) fn add_glyph(&mut self, bitmap: &stilra_font::Bitmap, x: i32) {
        let left = 1 + x + bitmap.left;
        let top = self.px + bitmap.top;
        let Some(tile) = &bitmap.color else {
            blend_glyph(&mut self.mask, &bitmap.mask, left, top);
            return;
        };

        let (width, height) = tile.size;
        if left >= 0
            && top >= 0
            && left as usize + width <= self.mask.width
            && top as usize + height <= self.mask.height
        {
            self.colors.push(ColorRun {
                tile: tile.clone(),
                left,
                top,
            });
        }
    }

    pub(crate) fn horizontal_ink(&self, minimum: u8) -> Option<std::ops::Range<i32>> {
        let mut ink = self.mask.horizontal_ink(minimum);
        for color in &self.colors {
            let bounds = color.bounds(minimum);
            if !bounds.is_empty() {
                let span = ink.get_or_insert(bounds.x..bounds.right());
                span.start = span.start.min(bounds.x);
                span.end = span.end.max(bounds.right());
            }
        }
        ink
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

        let text = Rect::new(left, top, right - left, bottom - top);
        self.colors
            .iter()
            .fold(text, |bounds, color| bounds.union(color.bounds(1)))
    }

    pub(crate) fn draw_pixels(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, rgba: Rgba) {
        canvas.composite(&self.mask, x, y, Color::from(rgba));
        for glyph in &self.colors {
            let (width, height) = glyph.tile.size;
            canvas.blit_premultiplied_opacity(
                &glyph.tile.pixels,
                glyph.tile.size,
                stilra_raster::Rect::new(
                    x + glyph.left,
                    y + glyph.top,
                    width as u32,
                    height as u32,
                ),
                rgba.alpha,
            );
        }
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

        self.draw_pixels(canvas, left, baseline - self.px, rgba);
    }

    /// Draws with the mask's top-left corner at buffer pixel `(x, y)`, for callers placing by ink.
    pub fn draw_at_mask(&self, canvas: &mut Canvas<'_>, (x, y): (i32, i32), rgba: Rgba) {
        self.draw_pixels(canvas, x, y, rgba);
    }

    /// Draws with the top-left corner of its line box at buffer pixel `(x, y)`.
    pub fn draw_at(&self, canvas: &mut Canvas<'_>, (x, y): (i32, i32), rgba: Rgba) {
        self.draw_pixels(canvas, x, y + self.px / 8, rgba);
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
        self.draw_pixels(
            canvas,
            scale.physical(rect.x) - scroll,
            y + (height + self.px * 3 / 4) / 2 - self.px,
            rgba,
        );
    }
}

/// Adds glyph coverage into `mask` with its top-left corner at `(left, top)`.
fn blend_glyph(mask: &mut Mask, glyph: &Mask, left: i32, top: i32) {
    for row in 0..glyph.height {
        let y = top + row as i32;

        if !(0..mask.height as i32).contains(&y) {
            continue;
        }

        for column in 0..glyph.width {
            let x = left + column as i32;

            if (0..mask.width as i32).contains(&x) {
                let source = glyph.pixels[row * glyph.width + column];
                let target = &mut mask.pixels[y as usize * mask.width + x as usize];

                *target = target.saturating_add(source);
            }
        }
    }
}
