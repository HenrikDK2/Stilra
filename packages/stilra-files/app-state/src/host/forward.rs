//! Forwarding methods on `App<D>` for `Host` navigation, layout, and service callbacks.

use std::path::PathBuf;

use files_navigation::Direction;
use files_ops::{lanes::SearchUpdate, listing::Metadata, loader::PathQuery};
use files_view::{filter::Focus, grid::Zoom};
use stilra_app::ui::Rect;
use stilra_sys::inotify::WatchId;

use super::Host;
use crate::{App, pathbar::EditTarget};

impl<D: Host> App<D> {
    #[inline]
    pub fn apply_filter(&mut self) {
        D::apply_filter(self);
    }

    #[inline]
    pub fn apply_filter_preserving(&mut self, focus: Focus) {
        D::apply_filter_preserving(self, focus);
    }

    #[inline]
    pub fn finish_removal(&mut self, focus: Focus) {
        D::finish_removal(self, focus);
    }

    #[inline]
    pub fn relayout(&mut self) {
        D::relayout(self);
    }

    #[inline]
    pub fn layout_pathbar(&mut self) {
        D::layout_pathbar(self);
    }

    #[inline]
    pub fn layout_network(&mut self) {
        D::layout_network(self);
    }

    #[inline]
    pub fn cancel_marquee(&mut self) -> bool {
        D::cancel_marquee(self)
    }

    #[inline]
    pub fn dismiss_name(&mut self) {
        D::dismiss_name(self);
    }

    #[inline]
    pub fn reconcile_rename(&mut self) {
        D::reconcile_rename(self);
    }

    #[inline]
    pub fn drop_layout_changed(&mut self) {
        D::drop_layout_changed(self);
    }

    #[inline]
    pub fn update_drop_action(&mut self) {
        D::update_drop_action(self);
    }

    #[inline]
    pub fn refresh_main_feedback(&mut self) {
        D::refresh_main_feedback(self);
    }

    #[inline]
    pub fn list_changed(&mut self) {
        D::list_changed(self);
    }

    #[inline]
    pub fn hide_menu(&mut self) {
        D::hide_menu(self);
    }

    #[inline]
    pub fn navigate(&mut self, path: PathBuf, direction: Direction) {
        D::navigate(self, path, direction);
    }

    #[inline]
    pub fn relative_navigation(&mut self, direction: Direction) {
        D::relative_navigation(self, direction);
    }

    #[inline]
    pub fn queue_folder_size(&mut self) {
        D::queue_folder_size(self);
    }

    #[inline]
    pub fn queue_metadata(&mut self) {
        D::queue_metadata(self);
    }

    #[inline]
    pub fn queue_size_cache_load(&mut self) {
        D::queue_size_cache_load(self);
    }

    #[inline]
    pub fn queue_size_cache_save(&mut self) {
        D::queue_size_cache_save(self);
    }

    #[inline]
    pub fn queue_thumbnails(&mut self, now: u64) {
        D::queue_thumbnails(self, now);
    }

    #[inline]
    pub fn start_path_search(&mut self, keep_results: bool) {
        D::start_path_search(self, keep_results);
    }

    #[inline]
    pub fn cancel_path_search(&mut self) {
        D::cancel_path_search(self);
    }

    #[inline]
    pub fn close_filter(&mut self) -> bool {
        D::close_filter(self)
    }

    #[inline]
    pub fn restore_folder_view(&mut self) {
        D::restore_folder_view(self);
    }

    #[inline]
    pub fn set_grid(&mut self, active: bool) {
        D::set_grid(self, active);
    }

    #[inline]
    pub fn zoom_items(&mut self, zoom: Zoom) {
        D::zoom_items(self, zoom);
    }

    #[inline]
    pub fn release_directory_watches(&mut self) {
        D::release_directory_watches(self);
    }

    #[inline]
    pub fn drop_highlight(&self) -> Option<Rect> {
        D::drop_highlight(self)
    }

    #[inline]
    pub fn queue_places(&mut self) {
        D::queue_places(self);
    }

    #[inline]
    pub fn queue_space(&mut self) {
        D::queue_space(self);
    }

    #[inline]
    pub fn space_after_change(&mut self) {
        D::space_after_change(self);
    }

    #[inline]
    pub fn schedule_mount_refresh(&mut self) {
        D::schedule_mount_refresh(self);
    }

    #[inline]
    pub fn queue_file_types(&mut self) {
        D::queue_file_types(self);
    }

    #[inline]
    pub fn listed(
        &mut self,
        generation: u64,
        result: std::io::Result<files_core::Entries>,
        watch: Option<WatchId>,
        metadata_complete: bool,
    ) {
        D::listed(self, generation, result, watch, metadata_complete);
    }

    #[inline]
    pub fn update_metadata(
        &mut self,
        generation: u64,
        rows: Vec<(std::ffi::OsString, Option<Metadata>)>,
    ) {
        D::update_metadata(self, generation, rows);
    }

    #[inline]
    pub fn path_expanded(&mut self, path: PathBuf, query: PathQuery) {
        D::path_expanded(self, path, query);
    }

    #[inline]
    pub fn search_update(&mut self, update: SearchUpdate) {
        D::search_update(self, update);
    }

    #[inline]
    pub fn text_edit_changed(&mut self, target: EditTarget) {
        D::text_edit_changed(self, target);
    }
}
