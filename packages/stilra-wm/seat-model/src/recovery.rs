//! The replacement lock client of a session whose lock client crashed.
use std::{
    io,
    os::unix::net::UnixStream,
    process::{Child, Command, Stdio},
    sync::Arc,
};
use stilra_sys::{event::Signals, inherit};
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1 as lock;
use wayland_server::{Client, DisplayHandle, Resource, backend::ClientData};

struct Peer;
impl ClientData for Peer {}

pub struct Recovery {
    pub child: Child,
    pub client: Client,
    pub requested: bool,
    /// When this replacement first had a mapped lock surface.
    pub mapped: Option<u64>,
}

impl Recovery {
    pub fn start(
        mut command: Command,
        display: &DisplayHandle,
        signals: &Signals,
    ) -> io::Result<Self> {
        let (server, socket) = UnixStream::pair()?;
        let fd = inherit::descriptor(&mut command, socket)?;
        command
            .env("WAYLAND_SOCKET", fd.to_string())
            .stdin(Stdio::null());
        signals.restore_in_child(&mut command);
        // The one override that call can bring back into the cleared environment.
        command.env_remove("VK_LOADER_LAYERS_DISABLE");
        let client = display.clone().insert_client(server, Arc::new(Peer))?;
        let child = inherit::spawn_bound(command)?;
        Ok(Self {
            child,
            client,
            requested: false,
            mapped: None,
        })
    }

    pub fn accepts(&self, object: &lock::ExtSessionLockV1) -> bool {
        !self.requested
            && object
                .client()
                .is_some_and(|peer| peer.id() == self.client.id())
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        if let Err(error) = self.child.kill() {
            stilra_log::warn!("app", "lock client not killed: {error}");
        }

        // A failed wait may leave a zombie.
        if let Err(error) = self.child.wait() {
            stilra_log::warn!("app", "lock client not reaped: {error}");
        }
    }
}
