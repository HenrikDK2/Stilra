//! App context menu State-level coordination (per-screen logic lives in `panel-render`).

use crate::{State, dashboard::popup::Detail};
pub use panel_rail_tray::app_menu::*;

impl State {
    /// Opens the menu of app tile `index` on `output`, replacing any rail popup.
    pub fn open_app_menu(&mut self, output: u32, index: usize, serial: u32, writable: bool) {
        let Some(screen) = self.screens.get_mut(output) else {
            return;
        };

        let Some(rail) = &screen.rail else { return };
        let Some(app) = rail.app_at(index) else {
            return;
        };

        let windows = self.desktop.app_windows(&app.ids);
        let image = self.desktop.launches.running_image(&app.ids);
        let mut menu = AppMenu::new(index, app, &windows, image, writable);

        menu.grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
        screen.tip.hover = None;
    }

    /// Runs hover decisions that came due; returns the earliest pending one.
    pub fn menu_submenu_deadline(&mut self, now: u64) -> Option<u64> {
        self.screens
            .iter_mut()
            .filter_map(|(_, screen)| screen.menu_submenu_due(now))
            .min()
    }
}
