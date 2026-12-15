//! Sidecars the rolling recorder writes beside a capture (extras.py): `*.wakeups.json`,
//! `surfaces.identity.json`, `memory.snapshot.json` and `profiler.json`. Missing files read as
//! unavailable, never zero.

mod markdown;

use crate::json::{self, Dict, Value};
use crate::{num, obj, spanmap};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub use markdown::markdown;

/// Python `sorted(directory.glob("*" + suffix))`: non-hidden entries whose name ends in `suffix`,
/// in name order.
pub(crate) fn glob(directory: &Path, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(suffix) && !name.starts_with('.'))
        })
        .collect();
    paths.sort();

    paths
}

/// Python `read(path)`: parsed JSON, `None` when unreadable or invalid.
pub(crate) fn read(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|bytes| json::parse(&bytes).ok())
        .unwrap_or(Value::Null)
}

/// Python `if not token` / integer token of a JSON value.
pub(crate) fn token(value: &Value) -> i128 {
    value.as_i128().unwrap_or(0)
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

/// Name trace tokens a wm source counted under its family (named token, same high 32 bits).
///
/// Builds before the exact-name rule in `stilra_sys::event::wakeups` folded every `(1 << 60) + n`
/// GPU token (frame fence, staging idle, retry) into `gpu complete`.
pub fn annotate_folds(extras: &mut Value, commit_rate: &Value) {
    let Some(rows) = extras
        .as_dict_mut()
        .and_then(|dict| dict.get_mut("wakeups"))
        .and_then(Value::as_list_mut)
    else {
        return;
    };
    let counted: HashSet<Option<i128>> = rows
        .iter()
        .filter(|row| row["component"].s() == "wm")
        .map(|row| row["token"].as_i128())
        .collect();
    let wakes = commit_rate["wake_tokens"].items();

    for row in rows.iter_mut() {
        let family = token(&row["token"]);

        if row["component"].s() != "wm" || family == 0 || family & 0xFFFF_FFFF != 0 {
            continue;
        }

        let folds: Vec<Value> = wakes
            .iter()
            .filter(|wake| {
                let value = token(&wake["token"]);
                value & !0xFFFF_FFFF == family
                    && value != family
                    && !counted.contains(&wake["token"].as_i128())
            })
            .cloned()
            .collect();
        row.set("folds", folds);
    }
}
