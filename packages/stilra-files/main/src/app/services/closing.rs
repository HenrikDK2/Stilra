use files_app_input::prelude::*;
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use std::ops::ControlFlow;

use super::{App, Result};
use crate::app::services::launch::LaunchImpl;

impl App {
    pub(super) fn close_step(&mut self, now: u64) -> Result<ControlFlow<(), Option<u64>>> {
        self.cancel_path_search();
        self.navigation.folder_sizes.cancel();
        self.close_network();

        let waiting_for_flash = self.finish_flash_on_close();
        let operations = self.finish_operations_on_close(now);
        let thumbnails = self.finish_thumbnails_on_close(now);
        let size_cache = self.finish_size_cache_on_close(now);
        let bookmarks = self.finish_bookmarks_on_close(now);
        let runs = self.0.finish_runs_on_close(now);
        if let Some(due) = operations
            .into_iter()
            .chain(thumbnails)
            .chain(size_cache)
            .chain(bookmarks)
            .chain(runs)
            .min()
        {
            let loader = self.lanes.advance(now)?;
            return Ok(ControlFlow::Continue(Some(
                loader.map_or(due, |loader| due.min(loader)),
            )));
        }

        if waiting_for_flash || self.sidebar.edits.writing() {
            return Ok(ControlFlow::Continue(self.lanes.advance(now)?));
        }
        Ok(ControlFlow::Break(()))
    }
}
