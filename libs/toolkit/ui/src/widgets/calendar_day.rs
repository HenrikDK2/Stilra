use crate::{Brush, Rect, interact::State, text::Style};

/// Calendar day with an accent for today and an outline for selection.
///
/// ```ignore
/// CalendarDay::new(area, "7").today(true).paint(brush, state);
/// ```
pub struct CalendarDay<'a> {
    area: Rect,
    label: &'a str,
    today: bool,
    outside_month: bool,
}

impl<'a> CalendarDay<'a> {
    pub fn new(area: Rect, label: &'a str) -> Self {
        Self {
            area: area.inset(2),
            label,
            today: false,
            outside_month: false,
        }
    }

    pub fn today(mut self, today: bool) -> Self {
        self.today = today;
        self
    }

    pub fn outside_month(mut self, outside_month: bool) -> Self {
        self.outside_month = outside_month;
        self
    }

    pub fn paint(self, brush: &mut Brush, state: State) {
        self.paint_feedback(brush, state, None);
    }

    pub fn paint_feedback(self, brush: &mut Brush, state: State, tint: Option<f32>) {
        let theme = brush.theme;
        let area = self.area;

        if self.today {
            brush.painter.fill(area, 8, theme.accent);
        }

        if let Some(tint) = tint {
            brush.tint(area, 8, theme.hover, tint);
        } else if !self.today && state.hover {
            brush.painter.hover(area, 8, theme);
        }

        if state.selected {
            brush.painter.ring(area, 8, 1, theme.accent_text);
        }

        if state.focus {
            brush.painter.focus_ring(area, 8, theme);
        }

        let ink = if self.today {
            theme.ink
        } else if self.outside_month {
            theme.text3
        } else {
            theme.text1
        };
        brush.label(self.label, Style::mono(12).with_weight(600), area, ink);
    }
}
