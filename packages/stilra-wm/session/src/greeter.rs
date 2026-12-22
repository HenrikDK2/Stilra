//! Spawn the greeter on wm's sole private Wayland connection.

use std::{
    io,
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use stilra_login::greeter::{Ending, Handoff};
use stilra_sys::{event::Signals, inherit::descriptor};
use wayland_server::{
    DisplayHandle,
    backend::{ClientData, ClientId, DisconnectReason},
};

/// Monotonic time the greeter's connection ended, in nanoseconds; 0 until then.
/// A compositor runs one greeter.
static DISCONNECTED: AtomicU64 = AtomicU64::new(0);

/// When the greeter's connection ended, in monotonic nanoseconds.
pub fn disconnected_at() -> Option<u64> {
    Some(DISCONNECTED.load(Ordering::Relaxed)).filter(|&at| at != 0)
}

/// Called once the greeter's connection ended.
pub type Disconnected = fn(ClientId, DisconnectReason);

struct Peer(Disconnected);

impl ClientData for Peer {
    fn initialized(&self, client: ClientId) {
        stilra_log::info!(
            "client",
            client = client,
            app_id = "stilra-greeter",
            "client connected"
        );
    }

    fn disconnected(&self, client: ClientId, reason: DisconnectReason) {
        stilra_log::info!(
            "client",
            client = client,
            app_id = "stilra-greeter",
            "disconnected"
        );
        DISCONNECTED.store(stilra_sys::time::monotonic_ns(), Ordering::Relaxed);
        (self.0)(client, reason);
    }
}

/// The running greeter; dropping it ends the process.
pub struct Greeter {
    child: Child,
    handoff: Option<Handoff>,
    started_stilra: Option<Ending>,
}

impl Greeter {
    /// Starts `binary` on its own connection to `display`; `None` without a binary.
    pub fn launch(
        binary: Option<&Path>,
        display: &mut DisplayHandle,
        signals: &Signals,
        disconnected: Disconnected,
    ) -> io::Result<Option<Self>> {
        binary
            .map(|path| Self::start(path, display, signals, disconnected))
            .transpose()
    }

    fn start(
        binary: &Path,
        display: &mut DisplayHandle,
        signals: &Signals,
        disconnected: Disconnected,
    ) -> io::Result<Self> {
        let (server, client) = UnixStream::pair()?;
        let mut command = Command::new(binary);
        let fd = descriptor(&mut command, client)?;
        command
            .env("WAYLAND_SOCKET", fd.to_string())
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_DEBUG")
            .env_remove("DISPLAY")
            .stdin(Stdio::null());
        signals.restore_in_child(&mut command);
        let enabled = std::env::var("STILRA_GREETER_HANDOFF").as_deref() == Ok("1");
        let handoff = Handoff::attach(&mut command, enabled).unwrap_or_default();
        let child = Self {
            child: command.spawn()?,
            handoff,
            started_stilra: None,
        };
        display.insert_client(server, Arc::new(Peer(disconnected)))?;

        Ok(child)
    }

    /// The accepted Stilra sign-in and how its final frame left the screen.
    pub fn started_stilra(&self) -> Option<Ending> {
        self.started_stilra
    }

    /// Whether the greeter ended after a sign-in; every other end is an error.
    pub fn exited(&mut self) -> io::Result<bool> {
        match self.child.try_wait()? {
            Some(status) if status.success() => {
                self.started_stilra = self
                    .handoff
                    .take()
                    .and_then(|handoff| handoff.accepted(status));
                Ok(true)
            }
            Some(status) => Err(io::Error::other(format!(
                "stilra-greeter exited with {status}"
            ))),
            None => Ok(false),
        }
    }
}

impl Drop for Greeter {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
