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
    polkit_retried: bool,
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
        self.polkit_retried = false;
        self.network_retried = false;

        if enabled {
            if let Some(path) = executable() {
                let polkit = start(&path, socket, signals, false)
                    .inspect_err(|error| launch_failed("polkit", "launch", error))
                    .map(|child| self.child = Some(child));
                let network = start(&path, socket, signals, true)
                    .inspect_err(|error| launch_failed("network-secret", "launch", error))
                    .map(|child| self.network = Some(child));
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
        self.reap_with(|network| restart(socket, signals, network));
    }

    fn reap_with(&mut self, mut restart: impl FnMut(bool) -> io::Result<Child>) {
        reap_agent(
            &mut self.child,
            &mut self.polkit_retried,
            self.enabled,
            "polkit",
            || restart(false),
        );
        reap_agent(
            &mut self.network,
            &mut self.network_retried,
            self.enabled,
            "network-secret",
            || restart(true),
        );
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        stop(&mut self.child);
        stop(&mut self.network);
    }
}

fn reap_agent(
    child: &mut Option<Child>,
    retried: &mut bool,
    enabled: bool,
    role: &'static str,
    restart: impl FnOnce() -> io::Result<Child>,
) {
    let Some(process) = child.as_mut() else {
        return;
    };
    let status = match process.try_wait() {
        Ok(Some(status)) => status,
        Ok(None) => return,
        Err(error) => {
            stilra_log::warn!(
                "app",
                role = role,
                error_kind = error.kind(),
                "credential agent status unavailable"
            );
            return;
        }
    };
    *child = None;

    let retry = enabled && !status.success() && !*retried;
    stilra_log::info!(
        "app",
        role = role,
        status = status,
        retry = retry,
        "credential agent exited"
    );
    if retry {
        *retried = true;
        match restart() {
            Ok(process) => *child = Some(process),
            Err(error) => launch_failed(role, "restart", &error),
        }
    }
}

fn launch_failed(role: &'static str, phase: &'static str, error: &io::Error) {
    stilra_log::warn!(
        "app",
        role = role,
        phase = phase,
        error_kind = error.kind(),
        "credential agent launch failed"
    );
}

fn restart(socket: &str, signals: &Signals, network: bool) -> io::Result<Child> {
    let path = executable().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Credential agent executable unavailable",
        )
    })?;
    start(&path, socket, signals, network)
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

const STOP_GRACE: std::time::Duration = std::time::Duration::from_millis(100);
const STOP_POLL: std::time::Duration = std::time::Duration::from_millis(5);

fn stop(child: &mut Option<Child>) {
    stop_with_grace(child, STOP_GRACE);
}

fn stop_with_grace(child: &mut Option<Child>, grace: std::time::Duration) {
    let Some(mut child) = child.take() else {
        return;
    };
    drop(child.stdin.take());

    let deadline = stilra_sys::time::instant() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {}
        }
        let Some(remaining) = deadline.checked_duration_since(stilra_sys::time::instant()) else {
            break;
        };
        if stilra_sys::event::Timer::sleep(remaining.min(STOP_POLL)).is_err() {
            break;
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests;
