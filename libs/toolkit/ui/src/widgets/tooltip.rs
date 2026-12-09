use super::Brush;
use crate::{Rect, text::Style};

/// A tooltip with a title and optional detail. The caller owns its popup and hover policy.
///
/// ```text
/// use stilra_ui::widgets::Tooltip;
/// let tooltip = Tooltip::new("Calendar").detail("Sunday, December 6");
/// assert_eq!(tooltip.size().1, 52);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Tooltip<'a> {
    title: &'a str,
    detail: &'a str,
    style: Style,
}

impl<'a> Tooltip<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            detail: "",
            style: Style::new(12, 600),
        }
    }

    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = detail;
        self
    }

    pub fn style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    pub fn size(self) -> (i32, i32) {
        let characters = self
            .title
            .chars()
            .count()
            .max(self.detail.chars().count())
            .min(34);
        let height = if self.detail.is_empty() { 32 } else { 52 };

        ((characters as i32 * 8 + 28).clamp(120, 300), height)
    }

    pub fn paint(self, brush: &mut Brush, rect: Rect) {
        let theme = brush.theme;
        brush.popover(rect, 14, true);

        let title = Rect::new(rect.x + 12, rect.y + 4, rect.width - 24, 24);
        brush.label_left(self.title, self.style, title, theme.text1);

        if !self.detail.is_empty() {
            let detail = Rect::new(rect.x + 12, rect.y + 26, rect.width - 24, 22);
            brush.label_left(self.detail, self.style, detail, theme.text2);
        }
    }

    /// Paint only the text of a tooltip whose caller draws the dashboard popover surface:
    /// 12 px insets, tile-title type over a caption-type detail, centred in `rect`.
    pub fn dashboard_text(self, brush: &mut Brush, rect: Rect) {
        let theme = brush.theme;
        let two = !self.detail.is_empty();
        let top = rect.y + (rect.height - if two { 34 } else { 18 }) / 2;

        brush.label_left(
            self.title,
            Style::new(13, 600),
            Rect::new(rect.x + 12, top, rect.width - 24, 18),
            theme.text1,
        );

        if two {
            brush.label_left(
                self.detail,
                Style::new(11, 500),
                Rect::new(rect.x + 12, top + 18, rect.width - 24, 16),
                theme.text2,
            );
        }
    }

    /// Fit a one-line shortcut hint above its anchor, with equal label insets.
    pub fn above(self, brush: &mut Brush, anchor: Rect, bounds: Rect) {
        let width = (brush.text.measure(self.title, self.style) + 28).min(bounds.width);
        let x = (anchor.x + (anchor.width - width) / 2).clamp(bounds.x, bounds.right() - width);
        let area = Rect::new(x, (anchor.y - 44).max(bounds.y), width, 28);
        brush.popover(area, 7, false);
        brush.label(self.title, self.style, area, brush.theme.text1);
    }

    /// Show a truncated label in a name bubble. Wrap when it cannot fit on one line.
    pub fn overflow_name(self, brush: &mut Brush, label: Rect, bounds: Rect) {
        const PADDING: i32 = 12;

        if self.title.is_empty() || bounds.width <= 2 * PADDING || bounds.height <= PADDING {
            return;
        }

        let measured = brush.text.measure(self.title, self.style);

        if measured <= label.width {
            return;
        }

        if measured + 28 <= bounds.width && bounds.height >= 28 {
            self.above(brush, label, bounds);
            return;
        }

        let width = bounds.width - 2 * PADDING;
        let scale = brush.painter.scale();
        let style = self.style.scaled(scale);
        let lines = (scale.physical(bounds.height - PADDING) / style.line()).max(0) as usize;

        if lines == 0 {
            return;
        }

        let (_, physical_width) = scale.physical_span(bounds.x + PADDING, width);
        let count = brush
            .text
            .wrap(self.title, style, physical_width, lines)
            .len() as i32;

        if count == 0 {
            return;
        }

        let height = (scale.logical_ceil(count * style.line()) + PADDING).min(bounds.height);
        let y = (label.y - height - 6).clamp(bounds.y, bounds.bottom() - height);
        let area = Rect::new(bounds.x, y, bounds.width, height);
        let body = Rect::new(bounds.x + PADDING, y + 6, width, height - PADDING);
        brush.popover(area, 7, false);
        brush.paragraph(self.title, self.style, body, lines, brush.theme.text1);
    }
}
