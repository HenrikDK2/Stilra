//! Discover the active compositor and manage one capture per display.

use crate::host::{self, errno_text, value_error};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Use the Wayland display to scope IPC and the collector lease.
pub struct Session {
    pub display: String,
    pub runtime: PathBuf,
    /// The compositor's profile datagram socket (`$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.profile`).
    pub profile: PathBuf,
    /// This collector's control socket (`stilra-profile stop`).
    pub control: PathBuf,
    pub lock: PathBuf,
}

impl Session {
    pub fn new() -> io::Result<Self> {
        let variable = |name| std::env::var(name).unwrap_or_default();
        Self::with(variable("WAYLAND_DISPLAY"), variable("XDG_RUNTIME_DIR"))
    }

    pub fn with(display: String, runtime: String) -> io::Result<Self> {
        if display.is_empty() || runtime.is_empty() {
            return Err(value_error(
                "WAYLAND_DISPLAY and XDG_RUNTIME_DIR must identify a Stilra session",
            ));
        }

        host::validate_name(&display, "WAYLAND_DISPLAY")?;

        let runtime = PathBuf::from(runtime);
        let socket = host::normalized(&runtime.join(&display));
        let mut profile = socket.clone().into_os_string();
        profile.push(".profile");
        let key = &stilra_os_api::sha256::hex(socket.as_os_str().as_encoded_bytes())[..12];

        Ok(Self {
            display,
            control: runtime.join(format!("profile-{key}.sock")),
            lock: runtime.join(format!("profile-{key}.lock")),
            profile: PathBuf::from(profile),
            runtime,
        })
    }

    /// A fresh `$XDG_STATE_HOME/stilra/profiles/{prefix}{UTC stamp}-XXXXXXXX` directory.
    pub fn capture_path(&self, prefix: &str) -> io::Result<PathBuf> {
        let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
        let root = state
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| host::home().join(".local/state"));
        let profiles = root.join("stilra/profiles");

        host::validate_prefix(prefix)?;
        host::create_private_dir(&profiles)?;

        host::mkdtemp(&format!("{prefix}{}-", host::utc_stamp()), &profiles)
    }

    /// Take the display's collector lease; the returned file holds it until dropped.
    pub fn acquire(&self) -> io::Result<File> {
        let lock = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.lock)
            .map_err(|error| host::os_error(error, &self.lock))?;

        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(value_error("a profile is already active for this display"));
            }
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }

        // A stale socket that stays makes the bind that follows fail with its own error.
        if let Err(error) = fs::remove_file(&self.control)
            && error.kind() != io::ErrorKind::NotFound
        {
            stilra_log::warn!("profile", "cannot remove the old control socket: {error}");
        }

        Ok(lock)
    }

    /// Profile sockets of session components (`….profile.PID`), by PID.
    pub fn components(&self) -> BTreeMap<i64, PathBuf> {
        let Some(parent) = self.profile.parent() else {
            return BTreeMap::new();
        };

        let prefix = format!(
            "{}.",
            self.profile
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        );

        host::names(parent)
            .into_iter()
            .filter_map(|name| {
                let suffix = name.strip_prefix(&prefix)?;
                let pid = suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
                    .then(|| suffix.parse().ok())??;
                let path = parent.join(&name);
                fs::metadata(&path)
                    .is_ok_and(|metadata| metadata.file_type().is_socket())
                    .then_some((pid, path))
            })
            .collect()
    }

    /// Send `command` to the compositor (or a component `endpoint`); return the replying PID.
    pub fn request(&self, command: &str, endpoint: Option<&Path>) -> io::Result<i64> {
        self.exchange(command, endpoint).map(|(pid, _)| pid)
    }

    /// Ask the compositor to sample its memory now; best effort, never waits.
    pub fn sample_memory(&self) -> io::Result<()> {
        let channel = UnixDatagram::unbound()?;
        channel.set_nonblocking(true)?;

        match channel.send_to(b"memory", &self.profile) {
            Err(error)
                if !matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::NotFound
                        | io::ErrorKind::ConnectionRefused
                ) =>
            {
                Err(io::Error::new(error.kind(), errno_text(&error)))
            }

            _ => Ok(()),
        }
    }

    /// One request/reply datagram; the reply must carry the compositor's credentials.
    pub fn exchange(&self, command: &str, endpoint: Option<&Path>) -> io::Result<(i64, String)> {
        let directory = host::mkdtemp("pf", &self.runtime)?;
        let reply = send_receive(
            &directory.join("s"),
            endpoint.unwrap_or(&self.profile),
            command,
        );
        host::remove_tree(&directory);
        let (message, credentials) = reply.map_err(|error| match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
                io::Error::new(io::ErrorKind::TimedOut, "timed out")
            }
            _ => io::Error::new(error.kind(), errno_text(&error)),
        })?;

        if message != "ok" && !message.starts_with("ok ") {
            let verb = command.split_whitespace().next().unwrap_or_default();
            return Err(value_error(format!("compositor profile {verb}: {message}")));
        }

        match credentials {
            Some(found) if found.uid == host::uid() && found.pid > 0 => {
                let rest = message.strip_prefix("ok").unwrap_or(&message);
                Ok((
                    i64::from(found.pid),
                    rest.strip_prefix(' ').unwrap_or(rest).to_owned(),
                ))
            }
            _ => Err(value_error("profile response lacks compositor credentials")),
        }
    }

    /// `sync` every component in parallel; `{pid: error}` for those that did not deliver a trace.
    pub fn finish_components(
        &self,
        endpoints: &BTreeMap<i64, PathBuf>,
        directory: &Path,
    ) -> BTreeMap<i64, String> {
        let items: Vec<(&i64, &PathBuf)> = endpoints.iter().collect();
        let mut errors = BTreeMap::new();

        for chunk in items.chunks(8) {
            std::thread::scope(|scope| {
                let workers: Vec<_> = chunk
                    .iter()
                    .map(|(pid, endpoint)| {
                        scope.spawn(move || (**pid, self.finish_component(**pid, endpoint)))
                    })
                    .collect();

                for ((pid, _), worker) in chunk.iter().zip(workers) {
                    match worker.join() {
                        Ok((_, None)) => {}
                        Ok((_, Some(error))) => {
                            errors.insert(**pid, error);
                        }
                        Err(_) => {
                            errors.insert(**pid, "component sync worker panicked".into());
                        }
                    }
                }
            });
        }

        let traced: std::collections::HashSet<_> = host::names(directory)
            .into_iter()
            .filter_map(|name| {
                let (_, suffix) = name.strip_suffix(".trace.json")?.rsplit_once('-')?;
                let pid = suffix.parse::<i64>().ok()?;
                let file = directory.join(name).symlink_metadata().ok()?;
                (file.is_file() && file.len() != 0).then_some(pid)
            })
            .collect();
        for &pid in endpoints.keys() {
            if !traced.contains(&pid) {
                errors
                    .entry(pid)
                    .or_insert_with(|| "component returned no trace file".into());
            }
        }
        errors
    }
    fn finish_component(&self, pid: i64, endpoint: &Path) -> Option<String> {
        match self.request("sync", Some(endpoint)) {
            Err(error) => return Some(error.to_string()),
            Ok(actual) if pid != actual => {
                return Some(format!("component changed from {pid} to {actual}"));
            }
            Ok(_) => {}
        }

        None
    }

    /// Ask the running collector over its control socket; `None` when none is listening.
    /// `late` runs after the command was sent and may return a line the collector uses while
    /// it is still working (the stop's workload description).
    pub fn command_then(
        &self,
        command: &str,
        late: impl FnOnce() -> Option<String>,
    ) -> io::Result<Option<String>> {
        let mut channel = match UnixStream::connect(&self.control) {
            Ok(channel) => channel,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(None);
            }

            Err(error) => return Err(io::Error::new(error.kind(), errno_text(&error))),
        };

        channel.write_all(command.as_bytes())?;
        channel.write_all(b"\n")?;
        channel.flush()?;

        if let Some(line) = late() {
            channel.write_all(line.as_bytes())?;
        }

        channel.shutdown(Shutdown::Write)?;
        let mut response = Vec::new();
        channel.take(64 * 1024).read_to_end(&mut response)?;

        Ok(Some(String::from_utf8_lossy(&response).trim().to_owned()))
    }
}

fn send_receive(
    local: &Path,
    remote: &Path,
    command: &str,
) -> io::Result<(String, Option<stilra_sys::passcred::Credentials>)> {
    let channel = stilra_os_api::private_socket::bind_datagram(local)?;
    channel.set_nonblocking(false)?;
    stilra_sys::passcred::enable(&channel)?;
    channel.set_read_timeout(Some(Duration::from_secs(15)))?;
    channel.set_write_timeout(Some(Duration::from_secs(15)))?;
    channel.connect(remote)?;
    channel.send(command.as_bytes())?;
    let mut buffer = vec![0; 8192];
    let (bytes, credentials) = stilra_sys::passcred::recv(&channel, &mut buffer)?;

    Ok((
        String::from_utf8_lossy(&buffer[..bytes]).into_owned(),
        credentials,
    ))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod security_tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn session_rejects_wayland_display_traversal() {
        for bad in ["", ".", "..", "../escape", "a/b", "wayland..0", "a\0b"] {
            assert!(
                Session::with(bad.into(), "/run/user/1000".into()).is_err(),
                "WAYLAND_DISPLAY={bad:?} must be rejected"
            );
        }

        let ok = Session::with("wayland-0".into(), "/run/user/1000".into()).unwrap();
        assert_eq!(
            ok.profile,
            PathBuf::from("/run/user/1000/wayland-0.profile")
        );
    }
}
