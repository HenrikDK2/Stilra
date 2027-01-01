//! Client data of the Xwayland connection: logs connect and disconnect.

use crate::client::{disconnected, private_client};

pub struct Peer;
impl wayland_server::backend::ClientData for Peer {
    fn initialized(&self, client: wayland_server::backend::ClientId) {
        private_client(&client, "Xwayland", "client connected");
    }

    fn disconnected(
        &self,
        client: wayland_server::backend::ClientId,
        reason: wayland_server::backend::DisconnectReason,
    ) {
        private_client(&client, "Xwayland", "client disconnected");
        disconnected(client, reason);
    }
}
