//! Read a capture's whole-session recording (`session-segments/`), one segment at a time
//!.
//!
//! Segments are named `seg-NNNNNNNN.seg`; the sequence number is the order of writing.
//! `pruned.json` / `session.recording.json` say what the disk cap already deleted.

pub mod decode;
mod scan;
mod summary;
mod zip;

use crate::json::{self, Value};
use decode::{Record, decode, event, name_of};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(any(test, feature = "test-support"))]
pub use decode::{NO_DURATION, encode};
#[cfg(any(test, feature = "test-support"))]
pub use decode::{Record as TestRecord, event as test_event};
pub use zip::unpack;

const DIRECTORY: &str = "session-segments";
/// The dump keeps about this many samples (DECODE_BUDGET in recorder/session.rs) for analysis.
const ANALYSIS_BUDGET: i64 = 1_300_000;

fn regular(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    stilra_sys::fs::open_regular(path)
        .ok()?
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}
fn read_json(path: &Path) -> Option<Value> {
    json::parse(&regular(path)?).ok()
}

/// One segment file and its `index.json` row.
struct Row {
    path: PathBuf,
    index: Value,
    /// `None` before the scan and for an unreadable segment.
    found: Option<scan::Found>,
    duplicates: Vec<usize>,
}

impl Row {
    /// `row.get("first_ns")` when truthy.
    fn first_ns(&self) -> Option<i64> {
        let first = &self.index["first_ns"];
        first.truthy().then(|| first.i())
    }
}

/// The whole-session recording beside a rolling capture.
pub struct Recording {
    rows: Vec<Row>,
    pruned: Value,
    /// Every event of the compositor trace, hashed.
    held: HashMap<u64, usize>,
    held_count: i64,
    /// Oldest event of each thread in the trace.
    held_from_ns: HashMap<i64, i64>,
    /// When the dump ended. Later samples are not part of the capture.
    held_until_ns: i128,
    /// Samples the analyzers get, the trace's included.
    budget: i64,
    /// First segment the analyzers get, once scanned.
    keep: usize,
    events_from_ns: i64,
    read: i64,
    covered: i64,
    analysed: i64,
    skipped: i64,
    /// Event name → `[count, busy ns]`, in first-seen order.
    totals: Vec<(String, [i128; 2])>,
    positions: HashMap<String, usize>,
}

impl Recording {
    pub fn new(directory: &Path) -> Self {
        let root = directory.join(DIRECTORY);
        let index = read_json(&root.join("index.json")).unwrap_or_default();
        let mut listed: HashMap<String, Value> = HashMap::new();

        for row in index.items() {
            if let Some(file) = row.as_dict().and_then(|dict| dict.get("file")) {
                listed.insert(crate::py::str_of(file), row.clone());
            }
        }

        let mut files: Vec<PathBuf> = crate::host::names(&root)
            .into_iter()
            .filter(|name| name.starts_with("seg-") && name.ends_with(".seg") && name.len() >= 8)
            .map(|name| root.join(name))
            .collect();
        files.extend(
            listed
                .keys()
                .filter(|name| {
                    name.strip_prefix("seg-")
                        .and_then(|n| n.strip_suffix(".seg"))
                        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                })
                .map(|name| root.join(name)),
        );
        files.sort_unstable();
        files.dedup();
        let rows = files
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                Row {
                    index: listed.get(&name).cloned().unwrap_or_else(|| crate::obj! {}),
                    path,
                    found: None,
                    duplicates: Vec::new(),
                }
            })
            .collect();
        let status = read_json(&directory.join("session.recording.json"))
            .filter(Value::truthy)
            .unwrap_or_else(|| crate::obj! {});
        let pruned = if status["pruned_segments"].truthy() {
            status
        } else {
            read_json(&root.join("pruned.json"))
                .filter(Value::truthy)
                .unwrap_or(status)
        };

        Self {
            rows,
            pruned,
            held: HashMap::new(),
            held_count: 0,
            held_from_ns: HashMap::new(),
            held_until_ns: 0,
            budget: ANALYSIS_BUDGET,
            keep: 0,
            events_from_ns: 0,
            read: 0,
            covered: 0,
            analysed: 0,
            skipped: 0,
            totals: Vec::new(),
            positions: HashMap::new(),
        }
    }

    /// The index lists segments.
    pub fn is_some(&self) -> bool {
        !self.rows.is_empty()
    }

    /// Oldest sample time, from the index.
    pub fn first_ns(&self) -> Option<i64> {
        self.rows.iter().filter_map(Row::first_ns).min()
    }

    pub fn last_ns(&self) -> Option<i64> {
        let last = self
            .rows
            .iter()
            .map(|row| row.index["last_ns"].as_i64().unwrap_or(0))
            .max()?;
        (last != 0).then_some(last)
    }

    /// When the capture ended, by its own account `captured`. The newest sample stands in only
    /// when that says nothing: segments written during the dump hold samples from after it.
    pub fn end_ns(&self, captured: i64) -> Option<i64> {
        if captured > self.first_ns().unwrap_or(0) {
            Some(captured)
        } else {
            self.last_ns()
        }
    }

    fn load(&self, index: usize) -> Option<(Vec<String>, Vec<Record>)> {
        decode(&regular(&self.rows[index].path)?)
    }

    fn count(&mut self, name: &str, events: i128, busy_ns: i128) {
        let position = match self.positions.get(name) {
            Some(position) => *position,
            None => {
                self.positions.insert(name.to_owned(), self.totals.len());
                self.totals.push((name.to_owned(), [0, 0]));
                self.totals.len() - 1
            }
        };

        let stat = &mut self.totals[position].1;
        stat[0] += events;
        stat[1] += busy_ns;
    }

    /// Add the dump's own compositor events so `totals` covers the whole span, and remember
    /// them so that no segment repeats one. `ended_ns` is when the dump copied its last event;
    /// the compositor adds the interval of the dump itself, which ends later.
    pub fn count_trace(&mut self, events: &[Value], ended_ns: Option<i64>) {
        let mut newest_end = None;
        self.held.reserve(events.len());

        for item in events {
            let Some(name) = item.as_dict().and_then(|dict| dict.get("name")) else {
                continue;
            };

            if item["ph"].as_str() != Some("M") {
                let name = crate::py::str_of(name);
                let busy = scan::duration_ns(item).unwrap_or(0);
                let stamp = crate::events::stamp(item);
                let end = i128::from(stamp) + busy;
                let oldest = self.held_from_ns.entry(item["tid"].i()).or_insert(stamp);
                *oldest = stamp.min(*oldest);
                *self.held.entry(scan::of_event(&name, item)).or_default() += 1;
                self.held_count += 1;
                newest_end = newest_end.max(Some(end));
                self.count(&name, 1, busy);
            }
        }

        // Without any end nothing says that a sample came after the capture.
        self.held_until_ns = ended_ns.map(i128::from).or(newest_end).unwrap_or(i128::MAX);
    }

    /// Session events of `pid` that the trace given to [`count_trace`](Self::count_trace) does
    /// not hold, streamed segment by segment. Every segment is read and counted (`totals`);
    /// only what the trace leaves of `ANALYSIS_BUDGET` is yielded, newest first in line.
    pub fn events(&mut self, pid: i64) -> impl Iterator<Item = Value> + '_ {
        self.scan();
        (self.keep..self.rows.len()).flat_map(move |position| {
            if self.rows[position]
                .found
                .is_some_and(|found| found.fresh > 0)
            {
                self.fresh_events(position, pid)
            } else {
                Vec::new()
            }
        })
    }

    /// The events of one segment that the trace does not hold, in time order.
    fn fresh_events(&mut self, position: usize, pid: i64) -> Vec<Value> {
        let row = &self.rows[position];
        let failed = || row.found.map_or(0, |f| f.last_fresh_ns);
        let Some((names, records)) = self.load(position) else {
            self.skipped += 1;
            self.read -= 1;
            self.events_from_ns = self.events_from_ns.max(failed());
            return Vec::new();
        };

        let mut duplicates = row.duplicates.iter().copied().peekable();
        let mut records: Vec<_> = records
            .into_iter()
            .enumerate()
            .filter_map(|(i, record)| {
                if duplicates.next_if_eq(&i).is_some() || !self.in_window(&record) {
                    None
                } else {
                    Some(record)
                }
            })
            .collect();
        if row.found.is_none_or(|f| f.fresh != records.len() as i64) {
            self.skipped += 1;
            self.read -= 1;
            self.events_from_ns = self.events_from_ns.max(failed());
            return Vec::new();
        }

        self.analysed += 1;
        // perf-ok: stable order matters (ties keep input order)
        records.sort_by_key(|record| record.stamp);
        records
            .iter()
            .map(|record| event(name_of(&names, record), record, pid))
            .collect()
    }

    /// Whether the recording holds events the trace does not, or lost some.
    pub fn beyond_trace(&self) -> bool {
        self.read + self.skipped > 0 || self.pruned["pruned_segments"].truthy()
    }

    /// From when on the event sections have every recorded event (monotonic ns).
    pub fn events_from_ns(&self) -> i64 {
        self.events_from_ns
    }

    pub fn summary(&self, frames_from_ns: Option<i64>, end_ns: i64) -> Value {
        summary::summary(self, frames_from_ns, end_ns)
    }
}

#[cfg(test)]
mod tests;
