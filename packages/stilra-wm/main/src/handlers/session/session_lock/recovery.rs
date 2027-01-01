//! An orphaned session has no public unlock path. Only the compositor can
//! create this socketpair and the child responsible for its PAM transaction.

use super::{DisplayHandle, State};
use crate::handlers::session::session_lock::surface::SessionLockSurfaceState as _;
use crate::handlers::session_lock::finish_unlock;
use crate::window_management::arrange::ArrangeState as _;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use stilra_sys::time::monotonic_ns;
use wm_seat_model::recovery::Recovery;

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

fn recovery_command(state: &mut State) -> io::Result<Command> {
    #[cfg(not(feature = "testing"))]
    let _ = state;

    #[cfg(feature = "testing")]
    if let Some(command) = state.session.lock.fixture.take() {
        return Ok(command);
    }

    packaged()
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SessionLockRecoveryState: Sized {
    /// SIGCHLD and Wayland dispatch both run before this pass. The lock
    /// client roundtrips its unlock before returning PAM success to the OS.
    fn recover_lock(&mut self, display: &DisplayHandle);
}

impl SessionLockRecoveryState for State {
    /// SIGCHLD and Wayland dispatch both run before this pass. The lock
    /// client roundtrips its unlock before returning PAM success to the OS.
    fn recover_lock(&mut self, display: &DisplayHandle) {
        if !self.session.lock.locked() || self.session.greeter {
            return;
        }
        let mapped = self.lock_surface_id().is_some();
        if let Some(recovery) = self.session.lock.recovery_mut() {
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

            self.session.lock.clear_recovery();
            self.session.lock.clear_owner();
            if granted {
                finish_unlock(self);
                return;
            }
            self.arrange();
        }

        // Retry one crashed replacement. Never spin on a missing helper.
        if self.session.lock.has_owner() || self.session.lock.attempts >= 2 {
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
        match recovery_command(self)
            .and_then(|command| Recovery::start(command, display, &self.session.programs.signals))
        {
            Ok(child) => self.session.lock.set_recovery(child),
            Err(error) => {
                self.session.lock.attempts = 2;
                stilra_log::warn!("app", "lock recovery unavailable: {error}");
            }
        }
    }
}
