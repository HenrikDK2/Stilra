use crate::{Rect, text::Style};

use super::{Brush, Button};

/// Raised rows with an optional heading and inset dividers.
/// ```text
/// use stilra_ui::{Rect, widgets::SettingsGroup};
/// let group = SettingsGroup::new(Rect::new(0, 0, 400, 200), 2);
/// assert_eq!(group.row(1).y, 68);
/// ```
#[derive(Clone, Copy)]
pub struct SettingsGroup {
    area: Rect,
    count: usize,
    tint: f32,
}

enum Value<'a> {
    Text(&'a str),
    Path(&'a str),
}

impl SettingsGroup {
    pub const ROW_HEIGHT: i32 = 44;
    const HEADING: i32 = 24;
    const PADDING: i32 = 16;

    pub fn new(area: Rect, count: usize) -> Self {
        Self {
            area,
            count,
            tint: 0.0,
        }
    }

    /// Apply pointer feedback to the action painted by this row.
    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    pub fn height(self) -> i32 {
        Self::HEADING + self.count as i32 * Self::ROW_HEIGHT
    }

    pub fn row(self, index: usize) -> Rect {
        Rect::new(
            self.area.x + Self::PADDING,
            self.area.y + Self::HEADING + index as i32 * Self::ROW_HEIGHT,
            (self.area.width - 2 * Self::PADDING).max(0),
            Self::ROW_HEIGHT,
        )
    }

    pub fn action(self, index: usize) -> Rect {
        let area = self.row(index);
        area.place((area.width / 2).min(216), 30, 1., 0.5)
    }

    pub fn button(self, index: usize) -> Rect {
        let area = self.row(index);
        area.place((area.width / 2).min(104), 30, 1., 0.5)
    }

    pub fn paint(self, brush: &mut Brush, title: &str) {
        if self.count == 0 {
            return;
        }

        brush.label_left(
            title,
            super::Modal::DETAIL,
            Rect {
                y: self.area.y,
                height: 20,
                ..self.row(0)
            },
            brush.theme.text2,
        );
        brush.painter.fill(
            Rect::new(
                self.area.x,
                self.area.y + Self::HEADING,
                self.area.width,
                self.height() - Self::HEADING,
            ),
            12,
            brush.theme.card,
        );

        for index in 1..self.count {
            let row = self.row(index);
            brush.painter.horizontal_rule(row, brush.theme.separator);
        }
    }

    pub fn label(self, brush: &mut Brush, index: usize, label: &str) {
        let row = self.row(index);
        let area = Rect {
            width: row.width / 3 - 8,
            ..row
        };

        brush.label_left(label, Style::new(14, 400), area, brush.theme.text1);
    }

    pub fn value(
        self,
        brush: &mut Brush,
        index: usize,
        label: &str,
        value: &str,
        action: Option<&str>,
    ) {
        self.fitted_value(brush, index, label, Value::Text(value), action);
    }

    /// Show a path with both ends visible when the row is narrow.
    pub fn path(
        self,
        brush: &mut Brush,
        index: usize,
        label: &str,
        path: &str,
        action: Option<&str>,
    ) {
        self.fitted_value(brush, index, label, Value::Path(path), action);
    }

    fn fitted_value(
        self,
        brush: &mut Brush,
        index: usize,
        label: &str,
        value: Value<'_>,
        action: Option<&str>,
    ) {
        self.label(brush, index, label);
        let row = self.row(index);
        let start = row.x + row.width / 3;
        let action_area = self.button(index);

        let end = if action.is_some() {
            action_area.x - 8
        } else {
            row.right()
        };
        let area = Rect::new(start, row.y, (end - start).max(0), row.height);
        let style = Style::new(13, 400);

        match value {
            Value::Text(text) => brush.label_right(text, style, area, brush.theme.text2),
            Value::Path(path) => {
                brush.label_right_fitted(path, style, area, brush.theme.text2, true)
            }
        }

        if let Some(action) = action {
            Button::new(action_area, action)
                .kind(super::Kind::Plain)
                .fill(brush.theme.card)
                .radius(8)
                .pointer_tint(self.tint)
                .paint(brush, Default::default());
        }
    }
}
