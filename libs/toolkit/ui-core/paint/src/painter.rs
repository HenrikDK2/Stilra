//! Drawing context for one frame of a surface: canvas, retained shapes, scale.

use crate::{Brush, Rect, Rgba, Shapes, Text, Theme};
use stilra_raster::{Canvas, Color, IconKind};
use stilra_scale::Scale;

/// Draws in logical pixels into a premultiplied ARGB buffer of `width * scale`
/// x `height * scale` pixels. Shapes and glyphs come from the surface's
/// [`Shapes`] cache, so steady-state frames rasterize nothing new and allocate
/// nothing. Drawing outside the clip rectangle is discarded.
///
/// ```
/// use stilra_ui_core_paint::{Painter, Rect, Shapes, Text, Theme, text::Style};
///
/// let theme = Theme::default();
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 200 * 2 * 80 * 2];
/// let mut painter = Painter::new(&mut pixels, (200, 80), 2, &mut shapes)
///     .with_clip(Rect::new(0, 0, 100, 80));
///
/// let button = Rect::new(8, 8, 80, 28);
/// painter.fill(button, 8, theme.card);
/// painter.ring(button, 8, 1, theme.border);
/// painter.focus_ring(button, 8, &theme);
/// ```
pub struct Painter<'a> {
    /// Underlying canvas in buffer pixels, for drawing the toolkit lacks.
    pub canvas: Canvas<'a>,
    shapes: &'a mut Shapes,
    scale: Scale,
    clip: Rect,
}

mod film;
mod gauge;
mod image;
pub use image::image_bounds;
mod ring;
mod stacked;
mod text;

impl<'a> Painter<'a> {
    /// `pixels` holds `scale.physical(width)` x `scale.physical(height)` of tightly
    /// packed pixels; `size` is the surface in logical pixels.
    pub fn new(
        pixels: &'a mut [u32],
        (width, height): (i32, i32),
        scale: impl Into<Scale>,
        shapes: &'a mut Shapes,
    ) -> Self {
        Self::in_region(pixels, Rect::new(0, 0, width, height), scale, shapes)
    }

    /// Paint a logical surface into an explicitly sized, tightly packed buffer.
    pub fn in_buffer(
        pixels: &'a mut [u32],
        (width, height): (i32, i32),
        (buffer_width, buffer_height): (u32, u32),
        scale: Scale,
        shapes: &'a mut Shapes,
    ) -> Self {
        let bounds = Rect::new(0, 0, buffer_width as i32, buffer_height as i32);

        Self::in_band(
            pixels,
            (Rect::new(0, 0, width, height), bounds),
            scale,
            shapes,
        )
    }

    /// Paint the logical `band` of a surface into pixels that hold the rectangle `bounds` of
    /// its buffer. At the edge of a padded buffer `bounds` is larger than the scaled band.
    pub fn in_band(
        pixels: &'a mut [u32],
        (band, bounds): (Rect, Rect),
        scale: Scale,
        shapes: &'a mut Shapes,
    ) -> Self {
        let bounds = bounds.raster();

        Self {
            canvas: Canvas::in_region(pixels, bounds, bounds.width as usize),
            shapes,
            scale,
            clip: band,
        }
    }

    /// Paint in surface coordinates into a tightly packed rectangle of pixels.
    ///
    /// ```
    /// use stilra_ui_core_paint::{Painter, Rect, Shapes};
    /// let mut pixels = [0; 20];
    /// let mut shapes = Shapes::default();
    /// let painter = Painter::in_region(&mut pixels, Rect::new(10, 5, 5, 4), 1, &mut shapes);
    /// ```
    pub fn in_region(
        pixels: &'a mut [u32],
        region: Rect,
        scale: impl Into<Scale>,
        shapes: &'a mut Shapes,
    ) -> Self {
        let scale = scale.into();
        Self::in_band(pixels, (region, region.scaled(scale)), scale, shapes)
    }

    /// Restricts drawing to the logical `clip` rectangle.
    pub fn with_clip(mut self, clip: Rect) -> Self {
        self.set_clip(clip);
        self
    }

    pub fn set_clip(&mut self, clip: Rect) {
        self.clip = clip;
        self.canvas.set_clip(clip.scaled(self.scale).raster());
    }

    /// Current clip in logical pixels; skip widgets that miss it.
    pub fn clip(&self) -> Rect {
        self.clip
    }

    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// Attach shared text and theme to the current target and clip.
    pub fn widgets<'b>(&'b mut self, text: &'b mut Text, theme: &'b Theme) -> Brush<'b, 'a> {
        Brush {
            painter: self,
            text,
            theme,
        }
    }

    /// Fill shell glass and collect its logical silhouette for backdrop blur.
    pub fn glass(&mut self, rect: Rect, radius: i32, color: Rgba, frost: bool, prefiltered: bool) {
        let color = self
            .shapes
            .glass_color(rect, radius, color, frost, prefiltered);
        self.fill(rect, radius, color);
    }

    /// Rounded rectangle filled with straight RGBA `rgba`.
    pub fn fill(&mut self, rect: Rect, radius: i32, rgba: Rgba) {
        if rgba.alpha == 0 || rect.is_empty() || !self.clip.intersects(rect) {
            return;
        }

        self.fill_pixels(rect.scaled(self.scale), self.scale.physical(radius), rgba);
    }

    pub fn fill_pixels(&mut self, rect: Rect, radius: i32, rgba: Rgba) {
        if rgba.alpha == 0 || !self.clip.scaled(self.scale).intersects(rect) {
            return;
        }

        // A square-cornered fill needs no cached coverage mask. Keep the
        // path rasterizer for extents beyond exact integer precision in f32.
        if radius == 0 && rect.width.max(rect.height) <= 1 << 24 {
            self.canvas.fill_rect(rect.raster(), rgba.into());
            return;
        }

        let mask = self.shapes.corners(rect.width, rect.height, radius);

        self.canvas
            .composite_corners(&mask, rect.raster(), Color::from(rgba));
    }

    /// Intersect a physical mask with the lower corners of a card.
    pub fn composite_bottom(
        &mut self,
        mask: &mut stilra_raster::Mask,
        rect: Rect,
        radius: i32,
        color: Color,
    ) {
        if radius > 0 {
            let r = radius.min(rect.width / 2).min(rect.height);
            let corner = self.shapes.rounded(2 * r, 2 * r, r, 0);
            let r = r as usize;
            for y in 0..r {
                let offset = (mask.height - r + y) * mask.width;
                let corner_row = (r + y) * 2 * r;
                for x in 0..r {
                    for (dst, src) in [(x, x), (mask.width - r + x, r + x)] {
                        let coverage = &mut mask.pixels[offset + dst];
                        *coverage = (u16::from(*coverage)
                            * u16::from(corner.pixels[corner_row + src])
                            / 255) as u8;
                    }
                }
            }
        }
        self.canvas.composite(mask, rect.x, rect.y, color);
    }

    /// Focus indicator: a 2 px `focus` ring 2 px outside `rect`.
    pub fn focus_ring(&mut self, rect: Rect, radius: i32, theme: &Theme) {
        self.focus_ring_gap(rect, radius, 4, theme);
    }

    /// Focus ring whose outer edge is `gap` logical pixels outside `rect`.
    pub fn focus_ring_gap(&mut self, rect: Rect, radius: i32, gap: i32, theme: &Theme) {
        self.ring(rect.inset(-gap), radius + gap, 2, theme.focus);
    }

    /// Hover tint over `rect`.
    pub fn hover(&mut self, rect: Rect, radius: i32, theme: &Theme) {
        self.fill(rect, radius, theme.hover);
    }

    /// Solid rectangle without antialiasing (separators, rulers).
    pub fn line(&mut self, rect: Rect, rgba: Rgba) {
        let rect = rect.scaled(self.scale);
        let color = Color::from(rgba);

        for row in 0..rect.height {
            self.canvas
                .hairline(rect.x, rect.y + row, rect.width.max(0) as u32, false, color);
        }
    }

    pub fn horizontal_rule(&mut self, rect: Rect, rgba: Rgba) {
        let rect = rect.scaled(self.scale);
        self.canvas.hairline(
            rect.x,
            rect.y,
            rect.width.max(0) as u32,
            false,
            Color::from(rgba),
        );
    }

    /// Built-in glyph `kind`, a `size` square centered in `rect` (shrunk to fit).
    /// `slot` names the widget drawing it, so its raster survives across frames.
    pub fn glyph(&mut self, slot: usize, kind: IconKind, rect: Rect, size: i32, rgba: Rgba) {
        let size = size.min(rect.width).min(rect.height);
        let square = rect.place(size, size, 0.5, 0.5).scaled(self.scale);

        self.glyph_pixels(slot, kind, square, rgba);
    }

    pub fn glyph_pixels(&mut self, slot: usize, kind: IconKind, square: Rect, rgba: Rgba) {
        self.shapes.glyph(slot, kind).paint(
            &mut self.canvas,
            kind,
            square.raster(),
            Color::from(rgba),
        );
    }

    pub fn glyph_ink_span(
        &mut self,
        slot: usize,
        kind: IconKind,
        size: u32,
        minimum: u8,
    ) -> std::ops::Range<i32> {
        self.shapes.glyph(slot, kind).ink_span(kind, size, minimum)
    }

    /// File or place icon with optional theme artwork and a built-in fallback.
    pub fn file_symbol(&mut self, kind: IconKind, rect: Rect, size: i32, rgba: Rgba) {
        #[cfg(feature = "icons")]
        {
            let size = size.min(rect.width).min(rect.height);

            if size > 0 && self.clip.intersects(rect) {
                let area = rect.place(size, size, 0.5, 0.5).scaled(self.scale).raster();

                if self.shapes.paint_file_symbol(&mut self.canvas, kind, area) {
                    return;
                }
            }
        }

        self.glyph(0, kind, rect, size, rgba);
    }

    /// File icon from per-type theme artwork named `name`, or the built-in
    /// `fallback` glyph while the artwork is loading or missing.
    pub fn file_icon(&mut self, name: &str, fallback: IconKind, rect: Rect, size: i32, rgba: Rgba) {
        #[cfg(feature = "icons")]
        {
            let size = size.min(rect.width).min(rect.height);

            if size > 0 && self.clip.intersects(rect) {
                let area = rect.place(size, size, 0.5, 0.5).scaled(self.scale).raster();

                if self.shapes.paint_file_art(&mut self.canvas, name, area) {
                    return;
                }
            }
        }

        #[cfg(not(feature = "icons"))]
        let _ = name;

        self.file_symbol(fallback, rect, size, rgba);
    }
}

/// Blends straight RGBA `rgba` over every pixel of a premultiplied buffer:
/// a full-surface scrim behind dialogs and overlays.
///
/// ```text
/// let mut pixels = vec![0xffff_ffff; 4];
/// stilra_ui_core_paint::wash(&mut pixels, stilra_ui_core_paint::Rgba::new(0, 0, 0, 0x80));
/// assert_eq!(pixels[0], 0xff7f_7f7f);
/// ```
pub fn wash(pixels: &mut [u32], rgba: Rgba) {
    let Color(source) = Color::from(rgba);
    let inverse = 255 - (source >> 24);

    for pixel in pixels {
        let mut blended = 0;

        for shift in [0, 8, 16, 24] {
            let channel = ((*pixel >> shift) & 255) * inverse / 255 + ((source >> shift) & 255);

            blended |= channel.min(255) << shift;
        }

        *pixel = blended;
    }
}

/// Writes straight RGBA `rgba` into every pixel of a cleared buffer `width`
/// pixels wide outside `hole`: a scrim with a see-through selection.
pub fn wash_outside(pixels: &mut [u32], width: i32, hole: Option<Rect>, rgba: Rgba) {
    let Color(color) = Color::from(rgba);
    let hole = hole.unwrap_or_default();

    for (row, line) in pixels.chunks_exact_mut(width.max(1) as usize).enumerate() {
        let y = row as i32;

        if y < hole.y || y >= hole.bottom() {
            line.fill(color);
            continue;
        }

        let left = hole.x.clamp(0, line.len() as i32) as usize;
        let right = hole.right().clamp(left as i32, line.len() as i32) as usize;

        line[..left].fill(color);
        line[right..].fill(color);
    }
}

impl Shapes {
    pub fn glass_color(
        &mut self,
        rect: Rect,
        radius: i32,
        mut color: Rgba,
        frost: bool,
        prefiltered: bool,
    ) -> Rgba {
        if color.alpha < 255 && !(frost && (prefiltered || self.frost_shape(rect, radius))) {
            color.alpha = 255;
        }

        color
    }
}
