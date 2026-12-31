//! Static `files_app_state::host::HostOps` implementation for `stilra-files::app::App`.

use std::path::{Path, PathBuf};

use files_app_input::prelude::*;
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::{App as StateApp, host::HostOps, window::Role};
use files_core::Column;
use files_menu::MenuKind;
use files_ops::fileops::{Stamp, clipboard::Selection};
use stilra_app::{
    ui::widgets::MenuAction,
    wl::{
        KeyEvent, PointerEvent, Popup, SurfaceScale, Window,
        xdg::{PopupBuilder, WindowBuilder},
    },
};
use stilra_desktop::Launch;

use crate::app::{
    App,
    ops_ui::clipboard::{
        ClipboardImpl,
        wayland::{WaylandClipboardImpl, drag::DragImpl, text::TextClipboardImpl},
    },
    services::{self, launch::LaunchImpl},
};

impl HostOps for App {
    #[inline]
    fn confirm_empty_trash(app: &mut StateApp<Self>) {
        OpsDialogImpl::confirm_empty_trash(app);
    }

    #[inline]
    fn show_menu(
        app: &mut StateApp<Self>,
        kind: MenuKind,
        at: (i32, i32),
        target: Option<PathBuf>,
    ) {
        InputImpl::show_menu(app, kind, at, target);
    }

    #[inline]
    fn show_properties(app: &mut StateApp<Self>, path: PathBuf) {
        PropertiesImpl::show_properties(app, path);
    }

    #[inline]
    fn show_device_properties(app: &mut StateApp<Self>, path: PathBuf) {
        PropertiesImpl::show_device_properties(app, path);
    }

    #[inline]
    fn show_sharing(app: &mut StateApp<Self>) {
        SharingImpl::open_sharing(app, app.current().to_owned());
    }

    #[inline]
    fn open_network(app: &mut StateApp<Self>, address: Option<&str>) {
        NetworkBrowseImpl::open_network(app, address);
    }

    #[inline]
    fn eject_device(_app: &mut StateApp<Self>, _device: usize) {}

    #[inline]
    fn unmount_device(_app: &mut StateApp<Self>, _device: usize) {}

    #[inline]
    fn mount_device(_app: &mut StateApp<Self>, _device: usize) {}

    #[inline]
    fn open_entry(app: &mut StateApp<Self>, index: usize) {
        InputImpl::open_row(app, index);
    }

    #[inline]
    fn set_clipboard(app: &mut StateApp<Self>, selection: Selection) {
        WaylandClipboardImpl::set_clipboard(app, selection);
    }

    #[inline]
    fn start_rename(app: &mut StateApp<Self>) {
        NamesImpl::begin_rename(app);
    }

    #[inline]
    fn renaming_lines(app: &mut StateApp<Self>, width: i32) -> Option<usize> {
        NamesImpl::renaming_lines(app, width)
    }

    #[inline]
    fn scroll_tick(app: &mut StateApp<Self>, now: u64) {
        ScrollingImpl::scroll_tick(app, now);
    }

    #[inline]
    fn advance_viewer(app: &mut StateApp<Self>, now: u64) {
        ViewerImpl::advance_viewer(app, now);
    }

    #[inline]
    fn place_dialog(app: &mut StateApp<Self>) {
        DialogMoveImpl::place_dialog(app);
    }

    #[inline]
    fn refresh_network_cursor(app: &mut StateApp<Self>, now: u64) {
        NetworkPointerImpl::refresh_network_cursor(app, now);
    }

    #[inline]
    fn damage_properties(app: &mut StateApp<Self>, id: u64) {
        PropertiesImpl::damage_properties(app, id);
    }

    #[inline]
    fn path_text_changed(app: &mut StateApp<Self>, complete: bool) {
        KeysTextImpl::path_text_changed(app, complete);
    }

    #[inline]
    fn primary_click(app: &mut StateApp<Self>, at: (i32, i32), row: Option<usize>) {
        PointerImpl::primary_click(app, at, row);
    }

    #[inline]
    fn cancel_file_drag(app: &mut StateApp<Self>) -> bool {
        DragImpl::cancel_file_drag(app)
    }

    #[inline]
    fn terminal(app: &mut StateApp<Self>, path: PathBuf) {
        LaunchImpl::terminal(app, path);
    }

    #[inline]
    fn release_item_click(app: &mut StateApp<Self>) {
        ItemClickImpl::release_item_click(app);
    }

    #[inline]
    fn set_keyboard_navigation(app: &mut StateApp<Self>, keyboard: bool) {
        FocusImpl::set_keyboard_navigation(app, keyboard);
    }

    #[inline]
    fn create_popup(
        app: &StateApp<Self>,
        builder: PopupBuilder<'_>,
        role: Role,
    ) -> (Popup, SurfaceScale) {
        app.window.shell.popup(builder, role)
    }

    #[inline]
    fn create_window(
        app: &StateApp<Self>,
        builder: WindowBuilder<'_>,
        role: Role,
    ) -> (Window, SurfaceScale) {
        app.window.shell.window(builder, role)
    }

    #[inline]
    fn menu_action(app: &mut StateApp<Self>, token: u64, action: MenuAction) {
        InputImpl::menu_action(app, token, action);
    }

    #[inline]
    fn launch(app: &mut StateApp<Self>, launch: Launch) {
        LaunchImpl::launch(app, launch);
    }

    #[inline]
    fn sort_by(app: &mut StateApp<Self>, column: Column) {
        InputImpl::sort_by(app, column);
    }

    #[inline]
    fn can_paste(app: &mut StateApp<Self>) -> bool {
        ClipboardImpl::can_paste(app)
    }

    #[inline]
    fn select_created(app: &mut StateApp<Self>) {
        MetadataImpl::select_created(app);
    }

    #[inline]
    fn stamp_run_target(path: &Path) -> std::io::Result<Stamp> {
        services::launch::stamp_run_target(path)
    }

    #[inline]
    fn run_file(app: &mut StateApp<Self>, path: &Path, stamp: Stamp) {
        LaunchImpl::run_file(app, path, stamp);
    }

    #[inline]
    fn paste_into(app: &mut StateApp<Self>, folder: PathBuf) {
        ClipboardImpl::paste_into(app, folder);
    }

    #[inline]
    fn text_clipboard_key(app: &mut StateApp<Self>, event: KeyEvent) -> bool {
        TextClipboardImpl::text_clipboard_key(app, event)
    }

    #[inline]
    fn copy_clipboard_text(app: &mut StateApp<Self>, value: &str) -> bool {
        TextClipboardImpl::copy_clipboard_text(app, value)
    }

    #[inline]
    fn cancel_cut(app: &mut StateApp<Self>) -> bool {
        ClipboardImpl::cancel_cut(app)
    }

    #[inline]
    fn new_window(app: &mut StateApp<Self>) {
        LaunchImpl::new_window(app);
    }

    #[inline]
    fn spawn_window(app: &mut StateApp<Self>, path: PathBuf) {
        LaunchImpl::spawn_window(app, path);
    }

    #[inline]
    fn file_drag_pointer(app: &mut StateApp<Self>, event: PointerEvent) -> bool {
        DragImpl::file_drag_pointer(app, event)
    }

    #[inline]
    fn run_in_terminal(app: &mut StateApp<Self>, path: &Path, stamp: Stamp) {
        LaunchImpl::run_in_terminal(app, path, stamp);
    }
}
