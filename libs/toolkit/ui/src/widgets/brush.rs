use crate::{Painter, Rect, Rgba, Text, Theme, text::Style};

const SHADOW_DEPTH: i32 = 14;

/// What a widget paints with: the surface painter, the shared text cache and
/// the theme tokens. Borrows only; build one per frame or per widget group.
///
/// ```
/// use stilra_ui::{Brush, Look, Painter, Shapes, Text};
///
/// let look = Look::parse("");
/// let mut text = Text::from_look(&look);
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 16 * 16];
/// let mut painter = Painter::new(&mut pixels, (16, 16), 1, &mut shapes);
/// let brush = Brush::new(&mut painter, &mut text, &look.theme);
/// assert_eq!(brush.theme.accent, look.theme.accent);
/// ```
pub struct Brush<'a, 'p> {
    pub painter: &'a mut Painter<'p>,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

impl<'a, 'p> Brush<'a, 'p> {
    /// Two centered lines for a filename, keeping its end when truncating.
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
        let keep = self.text.line_end(&value[end..], style, second, scale);

        if end + keep == value.len() {
            self.caption(&value[..end], style, first, self.theme.text1);
            self.caption(&value[end..], style, second, self.theme.text1);
            return;
        }

        let prefix = self.text.line_end(
            value,
            style,
            Rect {
                width: (rect.width - 18).max(1),
                ..first
            },
            scale,
        );
        let head = format!("{}…", &value[..prefix]);
        let mut start = value
            .char_indices()
            .rev()
            .take(96)
            .last()
            .map_or(end, |(start, _)| start.max(end));

        while self.text.line_end(&value[start..], style, second, scale) < value.len() - start {
            start += value[start..].chars().next().unwrap().len_utf8();
        }

        self.caption(&head, style, first, self.theme.text1);
        self.caption(&value[start..], style, second, self.theme.text1);
    }

    pub fn new(painter: &'a mut Painter<'p>, text: &'a mut Text, theme: &'a Theme) -> Self {
        Self {
            painter,
            text,
            theme,
        }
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
