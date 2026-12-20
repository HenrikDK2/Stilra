//! Text for GUI surfaces: shaped labels cached as coverage masks, measuring,
//! ellipsizing and wrapping. Fonts load on first use.

mod cache;
mod fit;
mod label;
mod prewarm;
mod shaper;
pub mod spans;

use crate::{Rect, Rgba};
use cache::Lru;
use fit::{fit_label, fit_middle, line_end};
pub use label::Label;
pub use prewarm::{FontsReadyGuard, add_default_fonts_ready};
use shaper::Shaper;
use stilra_raster::Canvas;
use stilra_scale::Scale;

/// Shaped labels kept; the least recently drawn goes first.
const LABEL_CACHE: usize = 512;
const LABEL_CACHE_BYTES: usize = 16 * 1024 * 1024;

/// Wrapped paragraphs and fitted line ends kept.
const LAYOUT_CACHE: usize = 256;
const FITTED_CACHE_BYTES: usize = 8 * 1024 * 1024;
const LAYOUT_CACHE_BYTES: usize = 2 * 1024 * 1024;

/// Font size, weight and family of a run of text. Sizes are pixels at scale 1.
///
/// ```text
/// use stilra_ui_core::text::Style;
///
/// const BODY: Style = Style::new(13, 400);
/// const CODE: Style = Style::mono(12).with_weight(600);
/// assert_eq!(BODY.line(), 18);
/// assert!(CODE.mono);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub px: i32,
    pub weight: u16,
    pub mono: bool,
}

impl Style {
    /// Body family at `px` pixels and `weight` (400 regular, 700 bold).
    pub const fn new(px: i32, weight: u16) -> Self {
        Self {
            px,
            weight,
            mono: false,
        }
    }

    /// Monospace family at `px` pixels, weight 500.
    pub const fn mono(px: i32) -> Self {
        Self {
            px,
            weight: 500,
            mono: true,
        }
    }

    pub const fn with_weight(self, weight: u16) -> Self {
        Self { weight, ..self }
    }

    /// The style with its size in buffer pixels at `scale`: for the `Text::draw*`
    /// methods, which work in buffer pixels.
    pub fn scaled(self, scale: Scale) -> Self {
        Self {
            px: scale.physical(self.px),
            ..self
        }
    }

    /// Height of a line box.
    pub const fn line(self) -> i32 {
        self.px * 14 / 10
    }

    /// Size in buffer pixels at `scale`, shrunk to fit `height` logical pixels.
    fn at(self, height: i32, scale: Scale) -> Self {
        Self {
            px: scale.physical(self.px.min(height)),
            ..self
        }
    }
}

/// Label cache over a body and a monospace family. Hits never allocate.
///
/// Methods taking `scale` work in logical pixels and shape at buffer
/// resolution; the others work in buffer pixels (scale 1).
///
/// ```no_run
/// use stilra_raster::Canvas;
/// use stilra_ui_core::{Rect, Rgba, Text, text::Style};
///
/// let mut text = Text::new("Inter", "Noto Sans Mono");
/// let mut pixels = vec![0; 200 * 40];
/// let mut canvas = Canvas::new(&mut pixels, 200, 40, 200);
/// let title = Style::new(13, 600);
/// let line = Rect::new(0, 0, 100, 20);
///
/// if let Some(label) = text.ellipsized("A long window title", title, line, 2) {
///     label.draw(&mut canvas, line, Rgba::opaque(255, 255, 255), 2);
/// }
///
/// text.draw(&mut canvas, "Share", title, (8, 24), Rgba::opaque(255, 255, 255));
/// ```
pub struct Text {
    shaper: Shaper,
    labels: Lru<Style, Option<Label>>,
    /// Ellipsized labels by style and width limit in buffer pixels.
    fitted: Lru<(Style, i32, bool), Option<Label>>,
    /// Byte length of the longest prefix within a width limit in buffer pixels.
    ends: Lru<(Style, i32), usize>,
    wraps: Lru<(Style, i32, usize), Vec<String>>,
}

impl Text {
    /// `font` and `mono` are family names or font file paths.
    pub fn new(font: &str, mono: &str) -> Self {
        Self {
            shaper: Shaper::new(font, mono),
            labels: Lru::new(LABEL_CACHE, LABEL_CACHE_BYTES),
            fitted: Lru::new(LAYOUT_CACHE, FITTED_CACHE_BYTES),
            ends: Lru::new(LAYOUT_CACHE, LAYOUT_CACHE_BYTES),
            wraps: Lru::new(LAYOUT_CACHE, LAYOUT_CACHE_BYTES),
        }
    }

    /// Text over the bundled NotoSans test fixture alone, for tests whose measurements
    /// must not depend on the fonts a machine has installed or indexed.
    pub fn hermetic() -> Self {
        let font = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../font/tests/fixtures/NotoSans.ttf"
        );

        Self::new(font, font).without_fallback_discovery()
    }

    /// Uses an explicit font file alone: glyphs it lacks draw as its missing
    /// glyph instead of triggering a scan of the system's fonts (tens of ms
    /// once). Family names still resolve through discovery.
    ///
    /// ```
    /// use stilra_ui_core::Text;
    ///
    /// let text = Text::new("Inter", "Noto Sans Mono").without_fallback_discovery();
    /// # drop(text);
    /// ```
    pub fn without_fallback_discovery(mut self) -> Self {
        self.shaper.without_fallback_discovery();
        self
    }

    /// Whether system fallback faces are still loading in the background. Glyphs the
    /// configured font lacks draw as its missing glyph until then; repaint once this
    /// turns false to show them.
    pub fn fonts_pending(&self) -> bool {
        self.shaper.fonts_pending()
    }

    /// Registers `wake`, called from a worker thread when fallback faces for glyphs the
    /// configured font lacks are ready. Have it wake the host's event loop and repaint
    /// whatever shows text; cached labels refresh on that paint.
    pub fn set_fonts_ready(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.shaper.set_fonts_ready(wake);
    }

    /// Drops cached labels shaped before fallback faces arrived.
    fn sync_fonts(&mut self) {
        if self.shaper.fonts_changed() {
            self.labels.clear();
            self.fitted.clear();
            self.ends.clear();
            self.wraps.clear();
        }
    }

    /// Retained bytes across the label, fitted-label, layout, and glyph caches.
    pub fn cache_bytes(&self) -> usize {
        self.labels.bytes()
            + self.fitted.bytes()
            + self.ends.bytes()
            + self.wraps.bytes()
            + self.glyph_bytes()
    }

    /// Reclaim cached labels, layout results, and rasterized glyphs when idle or hidden.
    pub fn trim_idle(&mut self) {
        // PERF: reclaim up to 29 MiB of cached labels/fitted/wraps/glyphs on idle/hide/close.
        self.labels.clear_and_shrink();
        self.fitted.clear_and_shrink();
        self.ends.clear_and_shrink();
        self.wraps.clear_and_shrink();
        self.shaper.trim_idle();
    }

    /// `text` at `style` and `scale`, shrunk to fit `height` logical pixels.
    pub fn label(
        &mut self,
        text: &str,
        style: impl Into<Style>,
        height: i32,
        scale: impl Into<Scale>,
    ) -> Option<&Label> {
        self.sync_fonts();

        let scale = scale.into();
        let style = style.into().at(height, scale);
        let shaper = &mut self.shaper;

        let text = shaper::visible_window(text);
        self.labels
            .get_or_insert_with(style, text, || shaper.shape(text, style))
            .as_ref()
    }

    /// Shape transient input without storing its text in the label or layout caches.
    pub fn transient_label(
        &mut self,
        text: &str,
        style: Style,
        height: i32,
        scale: Scale,
    ) -> Option<Label> {
        self.sync_fonts();
        self.shaper.shape(text, style.at(height, scale))
    }

    pub fn transient_fitted_label(
        &mut self,
        value: &str,
        style: Style,
        height: i32,
        width: i32,
        scale: Scale,
    ) -> Option<Label> {
        self.sync_fonts();

        fit_label(
            &mut self.shaper,
            None,
            value,
            style.at(height, scale),
            (width, scale),
        )
    }

    /// Like [`Text::label`], cut with an ellipsis to fit `rect`'s width.
    pub fn ellipsized(
        &mut self,
        text: &str,
        style: impl Into<Style>,
        rect: Rect,
        scale: impl Into<Scale>,
    ) -> Option<&Label> {
        self.fitted_label(text, style.into(), rect, scale.into(), false)
    }

    /// Fit a label while preserving the start and end of the string.
    pub fn ellipsized_middle(
        &mut self,
        text: &str,
        style: Style,
        rect: Rect,
        scale: Scale,
    ) -> Option<&Label> {
        self.fitted_label(text, style, rect, scale, true)
    }

    fn fitted_label(
        &mut self,
        text: &str,
        style: Style,
        rect: Rect,
        scale: Scale,
        middle: bool,
    ) -> Option<&Label> {
        self.sync_fonts();

        let style = style.at(rect.height, scale);
        let limit = scale.physical(rect.width);
        let Self {
            shaper,
            fitted,
            ends,
            ..
        } = self;

        fitted
            .get_or_insert_with((style, limit, middle), text, || {
                if middle {
                    fit_middle(shaper, text, style, limit)
                } else {
                    fit_label(shaper, Some(ends), text, style, (limit, scale))
                }
            })
            .as_ref()
    }

    /// Byte length of the longest prefix of `text` (at most 96 characters, at
    /// least one) whose label fits `rect`'s width.
    pub fn line_end(
        &mut self,
        text: &str,
        style: impl Into<Style>,
        rect: Rect,
        scale: impl Into<Scale>,
    ) -> usize {
        self.sync_fonts();

        let scale = scale.into();
        let style = style.into().at(rect.height, scale);

        line_end(
            &mut self.shaper,
            &mut self.ends,
            text,
            style,
            scale.physical(rect.width),
        )
    }

    /// Advance width of one line in buffer pixels.
    pub fn measure(&mut self, text: &str, style: Style) -> i32 {
        self.label(text, style, style.px, Scale::ONE)
            .map_or(0, Label::advance)
    }

    /// At most `max_lines` lines of `width` buffer pixels; the last is ellipsized.
    pub fn wrap(&mut self, text: &str, style: Style, width: i32, max_lines: usize) -> &[String] {
        self.sync_fonts();

        let shaper = &mut self.shaper;

        self.wraps
            .get_or_insert_with((style, width, max_lines), text, || {
                shaper
                    .with_layout(text, style, |layout| {
                        layout.wrap(text, width as f32, max_lines)
                    })
                    .unwrap_or_default()
            })
    }

    /// One line cut to `width` buffer pixels with an ellipsis. Copies the
    /// result; paint code should prefer [`Text::draw_ellipsized`].
    pub fn ellipsize(&mut self, text: &str, style: Style, width: i32) -> String {
        self.wrap(text, style, width, 1)
            .first()
            .cloned()
            .unwrap_or_default()
    }

    /// Draws one line with its line box's top-left corner at buffer pixel `(x, y)`.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        at: (i32, i32),
        rgba: Rgba,
    ) {
        if let Some(label) = self.label(text, style, style.px, Scale::ONE) {
            label.draw_at(canvas, at, rgba);
        }
    }

    /// Draws one line horizontally centered on `center_x`, line box top at `y`.
    pub fn draw_centered(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        (center_x, y): (i32, i32),
        rgba: Rgba,
    ) {
        if let Some(label) = self.label(text, style, style.px, Scale::ONE) {
            label.draw_at(canvas, (center_x - label.advance() / 2, y), rgba);
        }
    }

    /// Wrapped paragraph of at most `max_lines` inside `area` (buffer pixels);
    /// returns the height used.
    pub fn draw_wrapped(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        (area, max_lines): (Rect, usize),
        rgba: Rgba,
    ) -> i32 {
        self.wrap(text, style, area.width, max_lines);

        let Self {
            shaper,
            labels,
            wraps,
            ..
        } = self;
        let lines = wraps.get_or_insert_with((style, area.width, max_lines), text, Vec::new);

        for (row, line) in lines.iter().enumerate() {
            let line = shaper::visible_window(line);
            let label = labels.get_or_insert_with(style, line, || shaper.shape(line, style));

            if let Some(label) = label {
                label.draw_at(canvas, (area.x, area.y + row as i32 * style.line()), rgba);
            }
        }

        lines.len() as i32 * style.line()
    }
}
