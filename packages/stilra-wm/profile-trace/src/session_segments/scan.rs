//! Which recorded samples the compositor trace already holds, and from when on the event
//! sections have every one.
//!
//! The trace holds the newest segments plus whatever each thread still had in memory. A quiet
//! thread's memory reaches back to the start of the recording, so the trace's oldest event says
//! nothing about the segments in between: samples are compared one by one.

use super::decode::{NO_DURATION, Record, name_of};
use super::{Recording, Row};
use crate::json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What reading one segment found.
#[derive(Clone, Copy)]
pub(super) struct Found {
    /// Samples the trace does not hold.
    pub(super) fresh: i64,
    /// When the newest of them began.
    pub(super) last_fresh_ns: i64,
}

fn print(
    name: &str,
    thread: i64,
    stamp: i64,
    duration: Option<i128>,
    payload: Option<(bool, [u64; 4])>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    (name, thread, stamp, duration, payload).hash(&mut hasher);

    hasher.finish()
}

/// Nanoseconds of a Chrome event's `dur`.
pub(super) fn duration_ns(event: &Value) -> Option<i128> {
    match &event["dur"] {
        Value::Int(number) => Some(i128::from(*number) * 1000),
        Value::Big(number) => number.checked_mul(1000),
        Value::Null => None,
        other => Some(i128::from(crate::py::round0(other.f() * 1000.0))),
    }
}

/// Identity of one event of the trace.
pub(super) fn of_event(name: &str, event: &Value) -> u64 {
    print(
        name,
        event["tid"].i(),
        crate::events::stamp(event),
        duration_ns(event),
        event["args"].as_dict().map(|_| {
            let counter = event["ph"].s() == "C";
            let keys = if counter {
                ["value", "id", "width", "height"]
            } else {
                ["arg0", "arg1", "arg2", "arg3"]
            };

            (
                counter,
                keys.map(|key| event["args"][key].as_i128().unwrap_or(0) as u64),
            )
        }),
    )
}

/// Identity of the same event in a segment.
fn of_record(name: &str, record: &Record, legacy: bool) -> u64 {
    let duration = (record.duration != NO_DURATION).then_some(i128::from(record.duration));

    print(
        name,
        i64::from(record.thread),
        record.stamp.cast_signed(),
        duration,
        (!legacy).then_some((
            record.counter != 0,
            if record.counter != 0 && !name.starts_with("memory:") {
                [record.args[0], 0, 0, 0]
            } else {
                record.args
            },
        )),
    )
}

impl Row {
    fn samples(&self) -> i64 {
        let samples = &self.index["samples"];

        if samples.truthy() { samples.i() } else { 0 }
    }

    /// When the newest sample of an unreadable segment began, by the index.
    fn listed_last_ns(&self) -> i64 {
        self.index["last_ns"].as_i64().unwrap_or(0)
    }
}

impl Recording {
    /// Whether the capture spans this sample but its trace does not hold it.
    pub(super) fn in_window(&self, record: &Record) -> bool {
        let busy = match record.duration {
            NO_DURATION => 0,
            duration => i128::from(duration),
        };

        i128::from(record.stamp) + busy <= self.held_until_ns
    }

    fn duplicate(&mut self, name: &str, record: &Record) -> bool {
        if self
            .held_from_ns
            .get(&i64::from(record.thread))
            .is_none_or(|&oldest| record.stamp.cast_signed() < oldest)
        {
            return false;
        }

        for legacy in [false, true] {
            if let Some(count) = self.held.get_mut(&of_record(name, record, legacy))
                && *count > 0
            {
                *count -= 1;
                return true;
            }
        }
        false
    }

    /// Read every segment once: count what the trace does not hold, then choose the segments
    /// the analyzers get.
    pub(super) fn scan(&mut self) {
        for position in 0..self.rows.len() {
            let Some((names, records)) = self.load(position) else {
                self.skipped += 1;
                continue;
            };

            let mut found = Found {
                fresh: 0,
                last_fresh_ns: 0,
            };

            // One sum per name of the segment, the last for records without a listed name.
            let mut sums = vec![[0; 2]; names.len() + 1];

            for (i, record) in records.iter().enumerate() {
                let name = name_of(&names, record);
                if !self.in_window(record) {
                    continue;
                }

                if self.duplicate(name, record) {
                    self.rows[position].duplicates.push(i);
                    continue;
                }

                found.fresh += 1;
                found.last_fresh_ns = found.last_fresh_ns.max(record.stamp.cast_signed());
                let sum = &mut sums[(record.name as usize).min(names.len())];
                sum[0] += 1;
                sum[1] += match record.duration {
                    NO_DURATION => 0,
                    busy => i128::from(busy),
                };
            }

            for (name, [events, busy]) in names.iter().map(String::as_str).chain(["?"]).zip(sums) {
                if events > 0 {
                    self.count(name, events, busy);
                }
            }

            if found.fresh == 0 && !records.is_empty() {
                self.covered += 1;
            } else {
                self.read += 1;
            }

            self.rows[position].found = Some(found);
        }

        self.keep = self.kept_from();
        self.events_from_ns = self.complete_from();
    }

    /// Index of the oldest segment whose events the analyzers also keep in memory: walks from
    /// the newest segment until these and the trace reach `budget` samples.
    fn kept_from(&self) -> usize {
        let mut total = self.held_count;
        let mut index = self.rows.len();

        for (position, row) in self.rows.iter().enumerate().rev() {
            let fresh = row.found.map_or(0, |found| found.fresh);
            total += fresh;

            if fresh > 0 && total > self.budget {
                break;
            }

            index = position;
        }

        index
    }

    /// When the newest event the analyzers never see began; 0 without one.
    fn complete_from(&self) -> i64 {
        let mut from = if self.pruned["pruned_segments"].truthy() {
            self.pruned["pruned_before_ns"].i()
        } else {
            0
        };

        let mut replayed = 0;

        for (position, row) in self.rows.iter().enumerate().rev() {
            if row.first_ns().map(i128::from) > Some(self.held_until_ns) {
                continue;
            }

            replayed += row.samples();
            let missed = match row.found {
                Some(found) if found.fresh > 0 && position < self.keep => found.last_fresh_ns,
                // Unreadable here, but the dump replayed the newest segments itself.
                None if replayed > self.budget => {
                    let last = i128::from(row.listed_last_ns()).min(self.held_until_ns);
                    i64::try_from(last).unwrap_or(0)
                }
                _ => continue,
            };

            from = from.max(missed);
        }

        from
    }
}
