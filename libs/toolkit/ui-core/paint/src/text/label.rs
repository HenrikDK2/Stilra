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
                let last = pixels
                    .iter()
                    .rposition(visible)
                    .expect("the row has a visible pixel");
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

/// The advance of a label whose line is `width` pixels wide.
pub(super) fn advance(width: f32) -> i32 {
    (width.ceil() as usize).min(MAX_MASK_WIDTH) as i32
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
        let advance = advance(width);
        Self {
            mask: Mask::new(advance as usize + 2, (px * 2) as usize),
            colors: Vec::new(),
            px,
            advance,
        }
    }

    /// Return the exclusive bottom of the rows that can contain mask coverage.
    pub(super) fn add_glyph(&mut self, bitmap: &stilra_font::Bitmap, x: i32) -> usize {
        let left = 1 + x + bitmap.left;
        let top = self.px + bitmap.top;
        let Some(tile) = &bitmap.color else {
            blend_glyph(&mut self.mask, &bitmap.mask, left, top);
            return bitmap.mask.height.saturating_add_signed(top as isize);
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
        0
    }

    /// Keep the original baseline and color positions. Only monochrome glyphs
    /// need coverage storage after the line has been shaped.
    pub(super) fn trim(&mut self, rows: usize) {
        if rows < self.mask.height {
            self.mask.resize(self.mask.width, rows);
            self.mask.pixels.shrink_to_fit();
        }
    }

    pub(super) fn byte_len(&self) -> usize {
        // Charge each retained reference conservatively: the glyph cache
        // can release its copy while a shaped label still owns the tile.
        self.mask.pixels.capacity()
            + self.colors.capacity() * size_of::<ColorRun>()
            + self
                .colors
                .iter()
                .map(|run| run.tile.bytes())
                .sum::<usize>()
    }

    pub fn horizontal_ink(&self, minimum: u8) -> Option<std::ops::Range<i32>> {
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
        let mut top = self.px * 2;
        let mut bottom = 0;

        for (y, row) in self.mask.pixels.chunks(self.mask.width).enumerate() {
            if let Some(first) = row.iter().position(|&pixel| pixel != 0) {
                let last = row
                    .iter()
                    .rposition(|&pixel| pixel != 0)
                    .expect("the row has a visible pixel");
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

    pub fn draw_pixels(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, rgba: Rgba) {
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

    pub fn draw_left(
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

#[test]
fn trimming_keeps_clipped_pixels_and_logical_bounds() {
    let draw = |label: &Label| {
        let mut pixels = [0; 20 * 32];
        let mut canvas = Canvas::new(&mut pixels, 20, 32, 20);
        label.draw_at_mask(&mut canvas, (-1, 2), Rgba::opaque(255, 255, 255));
        (pixels, label.ink_bounds(), label.width(), label.advance())
    };

    for offset in [-20, -14, -3, 10] {
        let mut label = Label::new(12., 12);
        let mut mask = Mask::new(6, 6);
        mask.pixels.fill(255);
        let glyph = stilra_font::Bitmap {
            mask,
            color: None,
            top: offset,
            left: 0,
        };
        let rows = label.add_glyph(&glyph, 0);
        let before = draw(&label);
        label.trim(rows);

        assert_eq!(draw(&label), before);
        assert_eq!(
            label.mask.pixels.capacity(),
            14 * (offset + 18).clamp(0, 24) as usize
        );
    }
}

#[test]
fn label_accounts_for_color_pixels_after_glyph_release() {
    use std::sync::Arc;
    let tile =
        Arc::new(stilra_font::ColorTile::decode(b"P3 1 1 255 255 0 0\n", (1, 1), 1).unwrap());
    let live = Arc::downgrade(&tile);
    let mut label = Label::new(10., 10);
    label.colors.push(ColorRun {
        tile,
        left: 0,
        top: 0,
    });
    assert_eq!(live.strong_count(), 1);
    assert!(
        label.byte_len()
            >= label.mask.pixels.capacity() + label.colors.capacity() * size_of::<ColorRun>() + 4
    );

    let mut labels = super::cache::Lru::new(4, 4096);
    let bytes = label.byte_len();
    labels.get_or_insert_with((), "red", || Some(label));
    assert_eq!(labels.bytes(), bytes + 3);
    assert_eq!(live.strong_count(), 1);
    labels.clear();
    assert_eq!(labels.bytes(), 0);
    assert!(live.upgrade().is_none());
}
