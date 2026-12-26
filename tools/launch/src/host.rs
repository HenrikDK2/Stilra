//! Host facts the sandbox needs: the passwd entry, host paths to hide, the cargo registry.

use crate::common::Result;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct User {
    pub uid: u32,
    pub name: String,
    pub home: PathBuf,
    pub shell: String,
}

pub fn user() -> User {
    let uid = fs::metadata("/proc/self").map_or(0, |meta| meta.uid());
    let text = fs::read_to_string("/etc/passwd").unwrap_or_default();

    for line in text.lines() {
        let field: Vec<&str> = line.split(':').collect();

        if field.len() >= 7 && field[2].parse() == Ok(uid) {
            return User {
                uid,
                name: field[0].into(),
                home: field[5].into(),
                shell: field[6].into(),
            };
        }
    }

    let var = |key: &str, default: &str| std::env::var(key).unwrap_or_else(|_| default.into());

    User {
        uid,
        name: var("USER", "user"),
        home: var("HOME", "/").into(),
        shell: var("SHELL", "/bin/sh"),
    }
}

/// Resolve an existing prefix before appending missing components.
pub fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute =
        std::path::absolute(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut suffix = Vec::new();
    for prefix in absolute.ancestors() {
        match fs::canonicalize(prefix) {
            Ok(mut resolved) => {
                resolved.extend(suffix.into_iter().rev());
                return Ok(crate::common::repo::normalize(&resolved));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                suffix.push(
                    prefix
                        .file_name()
                        .ok_or_else(|| format!("unresolved {}", path.display()))?,
                );
            }
            Err(error) => return Err(format!("{}: {error}", prefix.display())),
        }
    }
    Err(format!("unresolved {}", path.display()))
}

/// Host home, or its entries other than the ancestors of paths mounted inside it.
///
/// The cargo registry is mounted at its host path, which may sit under the home directory; the
/// home directory then exists in the sandbox but must hold nothing else.
fn unmounted(home: &Path, mounted: &[PathBuf]) -> Vec<PathBuf> {
    let inside: Vec<&PathBuf> = mounted.iter().filter(|p| p.starts_with(home)).collect();

    if inside.is_empty() {
        return vec![home.to_path_buf()];
    }

    let (mut found, mut pending) = (Vec::new(), vec![home.to_path_buf()]);

    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };

        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort_unstable();

        for entry in entries {
            // perf-ok: small bounded `inside`; linear scan beats building an index
            if inside.iter().any(|p| **p == entry) {
                continue;
            }

            if inside.iter().any(|p| p.starts_with(&entry)) {
                pending.push(entry);
            } else {
                found.push(entry);
            }
        }
    }

    if found.is_empty() {
        found.push(home.join(".stilra-no-such-entry"));
    }

    found
}

fn unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);

    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok());

        match (bytes[at], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

pub fn host_paths(home: &Path, runtime: &str, mounted: &[PathBuf]) -> Vec<OsString> {
    let env = |key: &str| std::env::var(key).ok();
    let host_runtime = PathBuf::from(env("XDG_RUNTIME_DIR").unwrap_or_else(|| runtime.into()));
    let display = env("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let mut paths = unmounted(home, mounted);
    paths.push(host_runtime.join("bus"));
    paths.push(host_runtime.join(display));

    for address in env("DBUS_SESSION_BUS_ADDRESS")
        .unwrap_or_default()
        .split(';')
    {
        if let Some(fields) = address.strip_prefix("unix:") {
            let found = fields.split(',').filter_map(|f| f.strip_prefix("path="));
            paths.extend(found.map(|path| PathBuf::from(unquote(path))));
        }
    }

    paths.into_iter().map(PathBuf::into_os_string).collect()
}

pub fn host_state_paths(home: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut homes = vec![home.to_path_buf()];
    homes.extend(
        std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from),
    );
    let mut paths: Vec<PathBuf> = homes.iter().map(|h| h.join(".local/state")).collect();

    for key in ["XDG_STATE_HOME", "STILRA_LOG_DIR"] {
        let value = std::env::var_os(key).map(PathBuf::from);
        paths.extend(value.filter(|path| path.is_absolute()));
    }

    paths.iter().map(|path| resolve(path)).collect()
}

/// Fill the host cargo registry before the offline sandbox starts: it binds the registry
/// read-only and cannot fetch, so a fresh container fails on the first crate otherwise.
pub fn prefetch_registry(repo: &Path, cargo_home: &Path) -> Result<()> {
    let fetch = |extra: &[&str], quiet: bool| {
        let mut command = Command::new("cargo");
        command
            .args(["fetch", "--locked"])
            .args(extra)
            .arg("--quiet")
            .env("CARGO_HOME", cargo_home)
            .current_dir(repo);

        if quiet {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }

        command.status()
    };

    match fetch(&["--offline"], true) {
        Ok(status) if status.success() => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cargo fetch --locked: {error}")),
        Ok(status) => {
            if let Some(signal) = status.signal() {
                return Err(format!(
                    "cargo fetch --locked interrupted by signal {signal}"
                ));
            }
        }
    }

    let status = fetch(&[], false).map_err(|error| format!("cargo fetch --locked: {error}"))?;

    if !status.success() {
        return Err("cargo fetch --locked failed".into());
    }

    Ok(())
}
