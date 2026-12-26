//! Idle budget: CPU by function and wakeup source, wakeups with arming sites, profiler cost
//!.
//!
//! Inputs are `*.cpu.json` (raw addresses, module map, source-tagged samples; see
//! `libs/support/trace/src/profile/cpu.rs`) and `*.wakeups.json`. Every CPU row names a function
//! and `file:line` when split debug info matching the mapped build-id is available; otherwise the
//! row says why not. Memory parts of this section belong to the memory report.

mod attribute;
mod cpu;
mod markdown;
pub mod shm_routes;
#[cfg(test)]
mod tests;

pub use attribute::attribute_findings;
pub use markdown::markdown;

use crate::addr2line::{Answers, Requests};
use crate::idle_dispatch;
use crate::idle_symbols::Stacks;
use crate::json::{self, Value};
use crate::obj;
use crate::py::round;
use crate::spanmap;
use crate::tally::{Ordered, key_of};
use cpu::summarize_cpu;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn load(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| json::parse(&bytes).ok())
        .unwrap_or_default()
}

fn label(component: &str, source: &Value) -> String {
    spanmap::source_label(component, source["name"].s(), source["token"].as_i128())
}

fn summarize_wakeups(data: &Value, duration_s: f64) -> Value {
    let component = data["component"].s();
    let mut timers: Ordered<Vec<&Value>> = Ordered::new();

    for timer in data["timers"].items() {
        timers.entry(timer["token"].clone(), Vec::new).push(timer);
    }

    let per_second = |total: &Value| {
        if duration_s != 0.0 {
            Value::Float(round(total.f() / duration_s, 2))
        } else {
            Value::Null
        }
    };

    let sources: Vec<Value> = data["sources"]
        .items()
        .iter()
        .map(|source| {
            let armed: Vec<Value> = timers
                .get(&source["token"])
                .filter(|_| source["token"].truthy())
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(|timer| {
                    obj! {
                        "file" => &timer["file"],
                        "line" => &timer["line"],
                        "arms" => &timer["arms"],
                        "min_delay_ms" => round(timer["min_delay_ns"].f() / 1e6, 3),
                    }
                })
                .collect();
            obj! {
                "name" => label(component, source),
                "token" => &source["token"],
                "per_s" => per_second(&source["total"]),
                "total" => &source["total"],
                "busy_ms" => round(source["busy_ns"].f() / 1e6, 2),
                "dispatch" => idle_dispatch::summarize(source),
                "armed_at" => armed,
            }
        })
        .collect();
    let mut sites = data["timers"].items().to_vec();
    // perf-ok: stable order matters (ties keep input order)
    sites.sort_by_key(|timer| std::cmp::Reverse(timer["arms"].as_i128()));
    let unattached: Vec<Value> = timers
        .iter()
        .filter(|(token, _)| !token.truthy())
        .flat_map(|(_, rows)| rows.iter().map(|timer| (*timer).clone()))
        .collect();

    obj! {
        "component" => component,
        "pid" => &data["pid"],
        "sources" => sources,
        "unattached_timers" => unattached,
        "timer_sites" => sites,
        "profiler" => &data["profiler"],"process_start_ticks"=>&data["process_start_ticks"],
    }
}

fn process(data: &Value) -> Option<(&str, i64)> {
    let component = data["component"].as_str().filter(|name| !name.is_empty())?;
    let Value::Int(pid) = data["pid"] else {
        return None;
    };
    (pid > 0).then_some((component, pid))
}

fn source_names(data: &Value) -> HashMap<String, String> {
    let component = data["component"].s();
    let sources = data["sources"]
        .items()
        .iter()
        .filter(|source| source["token"].truthy());

    sources
        .map(|source| (key_of(&source["token"]), label(component, source)))
        .collect()
}

fn percent(numerator: f64, window: f64) -> Value {
    if window != 0.0 {
        Value::Float(round(100.0 * numerator / window, 4))
    } else {
        Value::Null
    }
}

fn self_cost(cpu_rows: &[(Value, Stacks)], wakeup_rows: &[Value], duration_s: f64) -> Vec<Value> {
    let mut by_identity = HashMap::new();
    for (row, _) in cpu_rows {
        if let Some(identity) = process(row) {
            by_identity
                .entry((identity, key_of(&row["process_start_ticks"])))
                .and_modify(|previous| *previous = None)
                .or_insert(Some(row));
        }
    }

    wakeup_rows
        .iter()
        .map(|wake| {
            let profiler = &wake["profiler"];
            let sampler = &profiler["sampler"];
            let cpu = process(wake)
                .and_then(|identity| by_identity.get(&(identity, key_of(&wake["process_start_ticks"]))))
                .copied()
                .flatten();
            let drain = cpu.and_then(|cpu| cpu["drain_cpu_ns"].as_f64());
            let elapsed = &sampler["elapsed_ns"];

            let window = if elapsed.truthy() {
                elapsed.f()
            } else {
                duration_s * 1e9
            };
            obj! {
                "component" => &wake["component"],
                "pid" => &wake["pid"],
                "resource_sampler_cpu_percent" => sampler["cpu_ns"].as_f64().map(|ns|percent(ns,window)),
                "cpu_drain_cpu_percent" => drain.map(|ns|percent(ns,window)),
                "ring_bytes_reserved" => &profiler["ring_bytes_reserved"],
                "ring_bytes_resident" => &profiler["ring_bytes_resident"],
                "cpu_store_bytes" => cpu.map_or(Value::Null, |cpu| cpu["store_bytes"].clone()),
            }
        })
        .collect()
}

fn glob(directory: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(suffix))
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();

    paths
}

type Names<'a> = HashMap<(&'a str, i64), Option<HashMap<String, String>>>;

fn wake_names(wakes: &[Value]) -> Names<'_> {
    let mut names = HashMap::new();

    for data in wakes {
        if let Some(key) = process(data) {
            names
                .entry(key)
                .and_modify(|entry| *entry = None)
                .or_insert_with(|| Some(source_names(data)));
        }
    }

    names
}

/// The CPU and wakeup dumps of every component, the sampled stacks waiting for their names.
pub struct Dumps {
    cpu: Vec<(Value, Stacks)>,
    wakes: Vec<Value>,
    session: Value,
}

impl Dumps {
    /// `None` without CPU or wakeup evidence.
    pub fn load(directory: &Path, requests: &mut Requests) -> Option<Self> {
        let cpu_files = glob(directory, ".cpu.json");
        let wake_files = glob(directory, ".wakeups.json");

        if cpu_files.is_empty() && wake_files.is_empty() {
            return None;
        }

        Some(Self {
            cpu: cpu_files
                .iter()
                .map(|path| {
                    let data = load(path);
                    let stacks = Stacks::locate(&data, requests);
                    (data, stacks)
                })
                .collect(),
            wakes: wake_files.iter().map(|path| load(path)).collect(),
            session: load(&directory.join("session.recording.json")),
        })
    }

    /// The Idle budget data.
    pub fn summarize(self, seconds: f64, answers: &Answers) -> Value {
        let mut problems = Vec::new();
        let names = wake_names(&self.wakes);
        let empty = HashMap::new();
        let cpu: Vec<Value> = self
            .cpu
            .iter()
            .map(|(data, stacks)| {
                summarize_cpu(
                    data,
                    &stacks.resolve(answers, &mut problems),
                    process(data)
                        .and_then(|key| names.get(&key))
                        .and_then(Option::as_ref)
                        .unwrap_or(&empty),
                    seconds,
                )
            })
            .collect();
        let wake: Vec<Value> = self
            .wakes
            .iter()
            .map(|data| summarize_wakeups(data, seconds))
            .collect();
        let costs = self_cost(&self.cpu, &wake, seconds);
        problems.sort_unstable();
        problems.dedup();

        obj! {
            "session" => if self.session.truthy() && self.session["enabled"].truthy() {
                self.session
            } else {
                Value::Null
            },
            "duration_s" => seconds,
            "cpu" => cpu,
            "wakeups" => wake,
            "profiler_cost" => costs,
            "problems" => problems,
        }
    }
}
