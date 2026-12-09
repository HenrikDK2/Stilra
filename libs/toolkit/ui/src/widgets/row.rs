use super::Brush;
use crate::{IconKind, Rect, interact::State, text::Style};

/// One entry of a list: ellipsized text, a soft fill when `active` (the
/// current choice) and an outline when selected or focused.
///
/// ```text
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Row;
///
/// let row = Row::new(Rect::new(0, 0, 200, 24), "Speakers").active(true);
/// assert!(row.is_active());
/// let network = Row::choice(Rect::new(0, 0, 200, 28), "Home Wi-Fi", 0)
///     .active(true)
///     .note("Connected");
/// assert!(network.is_active());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    rect: Rect,
    text: &'a str,
    style: Style,
    active: bool,
    pointer_tint: Option<f32>,
    choice: Option<Choice<'a>>,
}

#[derive(Clone, Copy, Debug)]
struct Choice<'a> {
    slot: usize,
    leading: Option<IconKind>,
    trailing: Option<IconKind>,
    note: &'a str,
    trailing_space: i32,
    highlight: bool,
    leading_badge: bool,
}

impl<'a> Row<'a> {
    pub fn new(rect: Rect, text: &'a str) -> Self {
        Self {
            rect,
            text,
            style: Style::new(13, 500),
            active: false,
            pointer_tint: None,
            choice: None,
        }
    }

    /// A choice row with a check beside the active option and room for icons or a note.
    pub fn choice(rect: Rect, text: &'a str, slot: usize) -> Self {
        Self {
            pointer_tint: None,
            choice: Some(Choice {
                slot,
                leading: None,
                trailing: None,
                note: "",
                trailing_space: 0,
                highlight: false,
                leading_badge: false,
            }),
            ..Self::new(rect, text)
        }
    }

    pub fn leading_icon(mut self, icon: Option<IconKind>) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.leading = icon;
        }

        self
    }

    /// Place the leading symbol on a small round badge.
    pub fn leading_badge(mut self, badge: bool) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.leading_badge = badge;
        }

        self
    }

    /// Keep a caller-painted action at the trailing edge clear of the row label.
    pub fn trailing_space(mut self, pixels: i32) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.trailing_space = pixels;
        }

        self
    }

    /// Mark the current choice with a tinted background and a leading accent.
    pub fn highlight_active(mut self) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.highlight = true;
        }

        self
    }

    pub fn trailing_icon(mut self, icon: Option<IconKind>) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.trailing = icon;
        }

        self
    }

    pub fn note(mut self, note: &'a str) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.note = note;
        }

        self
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
    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.pointer_tint = Some(tint);
        self
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        if let Some(choice) = self.choice {
            self.paint_choice(brush, state, choice);
            return;
        }

        let theme = brush.theme;

        if self.active {
            brush.painter.fill(self.rect, 8, theme.soft);
        }

        if state.selected || state.focus {
            brush.painter.ring(self.rect, 8, 1, theme.focus);
        }

        brush.label_padded(self.text, self.style, self.rect, 2, theme.text1);
    }

    fn paint_choice(&self, brush: &mut Brush, state: State, choice: Choice<'_>) {
        let theme = brush.theme;
        let rect = self.rect;

        if self.active && choice.highlight {
            brush.choice_surface(rect);
        }

        if let Some(tint) = self.pointer_tint {
            brush.tint(rect, 10, theme.hover, tint);
        } else if state.hover || state.pressed {
            brush.painter.hover(rect, 10, theme);
        }

        if state.focus {
            brush.painter.focus_ring(rect, 10, theme);
        }

        let left = if let Some(icon) = choice.leading {
            let x = if choice.highlight { 0 } else { 8 };
            let cell = Rect::new(rect.x + x, rect.y, 24, rect.height);

            if choice.leading_badge {
                brush
                    .painter
                    .fill(cell.place(24, 24, 0.5, 0.5), 12, theme.card);
            }

            brush
                .painter
                .glyph(choice.slot, icon, cell, 16, theme.text2);
            if choice.highlight {
                if choice.leading_badge { 40 } else { 28 }
            } else {
                40
            }
        } else {
            12
        };
        let mut right = if choice.highlight { 3 } else { 10 } + choice.trailing_space;
        let end = |right| Rect::new(rect.right() - right - 20, rect.y, 20, rect.height);

        if self.active && !choice.highlight {
            brush.painter.glyph(
                choice.slot + 30,
                IconKind::Check,
                end(right),
                14,
                theme.accent_text,
            );
            right += 24;
        }

        if let Some(icon) = choice.trailing {
            let (size, ink) = if choice.highlight {
                (17, theme.text2)
            } else {
                (14, theme.text3)
            };
            brush
                .painter
                .glyph(choice.slot + 60, icon, end(right), size, ink);
            right += 24;
        }

        if !choice.note.is_empty() {
            let area = Rect::new(rect.right() - right - 70, rect.y, 70, rect.height);
            brush.label_left(choice.note, Style::new(11, 500), area, theme.text3);
            right += 74;
        }

        let ink = if self.active || choice.highlight {
            theme.text1
        } else {
            theme.text2
        };
        let area = Rect::new(
            rect.x + left,
            rect.y,
            rect.width - left - right,
            rect.height,
        );
        brush.label_left(self.text, self.style, area, ink);
    }
}
