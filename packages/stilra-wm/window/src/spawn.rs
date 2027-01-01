//! The portal client marker and the reap reporting of session programs (`wm_spawn`).

use crate::companions::ConfigCompanionsState as _;

/// Client data of the private portal connection; marks the only client that sees `wm_share_v1`.
pub struct PortalPeer;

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
        wm_seat_model::client::disconnected(client, reason);
    }
}

/// Session spawn behaviour of the compositor.
pub trait SessionSpawnState {
    fn reap_programs(&mut self);
}

impl SessionSpawnState for wm_state::State {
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
