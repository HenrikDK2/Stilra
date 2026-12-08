//! Session cleanup after the compositor exits, and the bounded helper commands it uses.
use std::process::Command;

use stilra_sys::event::SignalWatch;

use super::SESSION_TARGET;

pub fn teardown(signals: &SignalWatch, imported: &[&str]) {
    cleanup(
        signals,
        "systemctl",
        ["--user", "stop", SESSION_TARGET, "graphical-session.target"],
    );
    // D-Bus activation can overwrite entries with empty values but cannot remove them.
    let empty = imported.iter().map(|name| format!("{name}="));
    cleanup(signals, "dbus-update-activation-environment", empty);
    cleanup(
        signals,
        "systemctl",
        ["--user", "unset-environment"]
            .into_iter()
            .chain(imported.iter().copied()),
    );
}

fn cleanup(
    signals: &SignalWatch,
    helper: &str,
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) {
    let mut command = helper_command(helper);
    command.args(args);
    signals.restore_in_child(&mut command);

    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => stilra_log::warn!("cleanup", helper = helper, "exited with {status}"),
        Err(error) => stilra_log::warn!("cleanup", helper = helper, "{error}"),
    }
}

pub fn helper_command(helper: &str) -> Command {
    let mut command = Command::new("timeout");
    command.args(["-k", "1", "10", helper]);

    command
}
