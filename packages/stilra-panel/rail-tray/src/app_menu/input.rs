//! App and tray menu interaction logic, decoupled from `Screen` via explicit arguments.

use super::{AppMenu, MenuAction, Pages};
use crate::{
    rail_actions::RailAction,
    tray::{self, Command as TrayCommand, MenuAction as TrayMenuAction},
    widgets::{Kind, Rail},
};
use stilra_input::keys::{KEY_ESC, KEY_LEFT};
use stilra_ui::widgets::MenuAction as MenuInput;
use stilra_wlclient::{PointerEvent, monotonic_ns};

/// What the host should do after a menu key press.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    None,
    Redraw,
    Close,
    RunRow(usize),
}

impl AppMenu {
    /// Returns `true` when this menu still matches the widget at its index on `rail`.
    pub fn matches_rail(&self, rail: Option<&Rail>) -> bool {
        if let Some((id, _)) = self.tray {
            rail.and_then(|rail| rail.widgets.get(self.widget))
                .is_some_and(|widget| widget.kind == Kind::Tray(id))
        } else if let Some(key) = &self.key {
            rail.and_then(|rail| rail.app_at(self.widget))
                .is_some_and(|app| app.key == *key)
        } else {
            rail.is_some_and(|rail| rail.is_clock(self.widget))
        }
    }

    /// Runs `row` when enabled, pushing any resulting tray/rail commands; returns `true` when
    /// the host should close the menu.
    pub fn run_row(
        &mut self,
        row: usize,
        tray_commands: &mut Vec<TrayCommand>,
        rail_actions: &mut Vec<RailAction>,
    ) -> bool {
        // Hover already opened, or is opening, this row's page.
        if self.stack.shows(row) {
            return false;
        }

        if let Some(index) = self.stack.close_over() {
            self.parent_rows.truncate(index + 1);
            self.rows = self.parent_rows.pop().unwrap_or_default();

            if let Some((_, parents)) = self.tray.as_mut() {
                parents.truncate(index);
            }
        }

        let Some(item) = self.rows.get(row).filter(|item| item.enabled) else {
            return false;
        };

        if let MenuAction::Tray(action) = item.action {
            self.stack.opening = matches!(action, TrayMenuAction::Page(_, Some(_))).then_some(row);
            tray_commands.push(TrayCommand::Menu(action));

            return matches!(action, TrayMenuAction::Click(..));
        }

        let page = matches!(item.action, MenuAction::TrayPage(_));
        rail_actions.push(RailAction::Menu(item.action.clone()));
        !page
    }

    /// Pointer hover over the menu popup; returns `true` if the popup needs repainting.
    pub fn hover_popup(&mut self, position: Option<(f64, f64)>) -> bool {
        let position = position.map(|(x, y)| (x as i32, y as i32));
        let (stack, rows) = self.split();
        let dirty = stack.hover(position, &rows, monotonic_ns());
        self.track_submenu(position);
        dirty
    }

    /// Pointer scroll over the menu popup; returns `true` if the popup needs repainting.
    pub fn scroll_popup(&mut self, position: (f64, f64), event: PointerEvent) -> bool {
        let at = (position.0 as i32, position.1 as i32);
        let rows = Pages {
            parents: &self.parent_rows,
            top: &self.rows,
        };
        if self.stack.scroll_at(at, &rows, monotonic_ns(), |scroller| {
            self.scroll.apply(scroller, event);
        }) {
            self.track_submenu(Some(at));
            true
        } else {
            false
        }
    }

    /// Pointer button over the menu popup; returns `(dirty, activated_row)`.
    pub fn button_popup(&mut self, position: (f64, f64), pressed: bool) -> (bool, Option<usize>) {
        let hover_dirty = self.hover_popup(Some(position));
        let (changed, row) = self.stack.button(pressed, monotonic_ns());
        (hover_dirty | changed, row)
    }

    /// Key press while the menu is open.
    pub fn handle_key(&mut self, key: u32, tray_commands: &mut Vec<TrayCommand>) -> KeyOutcome {
        self.stack.keyboard();

        let back = self.stack.parents() > 0 && matches!(key, KEY_ESC | KEY_LEFT);

        if back {
            let Some((id, _)) = self.tray else {
                return KeyOutcome::None;
            };

            self.stack.opening = None;
            tray_commands.push(tray::Command::Menu(TrayMenuAction::Page(id, None)));
            return KeyOutcome::None;
        }

        let (stack, rows) = self.split();

        match stack.key(key, &rows) {
            MenuInput::Activate(row) => KeyOutcome::RunRow(row),
            MenuInput::Close => KeyOutcome::Close,
            MenuInput::Redraw => KeyOutcome::Redraw,
            MenuInput::Keep | MenuInput::Toggle(..) | MenuInput::Slide(..) => KeyOutcome::None,
        }
    }

    /// Rebuilds the menu when the app's window list changed; returns `true` when replaced.
    pub fn refresh_windows(
        &mut self,
        rail: Option<&Rail>,
        desktop: &panel_session::Desktop,
    ) -> bool {
        let Some(app) = rail
            .and_then(|rail| rail.app_at(self.widget))
            .filter(|app| self.key.as_ref() == Some(&app.key))
        else {
            return false;
        };

        let windows = desktop.app_windows(&app.ids);
        if windows == self.windows {
            return false;
        }

        let mut next = AppMenu::new(
            self.widget,
            app,
            &windows,
            desktop.launches.running_image(&app.ids),
            self.writable,
        );
        next.grab = self.grab.take();
        *self = next;
        true
    }
}
