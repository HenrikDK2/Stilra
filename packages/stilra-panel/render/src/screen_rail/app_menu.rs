use crate::Screen;
use panel_dashboard::Detail;
use panel_rail_tray::{
    app_menu::{input::KeyOutcome, submenu::SubmenuDue},
    rail_actions::RailAction,
};
use panel_session::Desktop;
use stilra_wlclient::PointerEvent;

impl Screen {
    pub fn check_app_menu(&mut self) {
        if self
            .app_menu
            .as_ref()
            .is_some_and(|menu| !menu.matches_rail(self.rail.as_ref()))
        {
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

    pub fn run_menu_row(&mut self, row: usize) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        if menu.run_row(row, &mut self.tray.commands, &mut self.rail_actions) {
            self.close_app_menu();
        }
    }

    pub fn hover_app_menu(&mut self, position: Option<(f64, f64)>) {
        let (Some(popup), Some(menu)) = (&mut self.popup, &mut self.app_menu) else {
            return;
        };

        popup.dirty |= menu.hover_popup(position);
    }

    pub fn scroll_app_menu(&mut self, position: (f64, f64), event: PointerEvent) {
        let (Some(menu), Some(popup)) = (&mut self.app_menu, &mut self.popup) else {
            return;
        };

        popup.dirty |= menu.scroll_popup(position, event);
    }

    pub fn app_menu_button(&mut self, position: (f64, f64), pressed: bool) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let (changed, row) = menu.button_popup(position, pressed);
        if let Some(popup) = &mut self.popup {
            popup.dirty |= changed;
        }
        if let Some(row) = row {
            self.run_menu_row(row);
        }
    }

    pub fn app_menu_key(&mut self, key: u32) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        match menu.handle_key(key, &mut self.tray.commands) {
            KeyOutcome::RunRow(row) => self.run_menu_row(row),
            KeyOutcome::Close => self.close_app_menu(),
            KeyOutcome::Redraw => {
                if let Some(popup) = &mut self.popup {
                    popup.dirty = true;
                }
            }
            KeyOutcome::None => {}
        }
    }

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

    pub fn is_app_tile(&self, index: usize) -> bool {
        self.rail
            .as_ref()
            .is_some_and(|rail| rail.is_app_tile(index))
    }

    pub fn is_clock(&self, index: usize) -> bool {
        self.rail.as_ref().is_some_and(|rail| rail.is_clock(index))
    }

    pub fn refresh_app_menu(&mut self, desktop: &Desktop) {
        if let Some(menu) = &mut self.app_menu
            && menu.refresh_windows(self.rail.as_ref(), desktop)
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    pub fn menu_submenu_due(&mut self, now: u64) -> Option<u64> {
        let due = self
            .app_menu
            .as_mut()?
            .submenu_due(now, &mut self.tray.commands);
        match due {
            SubmenuDue::None => {}
            SubmenuDue::OpenRow(row) => {
                self.run_menu_row(row);
                if let Some(popup) = &mut self.popup {
                    popup.dirty = true;
                }
            }
            SubmenuDue::Closed => {
                if let Some(popup) = &mut self.popup {
                    popup.dirty = true;
                }
            }
        }
        self.app_menu.as_ref()?.submenu_deadline()
    }
}
