use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Child,
};

use stilra_desktop::Launch;
use stilra_sys::event::Signals;

impl super::Programs {
    pub(crate) fn panel_pid(&self) -> Option<u32> {
        self.panel.pid()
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
    retried: bool,
    stay_down_on_success: bool,
}

impl Companion {
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }

    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            args: None,
            child: None,
            retried: false,
            stay_down_on_success: false,
        }
    }

    /// A zero exit status is final: the companion is not restarted.
    pub fn stay_down_on_success(mut self) -> Self {
        self.stay_down_on_success = true;
        self
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn start(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        let sibling = std::env::current_exe()?.with_file_name(self.name);

        let binary = if super::is_executable(&sibling) {
            sibling
        } else {
            PathBuf::from(self.name)
        };
        let mut launch = Launch::new(binary)
            .args(self.args.as_ref().unwrap())
            .envs(super::SESSION_ENV)
            .env("WAYLAND_DISPLAY", socket);

        signals.restore_in_child(launch.command_mut());
        self.child = Some(launch.command_mut().spawn()?);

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
            Err(_) => {
                self.retried = true;
                self.start(socket, signals)?;
            }
        }

        Ok(())
    }

    pub fn reap(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_wait()?
        {
            self.child = None;

            // The child's own stderr is inherited; this line says why it went away.
            stilra_log::warn!("app", "{} exited with {status}", self.name);

            // A clean exit is a decision (another daemon owns the job), not a crash.
            if self.stay_down_on_success && status.success() {
                return Ok(());
            }

            if self.retried {
                return Err(std::io::Error::other(format!("exited with {status}")));
            }

            self.retried = true;
            self.start(socket, signals)?;
        }

        Ok(())
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.stop();
    }
}
