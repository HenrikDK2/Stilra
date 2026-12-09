use std::path::PathBuf;

use stilra_app::ui::Rect;

use super::store::Edit;
use crate::app::App;

impl App {
    /// The Bookmarks edge under a folder dragged out of the list: the same
    /// insertion line an internal drag shows, like an app onto the dock.
    pub(in crate::app) fn bookmark_pin_at(&self, at: (i32, i32)) -> Option<(usize, Rect)> {
        self.sidebar.insertion(self.layout.sidebar, at, false)
    }

    pub(in crate::app) fn pin_bookmark(&mut self, folder: PathBuf, index: usize) {
        let anchor = self.sidebar.anchor(index);
        self.queue_bookmark(Edit::Add(folder, anchor));
    }
}
