use stilra_app::{text_field, ui::grid::Step, wl::KeyEvent};

use super::super::{
    App,
    bindings::{self, Action, Binding},
    grid::Zoom,
    navigation::Direction,
};

impl App {
    pub fn key(&mut self, event: KeyEvent) {
        if self.picker_key(event) {
            return;
        }

        if self.text_clipboard_key(event) {
            return;
        }

        if let Some(root) = self.menu.as_mut() {
            let menu = if let Some(child) = root.child.as_deref_mut() {
                child
            } else {
                root
            };
            let action = if event.key == 105
                && matches!(
                    menu.data.kind,
                    super::super::menu::MenuKind::Applications | super::super::menu::MenuKind::Sort
                ) {
                stilra_app::ui::widgets::MenuAction::Close
            } else {
                menu.key(event, self.settings.hidden)
            };
            menu.damage.add(menu.area);
            let token = menu.token;
            self.menu_action(token, action);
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
            } else if self.filter.close(&mut self.list.entries) {
                self.query_changed();
            } else if !self.cancel_cut() {
                self.list.entries.clear_selection();
                self.list_changed();
            }

            return;
        }

        if self.pathbar.edit.is_some() && self.path_key(event) {
            return;
        }

        if self.filter.query.is_some() && self.filter_key(event) {
            return;
        }

        let binding = Binding::event(event);
        let action = binding.resolve(&self.settings.bindings, Action::default_binding);

        if let Some(action) = action {
            if !self.bookmark_action(action, binding) {
                self.perform(action);
            }
        } else if !self.move_cursor(event)
            && let Some(text) = typed(event)
        {
            self.filter.begin(&self.list.entries);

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
                    if self.input.sidebar_action
                        && self
                            .sidebar
                            .empty_keyboard_target(self.layout.sidebar, self.input.sidebar_cursor)
                    {
                        self.confirm_empty_trash();
                        return;
                    }

                    self.damage.add(self.layout.sidebar);

                    if let Some(path) = self.sidebar.keyboard_target(
                        self.layout.sidebar,
                        self.input.sidebar_cursor,
                        self.animation_time(),
                    ) {
                        self.navigate(path, Direction::Visit);
                    }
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
            Action::Reload => self.relative_navigation(Direction::Reload),
            Action::Home => {
                if let Some(home) = stilra_os::xdg::home() {
                    self.navigate(home, Direction::Visit);
                }
            }
            Action::EditPath => {
                self.pathbar.edit(self.navigation.history.path());
                self.damage.add(self.layout.path);
            }
            Action::Filter => {
                if self.filter.close(&mut self.list.entries) {
                    self.query_changed();
                } else {
                    self.filter.begin(&self.list.entries);
                    self.damage.add(self.layout.path);
                }
            }
            Action::Hidden => self.show_hidden(!self.settings.hidden),
            Action::All | Action::Invert => {
                self.list.entries.select_visible(action == Action::Invert);
                self.list_changed();
            }
            Action::Terminal => self.terminal(self.current().to_owned()),
            Action::Focus => {
                self.input.sidebar_action = false;
                self.input.sidebar_focused = !self.input.sidebar_focused;
                self.damage.add(self.layout.sidebar);
                self.list_changed();
            }
            Action::NewWindow => self.new_window(),
            Action::Close => self.window.closed = true,
            Action::ViewList => self.set_grid(false),
            Action::ViewGrid => self.set_grid(true),
            Action::ZoomIn => self.zoom_items(Zoom::In),
            Action::ZoomOut => self.zoom_items(Zoom::Out),
            Action::ZoomReset => self.zoom_items(Zoom::Reset),
            Action::Shortcuts => self.show_shortcuts(),
            action => self.operation_action(action),
        }
    }

    fn move_cursor(&mut self, event: KeyEvent) -> bool {
        if event.mods.alt() || event.mods.logo() {
            return false;
        }

        if self.input.sidebar_focused
            && matches!(event.sym, bindings::LEFT | bindings::RIGHT)
            && self
                .sidebar
                .empty_keyboard_target(self.layout.sidebar, self.input.sidebar_cursor)
        {
            self.input.sidebar_action = event.sym == bindings::RIGHT;
            self.damage.add(self.layout.sidebar);
            return true;
        }

        let count = self.list.entries.visible().len();
        let grid = self.settings.grid.active && !self.input.sidebar_focused;

        let page = if grid {
            self.layout
                .list
                .visible(count, self.list.scroll)
                .len()
                .max(1) as isize
        } else {
            (self.layout.list.area().height / self.layout.list.cell_height()).max(1) as isize
        };

        let shift = match event.sym {
            bindings::UP => -1,
            bindings::DOWN => 1,
            bindings::PAGE_UP => -page,
            bindings::PAGE_DOWN => page,
            bindings::HOME => isize::MIN,
            bindings::END => isize::MAX,
            bindings::LEFT | bindings::RIGHT if grid => 0,
            _ => return false,
        };

        if self.input.sidebar_focused {
            self.input.sidebar_action = false;
            self.input.sidebar_cursor = self.sidebar.keyboard_index(
                self.layout.sidebar,
                self.input.sidebar_cursor.saturating_add_signed(shift),
            );
            self.damage.add(self.layout.sidebar);
        } else if count > 0 {
            let index = self
                .list
                .cursor
                .map_or(0, |index| {
                    let step = match event.sym {
                        bindings::UP => Some(Step::Up),
                        bindings::DOWN => Some(Step::Down),
                        bindings::LEFT => Some(Step::Left),
                        bindings::RIGHT => Some(Step::Right),
                        _ => None,
                    };

                    if grid && let Some(step) = step {
                        self.layout.list.step(index, count, step)
                    } else {
                        index.saturating_add_signed(shift)
                    }
                })
                .min(count - 1);
            let range = self
                .picker
                .as_ref()
                .is_none_or(|picker| picker.mode().multiple_selection());
            self.list
                .choose(index, self.layout, false, range && event.mods.shift());
            self.list_changed();
        }

        true
    }

    fn path_key(&mut self, event: KeyEvent) -> bool {
        match event.sym {
            bindings::ENTER | bindings::TAB => self.path_submit(event.sym == bindings::TAB),
            _ => {
                if !self
                    .pathbar
                    .edit
                    .as_mut()
                    .is_some_and(|edit| text_field::key(edit, event))
                {
                    return false;
                }
            }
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
        let start = stilra_sys::time::monotonic_ns();
        self.apply_filter();
        self.list.scroll = 0;
        self.list.cursor = (!self.list.entries.visible().is_empty()).then_some(0);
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
