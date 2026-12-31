use files_app_nav::prelude::*;
use files_app_state::{App, Host};
use files_menu::bindings;
use files_view::list::List;
use stilra_app::{ui::grid::Step, wl::KeyEvent};

use super::item_click::ItemClickImpl;

pub trait FocusImpl {
    fn perform_focus(&mut self, prev: bool);
    fn set_keyboard_navigation(&mut self, keyboard: bool);
    fn move_cursor(&mut self, event: KeyEvent) -> bool;
    fn damage_focus_ring(&mut self);
}

impl<D: Host> FocusImpl for App<D> {
    fn perform_focus(&mut self, prev: bool) {
        self.input.sidebar_action = false;

        if self.pathbar.edit.take().is_some() {
            self.input.sidebar_focused = prev;
        } else if self.input.sidebar_focused {
            self.input.sidebar_focused = false;

            if !prev {
                self.pathbar.edit(self.navigation.history.path());
            }
        } else {
            if prev {
                self.pathbar.edit(self.navigation.history.path());
            } else {
                self.input.sidebar_focused = true;
            }
        }

        if !self.input.sidebar_focused
            && self.pathbar.edit.is_none()
            && self.list.cursor.is_none()
            && !self.list.entries.visible().is_empty()
        {
            self.list.cursor = Some(0);
            self.list
                .reveal(0, self.layout, stilra_sys::time::monotonic_ns());
        }

        if self.input.sidebar_focused {
            self.reveal_sidebar_focus();
        }
        self.damage.add(self.layout.sidebar);
        self.damage.add(self.layout.path);
        self.list_changed();
    }

    fn set_keyboard_navigation(&mut self, keyboard: bool) {
        let mode = if keyboard {
            super::Navigation::Keyboard
        } else {
            super::Navigation::Pointer
        };

        if self.input.navigation != mode {
            // Only one of the two modes shows the ring, and only that call finds it.
            self.damage_focus_ring();
            self.input.navigation = mode;
            self.damage_focus_ring();
        }
    }

    fn damage_focus_ring(&mut self) {
        if !self.input.keyboard_navigation() {
            return;
        }

        if self.input.sidebar_focused {
            self.damage.add(self.layout.sidebar);
        } else if let Some(index) = self.list_focus() {
            self.damage_item(index);
        }
    }

    fn move_cursor(&mut self, event: KeyEvent) -> bool {
        if event.mods.alt() || event.mods.logo() {
            return false;
        }

        if self.move_sidebar_action(event.sym) {
            return true;
        }

        let count = self.list.entries.visible().len();
        let grid = self.settings.grid.active && !self.input.sidebar_focused;

        let page = if self.input.sidebar_focused {
            (self.layout.sidebar.height / files_sidebar::ROW_HEIGHT).max(1) as isize
        } else if grid {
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
            self.input.sidebar_cursor = self.input.sidebar_cursor.saturating_add_signed(shift);
            self.reveal_sidebar_focus();
        } else if count > 0 {
            let base = self.list.cursor.unwrap_or_else(|| match event.sym {
                bindings::END => count - 1,
                _ => 0,
            });

            let step = match event.sym {
                bindings::UP => Some(Step::Up),
                bindings::DOWN => Some(Step::Down),
                bindings::LEFT => Some(Step::Left),
                bindings::RIGHT => Some(Step::Right),
                _ => None,
            };

            let index = if grid && let Some(step) = step {
                self.layout.list.step(base, count, step)
            } else {
                match event.sym {
                    bindings::HOME => 0,
                    bindings::END => count - 1,
                    _ => base.saturating_add_signed(shift),
                }
            }
            .min(count - 1);

            if event.mods.ctrl() {
                self.list.cursor = Some(index);
                self.list
                    .reveal(index, self.layout, stilra_sys::time::monotonic_ns());
            } else {
                let range = event.mods.shift()
                    && self
                        .picker
                        .as_ref()
                        .is_none_or(|picker| picker.mode().multiple_selection());
                self.list.choose(index, self.layout, false, range);
            }

            self.list_changed();
        }

        true
    }
}

pub(super) fn toggle_list_cursor(list: &mut List, multiple: bool) -> bool {
    let Some(index) = list.cursor else {
        return false;
    };

    let Some(&id) = list.entries.visible().get(index) else {
        return false;
    };

    list.entries.select(id, multiple);
    list.anchor = Some(index);

    true
}
