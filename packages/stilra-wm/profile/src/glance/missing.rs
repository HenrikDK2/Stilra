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

    if context.events_from > context.start {
        rows.push((
            format!(
                "compositor events of the first {:.1} s",
                (context.events_from - context.start) as f64 / 1e9
            ),
            "the event sections keep the newest samples; `session-segments/` in the capture \
             has the rest, up to the disk cap"
                .into(),
        ));
    }

    if context.samples.is_empty() {
        rows.push((
            "resource samples: wm vs client CPU split, memory mappings, off-CPU, kernel stacks"
                .into(),
            "samples.jsonl is empty; use `stilra-profile start` and `stop` (sampler on) \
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
            "`stilra-profile start --perf`, then `stop`".into(),
        ));
    }

    if data["overwritten_events"]["wm.trace.json"].truthy() {
        rows.push((
            "history before the retained ring tail".into(),
            "raise STILRA_PROFILE_RING_MIB (1-256) or capture sooner after the event".into(),
        ));
    }

    let unemitted = unemitted_stages(context.frames);

    if !unemitted.is_empty() {
        rows.push((
            format!("frame stages never emitted: {}", unemitted.join(", ")),
            "a wm span emit site is missing or renamed (profile-report stages)".into(),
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

/// Stages whose `stages_ns` value is null in every frame record: nothing emitted them.
fn unemitted_stages(frames: &[Value]) -> Vec<String> {
    let mut seen: Vec<(String, bool)> = Vec::new();

    for frame in frames {
        for (name, value) in frame["stages_ns"].entries() {
            // perf-ok: small fixed list
            match seen.iter_mut().find(|(known, _)| known == name.as_str()) {
                Some((_, filled)) => *filled |= !value.is_null(),
                None => seen.push((name.to_string(), !value.is_null())),
            }
        }
    }

    seen.into_iter()
        .filter(|(_, filled)| !filled)
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(compose: Value, shadow: Value) -> Value {
        obj! { "stages_ns" => obj! { "compose" => compose, "shadow" => shadow } }
    }

    #[test]
    fn a_stage_null_in_every_frame_is_listed() {
        let frames = [
            frame(Value::Int(5), Value::Null),
            frame(Value::Null, Value::Null),
        ];
        assert_eq!(unemitted_stages(&frames), ["shadow"]);
        assert!(unemitted_stages(&[]).is_empty());
    }
}
