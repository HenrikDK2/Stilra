use crate::{Rect, text::Style};

use super::{Brush, Button};

/// Raised rows with an optional heading and inset dividers.
/// ```text
/// use stilra_ui_lists::{Rect, widgets::SettingsGroup};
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

    pub(super) fn value_area(self, index: usize, has_button: bool) -> Rect {
        let row = self.row(index);
        let start = row.x + row.width / 3;
        let end = if has_button {
            self.button(index).x - 8
        } else {
            row.right()
        };
        Rect::from_edges(start, row.y, end, row.bottom())
    }

    pub(super) fn paint_button(self, brush: &mut Brush, index: usize, action: &str) {
        Button::new(self.button(index), action)
            .kind(super::Kind::Plain)
            .fill(brush.theme.card)
            .radius(8)
            .pointer_tint(self.tint)
            .paint(brush, Default::default());
    }

    /// A non-sensitive value with the group's label and value columns.
    pub fn property<'a>(
        self,
        index: usize,
        label: &'a str,
        value: &'a str,
        slot: usize,
    ) -> super::PropertyRow<'a> {
        super::PropertyRow::settings(self, index, label, value, slot)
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
        let area = self.value_area(index, action.is_some());
        let style = Style::new(13, 400);

        match value {
            Value::Text(text) => brush.label_right(text, style, area, brush.theme.text2),
            Value::Path(path) => {
                brush.label_right_fitted(path, style, area, brush.theme.text2, true)
            }
        }

        if let Some(action) = action {
            self.paint_button(brush, index, action);
        }
    }
}
