use crate::{Rect, interact::State, text::Style};

use super::{Brush, Button, Row};

/// A full-page choice list with shared hit bounds, selection and keyboard movement.
///
/// ```text
/// use stilra_ui::{Rect, widgets::PickerList};
/// let mut picker = PickerList::new(40).visible_rows(5);
/// picker.step(7);
/// assert_eq!(picker.selected(), Some(7));
/// assert_eq!(picker.hit(Rect::new(0, 0, 150, 300), 10, 49), Some(3));
/// ```
pub struct PickerList {
    first: usize,
    selected: usize,
    count: usize,
    rows: usize,
}

impl PickerList {
    pub fn new(count: usize) -> Self {
        Self {
            first: 0,
            selected: 0,
            count,
            rows: 10,
        }
    }

    pub fn visible_rows(mut self, count: usize) -> Self {
        self.rows = count.max(1);
        self
    }

    pub fn selected(&self) -> Option<usize> {
        (self.selected < self.count).then_some(self.selected)
    }

    pub fn step(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.count.saturating_sub(1));
        self.first = self
            .first
            .min(self.selected)
            .max(self.selected.saturating_sub(self.rows - 1));
    }

    fn row(area: Rect, index: usize) -> Rect {
        Rect::new(area.x, area.y + 48 + index as i32 * 33, area.width, 32)
    }

    pub fn back(area: Rect) -> Rect {
        Rect::new(area.right() - 76, area.y, 76, 32)
    }

    pub fn hit(&self, area: Rect, x: i32, y: i32) -> Option<usize> {
        (0..self.rows.min(self.count.saturating_sub(self.first)))
            .find(|&index| Self::row(area, index).contains(x, y))
            .map(|index| self.first + index)
    }

    pub fn paint<'a>(
        &self,
        brush: &mut Brush,
        area: Rect,
        title: &str,
        label: impl Fn(usize) -> Option<&'a str>,
    ) {
        self.paint_feedback(brush, area, title, label, (0.0, |_| 0.0));
    }

    pub fn paint_feedback<'a>(
        &self,
        brush: &mut Brush,
        area: Rect,
        title: &str,
        label: impl Fn(usize) -> Option<&'a str>,
        (back, tint): (f32, impl Fn(usize) -> f32),
    ) {
        brush.label_ellipsized(
            title,
            Style::new(17, 650),
            Rect {
                height: 32,
                width: (area.width - 85).max(0),
                ..area
            },
            brush.theme.text1,
        );
        Button::new(Self::back(area), "Back")
            .pointer_tint(back)
            .paint(brush, State::default());

        for offset in 0..self.rows {
            let index = self.first + offset;

            if let Some(text) = label(index) {
                let area = Self::row(area, offset);
                brush.tint(area, 7, brush.theme.hover, tint(index));
                Row::new(area, text)
                    .active(index == self.selected)
                    .paint(brush, State::default());
            }
        }

        let summary = if self.count == 0 {
            "No choices available".to_owned()
        } else {
            format!(
                "{}–{} of {}",
                self.first + 1,
                (self.first + self.rows).min(self.count),
                self.count
            )
        };

        let summary_area = Rect {
            y: area.y + 54 + self.rows as i32 * 33,
            height: 23,
            ..area
        };

        brush.label_left(
            &summary,
            Style::new(12, 500),
            summary_area,
            brush.theme.text2,
        );
    }
}
