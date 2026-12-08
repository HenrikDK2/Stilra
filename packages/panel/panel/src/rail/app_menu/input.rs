use super::{Kind, MenuAction, MenuInput, RailAction, Screen};
use crate::popup::Detail;
use stilra_ui::interact::PointerHit;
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
        let shown = match menu.hovered_page {
            Some(index) => {
                index + 1 == menu.parent_pages.len() && menu.parent_pages[index].anchor == row
            }
            None => menu.opening == Some(row),
        };

        if shown {
            return;
        }

        if let Some(index) = menu.hovered_page.take() {
            let page = menu.parent_pages.remove(index);
            menu.parent_pages.truncate(index);
            menu.rows = page.rows;
            menu.view = page.view;
            menu.feedback = page.feedback;
            menu.measured = None;

            if let Some((_, parents)) = menu.tray.as_mut() {
                parents.truncate(index);
            }
        }

        let Some(item) = menu.rows.get(row).filter(|item| item.enabled) else {
            return;
        };

        if let MenuAction::Tray(action) = item.action {
            menu.opening =
                matches!(action, crate::tray::MenuAction::Page(_, Some(_))).then_some(row);
            self.tray_commands.push(crate::tray::Command::Menu(action));

            if matches!(action, crate::tray::MenuAction::Click(..)) {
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
        menu.hovered_page = position.and_then(|(x, y)| {
            menu.parent_pages
                .iter()
                .position(|page| page.bounds.contains(x, y))
        });
        let mut changed = menu
            .view
            .hover_popup(menu.bounds, position, menu.rows.len(), |index| {
                menu.rows[index].popup()
            });

        for page in &mut menu.parent_pages {
            changed |= page
                .view
                .hover_popup(page.bounds, position, page.rows.len(), |index| {
                    page.rows[index].popup()
                });
        }

        let now = monotonic_ns();
        changed |= menu.feedback.track(menu.view.hovered_action(), now);

        for page in &mut menu.parent_pages {
            changed |= page.feedback.track(page.view.hovered_action(), now);
        }

        popup.dirty |= changed;

        self.track_menu_submenu(position);
    }

    pub fn app_menu_button(&mut self, position: (f64, f64), pressed: bool) {
        self.hover_app_menu(Some(position));
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let hit = menu.hit().map_or(PointerHit::None, PointerHit::Action);
        let feedback = menu.hovered_page.map_or(&mut menu.feedback, |index| {
            &mut menu.parent_pages[index].feedback
        });
        let (changed, row) = feedback.button(hit, pressed, monotonic_ns());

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

        menu.hovered_page = None;
        menu.feedback = Default::default();

        for page in &mut menu.parent_pages {
            page.feedback = Default::default();
        }

        let back = !menu.parent_pages.is_empty() && matches!(key, 1 | 105);

        if back {
            let Some((id, _)) = menu.tray else { return };
            menu.opening = None;
            self.tray_commands
                .push(crate::tray::Command::Menu(crate::tray::MenuAction::Page(
                    id, None,
                )));
            return;
        }

        match menu
            .view
            .key_popup(menu.bounds, key, menu.rows.len(), |index| {
                menu.rows[index].popup()
            }) {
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
