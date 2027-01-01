//! Session programs: `wm_session::spawn` resolves, starts and reaps them; wm keeps
//! the portal's client marker, the screenshot launch and the reap reporting.

use crate::config::companions::ConfigCompanionsState as _;
pub(crate) mod screenshot;

pub(crate) use wm_session::spawn::*;

/// Client data of the private portal connection; marks the only client that sees `wm_share_v1`.
pub(crate) struct PortalPeer;

impl wayland_server::backend::ClientData for PortalPeer {
    fn initialized(&self, client: wayland_server::backend::ClientId) {
        stilra_log::info!(
            "client",
            client = client,
            app_id = "wm-portal",
            "client connected"
        );
    }

    fn disconnected(
        &self,
        client: wayland_server::backend::ClientId,
        reason: wayland_server::backend::DisconnectReason,
    ) {
        stilra_log::info!(
            "client",
            client = client,
            app_id = "wm-portal",
            "client disconnected"
        );
        crate::diagnostics::disconnected(client, reason);
    }
}

/// Session spawn behaviour of the compositor.
pub trait SessionSpawnState {
    fn reap_programs(&mut self);
}

impl SessionSpawnState for crate::state::State {
    fn reap_programs(&mut self) {
        for (name, result) in self.session.programs.reap() {
            match result {
                // The lock watcher is optional: a failure keeps its feature off without a banner.
                Err(e) if name == "Lock" => stilra_log::warn!("app", "lock watcher failed: {e}"),
                Err(e) => self.companion_error(name, e),
                Ok(()) => {}
            }
        }

        if let Err(e) = self.session.programs.reap_portal() {
            stilra_log::warn!("app", "wm-portal reap failed: {e}");
        }
    }
}
