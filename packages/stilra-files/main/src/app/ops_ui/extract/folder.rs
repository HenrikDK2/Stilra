//! Pick the current folder using the existing list and navigation controls.
//! Browsing temporarily owns the archive edit, including its validated stamp.
use super::{App, DestinationEdit, Layout, Operations, pick_buttons};

impl Operations {
    pub(in crate::app) fn picking_folder(&self) -> bool {
        self.folder.is_some()
    }

    fn finish_folder_pick(&mut self, accept: bool, current: &std::path::Path) {
        if let Some(mut edit) = self.folder.take() {
            if accept {
                current.clone_into(&mut edit.parent);
            }
            self.archive.edit = Some(*edit);
        }
    }

    pub(in crate::app) fn reserve_folder_controls(&self, layout: &mut Layout) {
        if self.picking_folder() {
            layout.path.width = (pick_buttons(*layout)[0].x - layout.path.x - 8).max(1);
        }
    }
}

impl App {
    pub(super) fn start_folder_pick(&mut self, edit: Box<DestinationEdit>) {
        if self.search.active() {
            self.close_filter();
        }

        self.ops.folder = Some(edit);
        self.apply_filter();
        self.relayout();
    }

    pub(super) fn finish_folder_pick(&mut self, accept: bool) -> bool {
        let current = self.current().to_owned();
        self.ops.finish_folder_pick(accept, &current);
        self.apply_filter();
        self.relayout();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use stilra_app::{
        Size,
        ui::{TextEdit, interact::FocusRing},
    };

    fn edit() -> Box<DestinationEdit> {
        let metadata = std::fs::metadata(".").unwrap();
        Box::new(DestinationEdit {
            source: "/source.zip".into(),
            stamp: (&metadata).into(),
            parent: "/original".into(),
            name: TextEdit::new("edited".into(), 6),
            focus: FocusRing::new(2),
        })
    }

    #[test]
    fn only_accepted_picks_change_the_destination_and_archive_edits_round_trip() {
        let mut ops = Operations::default();
        let current = Path::new("/chosen");
        for accept in [false, true] {
            ops.folder = Some(edit());
            assert!(ops.picking_folder());
            ops.finish_folder_pick(accept, current);
            assert!(!ops.picking_folder());
            let edit = ops.archive.edit.take().unwrap();
            assert_eq!(
                edit.parent,
                if accept {
                    current
                } else {
                    Path::new("/original")
                }
            );
            assert_eq!(edit.name.value(), "edited");
            assert_eq!(edit.focus.stop(), 2);
            assert_eq!(edit.source, Path::new("/source.zip"));

            ops.finish_folder_pick(true, current);
            assert!(ops.archive.edit.is_none());
        }
    }

    #[test]
    fn toolbar_chooser_leaves_breadcrumbs_and_uses_matching_hit_targets() {
        let mut ops = Operations::default();
        ops.folder = Some(edit());
        for width in [640, 1024] {
            let mut layout =
                Layout::initial(Size::new(width, 420), 214, Default::default(), None, None);
            ops.reserve_folder_controls(&mut layout);
            for (index, area) in pick_buttons(layout).into_iter().enumerate() {
                assert!(layout.path.right() < area.x);
                let (x, y) = area.center();
                assert!(
                    matches!(ops.extract_target(layout,x,y),Some(crate::app::ops_ui::Target::ExtractAction(true,i)) if i==index)
                );
            }
        }
    }
}
