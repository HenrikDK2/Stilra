use stilra_app::ui::{
    Brush, Rect,
    interact::State,
    widgets::{Button, DestinationDialog},
};

use super::{Layout, Operations};

impl Operations {
    pub(in crate::app) fn picking_extract_folder(&self) -> bool {
        self.archive.edit.as_ref().is_some_and(|edit| edit.browsing)
    }

    pub(in crate::app::ops_ui) fn extract_overlay(&self) -> bool {
        self.archive
            .edit
            .as_ref()
            .is_some_and(|edit| !edit.browsing)
    }

    pub(in crate::app::ops_ui) fn paint_extract(
        &self,
        brush: &mut Brush,
        layout: Layout,
        tint: &impl Fn(crate::app::ops_ui::Target) -> f32,
    ) {
        use crate::app::ops_ui::Target;
        let Some(edit) = &self.archive.edit else {
            return;
        };

        if edit.browsing {
            for (index, (area, label)) in pick_buttons(layout)
                .into_iter()
                .zip(["Cancel", "Choose"])
                .enumerate()
            {
                Button::new(area, label)
                    .pointer_tint(tint(Target::ExtractAction(true, index)))
                    .paint(brush, State::default());
            }

            return;
        }

        DestinationDialog::new(layout.list.area())
            .pointer_tint(std::array::from_fn(|index| {
                tint(Target::ExtractAction(false, index))
            }))
            .paint(
                brush,
                "Extract to folder",
                &edit.parent.to_string_lossy(),
                edit.name.value(),
                ["Cancel", "Browse", "Extract"],
            );
    }
}

pub(super) fn edit_buttons(layout: Layout) -> [Rect; 3] {
    DestinationDialog::new(layout.list.area()).actions()
}

pub(super) fn pick_buttons(layout: Layout) -> [Rect; 2] {
    std::array::from_fn(|index| Rect::new(layout.header.width - 180 + index as i32 * 88, 6, 82, 30))
}
