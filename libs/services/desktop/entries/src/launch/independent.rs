use std::{io, process::Stdio, thread};

use super::Launch;
use crate::scope;

impl Launch {
    /// Start a desktop app that survives the launcher. Use a worker when
    /// launching from an event loop. An unavailable user manager leaves the
    /// app in the caller's cgroup, orphaned in a new Unix session.
    ///
    /// ```no_run
    /// use stilra_desktop_entries::Launch;
    /// Launch::new("foot").activation_token("token").spawn_independent()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn spawn_independent(mut self) -> io::Result<()> {
        self.prepare_file()?;
        let id = self.id().to_owned();

        self.command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if let Ok(Some(output)) = stilra_log::capture_app_output(&id)
            && let Ok(stdout) = output.try_clone()
        {
            self.command.stdout(stdout).stderr(output);
        }

        stilra_sys::inherit::spawn_orphan(self.command, move |pid| {
            if let Err(error) = scope::attach(pid, &id) {
                stilra_log::debug!(
                    "launch",
                    app = id,
                    child_pid = pid,
                    "App scope unavailable: {error}"
                );
            }
        })
    }

    /// Start an app off the event loop. On exec success, call `started` with
    /// its app ID on the worker thread. Log launch errors.
    pub fn spawn_independent_background(
        self,
        started: impl FnOnce(&str) + Send + 'static,
    ) -> io::Result<()> {
        let id = self.id().to_owned();

        thread::Builder::new()
            .name("app-launch".into())
            .spawn(move || match self.spawn_independent() {
                Ok(()) => started(&id),
                Err(error) => {
                    stilra_log::warn!("launch", app = id, "Cannot start app: {error}");
                }
            })?;

        Ok(())
    }
}
