use std::{
    ffi::OsString, io, os::unix::net::UnixStream, process::Child, sync::Arc, time::Duration,
};

use stilra_desktop_entries::Launch;
use stilra_sys::{
    event::{Poll, Timer},
    inherit::descriptor,
};

use wayland_server::{DisplayHandle, backend::ClientData};

/// Epoll token of the respawn backoff timer.
pub const TOKEN: u64 = 13;

const NAME: &str = "stilra-portal";
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// The wm-spawned `stilra-portal` process and its respawn backoff.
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
    /// Client data of the private connection, the compositor's portal marker.
    peer: Arc<dyn ClientData>,
}

impl Portal {
    pub fn new(scale: u32, peer: Arc<dyn ClientData>) -> io::Result<Self> {
        Ok(Self {
            config: None,
            words: command(),
            child: None,
            timer: Timer::new()?,
            pending: false,
            backoff: FIRST_BACKOFF,
            scale,
            peer,
        })
    }

    pub fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    pub fn words(&self) -> Option<&[OsString]> {
        self.words.as_deref()
    }

    pub(super) fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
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
    pub fn spawn(&mut self, launch: Launch, handle: &mut DisplayHandle) -> io::Result<()> {
        let peer = self.peer.clone();
        self.spawn_with(launch, |server| {
            handle.insert_client(server, peer).map(drop)
        })
    }

    fn spawn_with(
        &mut self,
        mut launch: Launch,
        attach: impl FnOnce(UnixStream) -> io::Result<()>,
    ) -> io::Result<()> {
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

        if let Err(error) = attach(server) {
            self.schedule()?;
            return Err(error);
        }

        // The command owns the inherited peer. A failed exec closes it, and
        // normal Wayland dispatch then removes the attached client.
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

        Ok(())
    }

    /// Kills and reaps the child and forgets a pending respawn.
    pub fn stop(&mut self) {
        if let Some(child) = self.child.take() {
            super::kill_and_reap(child);
        }

        self.pending = false;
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

    /// Consumes the timer expiry; the caller respawns when it returns `true`.
    pub fn fired(&mut self) -> io::Result<bool> {
        let expired = self.timer.expired()?;
        self.pending &= !expired;

        Ok(expired)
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
        self.stop();
    }
}

/// `WM_PORTAL` unset: sibling `stilra-portal`, else PATH. Empty: disabled. Otherwise its command words.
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

    let words = wm_settings::config::command_words(spec.to_str()?).ok()?;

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
            stilra_log::warn!("app", reason = e.kind(), "wm-portal start failed");
        }

        Ok(())
    }

    /// Spawns `stilra-portal` now on a private connection; no-op without a portal command.
    pub fn start_portal(&mut self, handle: &mut DisplayHandle) -> std::io::Result<()> {
        let Some(words) = self.portal.words() else {
            return Ok(());
        };

        let launch = self.session_command(&words[0], &words[1..], &self.socket);

        self.portal.spawn(launch, handle)
    }

    /// Collects an exited portal and schedules its respawn.
    pub fn reap_portal(&mut self) -> std::io::Result<()> {
        self.portal.reap()
    }

    /// Stops the portal before the compositor closes its connection, so a
    /// normal exit is not a lost compositor to it.
    pub fn stop_portal(&mut self) {
        self.portal.stop();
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
        let result = match self.portal.fired() {
            Ok(false) => return,
            Ok(true) => self.start_portal(handle),
            Err(error) => Err(error),
        };

        if let Err(e) = result {
            stilra_log::warn!("app", "wm-portal respawn failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests;
