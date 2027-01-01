//! Process identity, protections, typed errors, and zero-alloc formatting shared
//! across all task-manager crates and the priority helper.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

use std::{fs, io, os::fd::AsRawFd};
use stilra_sys::peercred::effective_uid;

pub mod actions;
pub mod error;
pub mod format;

pub type Selection = (Key, u32);

pub const NICE: [i32; 5] = [10, 5, 0, -5, -10];
pub const SAMPLE_NS: u64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Key {
    pub pid: u32,
    pub start_ticks: u64,
}

/// Linux comm may itself contain spaces, closing parentheses and newlines.
#[inline]
pub fn stat_fields(text: &str) -> Option<(&str, &str, &str)> {
    let (pid, rest) = text.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(") ")?;
    Some((pid, name, rest))
}

#[inline]
pub fn stat_identity(text: &str) -> Option<(Key, &str, char)> {
    let (pid, name, rest) = stat_fields(text)?;
    let mut fields = rest.split_ascii_whitespace();
    let state = fields.next()?.parse().ok()?;
    let start_ticks = fields.nth(18)?.parse().ok()?;
    Some((
        Key {
            pid: pid.parse().ok()?,
            start_ticks,
        },
        name,
        state,
    ))
}

#[inline]
pub fn reserved(pid: u32) -> bool {
    pid <= 1 || pid == std::process::id()
}

/// Shared by the UI and the last check against live procfs data.
#[inline]
pub fn protected(key: Key, uid: u32, name: &str) -> bool {
    uid != effective_uid() || restricted(key, name)
}

#[inline]
pub fn restricted(key: Key, name: &str) -> bool {
    reserved(key.pid) || protected_name(name)
}

fn protected_name(name: &str) -> bool {
    // Nix wraps several session binaries. Linux truncates comm to 15 bytes.
    let name = name.strip_prefix('.').unwrap_or(name);
    let name = name.strip_suffix("-wrapped").unwrap_or(name);
    matches!(
        name,
        "init"
            | "systemd"
            | "dbus-daemon"
            | "dbus-broker"
            | "dbus-broker-lau"
            | "dbus-broker-launch"
            | "stilra-session"
            | "stilra-task-man"
            | "stilra-task-ma"
            | "stilra-wm"
            | "stilra-wm-wrap"
            | "stilra-portal"
            | "stilra-panel"
            | "stilra-panel-w"
            | "stilra-lock"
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

// Keep argv comfortably below the Linux exec limit, including pointer overhead.
pub const MAX_TARGETS: usize = 1024;

pub fn validate_request(action: actions::Action, keys: &[Selection]) -> io::Result<()> {
    if keys.len() > MAX_TARGETS {
        return Err(error::Error::TooManyTargets {
            max: MAX_TARGETS,
            got: keys.len(),
        }
        .into());
    }
    let mut pids = std::collections::BTreeSet::new();
    if matches!(action, actions::Action::Priority(nice) if !NICE.contains(&nice))
        || keys.is_empty()
        || keys
            .iter()
            .any(|(key, _)| reserved(key.pid) || key.pid > i32::MAX as u32 || !pids.insert(key.pid))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

pub struct Target {
    directory: fs::File,
    key: Key,
    uid: u32,
}

impl Target {
    pub fn open(key: Key, uid: u32) -> io::Result<Self> {
        if reserved(key.pid) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let directory = fs::File::open(format!("/proc/{}", key.pid))?;
        Ok(Self {
            directory,
            key,
            uid,
        })
    }

    /// Check all four UIDs last. A pinned directory cannot follow a recycled PID.
    pub fn check(&self) -> io::Result<char> {
        let Self { key, uid, .. } = *self;
        let base = format!("/proc/self/fd/{}", self.directory.as_raw_fd());
        let bytes = fs::read(format!("{base}/stat"))?;
        let stat = String::from_utf8_lossy(&bytes);
        let (current, name, state) = stat_identity(&stat).ok_or(io::ErrorKind::InvalidData)?;
        if current != key || matches!(state, 'Z' | 'X' | 'x') {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Process has exited",
            ));
        }
        if protected_name(name) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let bytes = fs::read(format!("{base}/status"))?;
        let status = String::from_utf8_lossy(&bytes);
        let leader = status
            .lines()
            .find_map(|line| line.strip_prefix("Tgid:")?.trim().parse::<u32>().ok());
        if leader != Some(key.pid) || !owned_by(&status, uid) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }

        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    #[test]
    fn oversized_and_duplicate_requests_are_rejected_before_authorization() {
        let key = Key {
            pid: u32::from(u16::MAX) + std::process::id(),
            start_ticks: 99,
        };
        let error = validate_request(
            actions::Action::Priority(-10),
            &vec![(key, 42); MAX_TARGETS + 1],
        )
        .unwrap_err();
        assert!(error.to_string().contains("Select at most"));
        assert!(
            validate_request(
                actions::Action::Priority(0),
                &[
                    (key, 42),
                    (
                        Key {
                            start_ticks: 100,
                            ..key
                        },
                        42
                    )
                ]
            )
            .is_err()
        );
    }

    #[test]
    fn missing_malformed_or_mixed_user_ids_deny_control() {
        for status in [
            "",
            "Uid:\t42 42 42",
            "Uid:\t42 42 42 0",
            "Uid:\t0 42 42 42",
            "Uid:\t42 0 42 42",
            "Uid:\t42 42 -1 42",
            "Uid:\t42 42 42 42\nKthread:\t1",
        ] {
            assert!(!owned_by(status, 42), "{status}");
        }
        assert!(owned_by("Name:\tx\nUid:\t42 42 42 42\nGid:\t1 1 1 1", 42));
    }
}
