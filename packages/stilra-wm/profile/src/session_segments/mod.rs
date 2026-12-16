//! Read a capture's whole-session recording (`session-segments/`), one segment at a time
//!.
//!
//! Segments are named `seg-NNNNNNNN.seg`; the sequence number is the order of writing.
//! `pruned.json` / `session.recording.json` say what the disk cap already deleted.

mod decode;
mod summary;
mod zip;

use crate::json::{self, Value};
use decode::{NO_DURATION, Record, decode, event, name_of};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use zip::unpack;

const DIRECTORY: &str = "session-segments";
/// The dump keeps about this many samples (DECODE_BUDGET in recorder/session.rs) for analysis.
const ANALYSIS_BUDGET: i64 = 1_300_000;

fn read_json(path: &Path) -> Option<Value> {
    json::parse(&std::fs::read(path).ok()?).ok()
}

/// One segment file and its `index.json` row.
struct Row {
    path: PathBuf,
    index: Value,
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
        files.sort_unstable();
        let rows = files
            .into_iter()
            .filter(|path| path.is_file())
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                Row {
                    index: listed.get(&name).cloned().unwrap_or_else(|| crate::obj! {}),
                    path,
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
            read: 0,
            covered: 0,
            analysed: 0,
            skipped: 0,
            totals: Vec::new(),
            positions: HashMap::new(),
        }
    }

    /// Python `bool(recording)`: the index lists segments.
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

    fn open(&mut self, index: usize) -> Option<(Vec<String>, Vec<Record>)> {
        let decoded = std::fs::read(&self.rows[index].path)
            .ok()
            .and_then(|data| decode(&data));

        if decoded.is_some() {
            self.read += 1;
        } else {
            self.skipped += 1;
        }

        decoded
    }

    fn count(&mut self, name: &str, busy_ns: i128) {
        let position = match self.positions.get(name) {
            Some(position) => *position,
            None => {
                self.positions.insert(name.to_owned(), self.totals.len());
                self.totals.push((name.to_owned(), [0, 0]));
                self.totals.len() - 1
            }
        };

        let stat = &mut self.totals[position].1;
        stat[0] += 1;
        stat[1] += busy_ns;
    }

    /// Add the dump's own compositor events so `totals` covers the whole span.
    pub fn count_trace(&mut self, events: &[Value]) {
        for item in events {
            let Some(name) = item.as_dict().and_then(|dict| dict.get("name")) else {
                continue;
            };

            if item["ph"].as_str() != Some("M") {
                let duration = &item["dur"];

                let busy = match duration {
                    Value::Int(number) => i128::from(*number) * 1000,
                    Value::Big(number) => number * 1000,
                    Value::Null => 0,
                    other => i128::from(crate::py::round0(other.f() * 1000.0)),
                };

                self.count(&crate::py::str_of(name), busy);
            }
        }
    }

    /// Index of the oldest segment whose events the analyzers also keep in memory: walks from
    /// the newest segment until `ANALYSIS_BUDGET` samples are covered.
    fn analysed_from(&self, before_ns: i64) -> usize {
        let mut total = 0;
        let mut index = self.rows.len();

        for position in (0..self.rows.len()).rev() {
            let row = &self.rows[position];

            if row.first_ns().is_some_and(|first| first >= before_ns) {
                index = position;
                continue;
            }

            let samples = &row.index["samples"];
            total += if samples.truthy() { samples.i() } else { 0 };

            if total > ANALYSIS_BUDGET {
                break;
            }

            index = position;
        }

        index
    }

    /// Session events of `pid` from before `before_ns`, streamed segment by segment. Every
    /// segment is read and counted (`totals`); only the newest `ANALYSIS_BUDGET` samples are
    /// yielded.
    pub fn events(&mut self, pid: i64, before_ns: i64) -> Box<dyn Iterator<Item = Value> + '_> {
        let keep = self.analysed_from(before_ns);
        Box::new(Segments {
            recording: self,
            pid,
            before_ns,
            keep,
            position: 0,
            pending: Vec::new().into_iter(),
        })
    }

    pub fn summary(&self, frames_from_ns: Option<i64>, end_ns: i64) -> Value {
        summary::summary(self, frames_from_ns, end_ns)
    }
}

/// The lazy walk behind [`Recording::events`].
struct Segments<'a> {
    recording: &'a mut Recording,
    pid: i64,
    before_ns: i64,
    keep: usize,
    position: usize,
    pending: std::vec::IntoIter<Value>,
}

impl Iterator for Segments<'_> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        loop {
            if let Some(item) = self.pending.next() {
                return Some(item);
            }

            let position = self.position;

            if position >= self.recording.rows.len() {
                return None;
            }

            self.position += 1;

            if self.recording.rows[position]
                .first_ns()
                .is_some_and(|first| first >= self.before_ns)
            {
                self.recording.covered += 1;
                continue;
            }

            let Some((names, records)) = self.recording.open(position) else {
                continue;
            };

            let before = i128::from(self.before_ns);
            let mut older: Vec<Record> = records
                .into_iter()
                .filter(|record| i128::from(record.stamp) < before)
                .collect();

            for record in &older {
                let busy = if record.duration == NO_DURATION {
                    0
                } else {
                    i128::from(record.duration)
                };
                self.recording.count(name_of(&names, record), busy);
            }

            if position < self.keep {
                continue;
            }

            self.recording.analysed += 1;
            // perf-ok: stable order matters (ties keep input order)
            older.sort_by_key(|record| record.stamp);
            // perf-ok: `pending` owns its events; `older` and `names` are rebuilt per segment
            #[expect(
                clippy::needless_collect,
                reason = "perf-ok: `pending` owns its events"
            )]
            let events: Vec<Value> = older
                .iter()
                .map(|record| event(name_of(&names, record), record, self.pid))
                .collect();
            self.pending = events.into_iter();
        }
    }
}

#[cfg(test)]
mod tests;
