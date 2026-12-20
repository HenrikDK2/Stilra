//! Sidecars the rolling recorder writes beside a capture: `*.wakeups.json`,
//! `surfaces.identity.json`, `memory.snapshot.json` and `profiler.json`. Missing files read as
//! unavailable, never zero.

mod markdown;

use crate::json::{self, Dict, Value};
use crate::{num, obj, spanmap};
use std::fs;
use std::path::{Path, PathBuf};

pub use markdown::markdown;

#[cfg(test)]
mod tests;

/// A Nix executable keeps its leading dot in recorder filenames. Accept only
/// wrapped binaries known to the session report and a canonical nonzero PID.
fn selected(name: &str, suffix: &str) -> bool {
    let Some(stem) = name.strip_suffix(suffix) else {
        return false;
    };
    let Some(hidden) = stem.strip_prefix('.') else {
        return !stem.is_empty();
    };
    if !matches!(suffix, ".heap.json" | ".wakeups.json" | ".trace.json") {
        return false;
    }
    let Some((binary, pid)) = hidden.rsplit_once("-wrapped-") else {
        return false;
    };
    !pid.starts_with(['0', '+'])
        && pid.parse::<u32>().is_ok()
        && matches!(
            binary,
            "wm" | "stilra-session"
                | "panel"
                | "wallpaper"
                | "lock"
                | "files"
                | "osd"
                | "screenshot"
                | "wm-portal"
                | "stilra-notify"
                | "stilra-greeter"
                | "stilra-polkit"
                | "image-viewer"
                | "task-manager"
                | "seek"
                | "stilra-seek"
                | "stilra-task-manager"
                | "stilra-notifications-daemon"
                | "stilra-screenshot-editor"
                | "wm-portal-picker"
                | "stilra-wm"
                | "stilra-panel"
                | "stilra-wallpaper"
                | "stilra-lock"
                | "stilra-files"
                | "stilra-osd"
                | "stilra-screenshot"
                | "stilra-portal"
                | "stilra-image-viewer"
        )
}

/// Regular sidecars in filename order.
pub(crate) fn glob(directory: &Path, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| selected(name, suffix))
                && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();

    paths
}

/// Python `read(path)`: parsed JSON, `None` when unreadable or invalid.
pub(crate) fn read(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|bytes| json::parse(&bytes).ok())
        .unwrap_or(Value::Null)
}

fn wakeups(directory: &Path) -> Vec<Value> {
    let mut rows = Vec::new();

    for path in glob(directory, ".wakeups.json") {
        let document = read(&path);

        if document.as_dict().is_none() {
            continue;
        }

        let window = if document["window_s"].truthy() {
            document["window_s"].clone()
        } else {
            Value::Int(1)
        };

        for source in document["sources"].items() {
            let counted =
                crate::resources::py_sum(source["per_second"].items().iter().map(|pair| &pair[1]));
            let component = &document["component"];
            rows.push(obj! {
                "pid" => &document["pid"],
                "component" => component,
                "source" => spanmap::source_label(
                    component.s(),
                    source["name"].s(),
                    source["token"].as_i128(),
                ),
                "token" => &source["token"],
                "total" => &source["total"],
                "per_s" => num::div(&counted, &window),
                "busy_ns" => &source["busy_ns"],
                "handler_log2_us" => &source["handler_log2_us"],
            });
        }
    }

    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|left, right| {
        (-left["per_s"].f())
            .partial_cmp(&-right["per_s"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    rows
}

fn overhead(directory: &Path) -> Vec<Value> {
    let mut rows = Vec::new();

    for path in glob(directory, ".wakeups.json") {
        let document = read(&path);

        if let Some(profiler) = document["profiler"].as_dict() {
            let mut row = Dict::new();
            row.insert("pid", document["pid"].clone());
            row.insert("component", document["component"].clone());
            row.extend(
                profiler
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            rows.push(Value::Dict(row));
        }
    }

    rows
}

/// report.json `extras`.
pub fn load(directory: &Path) -> Value {
    let snapshot = read(&directory.join("memory.snapshot.json"));
    let identity = read(&directory.join("surfaces.identity.json"));

    let surfaces = match &identity {
        Value::Dict(dict) if !dict.is_empty() => dict
            .get("surfaces")
            .cloned()
            .unwrap_or(Value::List(Vec::new())),
        _ => Value::Null,
    };

    obj! {
        "wakeups" => wakeups(directory),
        "process_overhead" => overhead(directory),
        "surfaces" => surfaces,
        "memory_snapshot" => snapshot,
        "profiler" => read(&directory.join("profiler.json")),
    }
}
