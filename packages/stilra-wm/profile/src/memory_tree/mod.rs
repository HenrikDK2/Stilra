//! Idle-budget memory tree: kernel mapping classes → allocator → heap call sites.
//!
//! Reads `memory.snapshot.json` from the wm dump (smaps classes, allocator totals, sampled heap
//! call chains, module map) and answers three questions from one profile: where wm resident
//! memory sits, how much of it has no owner (bounded at 15% of wm PSS in headless idle), and which
//! function and file:line hold the live heap bytes.

mod markdown;
mod pixels;
mod sites;
mod symbols;

use crate::addr2line::{Answers, Requests};
use crate::json::{Dict, Value};
use crate::{num, obj};
use std::path::Path;

pub use markdown::markdown;
pub use sites::{heap_sites, locate_sites};
pub use symbols::Located;

const UNCLASSIFIED_LIMIT: f64 = 0.15;
const HEAP_GROUP: &str = "Heap (brk + glibc arenas)";

fn group(name: &str) -> &'static str {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));

    if starts(&["heap:"]) {
        HEAP_GROUP
    } else if starts(&["named:", "named-other:"]) {
        "Named mappings"
    } else if starts(&["memfd:", "shm:"]) {
        "memfd / shm"
    } else if starts(&["gpu:"]) {
        "GPU / driver mappings"
    } else if starts(&["stack:"]) {
        "Thread stacks"
    } else if starts(&["file:"]) {
        "Binary and libraries"
    } else if starts(&["kernel:"]) {
        "Kernel pages"
    } else {
        "Anonymous, unattributed"
    }
}

fn by_descending(left: &Value, right: &Value, key: &str) -> std::cmp::Ordering {
    (-left[key].f())
        .partial_cmp(&-right[key].f())
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn groups(classes: &[Value]) -> Dict {
    let mut groups = Dict::new();

    for row in classes {
        let entry = groups.entry(
            group(row["class"].s()),
            || obj! { "pss_kib" => 0, "rss_kib" => 0, "children" => Value::List(Vec::new()) },
        );

        for key in ["pss_kib", "rss_kib"] {
            let total = num::add(&entry[key], &row[key]);
            entry.set(key, total);
        }

        let child: Dict = ["class", "mappings", "pss_kib", "rss_kib", "size_kib"]
            .iter()
            .map(|key| ((*key).to_owned(), row[*key].clone()))
            .collect();

        if let Some(children) = entry
            .as_dict_mut()
            .and_then(|dict| dict.get_mut("children"))
            .and_then(Value::as_list_mut)
        {
            children.push(Value::Dict(child));
        }
    }

    for (_, entry) in groups.iter_mut() {
        if let Some(children) = entry
            .as_dict_mut()
            .and_then(|dict| dict.get_mut("children"))
            .and_then(Value::as_list_mut)
        {
            // perf-ok: stable order matters (ties keep input order)
            children.sort_by(|left, right| by_descending(left, right, "pss_kib"));
        }
    }

    groups
}

fn class_pss(classes: &[Value], name: &str) -> Value {
    classes
        .iter()
        .find(|row| row["class"].s() == name)
        .map_or(Value::Int(0), |row| row["pss_kib"].clone())
}

fn kib(value: &Value) -> Value {
    num::floordiv(value, &Value::Int(1024))
}

fn or_default(dict: &Value, key: &str) -> Value {
    if dict.has(key) {
        dict[key].clone()
    } else {
        Value::Int(0)
    }
}

/// Build the memory tree from a parsed `memory.snapshot.json`; `None` if it predates it.
fn tree(snapshot: &Value, located: Located, answers: &Answers) -> Value {
    let kernel = &snapshot["kernel"];

    let classes = kernel["classes"].items();
    let rollup = &snapshot["heap"];

    let total = if rollup["pss_kib"].truthy() {
        rollup["pss_kib"].clone()
    } else {
        crate::resources::py_sum(classes.iter().map(|row| &row["pss_kib"]))
    };
    let empty = Value::Dict(Dict::new());

    let allocator = if snapshot["allocator"].truthy() {
        &snapshot["allocator"]
    } else {
        &empty
    };
    let mut groups = groups(classes);
    // Large mallocs are individual anonymous mappings; the allocator knows their total.
    let plain = class_pss(classes, "anon:plain");
    let reserved = class_pss(classes, "anon:reserved");
    let mapped = kib(&or_default(allocator, "mapped_bytes"));

    let large = if num::cmp(&mapped, &plain).is_lt() {
        mapped.clone()
    } else {
        plain.clone()
    };
    let unclassified = num::add(&num::sub(&plain, &large), &reserved);
    let heap_pss = groups.entry(
        HEAP_GROUP,
        || obj! { "pss_kib" => 0, "rss_kib" => 0, "children" => Value::List(Vec::new()) },
    )["pss_kib"]
        .clone();
    let in_use = kib(&or_default(allocator, "in_use_bytes"));
    let Some(sites) = heap_sites(&snapshot["heap_sites"], located, answers) else {
        return Value::Null;
    };

    let sampled = (sites["sample_status"].s() == "sampled"
        && sites["estimated_live_bytes"].is_number())
    .then(|| kib(&sites["estimated_live_bytes"]));
    let live = num::add(&in_use, &mapped);
    // perf-ok: stable order matters (ties keep input order)
    groups.sort_by(|left, right| by_descending(&left.1, &right.1, "pss_kib"));
    let retained = num::sub(&heap_pss, &in_use);
    let mut allocator_row = allocator.as_dict().cloned().unwrap_or_default();
    allocator_row.insert("heap_pss_kib", heap_pss);
    allocator_row.insert(
        "retained_kib",
        if num::cmp(&retained, &Value::Int(0)).is_gt() {
            retained
        } else {
            Value::Int(0)
        },
    );
    allocator_row.insert("live_kib", live.clone());
    let fraction = |part: &Value, whole: &Value| {
        if whole.truthy() {
            num::div(part, whole)
        } else {
            Value::Null
        }
    };

    let gauges: Vec<Value> = snapshot["categories"]
        .items()
        .iter()
        .filter(|row| row["bytes"].truthy())
        .cloned()
        .collect();

    obj! {
        "wm_pss_kib" => &total,
        "wm_pss_anon_kib" => &rollup["pss_anon_kib"],
        "groups" => groups,
        "malloc_large_chunks_kib" => large,
        "unclassified_kib" => &unclassified,
        "unclassified_fraction" => fraction(&unclassified, &total),
        "unclassified_limit" => UNCLASSIFIED_LIMIT,
        "top_plain_anon" => if kernel.has("top_plain_anon") {
            kernel["top_plain_anon"].clone()
        } else {
            Value::List(Vec::new())
        },
        "allocator" => allocator_row,
        "heap_sampled_fraction" => sampled.map(|bytes|fraction(&bytes,&live)),
        "gauges" => gauges,
        "heap" => sites,
        "pixels" => pixels::reconcile(snapshot),
    }
}

/// The window manager's memory snapshot, its heap call sites waiting for their names.
pub struct Snapshot {
    data: Value,
    located: Located,
}

impl Snapshot {
    /// `None` without a snapshot or from a compositor that did not record its kernel classes.
    pub fn load(directory: &Path, requests: &mut Requests) -> Option<Self> {
        let bytes = std::fs::read(directory.join("memory.snapshot.json")).ok()?;
        let data = crate::json::parse(&bytes).ok()?;

        if !data["kernel"].truthy() {
            return None;
        }

        let located = locate_sites(
            &data["heap_sites"],
            Some(&data["kernel"]["modules"]),
            requests,
        )?;

        Some(Self { data, located })
    }

    /// report.json `memory.idle_budget`.
    pub fn tree(self, answers: &Answers) -> Value {
        tree(&self.data, self.located, answers)
    }
}

/// Python `mib(kib)`.
pub fn mib(kib: &Value) -> String {
    format!("{:.1} MiB", kib.f() / 1024.0)
}

pub(crate) fn missing_samples(heap: &Value) -> Option<&'static str> {
    match heap["sample_status"].s() {
        "sampled" => None,
        "disabled" => Some("Heap sampler off. Retained bytes unknown."),
        "no_live_samples" => {
            Some("Zero live samples. Allocator coverage and retained bytes unknown.")
        }
        _ => Some("Heap sample coverage unknown."),
    }
}
