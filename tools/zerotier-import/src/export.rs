//! Reads exports without following links, publishes snapshots atomically.

use crate::directory::{MAX_OUTPUT, check, identifier, snapshot};
use crate::json::Json;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_INPUT: u64 = 8 * 1024 * 1024;

const O_NONBLOCK: i32 = 0o4000;
#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
const O_NOFOLLOW: i32 = 0o400000;

/// Why one network's export produced no snapshot.
pub enum Failure {
    /// No export file: the published snapshot is withdrawn without complaint.
    Missing,
    /// Unreadable or invalid: the snapshot is withdrawn and the run fails.
    Rejected,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

fn read_export(path: &Path, network: &str, provider: &Json) -> Result<Vec<u8>, Failure> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(path)
        .map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                Failure::Missing
            } else {
                Failure::Rejected
            }
        })?;
    let metadata = file.metadata().map_err(|_| Failure::Rejected)?;

    if !metadata.is_file() || metadata.len() > MAX_INPUT {
        return Err(Failure::Rejected);
    }

    let mut raw = Vec::new();
    File::take(file, MAX_INPUT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Failure::Rejected)?;

    if raw.len() as u64 > MAX_INPUT {
        return Err(Failure::Rejected);
    }

    let data = Json::parse(&raw).map_err(|_| Failure::Rejected)?;
    let provider = provider.as_str().unwrap_or("");

    snapshot(&data, network, provider, metadata.mtime(), now()).map_err(|_| Failure::Rejected)
}

/// Write a private temporary file beside `path`, set mode 0640 and rename it into place.
fn publish(path: &Path, payload: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    let temporary = path.with_file_name(format!(".{name}.{}.{unique}.tmp", std::process::id()));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let written = output
        .write_all(payload)
        .and_then(|()| output.flush())
        .and_then(|()| output.set_permissions(fs::Permissions::from_mode(0o640)))
        .and_then(|()| fs::rename(&temporary, path));

    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    written
}

fn withdraw(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Refresh every configured network. `Ok(false)` means at least one export was rejected; `Err`
/// is a fatal problem (bad network ID in the configuration, unwritable output).
pub fn refresh(networks: &[(String, Json)], source: &Path, output: &Path) -> Result<bool, String> {
    let mut failed = false;
    let mut errors = Vec::new();
    let mut file = String::new();

    for (index, (network, provider)) in networks.iter().enumerate() {
        check(identifier(&Json::Str(network.clone()), 16).is_ok_and(|id| id == *network))
            .map_err(|_| "Invalid member directory".to_string())?;
        file.clear();
        file.push_str(network);
        file.push_str(".json");
        let path = output.join(&file);

        let result = match read_export(&source.join(&file), network, provider) {
            Ok(payload) => {
                debug_assert!(payload.len() <= MAX_OUTPUT);
                publish(&path, &payload)
            }
            Err(Failure::Missing) => withdraw(&path),
            Err(Failure::Rejected) => {
                failed = true;
                withdraw(&path)
            }
        };

        if let Err(error) = result {
            errors.push(format!("network {}: {error}", index + 1));
        }
    }

    if errors.is_empty() {
        Ok(!failed)
    } else {
        Err(errors.join(", "))
    }
}
