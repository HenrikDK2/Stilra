use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, DestinationDialog, DialogHeading, Kind, Modal},
};

use super::{Layout, Operations};
use crate::app::ops_ui::{Layer, Target};

const LABELS: [&str; 3] = ["Cancel", "Browse", "Extract"];

impl Operations {
    pub(in crate::app) fn archive_drag_area(&self, layout: Layout) -> Option<(Rect, Rect)> {
        if self.extract_overlay() {
            let card = dialog(layout).bounds();
            Some((card, Modal::drag_heading(card)))
        } else {
            self.compress_drag_area(layout)
        }
    }

    pub(in crate::app::ops_ui) fn extract_overlay(&self) -> bool {
        self.archive.editing()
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

    /// Cancel and accept beside the toolbar while the view picks a folder.
    pub(in crate::app::ops_ui) fn paint_folder_pick(
        &self,
        brush: &mut Brush,
        layout: Layout,
        tint: &impl Fn(Target) -> f32,
    ) {
        let Some(pick) = &self.folder else {
            return;
        };

        for (index, (area, label)) in pick_buttons(layout)
            .into_iter()
            .zip(["Cancel", pick.label()])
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
        let Some(edit) = self.archive.edit.as_ref() else {
            return;
        };

        if layer.scrim() {
            Modal::paint_scrim(brush, layout.full);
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
                &DialogHeading::new(
                    IconKind::Archive,
                    "Extract to folder",
                    &edit.parent.to_string_lossy(),
                ),
                &edit.name,
            );
    }
}

fn dialog(layout: Layout) -> DestinationDialog<'static> {
    DestinationDialog::new(layout.dialog, LABELS)
}

pub(in crate::app::ops_ui) fn edit_buttons(layout: Layout) -> [Rect; 3] {
    dialog(layout).actions()
}

/// Cancel and accept while the view picks a folder, left of the toolbar.
pub(in crate::app::ops_ui) fn pick_buttons(layout: Layout) -> [Rect; 2] {
    std::array::from_fn(|index| {
        Rect::new(layout.header.width - 386 + index as i32 * 96, 10, 88, 32)
    })
}

#[cfg(test)]
mod tests {
    use super::super::DestinationEdit;
    use super::*;
    use stilra_app::{
        Size,
        ui::{TextEdit, interact::FocusRing},
    };

    #[test]
    fn destination_actions_follow_the_card_across_sidebar_widths() {
        let mut ops = Operations::default();
        ops.archive.edit = Some(DestinationEdit {
            source: "/source.zip".into(),
            stamp: (&std::fs::metadata(".").unwrap()).into(),
            parent: "/original".into(),
            name: TextEdit::new("edited".into(), 6),
            focus: FocusRing::new(0),
        });
        assert!(ops.text_edit().is_some());
        ops.archive
            .edit
            .as_mut()
            .unwrap()
            .focus
            .tab(false, |_| true, 0);
        assert!(ops.text_edit().is_none());
        for (width, height, sidebar) in [(640, 420, 400), (1280, 800, 240)] {
            let mut layout = Layout::initial(
                Size::new(width, height),
                sidebar,
                Default::default(),
                None,
                None,
            );
            let card = dialog(layout);
            assert_eq!(card.bounds().center(), layout.full.center());
            layout.dialog = layout.full.offset(24, -16);
            let moved = card.bounds().offset(24, -16);
            assert_eq!(
                ops.archive_drag_area(layout),
                Some((moved, Modal::drag_heading(moved)))
            );
            for (index, area) in dialog(layout).actions().into_iter().enumerate() {
                let (x, y) = area.center();
                assert!(
                    matches!(ops.extract_target(layout, x, y), Some(Target::ExtractAction(false,i)) if i==index)
                );
            }
        }
    }
}
