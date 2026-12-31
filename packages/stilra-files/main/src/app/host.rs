//! Static `files_app_state::Host` implementation for `stilra-files::app::App`.
//! Every method is monomorphized at compile time with zero dynamic dispatch.

mod ops;

use std::path::PathBuf;

use files_app_input::prelude::*;
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::{App as StateApp, Host, pathbar::EditTarget};
use files_navigation::Direction;
use files_ops::{lanes::SearchUpdate, listing::Metadata, loader::PathQuery};
use files_view::{filter::Focus, grid::Zoom};
use stilra_app::ui::Rect;
use stilra_sys::inotify::WatchId;

use super::{App, ops_ui::clipboard::wayland::target::DropTargetImpl, services};

impl Host for App {
    #[inline]
    fn apply_filter(app: &mut StateApp<Self>) {
        super::apply_filter_state(app);
    }

    #[inline]
    fn apply_filter_preserving(app: &mut StateApp<Self>, focus: Focus) {
        super::apply_filter_preserving_state(app, focus);
    }

    #[inline]
    fn finish_removal(app: &mut StateApp<Self>, focus: Focus) {
        super::finish_removal_state(app, focus);
    }

    #[inline]
    fn relayout(app: &mut StateApp<Self>) {
        super::relayout_state(app);
    }

    #[inline]
    fn layout_pathbar(app: &mut StateApp<Self>) {
        super::layout_pathbar_state(app);
    }

    #[inline]
    fn layout_network(app: &mut StateApp<Self>) {
        super::layout_network_state(app);
    }

    #[inline]
    fn cancel_marquee(app: &mut StateApp<Self>) -> bool {
        MarqueeImpl::cancel_marquee(app)
    }

    #[inline]
    fn dismiss_name(app: &mut StateApp<Self>) {
        NamesImpl::dismiss_name(app);
    }

    #[inline]
    fn reconcile_rename(app: &mut StateApp<Self>) {
        NamesImpl::reconcile_rename(app);
    }

    #[inline]
    fn drop_layout_changed(app: &mut StateApp<Self>) {
        DropTargetImpl::drop_layout_changed(app);
    }

    #[inline]
    fn update_drop_action(app: &mut StateApp<Self>) {
        DropTargetImpl::update_drop_action(app);
    }

    #[inline]
    fn refresh_main_feedback(app: &mut StateApp<Self>) {
        FeedbackImpl::refresh_main_feedback(app);
    }

    #[inline]
    fn list_changed(app: &mut StateApp<Self>) {
        InputImpl::list_changed(app);
    }

    #[inline]
    fn hide_menu(app: &mut StateApp<Self>) {
        InputImpl::hide_menu(app);
    }

    #[inline]
    fn navigate(app: &mut StateApp<Self>, path: PathBuf, direction: Direction) {
        NavigationImpl::navigate(app, path, direction);
    }

    #[inline]
    fn relative_navigation(app: &mut StateApp<Self>, direction: Direction) {
        NavigationImpl::relative_navigation(app, direction);
    }

    #[inline]
    fn queue_folder_size(app: &mut StateApp<Self>) {
        FolderSizesImpl::queue_folder_size(app);
    }

    #[inline]
    fn queue_metadata(app: &mut StateApp<Self>) {
        MetadataImpl::queue_metadata(app);
    }

    #[inline]
    fn queue_size_cache_load(app: &mut StateApp<Self>) {
        SizeCacheImpl::queue_size_cache_load(app);
    }

    #[inline]
    fn queue_size_cache_save(app: &mut StateApp<Self>) {
        SizeCacheImpl::queue_size_cache_save(app);
    }

    #[inline]
    fn queue_thumbnails(app: &mut StateApp<Self>, now: u64) {
        ThumbnailsImpl::queue_thumbnails(app, now);
    }

    #[inline]
    fn start_path_search(app: &mut StateApp<Self>, keep_results: bool) {
        SearchImpl::start_path_search(app, keep_results);
    }

    #[inline]
    fn cancel_path_search(app: &mut StateApp<Self>) {
        SearchImpl::cancel_path_search(app);
    }

    #[inline]
    fn close_filter(app: &mut StateApp<Self>) -> bool {
        SearchImpl::close_filter(app)
    }

    #[inline]
    fn restore_folder_view(app: &mut StateApp<Self>) {
        SearchImpl::restore_folder_view(app);
    }

    #[inline]
    fn set_grid(app: &mut StateApp<Self>, active: bool) {
        GridImpl::set_grid(app, active);
    }

    #[inline]
    fn zoom_items(app: &mut StateApp<Self>, zoom: Zoom) {
        GridImpl::zoom_items(app, zoom);
    }

    #[inline]
    fn release_directory_watches(app: &mut StateApp<Self>) {
        NavigationImpl::release_directory_watches(app);
    }

    #[inline]
    fn drop_highlight(app: &StateApp<Self>) -> Option<Rect> {
        DropTargetImpl::drop_highlight(app)
    }

    #[inline]
    fn queue_places(app: &mut StateApp<Self>) {
        services::queue_places_state(app);
    }

    #[inline]
    fn queue_space(app: &mut StateApp<Self>) {
        services::queue_space_state(app);
    }

    #[inline]
    fn space_after_change(app: &mut StateApp<Self>) {
        services::space_after_change_state(app);
    }

    #[inline]
    fn schedule_mount_refresh(app: &mut StateApp<Self>) {
        services::schedule_mount_refresh_state(app);
    }

    #[inline]
    fn queue_file_types(app: &mut StateApp<Self>) {
        services::queue_file_types_state(app);
    }

    #[inline]
    fn listed(
        app: &mut StateApp<Self>,
        generation: u64,
        result: std::io::Result<files_core::Entries>,
        watch: Option<WatchId>,
        metadata_complete: bool,
    ) {
        NavigationImpl::listed(app, generation, result, watch, metadata_complete);
    }

    #[inline]
    fn update_metadata(
        app: &mut StateApp<Self>,
        generation: u64,
        rows: Vec<(std::ffi::OsString, Option<Metadata>)>,
    ) {
        MetadataImpl::update_metadata(app, generation, rows);
    }

    #[inline]
    fn path_expanded(app: &mut StateApp<Self>, path: PathBuf, query: PathQuery) {
        PathQueryImpl::path_expanded(app, path, query);
    }

    #[inline]
    fn search_update(app: &mut StateApp<Self>, update: SearchUpdate) {
        SearchImpl::search_update(app, update);
    }

    #[inline]
    fn text_edit_changed(app: &mut StateApp<Self>, target: EditTarget) {
        PathBarImpl::text_edit_changed(app, target);
    }
}
