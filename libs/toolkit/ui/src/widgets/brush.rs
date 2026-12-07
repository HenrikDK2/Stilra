use crate::{Painter, Rect, Rgba, Scale, Shapes, Text, Theme, text::Style};

mod feedback;

const SHADOW_DEPTH: i32 = 14;

/// Borrows the theme and retained caches for painting one or more regions.
///
/// ```
/// use stilra_ui::{Look, Rect, Scale, Shapes, Text, Widgets};
///
/// let look = Look::default();
/// let mut text = Text::from_look(&look);
/// let mut shapes = Shapes::default();
/// let mut pixels = [0; 32 * 32];
/// Widgets::new(&mut text, &look.theme, &mut shapes)
///     .draw(&mut pixels, Rect::new(0, 0, 32, 32), Scale::default(), |brush| {
///         brush.popover(Rect::new(0, 0, 32, 32), 8, true);
///     });
/// ```
pub struct Widgets<'a> {
    text: &'a mut Text,
    theme: &'a Theme,
    shapes: &'a mut Shapes,
}

impl<'a> Widgets<'a> {
    /// Begin collecting translucent surface shapes for this frame.
    pub fn begin_frost(&mut self, supported: bool) {
        self.shapes.begin_frost(supported);
    }

    /// Logical rounded glass shapes collected while painting.
    pub fn frost_shapes(&self) -> &[(Rect, i32)] {
        self.shapes.frost_shapes()
    }

    pub fn new(text: &'a mut Text, theme: &'a Theme, shapes: &'a mut Shapes) -> Self {
        Self {
            text,
            theme,
            shapes,
        }
    }

    /// Draw in surface coordinates into a tightly packed logical region at `scale`.
    pub fn draw<R>(
        &mut self,
        pixels: &mut [u32],
        region: Rect,
        scale: impl Into<Scale>,
        draw: impl FnOnce(&mut Brush) -> R,
    ) -> R {
        let mut painter = Painter::in_region(pixels, region, scale, self.shapes);
        draw(&mut painter.widgets(self.text, self.theme))
    }
}

/// What a widget paints with: the surface painter, the shared text cache and
/// the theme tokens. Borrows only; build one per frame or per widget group.
///
/// ```
/// use stilra_ui::{Look, Painter, Shapes, Text};
///
/// let look = Look::parse("");
/// let mut text = Text::from_look(&look);
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 16 * 16];
/// let mut painter = Painter::new(&mut pixels, (16, 16), 1, &mut shapes);
/// let brush = painter.widgets(&mut text, &look.theme);
/// assert_eq!(brush.theme.accent, look.theme.accent);
/// ```
pub struct Brush<'a, 'p> {
    pub painter: &'a mut Painter<'p>,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

impl<'a, 'p> Brush<'a, 'p> {
    /// Two centered lines for a filename, with an end ellipsis if needed.
    pub fn filename(&mut self, value: &str, style: Style, rect: Rect) {
        let height = rect.height / 2;
        let first = Rect::new(rect.x, rect.y, rect.width, height);
        let scale = self.painter.scale();
        let end = self.text.line_end(value, style, first, scale);

        if end == value.len() {
            self.caption(value, style, first, self.theme.text1);
            return;
        }

        let second = Rect::new(rect.x, rect.y + height, rect.width, height);
        self.caption(value[..end].trim_end(), style, first, self.theme.text1);
        self.label_ellipsized(value[end..].trim_start(), style, second, self.theme.text1);
    }

    /// Paint a natural-size label at a logical origin.
    pub fn label_at(&mut self, value: &str, style: Style, x: i32, y: i32, color: Rgba) {
        let scale = self.painter.scale();
        let at = (scale.physical(x), scale.physical(y));

        self.text.draw(
            &mut self.painter.canvas,
            value,
            style.scaled(scale),
            at,
            color,
        );
    }

    /// Align a natural-size label to the center of the logical line box.
    pub fn caption(&mut self, value: &str, style: Style, area: Rect, color: Rgba) {
        let scale = self.painter.scale();
        let (center_x, _) = area.center();
        let y = area.y + (area.height - style.line()) / 2;
        let at = (scale.physical(center_x), scale.physical(y));

        self.text.draw_centered(
            &mut self.painter.canvas,
            value,
            style.scaled(scale),
            at,
            color,
        );
    }

    /// Paint a left-aligned label, fitting height and ellipsizing to the width.
    pub fn label_left(&mut self, value: &str, style: impl Into<Style>, area: Rect, color: Rgba) {
        self.painter
            .label_left(self.text, value, style, area, color);
    }

    /// Paint a right-aligned label, fitting height and ellipsizing to the width.
    pub fn label_right(&mut self, value: &str, style: Style, area: Rect, color: Rgba) {
        self.label_right_fitted(value, style, area, color, false);
    }

    pub(super) fn label_right_fitted(
        &mut self,
        value: &str,
        style: Style,
        area: Rect,
        color: Rgba,
        middle: bool,
    ) {
        let scale = self.painter.scale();

        let label = if middle {
            self.text.ellipsized_middle(value, style, area, scale)
        } else {
            self.text.ellipsized(value, style, area, scale)
        };

        if let Some(label) = label {
            let (_, width) = scale.physical_span(area.x, area.width);
            let scroll = label.width() - width;
            label.draw_left(&mut self.painter.canvas, area, scroll, color, scale);
        }
    }

    /// Center a single line and shrink it to fit the height.
    pub fn label(&mut self, value: &str, style: impl Into<Style>, area: Rect, color: Rgba) {
        self.painter.label(self.text, value, style, area, color);
    }

    /// Center a single line and ellipsize it to fit the width.
    pub fn label_ellipsized(
        &mut self,
        value: &str,
        style: impl Into<Style>,
        area: Rect,
        color: Rgba,
    ) {
        self.label_padded(value, style, area, 0, color);
    }

    /// Center a single line and fit it inside the inset area.
    pub fn label_padded(
        &mut self,
        value: &str,
        style: impl Into<Style>,
        area: Rect,
        padding: i32,
        color: Rgba,
    ) {
        self.painter
            .label_padded(self.text, value, style, (area, padding), color);
    }

    /// Paint a popover surface, optionally with a one-pixel theme border.
    pub fn popover(&mut self, area: Rect, radius: i32, border: bool) {
        self.glass_surface(area, radius, self.theme.popover, border, false);
    }

    /// Paint one centered feedback glyph over a lightly frosted tile.
    pub fn frosted_glyph(
        &mut self,
        area: Rect,
        icon: crate::IconKind,
        warning: bool,
        opacity: f32,
    ) {
        let fade = |mut color: Rgba, alpha: u8| {
            color.alpha = (f32::from(alpha) * opacity).round() as u8;
            color
        };

        let tint = self.theme.glass.lerp(self.theme.text1, 0.5);
        self.painter
            .glass(area, 10, fade(tint, 24), self.theme.frost, false);
        self.painter.ring(area, 10, 1, fade(self.theme.border, 30));

        let ink = if warning {
            self.theme.danger
        } else {
            self.theme.text1
        };

        for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let offset = Rect::new(area.x + x, area.y + y, area.width, area.height);
            self.painter
                .glyph(0, icon, offset, 28, fade(self.theme.glass, 255));
        }

        self.painter.glyph(0, icon, area, 28, fade(ink, 255));
    }

    /// Paint a notification with its summary and body on themed glass.
    pub fn notification(&mut self, area: Rect, summary: &str, body: &str) {
        self.popover(area, 8, false);
        let line = |top| Rect::new(area.x + 12, area.y + top, area.width - 24, 22);
        self.label_left(summary, Style::new(13, 600), line(6), self.theme.text1);
        self.label_left(body, Style::new(12, 400), line(28), self.theme.text2);
    }

    /// Paint panel glass, optionally with a one-pixel theme border.
    pub fn panel_glass(&mut self, area: Rect, border: bool) {
        self.glass_surface(area, 0, self.theme.glass, border, false);
    }

    /// Paint rounded panel glass with a tint and a soft shadow in its transparent margin.
    pub fn shadowed_panel_glass(&mut self, area: Rect, radius: i32, margin: i32, tint: Rgba) {
        if area.is_empty() {
            return;
        }

        self.paint_shadow(area, radius, margin, 10);
        self.glass_surface(area, radius, tint, true, false);
    }

    /// Paint the window background, optionally using the glass theme color.
    pub fn window_background(&mut self, area: Rect, translucent: bool) {
        if translucent {
            self.panel_glass(area, false);
        } else {
            self.painter
                .fill(area, 0, Self::solid_window_color(self.theme, false));
        }
    }

    /// Color for opaque content buffers that cover a window's background.
    pub fn solid_window_color(theme: &Theme, translucent: bool) -> Rgba {
        Rgba {
            alpha: 255,
            ..if translucent {
                theme.glass
            } else {
                theme.popover
            }
        }
    }

    /// Paint edge-to-edge panel glass with a border on the inner edge.
    pub fn rail_glass(&mut self, area: Rect) {
        self.panel_glass(area, false);
        self.painter.fill(
            Rect::new(area.right() - 1, area.y, 1, area.height),
            0,
            self.theme.border,
        );
    }

    /// Paint glass over an already filtered backdrop in the current buffer.
    pub fn prefiltered_glass(&mut self, area: Rect, radius: i32, color: Rgba, border: bool) {
        self.glass_surface(area, radius, color, border, true);
    }

    fn glass_surface(
        &mut self,
        area: Rect,
        radius: i32,
        color: Rgba,
        border: bool,
        prefiltered: bool,
    ) {
        self.painter
            .glass(area, radius, color, self.theme.frost, prefiltered);

        if border {
            self.painter.ring(area, radius, 1, self.theme.border);
        }
    }

    /// Paint an opaque popover with a soft edge in its transparent margin.
    pub fn shadowed_popover(&mut self, area: Rect, radius: i32, margin: i32) {
        self.popover_shadow(area, radius, margin);
        self.frame(
            area,
            radius,
            Self::solid_window_color(self.theme, false),
            Some(self.theme.border),
        );
    }

    pub(super) fn popover_shadow(&mut self, area: Rect, radius: i32, margin: i32) {
        self.paint_shadow(area, radius, margin, 5);
    }

    fn paint_shadow(&mut self, area: Rect, radius: i32, margin: i32, divisor: u8) {
        let strength = self.theme.shadow;

        for spread in [margin, margin / 2, margin / 4] {
            self.painter.fill(
                area.inset(-spread),
                radius + spread,
                Rgba {
                    alpha: strength.alpha / divisor,
                    ..strength
                },
            );
        }
    }

    /// Paint a rounded fill and an optional one-pixel stroke.
    pub fn frame(&mut self, area: Rect, radius: i32, fill: Rgba, border: Option<Rgba>) {
        self.painter.fill(area, radius, fill);

        if let Some(border) = border {
            self.painter.ring(area, radius, 1, border);
        }
    }

    /// Selected choice with neutral tint and an accent along its leading edge.
    pub fn choice_surface(&mut self, area: Rect) {
        let clip = self.painter.clip();
        self.painter.fill(area, 6, self.theme.card);
        self.painter
            .set_clip(clip.intersection(Rect::new(area.x, area.y, 2, area.height)));
        self.painter.fill(area, 6, self.theme.accent);
        self.painter.set_clip(clip);
    }

    /// Paint wrapped lines and return their height in logical pixels.
    pub fn paragraph(
        &mut self,
        value: &str,
        style: Style,
        area: Rect,
        max_lines: usize,
        color: Rgba,
    ) -> i32 {
        let scale = self.painter.scale();
        let used = self.text.draw_wrapped(
            &mut self.painter.canvas,
            value,
            style.scaled(scale),
            (area.scaled(scale), max_lines),
            color,
        );

        scale.logical_ceil(used)
    }

    pub fn focus_ring(&mut self, rect: Rect, radius: i32) {
        self.painter.focus_ring(rect, radius, self.theme);
    }

    /// Fade the viewport edges wherever rows continue out of view.
    pub fn scroll_shadows(&mut self, area: Rect, scroll: i32, max_scroll: i32) {
        let strength = self.theme.shadow;

        for step in 0..SHADOW_DEPTH {
            let fade = (SHADOW_DEPTH - step) as u32;
            let alpha = (u32::from(strength.alpha) * fade / SHADOW_DEPTH as u32 / 2).min(255);
            let color = Rgba {
                alpha: alpha as u8,
                ..strength
            };

            if scroll > 0 {
                self.painter
                    .fill(Rect::new(area.x, area.y + step, area.width, 1), 0, color);
            }

            if scroll < max_scroll {
                self.painter.fill(
                    Rect::new(area.x, area.bottom() - 1 - step, area.width, 1),
                    0,
                    color,
                );
            }
        }
    }
}
