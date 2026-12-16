//! Evidence gaps: evidence the capture lacks and how to record it.

use crate::diag_stats::Context;
use crate::json::Value;
use crate::obj;
use crate::py::str_of;
use crate::spanmap;
use std::path::Path;

const OPTIONAL_WHY: &[(&str, &str)] = &[
    (
        "focus-change",
        "focus episodes are inferred from delivery-surface changes",
    ),
    (
        "window-grab",
        "move/resize episodes are inferred from pointer drags",
    ),
    ("frame-paint-area", "overdraw cannot be measured"),
    (
        "commit-copy",
        "copy cost is the whole client-commit span, not the copy alone",
    ),
];

pub fn missing(context: &Context, data: &Value, directory: &Path) -> Vec<Value> {
    let mut rows: Vec<(String, String)> = Vec::new();
    // perf-ok: small fixed list
    let present = |name: &str| {
        context.instant_names().any(|known| known == name)
            || context.spans.iter().any(|span| span["name"].s() == name)
    };

    if context.spans.is_empty() {
        rows.push((
            "compositor spans".into(),
            "start the session with STILRA_PROFILE=1 and capture again".into(),
        ));
    }

    if context.samples.is_empty() {
        rows.push((
            "resource samples: wm vs client CPU split, memory mappings, off-CPU, kernel stacks"
                .into(),
            "samples.jsonl is empty; use `stilra-profile record DURATION` (sampler on) \
             or a dump from a build with resource history"
                .into(),
        ));
    } else if !context.samples.iter().any(|sample| {
        sample["processes"]
            .items()
            .iter()
            .any(|p| p["exe"].truthy())
    }) {
        rows.push((
            "process exe path".into(),
            "resource sample field `exe` (not recorded by this capture)".into(),
        ));
    }

    for (name, why) in OPTIONAL_WHY {
        if !present(name) {
            let detail = spanmap::OPTIONAL
                .iter()
                .find(|row| row.0 == *name)
                .map_or("", |row| row.1);
            rows.push((
                format!("trace event `{name}`: {why}"),
                format!("needs wm to emit `{name}` ({detail})"),
            ));
        }
    }

    // Key on the recorded perf input: the report itself writes stacks.evidence.json
    // later, so testing that file made a re-run report differ from the first.
    if !directory.join("perf-status.json").exists() {
        rows.push((
            "call stacks for the hot span".into(),
            "`stilra-profile record --perf DURATION`".into(),
        ));
    }

    if data["overwritten_events"]["wm.trace.json"].truthy() {
        rows.push((
            "history before the retained ring tail".into(),
            "raise STILRA_PROFILE_RING_MIB (1-256) or capture sooner after the event".into(),
        ));
    }

    let frames = &data["coverage"]["frames"];

    if frames["status"].s() != "complete" {
        rows.push((
            format!(
                "frame evidence {} ({})",
                str_of(&frames["status"]),
                str_of(&frames["reason"])
            ),
            "capture with a presenting output and loss-free ring".into(),
        ));
    }

    rows.into_iter()
        .map(|(what, flag)| obj! { "missing" => what, "capture_flag" => flag })
        .collect()
}
