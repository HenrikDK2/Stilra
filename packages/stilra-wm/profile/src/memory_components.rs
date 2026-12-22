//! Sampled live heap call sites for every component dump.
//!
//! Same sampler, module map and symboliser as the wm section of `memory_tree`; one file per
//! process so panel, notifications, wallpaper, portal and files each show file:line owners of
//! their heap.

use crate::addr2line::{Answers, Requests};
use crate::extras::glob;
use crate::json::{Dict, Value};
use crate::memory_tree::{Located, heap_sites, locate_sites, mib};
use crate::num;
use crate::py::str_of;
use std::path::Path;

const TOP_SITES: usize = 8;

/// The dump of one component, its heap call sites waiting for their names.
pub struct Component {
    file: String,
    data: Value,
    located: Located,
}

/// The component dumps in file-name order; unreadable files are skipped.
pub fn load(directory: &Path, requests: &mut Requests) -> Vec<Component> {
    glob(directory, ".heap.json")
        .into_iter()
        .filter_map(|path| {
            let bytes = std::fs::read(&path).ok()?;
            let data = crate::json::parse(&bytes).ok()?;

            if !data.has("heap_sites") {
                return None;
            }

            let modules = data.has("modules").then(|| &data["modules"]);
            let located = locate_sites(&data["heap_sites"], modules, requests)?;
            let file = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();

            Some(Component {
                file,
                data,
                located,
            })
        })
        .collect()
}

/// One row per component.
pub fn summarize(components: Vec<Component>, answers: &Answers) -> Value {
    let rows = components.into_iter().filter_map(|component| {
        let Component {
            file,
            data,
            located,
        } = component;
        let heap = heap_sites(&data["heap_sites"], located, answers)?;
        let mut row = Dict::new();
        row.insert(
            "component",
            if data.has("component") {
                data["component"].clone()
            } else {
                Value::from(file)
            },
        );
        row.insert("pid", data["pid"].clone());
        row.extend(heap.as_dict().cloned().unwrap_or_default());
        Some(Value::Dict(row))
    });

    Value::List(rows.collect())
}

fn kib(value: &Value) -> Value {
    num::floordiv(value, &Value::Int(1024))
}

/// report.md "Component heap by call site (sampled)".
pub fn markdown(rows: &Value) -> Vec<String> {
    if !rows.truthy() {
        return Vec::new();
    }

    let mut lines = vec![
        String::new(),
        "## Component heap by call site (sampled)".to_owned(),
        "Only sampled live allocations remain. Freed transients are absent. An unresolved frame can group unrelated allocations until matching binaries are available. Untagged bytes can still have resolved callers.".into(),
    ];

    for heap in rows.items() {
        let name = format!("{} ({})", str_of(&heap["component"]), str_of(&heap["pid"]));

        if let Some(reason) = crate::memory_tree::missing_samples(heap) {
            lines.push(format!("- {name} · {reason}"));
            continue;
        }

        lines.push(format!(
            "- {name} · {} sampled live · {} samples · mean {} KiB · {} s",
            if heap["estimated_live_bytes"].is_number() {
                mib(&kib(&heap["estimated_live_bytes"]))
            } else {
                "unknown".into()
            },
            str_of(&heap["live_samples"]),
            str_of(&kib(&heap["mean_bytes"])),
            str_of(&heap["running_s"])
        ));
        if let Some(bytes) = heap["by_subsystem"]["untagged"].as_i128() {
            lines.push(format!(
                "  - Untagged estimate {:.2} MiB",
                bytes as f64 / 1_048_576.
            ));
        }
        for site in heap["top"].items().iter().take(TOP_SITES) {
            let status = if site["unresolved"].truthy() {
                "unresolved · "
            } else {
                ""
            };
            lines.push(format!(
                "  - {} · {status}{} · {}",
                mib(&kib(&site["live_bytes"])),
                str_of(&site["function"]),
                str_of(&site["location"])
            ));
            let chain = site["chains"][0].items();
            if chain.len() > 1 && !site["unresolved"].truthy() {
                let callers = chain[1..].iter().map(str_of).collect::<Vec<_>>();
                lines.push(format!("    - Example callers · {}", callers.join(" ← ")));
            }
        }
        let more = heap["top"].items().len().saturating_sub(TOP_SITES);
        if more > 0 {
            lines.push(format!("  - {more} more heap sites in report.json."));
        }
    }

    lines
}
