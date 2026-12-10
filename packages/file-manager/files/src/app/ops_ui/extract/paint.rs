use stilra_app::ui::{
    Brush, Rect,
    interact::State,
    widgets::{Button, DestinationDialog, Kind},
};

use super::{Layout, Operations};
use crate::app::ops_ui::{Layer, Target};

const LABELS: [&str; 3] = ["Cancel", "Browse", "Extract"];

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

    /// Whether Extract to folder or Compress is open over the view.
    pub fn overlay(&self) -> bool {
        self.extract_overlay() || self.compress_overlay()
    }

    /// The Extract to folder and Compress modals, or the part `layer` asks for.
    pub fn paint_overlay(
        &self,
        brush: &mut Brush,
        layout: Layout,
        layer: Layer,
        tint: &impl Fn(Target) -> f32,
    ) {
        self.paint_extract(brush, layout, layer, tint);
        self.paint_compress(brush, layout, layer, tint);
    }

    /// Cancel and Save here beside the toolbar while the view picks a folder.
    pub(in crate::app::ops_ui) fn paint_extract_pick(
        &self,
        brush: &mut Brush,
        layout: Layout,
        tint: &impl Fn(Target) -> f32,
    ) {
        if !self.picking_extract_folder() {
            return;
        }

        for (index, (area, label)) in pick_buttons(layout)
            .into_iter()
            .zip(["Cancel", "Save here"])
            .enumerate()
        {
            let kind = if index == 1 {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            Button::new(area, label)
                .kind(kind)
                .pointer_tint(tint(Target::ExtractAction(true, index)))
                .paint(brush, State::default());
        }
    }

    /// Extract to folder on the shared modal, or the part `layer` asks for.
    pub(in crate::app::ops_ui) fn paint_extract(
        &self,
        brush: &mut Brush,
        layout: Layout,
        layer: Layer,
        tint: &impl Fn(Target) -> f32,
    ) {
        let Some(edit) = self.archive.edit.as_ref().filter(|edit| !edit.browsing) else {
            return;
        };

        if layer.scrim() {
            brush
                .painter
                .fill(layout.list.area(), 0, brush.theme.shadow);
        }

        if !layer.card() {
            return;
        }

        let now = stilra_sys::time::monotonic_ns();

        dialog(layout)
            .name_focus(edit.focus.stop() == 0)
            .focus_rings(std::array::from_fn(|index| {
                edit.focus.amount(index + 1, now)
            }))
            .pointer_tint(std::array::from_fn(|index| {
                tint(Target::ExtractAction(false, index))
            }))
            .paint(
                brush,
                "Extract to folder",
                &edit.parent.to_string_lossy(),
                edit.name.value(),
            );
    }
}

fn dialog(layout: Layout) -> DestinationDialog<'static> {
    DestinationDialog::new(layout.list.area(), LABELS)
}

pub(in crate::app::ops_ui) fn edit_buttons(layout: Layout) -> [Rect; 3] {
    dialog(layout).actions()
}

/// Cancel and Save here while the view picks a folder, left of the toolbar.
pub(in crate::app::ops_ui) fn pick_buttons(layout: Layout) -> [Rect; 2] {
    std::array::from_fn(|index| {
        Rect::new(layout.header.width - 386 + index as i32 * 96, 10, 88, 32)
    })
}
