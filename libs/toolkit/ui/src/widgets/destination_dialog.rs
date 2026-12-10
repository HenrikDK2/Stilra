use crate::{Brush, Rect, interact::State};

use super::{Button, Kind, Modal, TextField};

/// Path line, a gap and the folder name field.
const PATH: i32 = 18;
const GAP: i32 = 8;
const FIELD: i32 = 32;

/// Destination modal: parent path, folder name and actions on the shared
/// [`Modal`]; the last label is the trailing primary.
///
/// ```ignore
/// DestinationDialog::new(view, labels).paint(
///     brush, "Extract to folder", "/home/user", "Archive",
/// );
/// ```
pub struct DestinationDialog<'a> {
    modal: Modal,
    labels: [&'a str; 3],
    tint: [f32; 3],
    rings: [f32; 3],
    name_focus: bool,
}

impl<'a> DestinationDialog<'a> {
    pub fn new(view: Rect, labels: [&'a str; 3]) -> Self {
        let width = Modal::width_for(&labels);

        Self {
            modal: Modal::new(view, width, 1, PATH + GAP + FIELD),
            labels,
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

    pub fn bounds(&self) -> Rect {
        self.modal.bounds()
    }

    /// Action rectangles in label order.
    pub fn actions(&self) -> [Rect; 3] {
        let row = self.modal.action_row(&self.labels);

        std::array::from_fn(|index| row[index])
    }

    pub fn paint(&self, brush: &mut Brush, title: &str, path: &str, folder_name: &str) {
        self.modal.paint(brush, title);
        let content = self.modal.content();
        let line = |y, height| Rect::new(content.x, content.y + y, content.width, height);
        brush.label_left(path, Modal::DETAIL, line(0, PATH), brush.theme.text2);
        TextField::new(line(PATH + GAP, FIELD))
            .rounded(8, 4)
            .paint_value(brush, folder_name, self.name_focus);

        let actions = self.actions().into_iter().zip(self.labels);

        for (index, (((area, label), tint), ring)) in
            actions.zip(self.tint).zip(self.rings).enumerate()
        {
            let kind = if index == 2 {
                Kind::Primary
            } else {
                Kind::Secondary
            };

            Button::new(area, label)
                .kind(kind)
                .radius(8)
                .focus_gap(0)
                .focus_amount(ring)
                .pointer_tint(tint)
                .paint(brush, State::default());
        }
    }
}
