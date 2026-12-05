use super::Brush;
use crate::{Rect, interact::State, text::Style};

/// One entry of a list: ellipsized text, a soft fill when `active` (the
/// current choice) and an outline when selected or focused.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Row;
///
/// let row = Row::new(Rect::new(0, 0, 200, 24), "Speakers").active(true);
/// assert!(row.is_active());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    rect: Rect,
    text: &'a str,
    style: Style,
    active: bool,
}

impl<'a> Row<'a> {
    pub fn new(rect: Rect, text: &'a str) -> Self {
        Self {
            rect,
            text,
            style: Style::new(13, 500),
            active: false,
        }
    }

    pub fn style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Fill, outline for `state.selected` or `state.focus`, then the text.
    pub fn paint(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        if self.active {
            brush.painter.fill(self.rect, 8, theme.soft);
        }

        if state.selected || state.focus {
            brush.painter.ring(self.rect, 8, 1, theme.focus);
        }

        brush.painter.label_padded(
            brush.text,
            self.text,
            self.style,
            (self.rect, 2),
            theme.text1,
        );
    }
}
