//! Drawing context for one frame of a surface: canvas, retained shapes, scale.

use crate::{Brush, Rect, Rgba, Shapes, Text, Theme, text::Style};
use stilra_raster::{Canvas, Color, IconKind};
use stilra_scale::Scale;

/// Draws in logical pixels into a premultiplied ARGB buffer of `width * scale`
/// x `height * scale` pixels. Shapes and glyphs come from the surface's
/// [`Shapes`] cache, so steady-state frames rasterize nothing new and allocate
/// nothing. Drawing outside the clip rectangle is discarded.
///
/// ```
/// use stilra_ui::{Painter, Rect, Shapes, Text, Theme, text::Style};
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

mod gauge;
mod image;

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

        Self {
            canvas: Canvas::in_region(pixels, bounds.into(), buffer_width as usize),
            shapes,
            scale,
            clip: Rect::new(0, 0, width, height),
        }
    }

    /// Paint in surface coordinates into a tightly packed rectangle of pixels.
    ///
    /// ```
    /// use stilra_ui::{Painter, Rect, Shapes};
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
        let bounds = region.scaled(scale).raster();
        let canvas = Canvas::in_region(pixels, bounds, bounds.width as usize);

        Self {
            canvas,
            shapes,
            scale,
            clip: region,
        }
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
    pub(crate) fn glass(
        &mut self,
        rect: Rect,
        radius: i32,
        mut color: Rgba,
        frost: bool,
        prefiltered: bool,
    ) {
        if color.alpha < 255 && !(frost && (prefiltered || self.shapes.frost_shape(rect, radius))) {
            color.alpha = 255;
        }

        self.fill(rect, radius, color);
    }

    /// Rounded rectangle filled with straight RGBA `rgba`.
    pub fn fill(&mut self, rect: Rect, radius: i32, rgba: Rgba) {
        if rgba.alpha == 0 || rect.is_empty() || !self.clip.intersects(rect) {
            return;
        }

        self.fill_pixels(rect.scaled(self.scale), self.scale.physical(radius), rgba);
    }

    pub(crate) fn fill_pixels(&mut self, rect: Rect, radius: i32, rgba: Rgba) {
        if rgba.alpha == 0 || !self.clip.scaled(self.scale).intersects(rect) {
            return;
        }

        let mask = self.shapes.rounded(rect.width, rect.height, radius, 0);

        self.canvas
            .composite(mask, rect.x, rect.y, Color::from(rgba));
    }

    /// Ring `width` logical pixels wide inside the rounded `rect`.
    pub fn ring(&mut self, rect: Rect, radius: i32, width: i32, rgba: Rgba) {
        if rgba.alpha == 0
            || rect.width <= 2 * width
            || rect.height <= 2 * width
            || !self.clip.intersects(rect)
        {
            return;
        }

        self.ring_pixels(
            rect.scaled(self.scale),
            self.scale.physical(radius),
            self.scale.physical(width),
            rgba,
        );
    }

    pub(crate) fn ring_pixels(&mut self, rect: Rect, radius: i32, width: i32, rgba: Rgba) {
        // Coverage exists only in the four corner squares and along the edges
        // between them; blend those disjoint parts so the empty interior is
        // never scanned. Rects too small for that are blended whole.
        let corner = radius.max(width) + 1;
        let edge = width + 1;
        let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
        let clip = self.clip.scaled(self.scale);
        let whole = [rect];
        let split = [
            Rect::new(x + corner, y, w - 2 * corner, edge),
            Rect::new(x + corner, y + h - edge, w - 2 * corner, edge),
            Rect::new(x, y + corner, edge, h - 2 * corner),
            Rect::new(x + w - edge, y + corner, edge, h - 2 * corner),
            Rect::new(x, y, corner, corner),
            Rect::new(x + w - corner, y, corner, corner),
            Rect::new(x, y + h - corner, corner, corner),
            Rect::new(x + w - corner, y + h - corner, corner, corner),
        ];
        let small = w <= 2 * corner || h <= 2 * corner;
        let parts: &[Rect] = if small { &whole } else { &split };

        let mut visible = parts
            .iter()
            .map(|&part| part.intersection(clip))
            .filter(|part| !part.is_empty())
            .peekable();

        if visible.peek().is_none() {
            return;
        }

        let mask = self.shapes.rounded(rect.width, rect.height, radius, width);
        let color = Color::from(rgba);

        for part in visible {
            self.canvas.set_clip(part.raster());
            self.canvas.composite(mask, x, y, color);
        }

        self.canvas.set_clip(clip.raster());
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

    pub(crate) fn horizontal_rule(&mut self, rect: Rect, rgba: Rgba) {
        let rect = rect.scaled(self.scale);
        self.canvas.hairline(
            rect.x,
            rect.y,
            rect.width.max(0) as u32,
            false,
            Color::from(rgba),
        );
    }

    /// Dashed one pixel border along the edges of `rect`.
    pub fn dashed(&mut self, rect: Rect, rgba: Rgba) {
        let rect = rect.scaled(self.scale);
        let color = Color::from(rgba);
        let (dash, gap) = (self.scale.physical(5), self.scale.physical(3));

        for at in (0..rect.width.max(0)).step_by((dash + gap) as usize) {
            let length = dash.min(rect.width - at) as u32;

            self.canvas
                .hairline(rect.x + at, rect.y, length, false, color);
            self.canvas
                .hairline(rect.x + at, rect.bottom() - 1, length, false, color);
        }

        for at in (0..rect.height.max(0)).step_by((dash + gap) as usize) {
            let length = dash.min(rect.height - at) as u32;

            self.canvas
                .hairline(rect.x, rect.y + at, length, true, color);
            self.canvas
                .hairline(rect.right() - 1, rect.y + at, length, true, color);
        }
    }

    /// Diagonal stripes over `rect`, marking excluded or unavailable content.
    pub fn hatch(&mut self, rect: Rect, rgba: Rgba) {
        let rect = rect.scaled(self.scale);
        let color = Color::from(rgba);
        let step = self.scale.physical(8);

        for y in 0..rect.height {
            let first = (step - y % step) % step;

            for x in (first..rect.width).step_by(step as usize) {
                self.canvas
                    .hairline(rect.x + x, rect.y + y, 1, false, color);
            }
        }
    }

    /// Built-in glyph `kind`, a `size` square centered in `rect` (shrunk to fit).
    /// `slot` names the widget drawing it, so its raster survives across frames.
    pub fn glyph(&mut self, slot: usize, kind: IconKind, rect: Rect, size: i32, rgba: Rgba) {
        let size = size.min(rect.width).min(rect.height);
        let square = rect.place(size, size, 0.5, 0.5).scaled(self.scale);

        self.glyph_pixels(slot, kind, square, rgba);
    }

    pub(crate) fn glyph_pixels(&mut self, slot: usize, kind: IconKind, square: Rect, rgba: Rgba) {
        self.shapes.glyph(slot, kind).paint(
            &mut self.canvas,
            kind,
            square.raster(),
            Color::from(rgba),
        );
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

    /// One line of `text` centered in `rect`, shrunk to fit its height.
    pub fn label(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        if let Some(label) = text.label(value, style, rect.height, self.scale) {
            label.draw(&mut self.canvas, rect, rgba, self.scale);
        }
    }

    /// Like [`Painter::label`], cut with an ellipsis to `rect`'s width.
    pub fn label_ellipsized(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        self.label_padded(text, value, style, (rect, 0), rgba);
    }

    /// Like [`Painter::label_ellipsized`], but starting at `rect`'s left edge instead
    /// of centered: titles and captions beside an icon.
    pub fn label_left(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        let scale = self.scale;

        if let Some(label) = text.ellipsized(value, style, rect, scale) {
            let width = scale.logical_ceil(label.width());
            let hugging = Rect::new(rect.x, rect.y, width, rect.height);

            label.draw(&mut self.canvas, hugging, rgba, scale);
        }
    }

    /// Like [`Painter::label_ellipsized`], but fitted to `rect` shrunk by
    /// `padding` on every side while centered in the whole `rect`.
    pub fn label_padded(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        (rect, padding): (Rect, i32),
        rgba: Rgba,
    ) {
        if let Some(label) = text.ellipsized(value, style, rect.inset(padding), self.scale) {
            label.draw(&mut self.canvas, rect, rgba, self.scale);
        }
    }

    /// One line of `text` at its natural size, horizontally centered in
    /// `rect` and vertically by its line box (button captions).
    pub fn caption(&mut self, text: &mut Text, value: &str, style: Style, rect: Rect, rgba: Rgba) {
        let scale = self.scale;
        let (center_x, _) = rect.center();
        let top = rect.y + (rect.height - style.line()) / 2;

        if let Some(label) = text.label(value, style, style.px, scale) {
            let at = (
                scale.physical(center_x) - label.advance() / 2,
                scale.physical(top),
            );

            label.draw_at(&mut self.canvas, at, rgba);
        }
    }
}

/// Blends straight RGBA `rgba` over every pixel of a premultiplied buffer:
/// a full-surface scrim behind dialogs and overlays.
///
/// ```
/// let mut pixels = vec![0xffff_ffff; 4];
/// stilra_ui::wash(&mut pixels, stilra_ui::Rgba::new(0, 0, 0, 0x80));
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
