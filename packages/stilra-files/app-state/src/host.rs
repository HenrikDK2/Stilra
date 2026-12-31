//! Static host callback traits allowing `files-app-*` component crates to invoke
//! sibling controllers and runtime-owned shell/service helpers on `App<D>` without
//! dynamic dispatch or crate cycles.

mod forward;
mod forward_ops;

use std::path::{Path, PathBuf};

use files_core::Column;
use files_menu::MenuKind;
use files_navigation::Direction;
use files_ops::{
    fileops::{Stamp, clipboard::Selection},
    lanes::SearchUpdate,
    listing::Metadata,
    loader::PathQuery,
};
use files_view::{filter::Focus, grid::Zoom};
use stilra_app::{
    ui::{Rect, widgets::MenuAction},
    wl::{
        KeyEvent, PointerEvent, Popup, SurfaceScale, Window,
        xdg::{PopupBuilder, WindowBuilder},
    },
};
use stilra_desktop_entries::Launch;
use stilra_sys::inotify::WatchId;

use crate::{
    App,
    pathbar::EditTarget,
    window::{Role, WaylandPaint},
};

/// Static callback surface for navigation, layout, services, and view orchestration.
pub trait Host: WaylandPaint + HostOps + Sized {
    fn apply_filter(app: &mut App<Self>);
    fn apply_filter_preserving(app: &mut App<Self>, focus: Focus);
    fn finish_removal(app: &mut App<Self>, focus: Focus);
    fn relayout(app: &mut App<Self>);
    fn layout_pathbar(app: &mut App<Self>);
    fn layout_network(app: &mut App<Self>);
    fn cancel_marquee(app: &mut App<Self>) -> bool;
    fn dismiss_name(app: &mut App<Self>);
    fn reconcile_rename(app: &mut App<Self>);
    fn drop_layout_changed(app: &mut App<Self>);
    fn update_drop_action(app: &mut App<Self>);
    fn refresh_main_feedback(app: &mut App<Self>);
    fn list_changed(app: &mut App<Self>);
    fn hide_menu(app: &mut App<Self>);
    fn navigate(app: &mut App<Self>, path: PathBuf, direction: Direction);
    fn relative_navigation(app: &mut App<Self>, direction: Direction);
    fn queue_folder_size(app: &mut App<Self>);
    fn queue_metadata(app: &mut App<Self>);
    fn queue_size_cache_load(app: &mut App<Self>);
    fn queue_size_cache_save(app: &mut App<Self>);
    fn queue_thumbnails(app: &mut App<Self>, now: u64);
    fn start_path_search(app: &mut App<Self>, keep_results: bool);
    fn cancel_path_search(app: &mut App<Self>);
    fn close_filter(app: &mut App<Self>) -> bool;
    fn restore_folder_view(app: &mut App<Self>);
    fn set_grid(app: &mut App<Self>, active: bool);
    fn zoom_items(app: &mut App<Self>, zoom: Zoom);
    fn release_directory_watches(app: &mut App<Self>);
    fn drop_highlight(app: &App<Self>) -> Option<Rect>;
    fn queue_places(app: &mut App<Self>);
    fn queue_space(app: &mut App<Self>);
    fn space_after_change(app: &mut App<Self>);
    fn schedule_mount_refresh(app: &mut App<Self>);
    fn queue_file_types(app: &mut App<Self>);
    fn listed(
        app: &mut App<Self>,
        generation: u64,
        result: std::io::Result<files_core::Entries>,
        watch: Option<WatchId>,
        metadata_complete: bool,
    );
    fn update_metadata(
        app: &mut App<Self>,
        generation: u64,
        rows: Vec<(std::ffi::OsString, Option<Metadata>)>,
    );
    fn path_expanded(app: &mut App<Self>, path: PathBuf, query: PathQuery);
    fn search_update(app: &mut App<Self>, update: SearchUpdate);
    fn text_edit_changed(app: &mut App<Self>, target: EditTarget);
}

/// Static callback surface for menus, dialogs, clipboard, launch, and input controllers.
pub trait HostOps: WaylandPaint + Sized {
    fn confirm_empty_trash(app: &mut App<Self>);
    fn show_menu(app: &mut App<Self>, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>);
    fn show_properties(app: &mut App<Self>, path: PathBuf);
    fn show_device_properties(app: &mut App<Self>, path: PathBuf);
    fn show_sharing(app: &mut App<Self>);
    fn open_network(app: &mut App<Self>, address: Option<&str>);
    fn eject_device(app: &mut App<Self>, device: usize);
    fn unmount_device(app: &mut App<Self>, device: usize);
    fn mount_device(app: &mut App<Self>, device: usize);
    fn open_entry(app: &mut App<Self>, index: usize);
    fn set_clipboard(app: &mut App<Self>, selection: Selection);
    fn start_rename(app: &mut App<Self>);
    fn renaming_lines(app: &mut App<Self>, width: i32) -> Option<usize>;
    fn scroll_tick(app: &mut App<Self>, now: u64);
    fn advance_viewer(app: &mut App<Self>, now: u64);
    fn place_dialog(app: &mut App<Self>);
    fn refresh_network_cursor(app: &mut App<Self>, now: u64);
    fn damage_properties(app: &mut App<Self>, id: u64);
    fn path_text_changed(app: &mut App<Self>, complete: bool);
    fn primary_click(app: &mut App<Self>, at: (i32, i32), row: Option<usize>);
    fn cancel_file_drag(app: &mut App<Self>) -> bool;
    fn terminal(app: &mut App<Self>, path: PathBuf);
    fn release_item_click(app: &mut App<Self>);
    fn set_keyboard_navigation(app: &mut App<Self>, keyboard: bool);
    fn create_popup(
        app: &App<Self>,
        builder: PopupBuilder<'_>,
        role: Role,
    ) -> (Popup, SurfaceScale);
    fn create_window(
        app: &App<Self>,
        builder: WindowBuilder<'_>,
        role: Role,
    ) -> (Window, SurfaceScale);
    fn menu_action(app: &mut App<Self>, token: u64, action: MenuAction);
    fn launch(app: &mut App<Self>, launch: Launch);
    fn sort_by(app: &mut App<Self>, column: Column);
    fn can_paste(app: &mut App<Self>) -> bool;
    fn select_created(app: &mut App<Self>);
    fn stamp_run_target(path: &Path) -> std::io::Result<Stamp>;
    fn run_file(app: &mut App<Self>, path: &Path, stamp: Stamp);
    fn paste_into(app: &mut App<Self>, folder: PathBuf);
    fn text_clipboard_key(app: &mut App<Self>, event: KeyEvent) -> bool;
    fn copy_clipboard_text(app: &mut App<Self>, value: &str) -> bool;
    fn cancel_cut(app: &mut App<Self>) -> bool;
    fn new_window(app: &mut App<Self>);
    fn spawn_window(app: &mut App<Self>, path: PathBuf);
    fn file_drag_pointer(app: &mut App<Self>, event: PointerEvent) -> bool;
    fn run_in_terminal(app: &mut App<Self>, path: &Path, stamp: Stamp);
}
