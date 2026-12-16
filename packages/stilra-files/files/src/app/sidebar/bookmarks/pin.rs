use std::path::{Path, PathBuf};

use super::store::Edit;
use crate::app::App;

impl App {
    /// The Bookmarks slot under a folder dragged out of the list, when it can
    /// be pinned: a single folder that is not bookmarked yet.
    pub(in crate::app) fn bookmark_pin_at(&self, folder: &Path, at: (i32, i32)) -> Option<usize> {
        if self
            .sidebar
            .bookmarks
            .iter()
            .any(|place| place.path == folder)
        {
            return None;
        }

        self.sidebar.insertion(self.layout.sidebar, at, false)
    }

    pub(in crate::app) fn pin_bookmark(&mut self, folder: PathBuf, index: usize) {
        let anchor = self.sidebar.anchor(index);
        self.land_bookmark_gap();
        self.queue_bookmark(Edit::Add(folder, anchor));
    }
}
