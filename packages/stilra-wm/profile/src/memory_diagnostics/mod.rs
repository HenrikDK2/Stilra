//! Endpoint RAM observations and retained owner changes, without leak or causal claims.

mod checkpoint;
mod input;
mod markdown;
mod owner_input;
mod owners;
mod phases;
mod samples;
mod snapshot;

#[cfg(test)]
mod tests;

use crate::json::Value;
use crate::{obj, report};
use std::{io, path::Path};

pub use markdown::markdown;

fn unavailable(reason: &str) -> Value {
    obj! { "status" => "unavailable", "reason" => reason }
}

fn dump(capture: &Value) -> Value {
    let raw = &capture["dump_memory"];
    if raw.is_null() {
        return unavailable("dump checkpoints were not recorded by this capture");
    }
    if capture["clock_domain"].s() != input::CLOCK
        || !matches!(raw["status"].s(), "complete" | "partial" | "unavailable")
    {
        return unavailable("unknown dump status or clock domain");
    }
    obj! {
        "status" => &raw["status"],
        "checkpoints" => checkpoint::compare(&raw["before"], &raw["after"], capture),
        "basis" => "Before/after synchronous WM dump retained difference; not the transient peak or an exact attribution of profiler overhead.",
    }
}

fn summarize(directory: &Path, samples: &[Value], capture: &Value) -> Value {
    obj! {
        "schema_version" => 1,
        "clock_domain" => input::CLOCK,
        "phases" => phases::load(directory, samples, capture),
        "dump" => dump(capture),
        "snapshot" => snapshot::load(directory, capture),
    }
}

/// Also produced for old and non-stress recordings, with explicit missing evidence.
pub fn write(directory: &Path, samples: &[Value], capture: &Value) -> io::Result<Value> {
    let data = summarize(directory, samples, capture);
    report::atomic(directory, "memory-diagnostics.json", &report::pretty(&data))?;
    let mut text = markdown(&data).join("\n");
    text.push('\n');
    report::atomic(directory, "memory-diagnostics.md", text.as_bytes())?;
    Ok(data)
}
