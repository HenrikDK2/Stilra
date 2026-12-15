//! Pick the current folder using the existing list and navigation controls.
//! Browsing temporarily owns the archive edit, including its validated stamp.
use super::{App, DestinationEdit, Layout, Operations, pick_buttons};

pub(in crate::app::ops_ui) enum FolderPick {
    Extract(Box<DestinationEdit>),
    Share,
}

impl FolderPick {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Extract(_) => "Save here",
            Self::Share => "Choose",
        }
    }
}

impl Operations {
    pub(in crate::app) fn picking_folder(&self) -> bool {
        self.folder.is_some()
    }

    pub(in crate::app) fn picking_share_folder(&self) -> bool {
        matches!(self.folder, Some(FolderPick::Share))
    }

    fn finish_folder_pick(&mut self, accept: bool, current: &std::path::Path) -> bool {
        match self.folder.take() {
            Some(FolderPick::Extract(mut edit)) => {
                if accept {
                    current.clone_into(&mut edit.parent);
                }
                self.archive.edit = Some(*edit);
                false
            }
            Some(FolderPick::Share) => accept,
            None => false,
        }
    }

    pub(in crate::app) fn reserve_folder_controls(&self, layout: &mut Layout) {
        if self.picking_folder() {
            layout.path.width = (pick_buttons(*layout)[0].x - layout.path.x - 8).max(1);
        }
    }
}

impl App {
    pub(in crate::app) fn choose_shared_folder(&mut self) {
        if self.picker.is_some()
            || self.ops.picking_folder()
            || self.ops.overlays_list()
            || self.network.open()
            || self.flash.open()
            || self.viewer_open()
        {
            return;
        }

        self.hide_menu();
        self.pathbar.edit = None;
        self.start_folder_pick(FolderPick::Share);
    }

    pub(super) fn start_folder_pick(&mut self, pick: FolderPick) {
        self.ops.folder = Some(pick);
        self.apply_filter();
        self.relayout();
    }

    pub(super) fn finish_folder_pick(&mut self, accept: bool) -> bool {
        let current = self.current().to_owned();
        let share = self.ops.finish_folder_pick(accept, &current);
        self.apply_filter();
        self.relayout();
        if share {
            self.open_sharing(current);
        }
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

    #[test]
    fn only_accepted_sharing_opens_review_and_archive_edits_round_trip() {
        let mut ops = Operations::default();
        let current = Path::new("/chosen");
        let metadata = std::fs::metadata(".").unwrap();
        for accept in [false, true] {
            ops.folder = Some(FolderPick::Share);
            assert!(ops.picking_share_folder());
            assert_eq!(ops.finish_folder_pick(accept, current), accept);
            assert!(!ops.picking_folder());
            assert!(!ops.finish_folder_pick(true, current));

            ops.folder = Some(FolderPick::Extract(Box::new(DestinationEdit {
                source: "/source.zip".into(),
                stamp: (&metadata).into(),
                parent: "/original".into(),
                name: TextEdit::new("edited".into(), 6),
                focus: FocusRing::new(2),
            })));
            assert!(!ops.picking_share_folder());
            assert!(!ops.finish_folder_pick(accept, current));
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
        }
    }

    #[test]
    fn toolbar_chooser_leaves_breadcrumbs_and_uses_matching_hit_targets() {
        let mut ops = Operations::default();
        ops.folder = Some(FolderPick::Share);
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
