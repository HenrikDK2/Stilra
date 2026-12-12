//! Process controls. A selection identifies an incarnation of a PID, never a PID alone.
use crate::metrics::{Key, stat_identity};
use std::{fs, io};
use stilra_sys::{
    peercred::{PeerProcess, effective_uid},
    scheduling::set_thread_nice,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Suspend,
    Resume,
    End,
    ForceEnd,
    /// Linux nice value of the process's main thread.
    Priority(i32),
}

fn reserved(pid: u32) -> bool {
    pid <= 1 || pid == std::process::id()
}

/// Shared by the UI and the last check against live procfs data.
pub fn protected(key: Key, uid: u32, name: &str) -> bool {
    // Nix wraps several session binaries. Linux truncates comm to 15 bytes.
    let name = name.strip_prefix('.').unwrap_or(name);
    let name = name.strip_suffix("-wrapped").unwrap_or(name);
    reserved(key.pid)
        || uid != effective_uid()
        || matches!(
            name,
            "init"
                | "systemd"
                | "dbus-daemon"
                | "dbus-broker"
                | "dbus-broker-lau"
                | "dbus-broker-launch"
                | "stilra-session"
                | "wm"
                | "wm-portal"
                | "panel"
                | "lock"
                | "stilra-polkit"
                | "stilra-greeter"
                | "Xwayland"
        )
}

// Check real, effective, saved and filesystem UIDs. Directory ownership alone
// cannot establish ownership of a process running with changed credentials.
fn owned_by(status: &str, uid: u32) -> bool {
    let mut owned = false;
    for line in status.lines() {
        if let Some(values) = line.strip_prefix("Uid:") {
            owned = values
                .split_ascii_whitespace()
                .map(|value| value.parse::<u32>().ok())
                .eq([Some(uid); 4]);
        }
        // Kernel threads can share a privileged user's UID.
        if let Some(value) = line.strip_prefix("Kthread:")
            && value.trim() != "0"
        {
            return false;
        }
    }
    owned
}

pub fn apply(key: Key, action: Action) -> io::Result<()> {
    if reserved(key.pid) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Acquire the handle before re-reading the selection. Never fall back to
    // signalling a numeric PID if the kernel cannot provide a stable handle.
    let process = PeerProcess::from_pid(key.pid)?;
    let uid = effective_uid();
    let status = fs::read(format!("/proc/{}/status", key.pid))?;
    if !owned_by(&String::from_utf8_lossy(&status), uid) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let bytes = fs::read(format!("/proc/{}/stat", key.pid))?;
    let stat = String::from_utf8_lossy(&bytes);
    let (current, name, state) = stat_identity(&stat).ok_or(io::ErrorKind::InvalidData)?;
    if current != key || matches!(state, 'Z' | 'X' | 'x') {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Process has exited",
        ));
    }
    if protected(current, uid, name) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    match action {
        Action::Suspend => process.suspend(),
        Action::Resume => process.resume(),
        Action::End => {
            process.terminate()?;
            // SIGTERM stays pending until a job-control stop is lifted.
            if state == 'T' {
                process.resume()?;
            }
            Ok(())
        }
        Action::ForceEnd => process.force_terminate(),
        // Linux setpriority only accepts a numeric TID. Keep the start-time
        // check adjacent to this call and propagate kernel permission errors.
        Action::Priority(nice) => set_thread_nice(key.pid, nice),
    }
}
