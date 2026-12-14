//! Bounded phase-boundary procfs reads; no thread, descriptor or full-smaps walk.

use super::field;
use crate::common::json::Json;
use crate::stage::trace::clock_ns;
use std::fs;
use std::path::Path;

type Fields = Vec<(&'static str, Option<i64>)>;

pub struct Checkpoint {
    pub read_start_ns: Option<i64>,
    pub read_end_ns: Option<i64>,
    pub pid: u32,
    process: Fields,
    host: Fields,
    pub identity_error: Option<String>,
    pub owner_checkpoint: Option<u64>,
    pub owner_error: Option<String>,
    pub owner_request_start_ns: Option<i64>,
    pub owner_request_end_ns: Option<i64>,
}

#[derive(Clone, Copy)]
struct Stat {
    started: i64,
    minor: Option<i64>,
    major: Option<i64>,
}

fn nonnegative(text: &str) -> Option<i64> {
    text.parse().ok().filter(|value| *value >= 0)
}

fn stat(text: &str) -> Option<Stat> {
    let words: Vec<_> = text.rsplit_once(')')?.1.split_whitespace().collect();
    let at = |index: usize| words.get(index).and_then(|text| nonnegative(text));
    Some(Stat {
        started: at(19)?,
        minor: at(7),
        major: at(9),
    })
}

fn memory(text: &str, key: &str) -> Option<i64> {
    field(text, key).filter(|value| *value >= 0)
}

fn process(before: &str, rollup: &str, after: &str) -> (Fields, Option<String>) {
    let before = stat(before);
    let after = stat(after);
    let same = before.zip(after).filter(|(a, b)| a.started == b.started);
    let value = |key| same.and_then(|_| memory(rollup, key));
    let pair = |first, second| value(first)?.checked_add(value(second)?);
    let fields = vec![
        ("process_start_ticks", same.map(|(_, stat)| stat.started)),
        ("rss_kib", value("Rss")),
        ("pss_kib", value("Pss")),
        ("private_kib", pair("Private_Clean", "Private_Dirty")),
        ("shared_kib", pair("Shared_Clean", "Shared_Dirty")),
        ("swap_kib", value("Swap")),
        ("swap_pss_kib", value("SwapPss")),
        ("minor_faults", same.and_then(|(_, stat)| stat.minor)),
        ("major_faults", same.and_then(|(_, stat)| stat.major)),
    ];
    let error = same.is_none().then(|| {
        if before.is_some() && after.is_some() {
            "process identity changed during checkpoint".into()
        } else {
            "process stat unavailable or malformed".into()
        }
    });
    (fields, error)
}

fn vmstat(text: &str, key: &str) -> Option<i64> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == key)
            .then(|| nonnegative(words.next()?))
            .flatten()
    })
}

fn pressure(text: &str, kind: &str) -> Option<i64> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == kind)
            .then(|| words.find_map(|word| nonnegative(word.strip_prefix("total=")?)))
            .flatten()
    })
}

fn host(meminfo: &str, swap: &str, mem_psi: &str, io_psi: &str) -> Fields {
    vec![
        ("mem_available_kib", memory(meminfo, "MemAvailable")),
        ("swap_total_kib", memory(meminfo, "SwapTotal")),
        ("swap_free_kib", memory(meminfo, "SwapFree")),
        ("swap_in_pages", vmstat(swap, "pswpin")),
        ("swap_out_pages", vmstat(swap, "pswpout")),
        ("memory_some_us", pressure(mem_psi, "some")),
        ("memory_full_us", pressure(mem_psi, "full")),
        ("io_some_us", pressure(io_psi, "some")),
        ("io_full_us", pressure(io_psi, "full")),
    ]
}

pub fn read(pid: u32) -> Checkpoint {
    read_at(Path::new("/proc"), pid)
}

fn read_at(root: &Path, pid: u32) -> Checkpoint {
    let read_start_ns = clock_ns().ok();
    let read = |path| fs::read_to_string(path).unwrap_or_default();
    let target = root.join(pid.to_string());
    let before = read(target.join("stat"));
    let rollup = read(target.join("smaps_rollup"));
    let host = host(
        &read(root.join("meminfo")),
        &read(root.join("vmstat")),
        &read(root.join("pressure/memory")),
        &read(root.join("pressure/io")),
    );
    let after = read(target.join("stat"));
    let (process, identity_error) = process(&before, &rollup, &after);
    Checkpoint {
        read_start_ns,
        read_end_ns: clock_ns().ok(),
        pid,
        process,
        host,
        identity_error,
        owner_checkpoint: None,
        owner_error: None,
        owner_request_start_ns: None,
        owner_request_end_ns: None,
    }
}

pub fn optional<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "null".into(), |value| value.to_string())
}

fn fields(values: &Fields) -> String {
    values
        .iter()
        .map(|(key, value)| format!("\"{key}\":{}", optional(*value)))
        .collect::<Vec<_>>()
        .join(",")
}

impl Checkpoint {
    pub fn pss_kib(&self) -> Option<i64> {
        self.process
            .iter()
            .find(|(key, _)| *key == "pss_kib")
            .and_then(|(_, value)| *value)
    }

    /// Integer fields are written directly: the tool JSON value's f64 cannot hold every ns.
    pub fn json(&self) -> String {
        let text = |value: &Option<String>| {
            value
                .as_ref()
                .map_or_else(|| "null".into(), |text| Json::Str(text.clone()).write())
        };
        format!(
            concat!(
                "{{\"read_start_ns\":{},\"read_end_ns\":{},\"pid\":{},{}",
                ",\"identity_error\":{},\"host\":{{{}}},\"owner_checkpoint\":{}",
                ",\"owner_error\":{},\"owner_request_start_ns\":{},\"owner_request_end_ns\":{}}}"
            ),
            optional(self.read_start_ns),
            optional(self.read_end_ns),
            self.pid,
            fields(&self.process),
            text(&self.identity_error),
            fields(&self.host),
            optional(self.owner_checkpoint),
            text(&self.owner_error),
            optional(self.owner_request_start_ns),
            optional(self.owner_request_end_ns),
        )
    }
}

#[cfg(test)]
mod tests;
