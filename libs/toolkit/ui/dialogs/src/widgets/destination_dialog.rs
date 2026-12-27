use crate::{Brush, Rect, TextEdit, interact::State, text::Style};

use super::{Button, DialogHeading, Kind, Modal, TextField};

/// Destination modal with a heading, editable folder name and trailing primary action.
pub struct DestinationDialog<'a> {
    modal: Modal,
    labels: [&'a str; 3],
    tint: [f32; 3],
    rings: [f32; 3],
    name_focus: bool,
}

impl<'a> DestinationDialog<'a> {
    pub fn new(view: Rect, labels: [&'a str; 3]) -> Self {
        let width = Modal::width_for(&labels).max(480);

        Self {
            modal: Modal::headed(view, width, 44, 32),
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

    pub fn paint(&self, brush: &mut Brush, heading: &DialogHeading<'_>, folder_name: &TextEdit) {
        self.modal.paint_heading(brush, heading);
        TextField::new(self.modal.content())
            .rounded(6, 12)
            .style(Style::new(14, 400))
            .paint(brush, folder_name, self.name_focus);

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
