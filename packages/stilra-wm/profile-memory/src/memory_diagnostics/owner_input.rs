//! Validate the bounded owner export before interpreting any absent category.

use super::checkpoint::{Identity, Window, identity, matches_capture, uint, window};
use super::input::{self, CLOCK, MAX_GAUGES, label};
use crate::json::Value;
use crate::obj;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) const ALLOCATOR: [&str; 5] = [
    "system_bytes",
    "in_use_bytes",
    "free_bytes",
    "mapped_bytes",
    "releasable_bytes",
];
pub(super) const PROFILER: [&str; 7] = [
    "trace_reserved_bytes",
    "trace_allocated_bytes",
    "trace_occupied_bytes",
    "resource_sampler_reserved_bytes",
    "resource_sampler_occupied_bytes",
    "checkpoint_capacity_bytes",
    "checkpoint_identity_capacity_bytes",
];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    pub name: String,
    pub basis: String,
    pub kind: String,
    pub id: u64,
}

pub(super) struct Owner {
    pub id: u64,
    pub identity: Identity,
    pub window: Window,
    pub complete: bool,
    pub gauges: BTreeMap<Key, Value>,
    pub generations: BTreeMap<u64, Option<u64>>,
    pub scalars: Value,
}

impl Owner {
    pub fn summary(&self) -> Value {
        obj! {
            "status" => if self.complete { "complete" } else { "partial" },
            "file" => format!("memory-stats-{}.json", self.id),
            "sample_start_ns" => self.window.start,
            "sample_end_ns" => self.window.end,
            "emitted_rows" => self.gauges.len(),
        }
    }
}

fn gauge(row: &Value) -> Result<(Key, Value), &'static str> {
    let name = label(&row["name"])
        .filter(|name| name.starts_with("memory:"))
        .ok_or("unknown or malformed owner category")?;
    let basis = row["basis"].s();
    if !matches!(
        basis,
        "resident_page_estimate"
            | "mapped_span"
            | "logical_size"
            | "capacity"
            | "capacity_limit"
            | "vulkan_allocation"
            | "driver_estimate"
    ) {
        return Err("unknown owner measurement basis");
    }
    let kind = row["owner_kind"].s();
    if !matches!(
        kind,
        "process"
            | "surface"
            | "capture_stream"
            | "vulkan_heap"
            | "tagged"
            | "effect_cache"
            | "renderer_texture"
    ) {
        return Err("unknown owner kind");
    }
    let id = uint(&row["owner_id"]).ok_or("malformed owner identifier")?;
    let mut normalized =
        obj! { "name" => name, "basis" => basis, "owner_kind" => kind, "owner_id" => id };
    for field in ["bytes", "width", "height"] {
        normalized.set(field, uint(&row[field]).ok_or("malformed owner size")?);
    }
    for field in ["map_generation", "commit_generation"] {
        if !row[field].is_null() {
            normalized.set(
                field,
                uint(&row[field]).ok_or("malformed surface generation")?,
            );
        }
    }
    for field in ["mapped", "lazy"] {
        if !row[field].is_null() {
            let Value::Bool(value) = row[field] else {
                return Err("malformed surface state");
            };
            normalized.set(field, value);
        }
    }
    let key = Key {
        name: name.into(),
        basis: basis.into(),
        kind: kind.into(),
        id,
    };
    Ok((key, normalized))
}

pub(super) fn parse(
    raw: &Value,
    id: u64,
    checkpoint: &Value,
    capture: &Value,
) -> Result<Owner, &'static str> {
    let expected = identity(checkpoint, "process_start_ticks")
        .filter(|id| matches_capture(*id, capture))
        .ok_or("checkpoint process identity unavailable or mismatched")?;
    if uint(&raw["schema_version"]) != Some(1) || uint(&raw["id"]) != Some(id) {
        return Err("unknown owner schema or mismatched checkpoint identifier");
    }
    if raw["clock_domain"].s() != CLOCK || identity(raw, "process_start_ticks") != Some(expected) {
        return Err("owner clock or process identity mismatch");
    }
    let observed =
        window(raw, "sample_start_ns", "sample_end_ns").ok_or("invalid owner sample interval")?;
    let requested = window(checkpoint, "owner_request_start_ns", "owner_request_end_ns")
        .ok_or("owner request interval unavailable")?;
    if requested.start > observed.start || observed.end > requested.end {
        return Err("owner observation outside request interval");
    }
    let Value::List(rows) = &raw["gauges"] else {
        return Err("owner gauges unavailable");
    };
    if rows.len() > MAX_GAUGES || uint(&raw["coverage"]["emitted_rows"]) != Some(rows.len() as u64)
    {
        return Err("owner row bound or emitted count mismatch");
    }
    let complete = match (&raw["coverage"]["status"], &raw["coverage"]["truncated"]) {
        (Value::Str(status), Value::Bool(false)) if status == "complete" => true,
        (Value::Str(status), Value::Bool(true)) if status == "partial" => false,
        _ => return Err("unknown or inconsistent owner coverage"),
    };
    let mut gauges = BTreeMap::new();
    let mut generations = BTreeMap::new();
    for row in rows {
        let (key, row) = gauge(row)?;
        if key.kind == "surface" {
            let generation = uint(&row["map_generation"]);
            if generations
                .insert(key.id, generation)
                .is_some_and(|prior| prior != generation)
            {
                return Err("inconsistent surface generation within owner checkpoint");
            }
        }
        if gauges.insert(key, row).is_some() {
            return Err("duplicate owner category and basis");
        }
    }
    let scalars = obj! { "allocator" => &raw["allocator"], "profiler" => &raw["profiler"] };
    Ok(Owner {
        id,
        identity: expected,
        window: observed,
        complete,
        gauges,
        generations,
        scalars,
    })
}

pub(super) fn load(
    directory: &Path,
    checkpoint: &Value,
    capture: &Value,
) -> Result<Owner, &'static str> {
    if checkpoint["owner_error"].truthy() {
        return Err("owner request failed; see raw checkpoint owner_error");
    }
    let id = uint(&checkpoint["owner_checkpoint"]).ok_or("owner checkpoint unavailable")?;
    let raw = input::read(directory, &format!("memory-stats-{id}.json"))?;
    parse(&raw, id, checkpoint, capture)
}
