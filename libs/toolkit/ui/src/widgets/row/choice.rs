use super::{Choice, Row};
use crate::{IconKind, Rect, interact::State, text::Style, widgets::Brush};

impl Row<'_> {
    pub(super) fn paint_choice(&self, brush: &mut Brush, state: State, choice: Choice<'_>) {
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
            let center = if choice.highlight { 12 } else { 20 };
            let label = if choice.highlight && !choice.leading_badge {
                28
            } else {
                40
            };
            let (center, label) = choice.insets.unwrap_or((center, label));
            let cell = Rect::new(rect.x + center - 12, rect.y, 24, rect.height);

            if choice.leading_badge {
                brush
                    .painter
                    .fill(cell.place(24, 24, 0.5, 0.5), 12, theme.card);
            }

            if choice.file_symbol {
                brush.painter.file_symbol(icon, cell, 18, theme.text2);
            } else {
                brush
                    .painter
                    .glyph(choice.slot, icon, cell, 16, theme.text2);
            }
            label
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
            (rect.width - left - right - self.reserve).max(0),
            rect.height,
        );
        brush.label_left(self.text, self.style, area, ink);
    }
}
