//! Calendar popup integration: thin `Screen` glue delegating to `panel-dashboard-ui`.
use crate::dashboard::popup::Detail;
pub use panel_dashboard_ui::calendar::*;

impl crate::Screen {
    /// Handles a `wm_panel_v1` show request: the clock origin opens the calendar popup,
    /// the status origin toggles the dashboard.
    pub fn show(&mut self, origin: stilra_wlclient::panel_protocol::panel::wm_panel_v1::Origin) {
        use stilra_wlclient::panel_protocol::panel::wm_panel_v1::Origin;

        match origin {
            Origin::Clock => self.open_calendar(),
            Origin::Status => self.set_drawer(Some(crate::dashboard::drawer::View::Dashboard)),
            _ => {}
        }
    }

    /// Closes the calendar popup when open, else opens it.
    pub fn toggle_calendar(&mut self) {
        if self.after_drawer == Some(Detail::Calendar) {
            self.after_drawer = None;
            return;
        }

        if self.detail == Some(Detail::Calendar) {
            self.detail = None;
        } else {
            self.open_calendar();
        }
    }

    /// Starts a fresh calendar or reverses its dismissal without resetting the month.
    pub fn open_calendar(&mut self) {
        if self.detail != Some(Detail::Calendar)
            && self.after_drawer != Some(Detail::Calendar)
            && !self.calendar_surface()
        {
            self.calendar = Calendar::new(self.calendar.month.today);
        }

        if self.drawer.is_some() {
            self.close_drawer();
            self.after_drawer = Some(Detail::Calendar);
            return;
        }

        self.tip_hovered(None);
        self.detail = Some(Detail::Calendar);
    }
}
