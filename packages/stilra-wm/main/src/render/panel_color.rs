//! Brightness and night light state sent to panel clients (`wm_panel_v1` since 3).

use crate::{render::color_control::panel_color_report, state::State};
use stilra_protocols::server::panel::wm_panel_v1::WmPanelV1;
use wayland_server::Resource;

/// First interface version that carries color events.
const SINCE: u32 = 3;

pub(crate) trait PanelColorState {
    /// Sends the current color state to one client that just bound.
    fn send_color_to(&self, obj: &WmPanelV1);

    /// Sends the current color state to every panel client.
    fn send_color_state(&self);
}

impl PanelColorState for State {
    fn send_color_to(&self, obj: &WmPanelV1) {
        if obj.version() < SINCE {
            return;
        }

        let report = panel_color_report(self);

        obj.brightness(u32::from(report.brightness));
        obj.night_light(u32::from(report.kelvin != 0), u32::from(report.kelvin));

        if obj.version() >= 5 {
            obj.night_light_schedule(u32::from(report.scheduled));
        }
    }

    fn send_color_state(&self) {
        for obj in &self.panel.clients {
            self.send_color_to(obj);
        }
    }
}
