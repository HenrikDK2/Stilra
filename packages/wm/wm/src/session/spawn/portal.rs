use std::{
    ffi::OsString, io, os::unix::net::UnixStream, process::Child, sync::Arc, time::Duration,
};

use stilra_desktop::Launch;
use stilra_sys::{
    event::{Poll, Timer},
    inherit::descriptor,
};

use wayland_server::DisplayHandle;

/// Epoll token of the respawn backoff timer.
pub const TOKEN: u64 = 13;

const NAME: &str = "wm-portal";
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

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

/// The wm-spawned `wm-portal` process and its respawn backoff.
///
/// Invariant: the timer is armed only while `pending` is set, so an idle portal costs no wakeups.
pub struct Portal {
    pub config: Option<std::path::PathBuf>,
    /// Resolved command words; `None` disables the portal (disabled, not found).
    words: Option<Vec<OsString>>,
    child: Option<Child>,
    timer: Timer,
    pending: bool,
    /// Delay of the next respawn; doubles per exit up to `MAX_BACKOFF`, reset by `ready`.
    backoff: Duration,
    scale: u32,
}

impl Portal {
    pub fn new(scale: u32) -> io::Result<Self> {
        Ok(Self {
            config: None,
            words: command(),
            child: None,
            timer: Timer::new()?,
            pending: false,
            backoff: FIRST_BACKOFF,
            scale,
        })
    }

    pub fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    pub fn words(&self) -> Option<&[OsString]> {
        self.words.as_deref()
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }

    /// True while a child runs or a respawn waits on the timer.
    pub fn busy(&self) -> bool {
        self.running() || self.pending
    }

    pub fn ready(&mut self) {
        self.backoff = FIRST_BACKOFF;
    }

    /// Spawns `launch` on a fresh private connection.
    /// Failures other than a missing binary retry on backoff.
    pub fn spawn(&mut self, mut launch: Launch, handle: &mut DisplayHandle) -> io::Result<()> {
        // Descriptor exhaustion is transient: retry on backoff like a failed exec.
        let connection = UnixStream::pair()
            .and_then(|(server, client)| Ok((server, descriptor(launch.command_mut(), client)?)));

        let (server, number) = match connection {
            Ok(connection) => connection,
            Err(error) => {
                self.schedule()?;
                return Err(error);
            }
        };

        launch
            .command_mut()
            .env("WAYLAND_SOCKET", number.to_string());

        if let Some(path) = &self.config {
            launch.command_mut().env("STILRA_CONFIG_FILE", path);
        }

        let child = match launch.command_mut().spawn() {
            Ok(child) => child,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.words = None;
                return Err(error);
            }
            Err(error) => {
                self.schedule()?;
                return Err(error);
            }
        };

        self.child = Some(child);
        handle.insert_client(server, Arc::new(PortalPeer))?;

        Ok(())
    }

    /// Arms the backoff timer once the child has exited.
    pub fn reap(&mut self) -> io::Result<()> {
        let Some(child) = &mut self.child else {
            return Ok(());
        };

        if child.try_wait()?.is_none() {
            return Ok(());
        }

        self.child = None;

        self.schedule()
    }

    /// Consumes the timer expiry; the caller respawns.
    pub fn fired(&mut self) -> io::Result<()> {
        self.timer.consume()?;
        self.pending = false;

        Ok(())
    }

    fn schedule(&mut self) -> io::Result<()> {
        if self.words.is_none() {
            return Ok(());
        }

        let delay = self.backoff / self.scale;
        self.timer.set((delay.as_nanos() as u64).max(1))?;
        self.pending = true;
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);

        Ok(())
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// `WM_PORTAL` unset: sibling `wm-portal`, else PATH. Empty: disabled. Otherwise its command words.
fn command() -> Option<Vec<OsString>> {
    let Some(spec) = std::env::var_os("WM_PORTAL") else {
        let sibling = std::env::current_exe().ok()?.with_file_name(NAME);

        let binary = if super::is_executable(&sibling) {
            sibling
        } else {
            super::executable(NAME).or_else(|| {
                stilra_log::info!("startup", binary = NAME, "optional binary missing");
                None
            })?
        };

        return Some(vec![binary.into_os_string()]);
    };

    let words = wm_core::config::command_words(spec.to_str()?).ok()?;

    if words.is_empty() {
        return None;
    }

    Some(words.into_iter().map(OsString::from).collect())
}

impl super::Programs {
    /// Watches the respawn timer and starts the portal; a failed start only logs.
    pub fn boot_portal(
        &mut self,
        poll: &Poll,
        handle: &mut DisplayHandle,
        path: Option<&std::path::Path>,
    ) -> std::io::Result<()> {
        self.portal.config = path.map(std::path::Path::to_path_buf);
        self.portal.watch(poll)?;

        if let Err(e) = self.start_portal(handle) {
            stilra_log::warn!("app", "wm-portal start failed: {e}");
        }

        Ok(())
    }

    /// Spawns `wm-portal` now on a private connection; no-op without a portal command.
    pub fn start_portal(&mut self, handle: &mut DisplayHandle) -> std::io::Result<()> {
        let Some(words) = self.portal.words() else {
            return Ok(());
        };

        let launch = self.session_command(&words[0], &words[1..], &self.socket);

        self.portal.spawn(launch, handle)
    }

    /// Resets the respawn backoff; the portal sent `wm_share_v1.ready`.
    pub fn portal_ready(&mut self) {
        self.portal.ready();
    }

    /// Spawns the portal unless it runs or its respawn is pending.
    pub fn ensure_portal(&mut self, handle: &mut DisplayHandle) -> std::io::Result<()> {
        if self.portal.busy() {
            return Ok(());
        }

        self.start_portal(handle)
    }

    /// Whether a portal process runs (it may not have sent `ready` yet).
    pub fn portal_running(&self) -> bool {
        self.portal.running()
    }

    /// Respawns the portal when its backoff timer fires; failures log and retry on backoff.
    pub fn portal_fired(&mut self, handle: &mut DisplayHandle) {
        let result = self.portal.fired().and_then(|()| self.start_portal(handle));

        if let Err(e) = result {
            stilra_log::warn!("app", "wm-portal respawn failed: {e}");
        }
    }
}
