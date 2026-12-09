use crate::{Brush, Rect, interact::State, text::Style};

use super::{Button, TextField};

/// Compact destination dialog with a parent path, folder name and three actions.
///
/// ```ignore
/// DestinationDialog::new(view).paint(
///     brush, "Extract to folder", "/home/user", "Archive", ["Cancel", "Browse", "Extract"],
/// );
/// ```
pub struct DestinationDialog {
    area: Rect,
    tint: [f32; 3],
    rings: [f32; 3],
    name_focus: bool,
}

impl DestinationDialog {
    pub fn new(view: Rect) -> Self {
        let width = (view.width - 16).clamp(1, 396);
        Self {
            area: Rect::new(view.x + (view.width - width) / 2, view.y + 28, width, 144),
            tint: [0.0; 3],
            rings: [0.0; 3],
            name_focus: true,
        }
    }

    pub fn pointer_tint(mut self, tint: [f32; 3]) -> Self {
        self.tint = tint;
        self
    }

    /// Eased focus ring visibility of the three actions.
    pub fn focus_rings(mut self, rings: [f32; 3]) -> Self {
        self.rings = rings;
        self
    }

    /// Whether the name field has keyboard focus (draws its caret and edge).
    pub fn name_focus(mut self, focused: bool) -> Self {
        self.name_focus = focused;
        self
    }

    pub fn actions(&self) -> [Rect; 3] {
        let area = self.area;
        let width = (area.width - 32).max(0) / 3;

        std::array::from_fn(|index| {
            Rect::new(
                area.x + 8 + index as i32 * (width + 8),
                area.y + 103,
                width,
                32,
            )
        })
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        title: &str,
        path: &str,
        folder_name: &str,
        action_labels: [&str; 3],
    ) {
        let area = self.area;
        brush.painter.fill(area, 12, brush.theme.popover);
        let line = |y| Rect::new(area.x + 14, area.y + y, area.width - 28, 28);
        brush.label_left(title, Style::new(16, 650), line(8), brush.theme.text1);
        brush.label_left(path, Style::new(12, 450), line(36), brush.theme.text2);
        TextField::new(line(66))
            .rounded(6, 4)
            .paint_value(brush, folder_name, self.name_focus);

        let actions = self.actions().into_iter().zip(action_labels);

        for (((area, label), tint), ring) in actions.zip(self.tint).zip(self.rings) {
            Button::new(area, label)
                .focus_amount(ring)
                .pointer_tint(tint)
                .paint(brush, State::default());
        }
    }
}
