//! What the compositor records when a client connects or disconnects.

use std::sync::atomic::{AtomicU64, Ordering};
use wayland_server::backend::{ClientId, DisconnectReason};

/// Client disconnects since start; `Origin::disconnected` and its peers bump it.
static DISCONNECTS: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn note_disconnect() {
    DISCONNECTS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn disconnect_count() -> u64 {
    DISCONNECTS.load(Ordering::Relaxed)
}

pub fn private_client(client: &ClientId, app_id: &str, message: &str) {
    stilra_log::info!("client", client = client, app_id = app_id, "{message}");
}

pub fn disconnected(client: ClientId, reason: DisconnectReason) {
    note_disconnect();
    if let DisconnectReason::ProtocolError(error) = reason {
        stilra_log::warn!(
            "protocol",
            client = client,
            interface = error.object_interface,
            object = error.object_id,
            code = error.code,
            "{}",
            error.message
        );

        if error.object_interface.starts_with("wl_shm") || error.message.contains("shm buffer") {
            stilra_log::warn!(
                "shm",
                client = client,
                object = error.object_id,
                code = error.code,
                "{}",
                error.message
            );
        }
    }
}
