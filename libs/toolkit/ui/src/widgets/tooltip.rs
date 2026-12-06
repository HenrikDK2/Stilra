use super::Brush;
use crate::{Rect, text::Style};

/// A tooltip with a title and optional detail. The caller owns its popup and hover policy.
///
/// ```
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

    /// Fit a one-line shortcut hint above its anchor, with equal label insets.
    pub fn above(self, brush: &mut Brush, anchor: Rect, bounds: Rect) {
        let width = (brush.text.measure(self.title, self.style) + 28).min(bounds.width);
        let x = (anchor.x + (anchor.width - width) / 2).clamp(bounds.x, bounds.right() - width);
        let area = Rect::new(x, (anchor.y - 44).max(bounds.y), width, 28);
        brush.popover(area, 7, false);
        brush.label(self.title, self.style, area, brush.theme.text1);
    }
}
