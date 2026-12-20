//! Save flight recorder data.

use crate::host::{self, TICKS};
use crate::json::{self, Dict, Style, Value};
use crate::session::Session;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Kept automatic captures (`previous[19:]` are deleted before the new one lands).
const KEEP_AUTOMATIC: usize = 19;

fn reason_text(reason: &str) -> Option<&'static str> {
    match reason {
        "manual" => Some("Profile dump shortcut"),
        "severe" => Some("A frame exceeded four refresh periods"),
        "repeated" => Some("Three frame misses within one second"),
        _ => None,
    }
}

/// Ask the compositor to dump its rolling buffers from `cutoff` into `directory`; report it.
/// `ask`: the owner pressed the key, so offer the optional workload description.
fn capture(
    session: &Session,
    cutoff: i64,
    trigger: &str,
    directory: &Path,
    ask: bool,
) -> io::Result<()> {
    let components = session.components();
    let end = stilra_sys::time::monotonic_ns() as i64;
    let expected_pid = session.request("status", None)?;
    let (pid, dump_memory) = crate::record::dump_memory(
        session,
        expected_pid,
        directory,
        &format!("rolling {cutoff}"),
    )?;
    let mut metadata = Dict::new();
    let identity = host::identity()?;
    metadata.extend(
        identity
            .as_dict()
            .into_iter()
            .flat_map(Dict::iter)
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    metadata.insert("wm_pid", pid);
    metadata.insert("wayland_display", session.display.as_str());
    metadata.insert("os_release", host::os_release());
    metadata.insert(
        "diagnostics",
        crate::metadata::build_metadata(&crate::metadata::Identities::new(pid)),
    );
    metadata.insert("mode", "rolling");
    metadata.insert("deep_perf", false);
    metadata.insert("dump_memory", dump_memory);
    metadata.insert(
        "missing_component_dumps",
        crate::record::missing(session.finish_components(&components, directory)),
    );
    metadata.insert(
        "workload",
        ask.then(|| crate::workload::ask(false)).flatten(),
    );
    metadata.insert("duration_ns", end - cutoff);
    metadata.insert("start_mono_ns", cutoff);
    metadata.insert("collector_cpu_percent", 0);
    metadata.insert("clock_ticks", TICKS);
    metadata.insert("trigger", trigger);
    metadata.insert("scenario", false);
    let samples = directory.join("samples.jsonl");
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&samples)
        .map_err(|error| host::os_error(error, &samples))?;
    let mut text = json::dumps(&Value::Dict(metadata), Style::Spaced);
    text.push('\n');
    crate::report::atomic(directory, "capture.json", text.as_bytes())?;
    crate::report::report(directory, Some(&session.runtime))?;

    Ok(())
}

/// Delete all but the newest kept `auto-*` captures, under `.auto.lock`, then land `pending`.
fn land_automatic(pending: &Path, directory: &Path) -> io::Result<()> {
    let root = directory.parent().unwrap_or(Path::new("."));
    let lock_path = root.join(".auto.lock");
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lock_path)
        .map_err(|error| host::os_error(error, &lock_path))?;
    lock.lock()?;
    let mut previous: Vec<(i128, PathBuf)> = host::names(root)
        .into_iter()
        .filter(|name| name.starts_with("auto-"))
        .map(|name| root.join(name))
        .filter(|path| path.is_dir())
        .filter_map(|path| {
            let metadata = fs::metadata(&path).ok()?;
            Some((
                i128::from(metadata.mtime()) * 1_000_000_000 + i128::from(metadata.mtime_nsec()),
                path,
            ))
        })
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    previous.sort_by_key(|item| std::cmp::Reverse(item.0));

    for (_, expired) in previous.iter().skip(KEEP_AUTOMATIC) {
        fs::remove_dir_all(expired)?;
    }

    fs::rename(pending, directory)?;
    drop(lock);

    Ok(())
}

/// Save the flight recorder since `cutoff` (`stilra-profile _rolling REASON CUTOFF`); the
/// profile key's manual saves are zipped and announced through the compositor.
pub fn flight_recorder(session: &Session, reason: &str, cutoff: i64) -> io::Result<()> {
    let manual = reason == "manual";
    let pending = session.capture_path(".pending-")?;
    let name = pending
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let landed = format!(
        "{}{}",
        if manual { "" } else { "auto-" },
        name.strip_prefix(".pending-").unwrap_or(&name)
    );
    let directory = pending.with_file_name(landed);

    let saved = (|| {
        let trigger = reason_text(reason)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, crate::py::repr_str(reason)))?;
        capture(session, cutoff, trigger, &pending, manual)?;

        if manual {
            fs::rename(&pending, &directory)
        } else {
            land_automatic(&pending, &directory)
        }
    })();

    if let Err(error) = saved {
        host::remove_tree(&pending);

        if manual {
            session.request(&format!("notice Profile capture failed: {error}"), None)?;
        }

        return Err(error);
    }

    if manual {
        let skip = std::env::var_os("STILRA_PROFILE_NO_ZIP").is_some_and(|value| !value.is_empty());

        let archive = if skip {
            None
        } else {
            crate::bundle::publish(&directory)
        };
        let saved = archive.unwrap_or_else(|| directory.clone());
        session.request(&format!("notice Profile saved: {}", saved.display()), None)?;
    }

    Ok(())
}
