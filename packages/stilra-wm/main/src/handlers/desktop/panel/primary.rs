//! Which output is the primary one, for the panel and, as `wm_monitors_v1`, for the lock and
//! login screens.

use crate::handlers::session::security_context;
use crate::state::State;
use crate::user_data::Data;
use stilra_protocols::server::monitors::wm_monitors_v1::{self, WmMonitorsV1};
use stilra_protocols::server::panel::wm_panel_v1::WmPanelV1;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

/// First `wm_panel_v1` version with `primary_output`.
const PANEL_VERSION: u32 = 14;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmMonitorsV1, _>(1, Data(()));
}

pub(crate) trait PanelPrimaryState {
    fn send_primary_output(&self, panel: &WmPanelV1);

    /// Tells everyone who asked which output is the primary one when that changed.
    fn announce_primary_output(&mut self);
}

impl PanelPrimaryState for State {
    fn send_primary_output(&self, panel: &WmPanelV1) {
        if panel.version() >= PANEL_VERSION {
            panel.primary_output(self.primary_output_name().to_owned());
        }
    }

    fn announce_primary_output(&mut self) {
        if self.panel.primary.sent == self.primary_output_name() {
            return;
        }

        self.panel.primary.sent = self.primary_output_name().to_owned();

        for panel in &self.panel.clients {
            self.send_primary_output(panel);
        }

        for screen in &self.panel.primary.screens {
            screen.primary(self.panel.primary.sent.clone());
        }
    }
}

trait PanelPrimaryStateLocal {
    fn primary_output_name(&self) -> &str;
}

impl PanelPrimaryStateLocal for State {
    fn primary_output_name(&self) -> &str {
        self.outputs
            .get(self.displays.monitors.primary(&self.outputs))
            .map_or("", |output| &output.name)
    }
}

impl GlobalDispatch<WmMonitorsV1, Data<()>> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WmMonitorsV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        let screen = init.init(new, Data(()));
        screen.primary(state.primary_output_name().to_owned());
        state.panel.primary.screens.push(screen);
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        security_context::unrestricted(&client)
    }
}

impl Dispatch<WmMonitorsV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmMonitorsV1,
        _: wm_monitors_v1::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        gone: &WmMonitorsV1,
        _: &Data<()>,
    ) {
        state.panel.primary.screens.retain(|screen| screen != gone);
    }
}
