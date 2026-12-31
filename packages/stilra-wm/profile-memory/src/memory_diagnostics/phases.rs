//! Workload boundaries are separate from the surrounding checkpoint observations.

use super::checkpoint::{self, Window, pair_identity, read_window, uint, window};
use super::input::{self, CLOCK, MAX_PHASES, label};
use super::{owners, samples, unavailable};
use crate::json::Value;
use crate::obj;
use std::path::Path;

fn surrounds(phase: Window, before: &Value, after: &Value) -> bool {
    let process = read_window(before)
        .zip(read_window(after))
        .is_some_and(|(first, last)| first.end <= phase.start && last.start >= phase.end);
    let owner = |checkpoint: &Value, before: bool| {
        if checkpoint["owner_checkpoint"].is_null() {
            return true;
        }

        window(checkpoint, "owner_request_start_ns", "owner_request_end_ns").is_some_and(|read| {
            if before {
                read.end <= phase.start
            } else {
                read.start >= phase.end
            }
        })
    };
    process && owner(before, true) && owner(after, false)
}

fn phase(directory: &Path, samples: &[Value], raw: &Value, capture: &Value) -> Value {
    let name = label(&raw["name"]);
    let interval =
        window(raw, "start_ns", "end_ns").filter(|interval| interval.start < interval.end);
    let before = &raw["before"];
    let after = &raw["after"];
    let mut row = obj! { "name" => name, "start_ns" => uint(&raw["start_ns"]), "end_ns" => uint(&raw["end_ns"]) };
    let Some(interval) = interval.filter(|_| name.is_some()) else {
        row.set("status", "unavailable");
        row.set("reason", "invalid phase name or interval");
        return row;
    };
    if !surrounds(interval, before, after) {
        row.set("status", "unavailable");
        row.set(
            "reason",
            "checkpoint windows do not surround the workload interval",
        );
        return row;
    }

    let identity = pair_identity(before, after, capture);
    if identity.is_some() {
        row.set("status", "observed");
    } else {
        row.set("status", "unavailable");
        row.set(
            "reason",
            "checkpoint process identities missing or inconsistent",
        );
    }
    row.set("checkpoints", checkpoint::compare(before, after, capture));
    let mut observations = samples::peak(samples, interval, identity);
    if let Some(mut vram) = observations.as_dict_mut().and_then(|d| d.remove("vram")) {
        vram.set("name", name);
        row.set("sampled_vram", vram);
    }

    row.set("sampled_pss", observations);
    row.set("owners", owners::compare(directory, before, after, capture));
    row
}

pub(super) fn parse(directory: &Path, samples: &[Value], raw: &Value, capture: &Value) -> Value {
    if uint(&raw["schema_version"]) != Some(1) || raw["clock_domain"].s() != CLOCK {
        return unavailable("unknown phase schema or clock domain");
    }
    let Some(pid) = uint(&raw["wm_pid"]).filter(|pid| *pid > 0) else {
        return unavailable("phase WM process identity unavailable");
    };
    if (!capture["wm_pid"].is_null() && uint(&capture["wm_pid"]) != Some(pid))
        || (!capture["clock_domain"].is_null() && capture["clock_domain"].s() != CLOCK)
    {
        return unavailable("phase identity or clock does not match capture");
    }
    let Value::List(phases) = &raw["phases"] else {
        return unavailable("phase list unavailable");
    };
    if phases.is_empty() || phases.len() > MAX_PHASES {
        return unavailable("phase list empty or exceeds 128-phase bound");
    }
    let mut expected = capture.clone();
    expected.set("wm_pid", pid);
    let rows: Vec<_> = phases
        .iter()
        .map(|raw| phase(directory, samples, raw, &expected))
        .collect();
    let observed = rows
        .iter()
        .filter(|row| row["status"].s() == "observed")
        .count();
    obj! {
        "status" => if observed == rows.len() { "complete" } else if observed == 0 { "unavailable" } else { "partial" },
        "rows" => rows,
        "basis" => "Endpoint reads and owner requests occur outside workload bounds. Their deltas include the interval between checkpoint reads, not only the workload body.",
    }
}

pub(super) fn load(directory: &Path, samples: &[Value], capture: &Value) -> Value {
    match input::read(directory, "stress.phases.json") {
        Ok(raw) => parse(directory, samples, &raw, capture),
        Err(reason) => unavailable(reason),
    }
}
