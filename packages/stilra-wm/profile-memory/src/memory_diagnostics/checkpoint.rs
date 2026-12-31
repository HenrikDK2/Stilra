//! Identity- and clock-checked endpoint measurements. Missing values stay unknown.

use crate::json::{Dict, Value};
use crate::obj;

pub(super) const PROCESS_FIELDS: [&str; 8] = [
    "pss_kib",
    "swap_pss_kib",
    "rss_kib",
    "private_kib",
    "shared_kib",
    "swap_kib",
    "minor_faults",
    "major_faults",
];
pub(super) const HOST_FIELDS: [&str; 9] = [
    "mem_available_kib",
    "swap_total_kib",
    "swap_free_kib",
    "swap_in_pages",
    "swap_out_pages",
    "memory_some_us",
    "memory_full_us",
    "io_some_us",
    "io_full_us",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    pub pid: u64,
    pub started: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub start: u64,
    pub end: u64,
}

/// Do not coerce floats, booleans, negative values or absent counters to zero.
pub(super) fn uint(value: &Value) -> Option<u64> {
    match value {
        Value::Int(number) => u64::try_from(*number).ok(),
        Value::Big(number) => u64::try_from(*number).ok(),
        _ => None,
    }
}

pub(super) fn identity(value: &Value, start_key: &str) -> Option<Identity> {
    if value["identity_error"].truthy() {
        return None;
    }

    let pid = uint(&value["pid"]).filter(|pid| *pid > 0)?;
    Some(Identity {
        pid,
        started: uint(&value[start_key])?,
    })
}

pub(super) fn window(value: &Value, start_key: &str, end_key: &str) -> Option<Window> {
    let start = uint(&value[start_key])?;
    let end = uint(&value[end_key])?;
    (start <= end).then_some(Window { start, end })
}

pub(super) fn read_window(value: &Value) -> Option<Window> {
    window(value, "read_start_ns", "read_end_ns")
}

pub(super) fn window_value(window: Option<Window>) -> Value {
    window.map_or(Value::Null, |window| {
        obj! { "start_ns" => window.start, "end_ns" => window.end }
    })
}

pub(super) fn matches_capture(identity: Identity, capture: &Value) -> bool {
    [
        ("wm_pid", identity.pid),
        ("process_start_ticks", identity.started),
    ]
    .into_iter()
    .all(|(field, expected)| capture[field].is_null() || uint(&capture[field]) == Some(expected))
}

pub(super) fn pair_identity(before: &Value, after: &Value, capture: &Value) -> Option<Identity> {
    let first = identity(before, "process_start_ticks")?;
    let last = identity(after, "process_start_ticks")?;
    (first == last && matches_capture(first, capture)).then_some(first)
}

pub(super) fn measurement(before: &Value, after: &Value, counter: bool, valid: bool) -> Value {
    let (begin, end) = (uint(before), uint(after));
    let reset = counter && begin.zip(end).is_some_and(|(begin, end)| end < begin);
    let delta = valid.then_some(()).and_then(|()| {
        let (begin, end) = begin.zip(end)?;
        (!reset).then_some(i128::from(end) - i128::from(begin))
    });
    let status = if !valid || begin.is_none() || end.is_none() {
        "unavailable"
    } else if reset {
        "counter_reset"
    } else {
        "observed"
    };
    obj! { "begin" => begin, "end" => end, "delta" => delta, "status" => status }
}

pub(super) fn compare(before: &Value, after: &Value, capture: &Value) -> Value {
    let first = read_window(before);
    let last = read_window(after);
    let ordered = first
        .zip(last)
        .is_some_and(|(first, last)| first.end <= last.start);
    let identity = pair_identity(before, after, capture);
    let mut process = Dict::new();
    for field in PROCESS_FIELDS {
        process.insert(
            field,
            measurement(
                &before[field],
                &after[field],
                field.ends_with("faults"),
                ordered && identity.is_some(),
            ),
        );
    }
    let mut host = Dict::new();
    for field in HOST_FIELDS {
        let counter = field.ends_with("_pages") || field.ends_with("_us");
        host.insert(
            field,
            measurement(
                &before["host"][field],
                &after["host"][field],
                counter,
                ordered,
            ),
        );
    }
    obj! {
        "status" => if ordered && identity.is_some() { "observed" } else { "unavailable" },
        "identity_status" => if identity.is_some() { "matched" } else { "missing_or_mismatched" },
        "time_status" => if ordered { "ordered" } else { "missing_or_overlapping" },
        "pid" => identity.map(|id| id.pid),
        "process_start_ticks" => identity.map(|id| id.started),
        "before_window" => window_value(first),
        "after_window" => window_value(last),
        "process" => process,
        "host" => host,
    }
}
