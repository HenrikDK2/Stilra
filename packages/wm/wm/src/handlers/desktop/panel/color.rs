//! Brightness and night light state sent to panel clients (`wm_panel_v1` since 3).

use super::{State, wm_panel_v1::WmPanelV1};
use wayland_server::Resource;

/// First interface version that carries color events.
const SINCE: u32 = 3;

impl State {
    /// Sends the current color state to one client that just bound.
    pub(super) fn send_color_to(&self, obj: &WmPanelV1) {
        if obj.version() < SINCE {
            return;
        }

        let report = self
            .render
            .color_control
            .report(self.render.output_color.is_some());

        obj.brightness(u32::from(report.brightness));
        obj.night_light(u32::from(report.kelvin != 0), u32::from(report.kelvin));

        if obj.version() >= 5 {
            obj.night_light_schedule(u32::from(report.scheduled));
        }
    }

    /// Sends the current color state to every panel client.
    pub(crate) fn send_color_state(&self) {
        for obj in &self.panel.clients {
            self.send_color_to(obj);
        }
    }
}
