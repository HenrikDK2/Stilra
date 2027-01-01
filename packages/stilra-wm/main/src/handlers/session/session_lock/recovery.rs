//! An orphaned session has no public unlock path. Only the compositor can
//! create this socketpair and the child responsible for its PAM transaction.

use super::{DisplayHandle, State, lock};
use crate::prelude::*;
use std::{
    io,
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
};
use stilra_sys::{event::Signals, inherit, time::monotonic_ns};
use wayland_server::{Client, Resource, backend::ClientData};

struct Peer;
impl ClientData for Peer {}

/// A replacement that maps and then dies sooner than this counts as a crash loop.
const QUICK: Duration = Duration::from_secs(10);
/// Quick crashes in a row after which the next replacement waits.
const QUICK_LIMIT: u8 = 3;
/// Minimum time between replacements during a crash loop.
const BACKOFF: Duration = Duration::from_secs(30);

/// Time since a `monotonic_ns` stamp, read through the stilra-sys clock.
fn elapsed_since(stamp: u64) -> Duration {
    Duration::from_nanos(monotonic_ns().saturating_sub(stamp))
}

pub(super) struct Recovery {
    pub(super) child: Child,
    pub(super) client: Client,
    pub(super) requested: bool,
    /// When this replacement first had a mapped lock surface.
    pub(super) mapped: Option<u64>,
}

impl Recovery {
    fn start(mut command: Command, display: &DisplayHandle, signals: &Signals) -> io::Result<Self> {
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
        if let Some(command) = self.session.lock.fixture.take() {
            return Ok(command);
        }

        packaged()
    }

    /// SIGCHLD and Wayland dispatch both run before this pass. The lock
    /// client roundtrips its unlock before returning PAM success to the OS.
    pub(crate) fn recover_lock(&mut self, display: &DisplayHandle) {
        if !self.session.lock.locked || self.session.greeter {
            return;
        }
        let mapped = self.lock_surface_id().is_some();
        if let Some(recovery) = &mut self.session.lock.recovery {
            if mapped && recovery.mapped.is_none() {
                recovery.mapped = Some(monotonic_ns());
            }
            let status = match recovery.child.try_wait() {
                Ok(None) => return,
                Ok(Some(status)) => status.success(),
                Err(_) => false,
            };
            let granted = recovery.requested && status;
            if let Some(lived) = recovery.mapped.map(elapsed_since) {
                // A replacement that drew a lock screen worked: a later crash
                // gets fresh attempts, with a delay while it keeps dying fast.
                self.session.lock.attempts = 0;
                self.session.lock.quick = if lived < QUICK {
                    self.session.lock.quick + 1
                } else {
                    0
                };
            }
            self.session.lock.recovery = None;
            self.session.lock.owner = None;
            if granted {
                self.finish_unlock();
                return;
            }
            self.arrange();
        }

        // Retry one crashed replacement. Never spin on a missing helper.
        if self.session.lock.owner.is_some() || self.session.lock.attempts >= 2 {
            return;
        }
        let looping = self.session.lock.quick >= QUICK_LIMIT
            && self
                .session
                .lock
                .started
                .is_some_and(|at| elapsed_since(at) < BACKOFF);
        if looping {
            return;
        }
        self.session.lock.attempts += 1;
        self.session.lock.started = Some(monotonic_ns());
        match self
            .recovery_command()
            .and_then(|command| Recovery::start(command, display, &self.session.programs.signals))
        {
            Ok(child) => self.session.lock.recovery = Some(child),
            Err(error) => {
                self.session.lock.attempts = 2;
                stilra_log::warn!("app", "lock recovery unavailable: {error}");
            }
        }
    }
}
