use super::{Kind, MenuAction, MenuInput, RailAction, Screen};
use crate::dashboard::popup::Detail;
use stilra_input::keys::{KEY_ESC, KEY_LEFT};
use stilra_wlclient::monotonic_ns;

impl Screen {
    /// Closes the menu when its tile is gone or replaced; call after the rail changes.
    pub fn check_app_menu(&mut self) {
        let Some(menu) = &self.app_menu else { return };

        let same = if let Some((id, _)) = menu.tray {
            self.rail
                .as_ref()
                .and_then(|rail| rail.widgets.get(menu.widget))
                .is_some_and(|widget| widget.kind == Kind::Tray(id))
        } else if let Some(key) = &menu.key {
            self.rail
                .as_ref()
                .and_then(|rail| rail.app_at(menu.widget))
                .is_some_and(|app| app.key == *key)
        } else {
            self.is_clock(menu.widget)
        };

        if !same {
            self.close_app_menu();
        }
    }

    pub fn close_app_menu(&mut self) {
        if matches!(self.detail, Some(Detail::AppMenu(_))) {
            self.detail = None;
        }

        if let Some(menu) = self.app_menu.take()
            && menu.restore_focus
            && self.is_clock(menu.widget)
        {
            self.focus_rail(Some(menu.widget));
        }
    }

    /// Runs the menu row `row` when enabled, then closes the menu.
    pub fn run_menu_row(&mut self, row: usize) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        // Hover already opened, or is opening, this row's page.
        if menu.stack.shows(row) {
            return;
        }

        if let Some(index) = menu.stack.close_over() {
            menu.parent_rows.truncate(index + 1);
            menu.rows = menu.parent_rows.pop().unwrap_or_default();

            if let Some((_, parents)) = menu.tray.as_mut() {
                parents.truncate(index);
            }
        }

        let Some(item) = menu.rows.get(row).filter(|item| item.enabled) else {
            return;
        };

        if let MenuAction::Tray(action) = item.action {
            menu.stack.opening =
                matches!(action, crate::rail::tray::MenuAction::Page(_, Some(_))).then_some(row);
            self.tray
                .commands
                .push(crate::rail::tray::Command::Menu(action));

            if matches!(action, crate::rail::tray::MenuAction::Click(..)) {
                self.close_app_menu();
            }

            return;
        }

        let page = matches!(item.action, MenuAction::TrayPage(_));
        self.rail_actions
            .push(RailAction::Menu(item.action.clone()));

        if !page {
            self.close_app_menu();
        }
    }

    /// Pointer over the menu popup at popup coordinates `position`.
    pub fn hover_app_menu(&mut self, position: Option<(f64, f64)>) {
        let Some(popup) = &mut self.popup else { return };
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let position = position.map(|(x, y)| (x as i32, y as i32));
        let (stack, rows) = menu.split();
        popup.dirty |= stack.hover(position, &rows, monotonic_ns());

        self.track_menu_submenu(position);
    }

    pub fn scroll_app_menu(&mut self, position: (f64, f64), event: stilra_wlclient::PointerEvent) {
        let (Some(menu), Some(popup)) = (&mut self.app_menu, &mut self.popup) else {
            return;
        };
        let at = (position.0 as i32, position.1 as i32);
        let rows = super::Pages {
            parents: &menu.parent_rows,
            top: &menu.rows,
        };
        if menu.stack.scroll_at(at, &rows, monotonic_ns(), |scroller| {
            menu.scroll.apply(scroller, event);
        }) {
            popup.dirty = true;
            self.track_menu_submenu(Some(at));
        }
    }

    pub fn app_menu_button(&mut self, position: (f64, f64), pressed: bool) {
        self.hover_app_menu(Some(position));
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let (changed, row) = menu.stack.button(pressed, monotonic_ns());

        if let Some(popup) = &mut self.popup {
            popup.dirty |= changed;
        }

        if let Some(row) = row {
            self.run_menu_row(row);
        }
    }

    /// A key press while the menu is open.
    pub fn app_menu_key(&mut self, key: u32) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        menu.stack.keyboard();

        let back = menu.stack.parents() > 0 && matches!(key, KEY_ESC | KEY_LEFT);

        if back {
            let Some((id, _)) = menu.tray else { return };
            menu.stack.opening = None;
            self.tray.commands.push(crate::rail::tray::Command::Menu(
                crate::rail::tray::MenuAction::Page(id, None),
            ));
            return;
        }

        let (stack, rows) = menu.split();

        match stack.key(key, &rows) {
            MenuInput::Activate(row) => self.run_menu_row(row),
            MenuInput::Close => self.close_app_menu(),
            MenuInput::Redraw => {
                if let Some(popup) = &mut self.popup {
                    popup.dirty = true;
                }
            }
            MenuInput::Keep | MenuInput::Toggle(..) | MenuInput::Slide(..) => {}
        }
    }

    /// Queues the menu of the keyboard-focused app tile; `false` when focus is elsewhere.
    pub fn menu_for_focus(&mut self, serial: u32) -> bool {
        let Some(index) = self.rail.as_ref().and_then(|rail| rail.focus.current()) else {
            return false;
        };

        let action = if self.is_clock(index) {
            RailAction::TraySettings {
                index,
                serial,
                keyboard: true,
            }
        } else if self.is_app_tile(index) {
            RailAction::OpenMenu { index, serial }
        } else {
            return false;
        };

        self.rail_actions.push(action);

        true
    }

    /// Whether widget `index` is an app tile that can open a menu.
    pub fn is_app_tile(&self, index: usize) -> bool {
        self.rail
            .as_ref()
            .is_some_and(|rail| matches!(rail.widgets[index].kind, Kind::Dock(_)))
    }

    pub(crate) fn is_clock(&self, index: usize) -> bool {
        self.rail
            .as_ref()
            .and_then(|rail| rail.widgets.get(index))
            .is_some_and(|widget| widget.kind == Kind::Clock)
    }
}

impl Screen {
    pub(crate) fn refresh_app_menu(&mut self, desktop: &crate::session::desktop::Desktop) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let Some(app) = self
            .rail
            .as_ref()
            .and_then(|rail| rail.app_at(menu.widget))
            .filter(|app| menu.key.as_ref() == Some(&app.key))
        else {
            return;
        };

        let windows = desktop.app_windows(&app.ids);
        if windows == menu.windows {
            return;
        }

        let mut next = super::AppMenu::new(
            menu.widget,
            app,
            &windows,
            desktop.launches.running_image(&app.ids),
            menu.writable,
        );
        next.grab = menu.grab.take();
        *menu = next;
        if let Some(popup) = &mut self.popup {
            popup.dirty = true;
        }
    }
}
