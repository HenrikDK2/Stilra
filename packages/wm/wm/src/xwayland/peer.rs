//! Client data of the Xwayland connection: logs connect and disconnect.

pub struct Peer;
impl wayland_server::backend::ClientData for Peer {
    fn initialized(&self, client: wayland_server::backend::ClientId) {
        crate::diagnostics::private_client(&client, "Xwayland", "client connected");
    }

    fn disconnected(
        &self,
        client: wayland_server::backend::ClientId,
        reason: wayland_server::backend::DisconnectReason,
    ) {
        crate::diagnostics::private_client(&client, "Xwayland", "client disconnected");
        crate::diagnostics::disconnected(client, reason);
    }
}
