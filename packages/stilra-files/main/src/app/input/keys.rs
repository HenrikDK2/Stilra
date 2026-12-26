use stilra_app::{text_field, wl::KeyEvent};

use super::super::{
    App,
    bindings::{self, Action, Binding},
    grid::Zoom,
    navigation::Direction,
};

impl App {
    pub fn key(&mut self, event: KeyEvent) {
        self.cancel_menu_probe();
        if self.network_key(event) {
            return;
        }

        if self.cancel_marquee() && event.sym == bindings::ESC {
            return;
        }

        if self.picker_key(event) {
            return;
        }

        if self.text_clipboard_key(event) {
            return;
        }

        if self.menu_key(event) {
            return;
        }

        if self.pending_menu.is_some() {
            self.hide_menu();
        }

        if self.flash_key(event) || self.operation_key(event) {
            return;
        }

        if self.bookmark_edit_key(event) {
            return;
        }

        if event.sym == bindings::ESC {
            if self.pathbar.edit.take().is_some() {
                self.damage.add(self.layout.path);
                self.list_changed();
            } else if self.close_filter() {
                self.query_changed();
            } else if !self.cancel_cut() {
                self.list.entries.clear_selection();
                self.list_changed();
            }

            return;
        }

        let binding = Binding::event(event);
        let overrides = &self.settings.bindings;
        let action = binding.resolve(overrides, Action::default_binding);

        if self.pathbar.edit.is_some() {
            if let Some(action @ (Action::Focus | Action::FocusPrev)) = action {
                if binding.parts() == (stilra_app::keymap::NONE, bindings::TAB)
                    && !overrides.iter().any(|(key, _)| *key == binding)
                    && self.pathbar.can_complete(self.current())
                {
                    self.path_submit(true);
                } else {
                    self.perform(action);
                }
                return;
            }

            if self.path_key(event) {
                return;
            }
        }

        let deleting_result = self.search.active()
            && matches!(action, Some(Action::Trash | Action::Delete))
            && self.list.entries.selection().next().is_some();
        if self.filter.query.is_some() && !deleting_result && self.filter_key(event) {
            return;
        }

        if event.mods.ctrl()
            && !event.mods.alt()
            && !event.mods.logo()
            && event.sym == u32::from(b' ')
            && self.pathbar.edit.is_none()
            && self.filter.query.is_none()
            && !self.input.sidebar_focused
        {
            let multi = self
                .picker
                .as_ref()
                .is_none_or(|picker| picker.mode().multiple_selection());

            if super::focus::toggle_list_cursor(&mut self.list, multi) {
                self.list_changed();
            }

            return;
        }

        if let Some(action) = action {
            if !self.bookmark_action(action, binding) {
                self.perform(action);
            }
        } else if !self.move_cursor(event)
            && let Some(text) = typed(event)
        {
            self.begin_filter();

            if let Some(query) = self.filter.query.as_mut() {
                query.insert(text);
            }

            self.query_changed();
        }
    }

    pub(super) fn perform(&mut self, action: Action) {
        if let Some(picker) = &self.picker
            && !matches!(
                action,
                Action::Open
                    | Action::Back
                    | Action::Forward
                    | Action::Parent
                    | Action::Reload
                    | Action::Home
                    | Action::EditPath
                    | Action::Filter
                    | Action::Hidden
                    | Action::Focus
                    | Action::FocusPrev
                    | Action::Close
                    | Action::ViewList
                    | Action::ViewGrid
                    | Action::ZoomIn
                    | Action::ZoomOut
                    | Action::ZoomReset
            )
            && !(matches!(action, Action::All) && picker.mode().multiple_selection())
        {
            return;
        }

        match action {
            Action::Open => {
                if self.input.sidebar_focused {
                    self.activate_sidebar_focus();
                } else if let Some(index) = self.list.cursor {
                    self.open_row(index);
                }
            }
            Action::Back => self.relative_navigation(Direction::Back),
            Action::Properties => {
                let paths = self.selected_paths();

                if paths.is_empty() {
                    let fallback = self
                        .list
                        .cursor
                        .and_then(|row| self.row_path(row))
                        .map_or_else(|| self.current().to_owned(), |(path, _)| path);
                    self.show_properties(fallback);
                } else {
                    self.show_selection_properties(paths);
                }
            }
            Action::Forward => self.relative_navigation(Direction::Forward),
            Action::Parent => self.relative_navigation(Direction::Visit),
            Action::Reload => {
                let current = self.current().to_owned();
                self.navigation.size_cache.forget(&current);
                self.relative_navigation(Direction::Reload);
            }
            Action::Home => {
                if let Some(home) = stilra_os::xdg::home() {
                    self.navigate(home, Direction::Visit);
                }
            }
            Action::EditPath => {
                self.clear_sidebar_focus();
                self.pathbar.edit(self.navigation.history.path());
                self.damage.add(self.layout.path);
                self.list_changed();
            }
            Action::Filter => {
                if self.close_filter() {
                    self.query_changed();
                } else {
                    self.begin_filter();
                    self.damage.add(self.layout.path);
                    self.list_changed();
                }
            }
            Action::Hidden => self.show_hidden(!self.settings.hidden),
            Action::All | Action::Invert => {
                self.list.entries.select_visible(action == Action::Invert);
                self.list_changed();
            }
            Action::Terminal => self.terminal(self.current().to_owned()),
            Action::Focus => self.perform_focus(false),
            Action::FocusPrev => self.perform_focus(true),
            Action::NewWindow => self.new_window(),
            Action::Close => self.window.closed = true,
            Action::ViewList => self.set_grid(false),
            Action::ViewGrid => self.set_grid(true),
            Action::ZoomIn => self.zoom_items(Zoom::In),
            Action::ZoomOut => self.zoom_items(Zoom::Out),
            Action::ZoomReset => self.zoom_items(Zoom::Reset),
            action => self.operation_action(action),
        }
    }

    fn path_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.pathbar.edit.as_mut() else {
            return false;
        };

        match path_key_action(edit, event) {
            PathKeyAction::Submit => self.path_submit(false),
            PathKeyAction::Edited => self.pathbar.invalidate_completion(),
            PathKeyAction::Pass => return false,
        }

        self.damage.add(self.layout.path);

        true
    }

    fn filter_key(&mut self, event: KeyEvent) -> bool {
        let Some(query) = self.filter.query.as_mut() else {
            return false;
        };

        if !text_field::key(query, event) {
            return false;
        }

        match event.sym {
            bindings::HOME | bindings::END | bindings::LEFT | bindings::RIGHT => {
                self.damage.add(self.layout.path);
            }
            _ => self.query_changed(),
        }

        true
    }

    fn query_changed(&mut self) {
        if self.filter.query.is_some() && !self.filter.text_changed() {
            self.damage.add(self.layout.path);
            return;
        }
        let start = stilra_sys::time::monotonic_ns();
        if self.picker.is_none() && !self.ops.picking_folder() {
            if self.filter.query.is_some() {
                self.clear_sidebar_focus();
            }

            self.start_path_search(false);
            if !self.search.active() {
                self.apply_filter();
            }
        } else if self.filter.query.is_some() {
            self.clear_sidebar_focus();
            self.apply_filter_preserving(Default::default());
            self.list.scroll = 0;
            self.list.cursor = (!self.list.entries.visible().is_empty()).then_some(0);
        } else {
            self.apply_filter_preserving(self.filter.original_focus);
            self.list.scroll = self
                .list
                .cursor
                .map_or(0, |row| self.layout.list.reveal(row, 0));
        }
        self.damage.add(self.layout.path);
        self.list_changed();
        self.trace.emit(format_args!(
            "files-filter n={} ns={}",
            self.list.entries.visible().len(),
            stilra_sys::time::monotonic_ns() - start
        ));
    }

    pub(in crate::app) fn path_text_changed(&mut self, editing_path: bool) {
        if editing_path {
            self.pathbar.invalidate_completion();
            self.damage.add(self.layout.path);
        } else {
            self.query_changed();
        }
    }
}

fn typed(event: KeyEvent) -> Option<char> {
    (!event.mods.ctrl() && !event.mods.alt() && !event.mods.logo())
        .then_some(event.text)
        .flatten()
        .filter(|character| !character.is_control())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathKeyAction {
    Submit,
    Edited,
    Pass,
}

pub(super) fn path_key_action(
    edit: &mut stilra_app::ui::TextEdit,
    event: KeyEvent,
) -> PathKeyAction {
    if matches!(event.sym, bindings::TAB | bindings::ISO_LEFT_TAB) {
        PathKeyAction::Pass
    } else if event.sym == bindings::ENTER && !event.mods.alt() && !event.mods.logo() {
        PathKeyAction::Submit
    } else if text_field::key(edit, event) {
        PathKeyAction::Edited
    } else {
        PathKeyAction::Pass
    }
}
