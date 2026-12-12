//! An orphaned session has no public unlock path. Only the compositor can
//! create this socketpair and the child responsible for its PAM transaction.

use super::{DisplayHandle, State, lock};
use std::{
    io,
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
};
use stilra_sys::{event::Signals, inherit};
use wayland_server::{Client, Resource, backend::ClientData};

struct Peer;
impl ClientData for Peer {}

pub(super) struct Recovery {
    pub(super) child: Child,
    pub(super) client: Client,
    pub(super) requested: bool,
}

impl Recovery {
    fn start(mut command: Command, display: &DisplayHandle, signals: &Signals) -> io::Result<Self> {
        let (server, socket) = UnixStream::pair()?;
        let fd = inherit::descriptor(&mut command, socket)?;
        command
            .env("WAYLAND_SOCKET", fd.to_string())
            .stdin(Stdio::null());
        signals.restore_in_child(&mut command);
        let client = display.clone().insert_client(server, Arc::new(Peer))?;
        let child = inherit::spawn_bound(command)?;
        Ok(Self {
            child,
            client,
            requested: false,
        })
    }

    pub(super) fn accepts(&self, object: &lock::ExtSessionLockV1) -> bool {
        !self.requested
            && object
                .client()
                .is_some_and(|peer| peer.id() == self.client.id())
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn packaged() -> io::Result<Command> {
    let path = option_env!("STILRA_LOCK_RECOVERY").unwrap_or("/usr/libexec/stilra/lock");
    let binary = stilra_os::permissions::verified_tool(Path::new(path))?;
    let mut command = Command::new(binary);
    // Keep the session's display preferences without inheriting loader,
    // shell, tracing or authentication helper overrides.
    command.env_clear();
    for key in [
        "HOME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "XDG_DATA_DIRS",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    Ok(command)
}

impl State {
    fn recovery_command(&mut self) -> io::Result<Command> {
        #[cfg(feature = "testing")]
        if let Some(command) = self.session_lock.fixture.take() {
            return Ok(command);
        }

        packaged()
    }

    /// SIGCHLD and Wayland dispatch both run before this pass. The lock
    /// client roundtrips its unlock before returning PAM success to the OS.
    pub(crate) fn recover_lock(&mut self, display: &DisplayHandle) {
        if !self.session_lock.locked || self.greeter {
            return;
        }
        if let Some(recovery) = &mut self.session_lock.recovery {
            let status = match recovery.child.try_wait() {
                Ok(None) => return,
                Ok(Some(status)) => status.success(),
                Err(_) => false,
            };
            let granted = recovery.requested && status;
            self.session_lock.recovery = None;
            self.session_lock.owner = None;
            if granted {
                self.finish_unlock();
                return;
            }
            self.arrange();
        }

        // Retry one crashed replacement. Never spin on a missing helper.
        if self.session_lock.owner.is_some() || self.session_lock.attempts >= 2 {
            return;
        }
        self.session_lock.attempts += 1;
        match self
            .recovery_command()
            .and_then(|command| Recovery::start(command, display, &self.programs.signals))
        {
            Ok(child) => self.session_lock.recovery = Some(child),
            Err(error) => {
                self.session_lock.attempts = 2;
                stilra_log::warn!("app", "lock recovery unavailable: {error}");
            }
        }
    }
}
