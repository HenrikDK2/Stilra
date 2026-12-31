//! Forwarding methods on `App<D>` for `HostOps` menu, dialog, clipboard, launch, and input callbacks.

use std::path::{Path, PathBuf};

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
use stilra_desktop_entries::Launch;

use super::Host;
use crate::{App, window::Role};

impl<D: Host> App<D> {
    #[inline]
    pub fn confirm_empty_trash(&mut self) {
        D::confirm_empty_trash(self);
    }

    #[inline]
    pub fn show_menu(&mut self, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>) {
        D::show_menu(self, kind, at, target);
    }

    #[inline]
    pub fn show_properties(&mut self, path: PathBuf) {
        D::show_properties(self, path);
    }

    #[inline]
    pub fn show_device_properties(&mut self, path: PathBuf) {
        D::show_device_properties(self, path);
    }

    #[inline]
    pub fn show_sharing(&mut self) {
        D::show_sharing(self);
    }

    #[inline]
    pub fn open_network(&mut self, address: Option<&str>) {
        D::open_network(self, address);
    }

    #[inline]
    pub fn eject_device(&mut self, device: usize) {
        D::eject_device(self, device);
    }

    #[inline]
    pub fn unmount_device(&mut self, device: usize) {
        D::unmount_device(self, device);
    }

    #[inline]
    pub fn mount_device(&mut self, device: usize) {
        D::mount_device(self, device);
    }

    #[inline]
    pub fn open_entry(&mut self, index: usize) {
        D::open_entry(self, index);
    }

    #[inline]
    pub fn set_clipboard(&mut self, selection: Selection) {
        D::set_clipboard(self, selection);
    }

    #[inline]
    pub fn start_rename(&mut self) {
        D::start_rename(self);
    }

    #[inline]
    pub fn renaming_lines(&mut self, width: i32) -> Option<usize> {
        D::renaming_lines(self, width)
    }

    #[inline]
    pub fn scroll_tick(&mut self, now: u64) {
        D::scroll_tick(self, now);
    }

    #[inline]
    pub fn advance_viewer(&mut self, now: u64) {
        D::advance_viewer(self, now);
    }

    #[inline]
    pub fn place_dialog(&mut self) {
        D::place_dialog(self);
    }

    #[inline]
    pub fn refresh_network_cursor(&mut self, now: u64) {
        D::refresh_network_cursor(self, now);
    }

    #[inline]
    pub fn damage_properties(&mut self, id: u64) {
        D::damage_properties(self, id);
    }

    #[inline]
    pub fn path_text_changed(&mut self, complete: bool) {
        D::path_text_changed(self, complete);
    }

    #[inline]
    pub fn primary_click(&mut self, at: (i32, i32), row: Option<usize>) {
        D::primary_click(self, at, row);
    }

    #[inline]
    pub fn cancel_file_drag(&mut self) -> bool {
        D::cancel_file_drag(self)
    }

    #[inline]
    pub fn terminal(&mut self, path: PathBuf) {
        D::terminal(self, path);
    }

    #[inline]
    pub fn release_item_click(&mut self) {
        D::release_item_click(self);
    }

    #[inline]
    pub fn set_keyboard_navigation(&mut self, keyboard: bool) {
        D::set_keyboard_navigation(self, keyboard);
    }

    #[inline]
    pub fn create_popup(&self, builder: PopupBuilder<'_>, role: Role) -> (Popup, SurfaceScale) {
        D::create_popup(self, builder, role)
    }

    #[inline]
    pub fn create_window(&self, builder: WindowBuilder<'_>, role: Role) -> (Window, SurfaceScale) {
        D::create_window(self, builder, role)
    }

    #[inline]
    pub fn menu_action(&mut self, token: u64, action: MenuAction) {
        D::menu_action(self, token, action);
    }

    #[inline]
    pub fn launch(&mut self, launch: Launch) {
        D::launch(self, launch);
    }

    #[inline]
    pub fn sort_by(&mut self, column: Column) {
        D::sort_by(self, column);
    }

    #[inline]
    pub fn can_paste(&mut self) -> bool {
        D::can_paste(self)
    }

    #[inline]
    pub fn select_created(&mut self) {
        D::select_created(self);
    }

    #[inline]
    pub fn stamp_run_target(path: &Path) -> std::io::Result<Stamp> {
        D::stamp_run_target(path)
    }

    #[inline]
    pub fn run_file(&mut self, path: &Path, stamp: Stamp) {
        D::run_file(self, path, stamp);
    }

    #[inline]
    pub fn paste_into(&mut self, folder: PathBuf) {
        D::paste_into(self, folder);
    }

    #[inline]
    pub fn text_clipboard_key(&mut self, event: KeyEvent) -> bool {
        D::text_clipboard_key(self, event)
    }

    #[inline]
    pub fn copy_clipboard_text(&mut self, value: &str) -> bool {
        D::copy_clipboard_text(self, value)
    }

    #[inline]
    pub fn cancel_cut(&mut self) -> bool {
        D::cancel_cut(self)
    }

    #[inline]
    pub fn new_window(&mut self) {
        D::new_window(self);
    }

    #[inline]
    pub fn spawn_window(&mut self, path: PathBuf) {
        D::spawn_window(self, path);
    }

    #[inline]
    pub fn file_drag_pointer(&mut self, event: PointerEvent) -> bool {
        D::file_drag_pointer(self, event)
    }

    #[inline]
    pub fn run_in_terminal(&mut self, path: &Path, stamp: Stamp) {
        D::run_in_terminal(self, path, stamp);
    }
}
