//! Save flight recorder data.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::host::{self, TICKS};
use crate::json::{self, Dict, Style, Value};
use crate::session::Session;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Previous captures retained alongside the new capture.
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
    crate::record::insert_host(&mut metadata, session, pid)?;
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
    crate::files::atomic(directory, "capture.json", text.as_bytes())?;
    crate::report::report(directory, Some(&session.runtime))?;

    Ok(())
}

/// Only collector-owned captures with the generated UTC stamp and nonce expire.
fn automatic(path: &Path) -> bool {
    let Some(name) = path
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|n| n.strip_prefix("auto-"))
    else {
        return false;
    };

    let bytes = name.as_bytes();
    bytes.len() == 25
        && bytes[8] == b'T'
        && &bytes[15..17] == b"Z-"
        && bytes[..8]
            .iter()
            .chain(&bytes[9..15])
            .all(u8::is_ascii_digit)
        && bytes[17..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        && crate::files::read_json(&path.join("capture.json"))
            .is_ok_and(|value| value["mode"].s() == "rolling")
}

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
        .filter(|path| path.symlink_metadata().is_ok_and(|m| m.is_dir()) && automatic(path))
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

    stilra_sys::rename::exclusive(pending, directory)?;
    for (_, expired) in previous.iter().skip(KEEP_AUTOMATIC) {
        fs::remove_dir_all(expired)?;
    }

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
            stilra_sys::rename::exclusive(&pending, &directory)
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

#[test]
fn failed_landing_preserves_previous_and_unrelated_directories() {
    let stage =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".rolling-").unwrap();
    let root = stage.path();
    for i in 0..21 {
        let path = root.join(format!("auto-20260101T000000Z-{i:08}"));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("capture.json"), r#"{"mode":"rolling"}"#).unwrap();
    }

    let unrelated = root.join("auto-personal");
    fs::create_dir(&unrelated).unwrap();
    let pending = root.join("pending");
    fs::create_dir(&pending).unwrap();
    assert!(land_automatic(&pending, &unrelated).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 24);
    land_automatic(&pending, &root.join("auto-new")).unwrap();
    assert!(unrelated.is_dir());
    assert_eq!(fs::read_dir(root).unwrap().count(), 22);
}
