use std::{
    ffi::OsString,
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};

use stilra_desktop_entries::Launch;
use stilra_sys::event::Signals;

/// Uptime after which a companion crash is treated as an isolated incident
/// rather than a tight crash loop, resetting the rapid-retry budget.
const STABLE_UPTIME: Duration = Duration::from_secs(30);

impl super::Programs {
    /// Report private recovery, mapped, and unlocked transitions without granting
    /// the watcher any authority on the recovery connection.
    pub fn report_lock(&mut self, recovering: bool, mapped: bool) {
        let Some((stream, last)) = &mut self.lock.status else {
            return;
        };

        let status = if !recovering {
            b'U'
        } else if mapped {
            b'D'
        } else {
            b'L'
        };
        if *last != status && stream.write_all(&[status]).is_ok() {
            *last = status;
        }
    }

    pub fn panel_pid(&self) -> Option<u32> {
        self.panel.pid()
    }

    pub fn notifications_pid(&self) -> Option<u32> {
        self.notifications.pid()
    }

    pub fn panel(&mut self, run: Option<Option<&Path>>) -> io::Result<()> {
        self.panel
            .configure(config_arguments(run), &self.socket, &self.signals)
    }

    pub fn notifications(&mut self, run: Option<Option<&Path>>) -> io::Result<()> {
        self.notifications
            .configure(config_arguments(run), &self.socket, &self.signals)
    }
}

fn config_arguments(run: Option<Option<&Path>>) -> Option<Vec<OsString>> {
    run.map(|path| match path {
        Some(path) => vec!["--config".into(), path.into()],
        None => Vec::new(),
    })
}

pub struct Companion {
    name: &'static str,
    args: Option<Vec<OsString>>,
    child: Option<Child>,
    started_at: Option<Instant>,
    retried: bool,
    status: Option<(UnixStream, u8)>,
    stay_down_on_success: bool,
}

impl Companion {
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }

    /// Whether it is switched on, running or not.
    pub fn wanted(&self) -> bool {
        self.args.is_some()
    }

    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            args: None,
            child: None,
            started_at: None,
            retried: false,
            status: None,
            stay_down_on_success: false,
        }
    }

    /// A zero exit status is final: the companion is not restarted.
    pub fn stay_down_on_success(mut self) -> Self {
        self.stay_down_on_success = true;
        self
    }

    fn stop(&mut self) {
        self.status = None;
        self.started_at = None;
        if let Some(child) = self.child.take() {
            super::kill_and_reap(child);
        }
    }

    /// Starts the program; one without arguments is switched off.
    fn start(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        let Some(args) = &self.args else {
            return Ok(());
        };
        let sibling = std::env::current_exe()?.with_file_name(self.name);

        let binary = if super::is_executable(&sibling) {
            sibling
        } else {
            PathBuf::from(self.name)
        };
        let mut launch = Launch::new(binary)
            .args(args)
            .envs(super::SESSION_ENV)
            .env("WAYLAND_DISPLAY", socket);

        let status = if self.name == "stilra-lock" {
            let (wm, watcher) = UnixStream::pair()?;
            wm.set_nonblocking(true)?;
            launch
                .command_mut()
                .stdin(OwnedFd::from(watcher))
                .env("STILRA_LOCK_STATUS", "stdin");
            Some((wm, b'U'))
        } else {
            None
        };

        signals.restore_in_child(launch.command_mut());
        self.child = Some(launch.command_mut().spawn()?);
        self.started_at = Some(stilra_sys::time::instant());
        self.status = status;

        Ok(())
    }

    pub fn configure(
        &mut self,
        args: Option<Vec<OsString>>,
        socket: &str,
        signals: &Signals,
    ) -> std::io::Result<()> {
        if args == self.args {
            return Ok(());
        }

        self.stop();
        self.args = args;
        self.retried = false;

        if self.args.is_none() {
            return Ok(());
        }

        match self.start(socket, signals) {
            Ok(()) => {}
            // An absent component leaves its feature off; wm keeps running.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                stilra_log::info!("startup", binary = self.name, "optional binary missing");
            }
            Err(error) => {
                stilra_log::warn!("startup", "{}: {error}; retrying", self.name);
                self.retried = true;
                self.start(socket, signals)?;
            }
        }

        Ok(())
    }

    pub fn reap(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        self.reap_with(stilra_sys::time::instant(), |companion| {
            companion.start(socket, signals)
        })
    }

    fn reap_with(
        &mut self,
        now: Instant,
        restart: impl FnOnce(&mut Self) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_wait()?
        {
            let uptime = self
                .started_at
                .take()
                .map(|started| now.saturating_duration_since(started));
            self.child = None;
            self.status = None;

            // The child's own stderr is inherited; this line says why it went away.
            stilra_log::warn!("app", "{} exited with {status}", self.name);

            // A clean exit is a decision (another daemon owns the job), not a crash.
            if self.stay_down_on_success && status.success() {
                return Ok(());
            }

            if uptime.is_some_and(|elapsed| elapsed >= STABLE_UPTIME) {
                self.retried = false;
            }

            if self.retried {
                return Err(std::io::Error::other(format!("exited with {status}")));
            }

            self.retried = true;
            restart(self)?;
        }

        Ok(())
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
