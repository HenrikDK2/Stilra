//! Publish evidence collected from short-lived process exit tails (evidence.py `exit_evidence`).

use crate::json::{self, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const EXIT_LIMIT: usize = 64;
const EXIT_BYTES: usize = 512 * 1024;

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => Some(*number),
        _ => None,
    }
}

fn read(path: &Path) -> Option<Value> {
    let mut payload = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(EXIT_BYTES as u64 + 1)
        .read_to_end(&mut payload)
        .ok()?;

    if payload.len() > EXIT_BYTES || std::str::from_utf8(&payload).is_err() {
        return None;
    }

    json::parse(&payload).ok()
}

/// `(file name, JSON)` of each exit tail to publish.
pub fn exit_evidence(
    runtime: &Path,
    capture: &Value,
    live: &HashSet<(i64, i64)>,
) -> Vec<(String, Value)> {
    let directory = runtime.join("stilra/profile/exit");
    let begin = capture["start_mono_ns"].i();
    let end = begin + capture["duration_ns"].i();
    let mut live = live.clone();
    let mut candidates: Vec<(i128, PathBuf)> = fs::read_dir(&directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".trace"))
        })
        .filter_map(|path| {
            let meta = fs::metadata(&path).ok()?;
            Some((
                i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec()),
                path,
            ))
        })
        .collect();
    candidates.sort();
    candidates.reverse();
    let mut published = Vec::new();

    for (_, path) in candidates.into_iter().take(EXIT_LIMIT) {
        let Some(mut tail) = read(&path) else {
            continue;
        };

        if !matches!(tail, Value::Dict(_))
            || ["schema_version", "boot_id", "clock_domain"]
                .iter()
                .any(|field| tail[*field] != capture[*field])
        {
            continue;
        }

        let (Some(pid), Some(started), Some(stamp)) = (
            int(&tail["pid"]),
            int(&tail["process_start_ticks"]),
            int(&tail["exit_ns"]),
        ) else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        let source = tail["source"].as_str().map(str::to_owned);
        let valid = (begin..end).contains(&stamp)
            && tail["capture_id"].is_null()
            && source.is_some_and(|source| name == format!("{source}-{pid}-{started}.trace"))
            && !live.contains(&(pid, started))
            && matches!(tail["records"], Value::List(_))
            && matches!(tail["coverage"], Value::Dict(_));

        if !valid {
            continue;
        }

        live.insert((pid, started));
        tail.set("capture_id", capture["capture_id"].clone());
        let records: Vec<Value> = tail["records"]
            .items()
            .iter()
            .filter(|row| {
                matches!(row, Value::Dict(_))
                    && row["pid"] == Value::Int(pid)
                    && row["process_start_ticks"] == Value::Int(started)
                    && int(&row["timestamp_ns"]).is_some_and(|stamp| (begin..end).contains(&stamp))
            })
            .cloned()
            .collect();
        tail.set("records", records);
        let stem = name.strip_suffix(".trace").unwrap_or(&name);
        published.push((format!("{stem}.evidence.json"), tail));
    }

    published
}
