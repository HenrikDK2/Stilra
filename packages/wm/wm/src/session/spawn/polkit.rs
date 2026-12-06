use std::{
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use stilra_sys::event::Signals;

/// Closing the inherited pipe lets the agent cancel its helper and unregister.
#[derive(Default)]
pub(super) struct Agent {
    enabled: bool,
    child: Option<Child>,
    network: Option<Child>,
    network_retried: bool,
}

impl Agent {
    pub fn configure(&mut self, enabled: bool, socket: &str, signals: &Signals) -> io::Result<()> {
        if enabled == self.enabled {
            return Ok(());
        }

        self.enabled = enabled;
        stop(&mut self.child);
        stop(&mut self.network);
        self.network_retried = false;

        if enabled {
            if let Some(path) = executable() {
                let polkit =
                    start(&path, socket, signals, false).map(|child| self.child = Some(child));
                let network =
                    start(&path, socket, signals, true).map(|child| self.network = Some(child));
                polkit.and(network)?;
            } else {
                stilra_log::info!(
                    "startup",
                    binary = "stilra-polkit",
                    "optional binary missing"
                );
            }
        }

        Ok(())
    }

    pub fn reap(&mut self, socket: &str, signals: &Signals) {
        if let Some(child) = &mut self.child
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            self.child = None;
        }

        if let Some(child) = &mut self.network
            && let Ok(Some(status)) = child.try_wait()
        {
            self.network = None;

            if !status.success() && !self.network_retried && self.enabled {
                self.network_retried = true;

                if let Some(path) = executable() {
                    match start(&path, socket, signals, true) {
                        Ok(child) => self.network = Some(child),
                        Err(error) => {
                            stilra_log::warn!("app", "network secret agent restart failed: {error}")
                        }
                    }
                }
            }
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        stop(&mut self.child);
        stop(&mut self.network);
    }
}

fn executable() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("stilra-polkit"))
        .filter(|path| super::is_executable(path))
        .or_else(|| super::executable("stilra-polkit"))
}

fn start(path: &Path, socket: &str, signals: &Signals, network: bool) -> io::Result<Child> {
    let mut command = Command::new(path);
    command.arg("--watch-parent");

    if network {
        command.arg("--network");
    }

    command
        .stdin(Stdio::piped())
        .envs(super::SESSION_ENV)
        .env("WAYLAND_DISPLAY", socket);
    signals.restore_in_child(&mut command);

    command.spawn()
}

fn stop(child: &mut Option<Child>) {
    if let Some(mut child) = child.take() {
        drop(child.stdin.take());
        let _ = child.wait();
    }
}
