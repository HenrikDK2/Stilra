use crate::{Rect, text::Style};

use super::{Brush, Button};

/// A label and value with room for an aligned trailing action.
///
/// ```text
/// use stilra_ui::{Rect, widgets::FormRow};
/// let row = FormRow::new(Rect::new(0, 0, 500, 48));
/// assert_eq!(row.action().right(), 500);
/// ```
pub struct FormRow(Rect, f32);

impl FormRow {
    pub fn new(area: Rect) -> Self {
        Self(area, 0.0)
    }

    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.1 = tint;
        self
    }

    pub fn action(&self) -> Rect {
        self.0.place((self.0.width / 2).min(190), 34, 1., 0.5)
    }

    pub fn paint(&self, brush: &mut Brush, label: &str, value: &str, action: Option<&str>) {
        let label_width = (self.0.width / 3).min(134);
        let label_area = Rect {
            width: label_width,
            ..self.0
        };

        let action_area = self.action();

        let end = if action.is_some() {
            action_area.x - 8
        } else {
            self.0.right()
        };
        let value_area = Rect::new(
            label_area.right(),
            self.0.y,
            (end - label_area.right()).max(0),
            self.0.height,
        );
        brush.label_left(label, Style::new(14, 450), label_area, brush.theme.text2);
        brush.label_left(value, Style::new(14, 450), value_area, brush.theme.text1);

        if let Some(action) = action {
            Button::new(action_area, action)
                .pointer_tint(self.1)
                .paint(brush, Default::default());
        }
    }
}
