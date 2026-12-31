use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
pub mod details;
pub mod dialog_move;
pub mod feedback;
pub mod focus;
pub mod focus_loss;
pub mod item_click;
pub mod keys;
pub mod marquee;
pub mod modal;
pub mod pointer;
pub mod scrolling;
pub mod sidebar_grip;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

pub use files_app_state::input::{Input, Navigation, paint_header};
use files_app_state::{App, Host};
use files_core::{Column, Kind};
use files_menu::{Command, MenuKind, bindings::Action};
use files_navigation::Direction;
use files_ops::{lanes::Priority, loader::Task};
use stilra_app::{ui::widgets::MenuAction, wl::PointerEvent};

use crate::{network::sharing::SharingImpl, picker::input::PickerInputImpl};

pub trait InputImpl {
    fn open_row(&mut self, index: usize);
    fn open_file(&mut self, path: PathBuf);
    fn list_changed(&mut self);
    fn sort_by(&mut self, column: Column);
    fn show_hidden(&mut self, hidden: bool);
    fn show_menu(&mut self, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>);
    fn hide_menu(&mut self);
    fn popup_pointer(&mut self, token: u64, event: PointerEvent);
    fn menu_action(&mut self, token: u64, action: MenuAction);
}

impl<D: Host> InputImpl for App<D> {
    fn open_row(&mut self, index: usize) {
        if let Some((path, kind)) = self.row_path(index) {
            match kind {
                Kind::Directory => self.navigate(path, Direction::Visit),
                Kind::Link => {
                    self.lanes.load(
                        self.row_generation(),
                        self.mounts.device(&path),
                        Priority::Visible,
                        Task::LinkTarget(path),
                    );
                }
                _ => self.open_file(path),
            }
        }
    }

    fn open_file(&mut self, path: PathBuf) {
        if self.picker.is_some() {
            self.confirm_picker(Some(path));
            return;
        }

        self.probe_file_action(path, files_dialogs::ArchiveIntent::Open);
    }

    fn list_changed(&mut self) {
        self.damage.add(self.layout.list.area());
        self.damage.add(self.layout.footer);
    }

    fn sort_by(&mut self, column: Column) {
        let sort = &mut self.settings.sort;
        sort.descending = sort.column == column && !sort.descending;
        sort.column = column;
        self.navigation.size_settled = false;

        let value = match (column, sort.descending) {
            (Column::Name, false) => "name",
            (Column::Name, true) => "name desc",
            (Column::Size, false) => "size",
            (Column::Size, true) => "size desc",
            (Column::Modified, false) => "modified",
            (Column::Modified, true) => "modified desc",
            (Column::Type, false) => "type",
            (Column::Type, true) => "type desc",
        };

        self.instance.remember("sort", value);
        if self.search.active() {
            self.search.sort = Some(self.settings.sort);
        }

        self.apply_filter();
        self.damage.add(self.layout.columns);
        self.list_changed();
    }

    fn show_menu(&mut self, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>) {
        self.hide_menu();
        // Folder and background menus also need the installed editors.
        let target = target
            .or_else(|| matches!(kind, MenuKind::Empty { .. }).then(|| self.current().to_owned()));

        if let Some(path) = target.as_ref().filter(|_| {
            matches!(
                kind,
                MenuKind::Context { .. }
                    | MenuKind::Archive { .. }
                    | MenuKind::Folder { .. }
                    | MenuKind::Empty { .. }
            )
        }) {
            let token = crate::app::next_token();

            if self.load_choices(
                token,
                path.clone(),
                files_ops::loader::ApplicationIntent::Menu,
            ) {
                self.pending_menu = Some(files_menu::PendingMenu {
                    kind,
                    at,
                    token,
                    generation: self.navigation.generation,
                    serial: self.seat.serial(),
                });
                return;
            }
        }

        self.menu = Some(files_app_ops::menu::new_popup_menu(
            self, kind, at, target, None,
        ));
    }

    fn hide_menu(&mut self) {
        self.cancel_menu_probe();
        self.menu = None;

        if let Some(pending) = self.pending_menu.take() {
            self.lanes.cancel(pending.token);
        }
    }

    fn popup_pointer(&mut self, token: u64, event: PointerEvent) {
        let Some(menu) = self.menu.as_mut().and_then(|menu| menu.for_token(token)) else {
            return;
        };

        let mut text = false;

        if let Some(edit) = menu.open_with.active_edit() {
            let handled = stilra_app::text_field::pointer(edit, &mut self.text, event);
            text = event
                .position()
                .is_some_and(|(x, y)| edit.pointer_over(x as i32, y as i32));
            if handled {
                menu.damage.add(menu.area);
            }
        }

        let (hit, activate) = menu.pointer(
            if text { PointerEvent::Leave } else { event },
            self.settings.hidden,
        );

        if event.position().is_some() {
            let hit = if text {
                stilra_app::ui::interact::PointerHit::Text
            } else {
                hit
            };
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                stilra_app::pointer::shape(hit),
            );
        }

        if activate && let Some((x, y)) = event.position() {
            let action = menu.click(x as i32, y as i32, self.settings.hidden);
            menu.damage.add(menu.area);
            self.menu_action(token, action);
        }

        self.track_submenu(token, event.position());
    }

    fn menu_action(&mut self, token: u64, action: MenuAction) {
        let child = self.menu.as_ref().is_some_and(|menu| menu.token != token);

        if child {
            self.child_menu_action(action);
            return;
        }

        if self.choose_application(action) {
            return;
        }

        if matches!(action, MenuAction::Keep | MenuAction::Redraw) {
            return;
        }

        let command = self
            .menu
            .as_ref()
            .and_then(|menu| menu.data.command(action, self.settings.hidden));

        if let Some(Command::OpenWith(_) | Command::Editors(_) | Command::SortMenu) = command {
            self.show_submenu(command, action, false);
            return;
        }

        self.hide_menu();

        match command {
            Some(Command::NewWindow) => self.new_window(),
            Some(Command::Hidden(hidden)) => self.show_hidden(hidden),
            Some(Command::SortMenu | Command::OpenWith(_) | Command::Editors(_)) => {}
            Some(Command::Sort(column)) => self.sort_by(column),
            Some(Command::Terminal(path)) => {
                self.terminal(path.unwrap_or_else(|| self.current().to_owned()))
            }
            Some(Command::Open(path)) => {
                if let Some(row) = self.list.cursor
                    && self
                        .row_path(row)
                        .is_some_and(|(candidate, _)| candidate == path)
                {
                    self.open_row(row);
                } else {
                    self.navigate(path, Direction::Visit);
                }
            }
            Some(Command::Run(path)) => self.confirm_run(path),
            Some(Command::RunInTerminal(path, stamp)) => self.run_in_terminal(&path, stamp),
            Some(Command::Custom(action, path, folder)) => self.run_custom(&action, path, folder),
            Some(Command::Launch(app, path)) => self.launch_file(&app, &path),
            Some(Command::Operation(Action::Bookmark)) => self.bookmark_current(),
            Some(Command::Operation(action)) => self.operation_action(action),
            Some(Command::EmptyTrash) => self.confirm_empty_trash(),
            Some(Command::PasteInto(path)) => self.paste_into(path),
            Some(Command::Extract(path, destination)) => self.begin_extract(path, destination),
            Some(Command::Share(path)) => self.open_sharing(path),
            Some(Command::Compress(path)) => self.begin_compress(path),
            Some(Command::Flash(path)) => self.start_flash(path),
            Some(Command::Bookmark(action, path)) => self.bookmark_menu(action, path),
            Some(Command::Properties(path)) => self.show_context_properties(path),
            Some(Command::DeviceProperties(path)) => self.show_device_properties(path),
            None => {}
        }
    }

    fn show_hidden(&mut self, hidden: bool) {
        self.settings.hidden = hidden;
        if self.search.active() {
            let focus = files_view::filter::Focus::capture(&self.list);
            if !hidden {
                self.list
                    .entries
                    .hide_search_dot_entries(self.navigation.history.path());
            }

            self.start_path_search(true);
            focus.restore(&mut self.list);
        }

        self.instance
            .remember("hidden", if hidden { "yes" } else { "no" });
        self.apply_filter();
        self.list_changed();
    }
}
