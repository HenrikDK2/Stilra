use std::{io, path::Path, process::Command, sync::atomic::Ordering, time::Duration};

use stilra_sys::time::monotonic_ns;

use super::{Entry, Location, Request};

const MAX_OUTPUT: usize = 1024 * 1024;
pub(super) const MAX_ENTRIES: usize = 4096;
pub(super) const TIMEOUT: Duration = Duration::from_secs(15);

pub fn list(request: &Request) -> io::Result<Vec<Entry>> {
    list_with(Path::new("gio"), request)
}

pub(super) fn list_with(gio: &Path, request: &Request) -> io::Result<Vec<Entry>> {
    let started = monotonic_ns();
    let location_type = request.location.kind();
    stilra_log::debug!(
        "network",
        phase = "list",
        location_type = location_type,
        status = "started",
        "Network listing started"
    );
    let result = if request.location.lists_servers() {
        super::discovery::list(gio, request)
    } else {
        run(gio, request, &request.location, TIMEOUT)
    };
    let elapsed_ms = monotonic_ns().saturating_sub(started) / 1_000_000;
    match &result {
        Ok(entries) => stilra_log::info!(
            "network",
            phase = "list",
            location_type = location_type,
            elapsed_ms = elapsed_ms,
            status = "complete",
            count = entries.len(),
            "Network listing completed"
        ),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => stilra_log::debug!(
            "network",
            phase = "list",
            location_type = location_type,
            elapsed_ms = elapsed_ms,
            status = "cancelled",
            error_kind = error.kind(),
            "Network listing cancelled"
        ),
        Err(error) => stilra_log::warn!(
            "network",
            phase = "list",
            location_type = location_type,
            elapsed_ms = elapsed_ms,
            status = "failed",
            error_kind = error.kind(),
            "Network listing failed"
        ),
    }
    result
}

pub(super) fn run(
    gio: &Path,
    request: &Request,
    location: &Location,
    timeout: Duration,
) -> io::Result<Vec<Entry>> {
    let mut command = Command::new(gio);
    command
        .args([
            "list",
            "--print-uris",
            "--attributes=standard::target-uri",
            "--",
        ])
        .arg(location.gvfs_uri().as_ref())
        .env("LC_ALL", "C");
    let (status, bytes) = stilra_sys_proc::process_output::run_timeout(
        command,
        timeout,
        || request.stop.load(Ordering::Relaxed),
        MAX_OUTPUT + 1,
    )
    .map_err(safe_error)?;
    if !status.success() {
        return Err(io::Error::other("Could not browse this network location"));
    }
    if bytes.len() > MAX_OUTPUT {
        return Err(io::Error::other("The network returned too many entries"));
    }
    parse(location, &bytes)
}

fn safe_error(error: io::Error) -> io::Error {
    let detail = match error.kind() {
        io::ErrorKind::Interrupted => "Network browsing was cancelled",
        io::ErrorKind::TimedOut => "The network did not respond in time",
        io::ErrorKind::NotFound => "Network browsing requires GIO and the GVfs SMB backend",
        _ => "Could not browse this network location",
    };
    io::Error::new(error.kind(), detail)
}

pub(super) fn parse(current: &Location, bytes: &[u8]) -> io::Result<Vec<Entry>> {
    let output = std::str::from_utf8(bytes)
        .map_err(|_| io::Error::other("The network returned invalid entries"))?;
    let mut entries = Vec::new();
    for line in output.lines() {
        if line.len() > 64 * 1024 {
            return Err(io::Error::other("The network returned an oversized entry"));
        }
        let mut fields = line.splitn(4, '\t');
        let (Some(_uri), Some(_size), Some(kind), Some(attributes)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !matches!(kind, "(shortcut)" | "(mountable)") {
            continue;
        }
        let Some(target) = attributes.strip_prefix("standard::target-uri=") else {
            continue;
        };
        let Ok(location) = current.browse_target(target) else {
            continue;
        };
        if location == *current
            // perf-ok: small bounded `entries`; linear scan beats building an index
            || entries
                .iter()
                .any(|entry: &Entry| entry.location == location)
        {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            return Err(io::Error::other("The network returned too many entries"));
        }
        entries.push(Entry {
            name: location.label(),
            location,
        });
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    Ok(entries)
}
