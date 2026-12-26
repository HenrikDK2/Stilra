mod details;
mod dialog_move;
mod enabled;
mod feedback;
mod focus;
mod header;
pub(super) use header::paint_header;
mod focus_loss;
mod item_click;
mod keys;
mod marquee;
mod modal;
mod pointer;
mod scrolling;
mod sidebar_grip;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use files_core::{Column, Kind};
use files_ops::{lanes::Priority, loader::Task};
use stilra_app::{
    ui::widgets::MenuAction,
    wl::{KeyMods, PointerEvent},
};

use super::{
    App,
    bindings::Action,
    menu::{Command, MenuKind, PopupMenu},
    navigation::Direction,
};

#[derive(Default, PartialEq)]
pub(super) enum Navigation {
    #[default]
    Pointer,
    Keyboard,
}

#[derive(Default)]
pub(super) struct Input {
    dialog: dialog_move::Movement,
    pub mods: KeyMods,
    pub(super) at: (i32, i32),
    pub(super) last_click: Option<(files_core::EntryId, u64, u32)>,
    header_click: Option<u32>,
    details_gesture: Option<details::Gesture>,
    pub(super) sidebar_drag: Option<f64>,
    pub(super) divider_active: Option<usize>,
    marquee: Option<marquee::Marquee>,
    pub(super) sidebar_focused: bool,
    pub(super) sidebar_cursor: usize,
    pub(super) sidebar_action: bool,
    pub(super) scroll_feed: stilra_app::ScrollFeed,
    pub keyboard_active: bool,
    navigation: Navigation,
    pub(super) header_feedback: feedback::HeaderFeedback,
}

impl Input {
    pub(super) fn keyboard_navigation(&self) -> bool {
        self.keyboard_active && self.navigation == Navigation::Keyboard
    }

    pub(super) fn position(&self) -> (i32, i32) {
        self.at
    }

    pub(super) fn take_double_click(
        &mut self,
        id: files_core::EntryId,
        generation: u64,
        now: u32,
        within_threshold: impl FnOnce(u32, u32) -> bool,
    ) -> bool {
        self.last_click
            .take()
            .is_some_and(|(previous, prev_gen, time)| {
                previous == id && prev_gen == generation && within_threshold(time, now)
            })
    }
}

impl App {
    pub(super) fn animation_time(&self) -> Option<u64> {
        (self.settings.animations == super::theme::Animations::On)
            .then(stilra_sys::time::monotonic_ns)
    }

    pub(super) fn row_path(&self, index: usize) -> Option<(PathBuf, Kind)> {
        let entries = &self.list.entries;
        let id = *entries.visible().get(index)?;

        Some((entries.path(self.current(), id)?, entries.kind(id)?))
    }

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

    pub fn open_file(&mut self, path: PathBuf) {
        if self.picker.is_some() {
            self.confirm_picker(Some(path));
            return;
        }

        self.probe_file_action(path, super::ops_ui::ArchiveIntent::Open);
    }

    pub(super) fn list_changed(&mut self) {
        self.damage.add(self.layout.list.area());
        self.damage.add(self.layout.footer);
    }

    pub(super) fn sort_by(&mut self, column: Column) {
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

    pub(super) fn show_menu(&mut self, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>) {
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
                self.pending_menu = Some(super::menu::PendingMenu {
                    kind,
                    at,
                    token,
                    generation: self.navigation.generation,
                    serial: self.seat.serial(),
                });
                return;
            }
        }

        self.menu = Some(PopupMenu::new(self, kind, at, target, None));
    }

    pub(super) fn hide_menu(&mut self) {
        self.cancel_menu_probe();
        self.menu = None;

        if let Some(pending) = self.pending_menu.take() {
            self.lanes.cancel(pending.token);
        }
    }

    pub fn popup_pointer(&mut self, token: u64, event: PointerEvent) {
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

    pub(in crate::app) fn menu_action(&mut self, token: u64, action: MenuAction) {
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
            let focus = super::filter::Focus::capture(&self.list);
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
