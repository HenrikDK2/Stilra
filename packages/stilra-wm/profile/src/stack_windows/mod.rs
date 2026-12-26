//! Offline stack window indexing and exclusive CPU sample attribution.

mod exclusive;

use crate::json::{Dict, Value};
use crate::obj;
use crate::tally::{Counter, Ordered, key_of};
use std::collections::HashMap;

pub use exclusive::exclusive_spans;

pub const IDENTITY: [&str; 2] = ["pid", "process_start_ticks"];
pub const THREAD: [&str; 4] = ["pid", "process_start_ticks", "tid", "thread_start_ticks"];
pub const WINDOWS: [&str; 2] = ["stack-frame-window", "stack-input-window"];

/// The values of `fields` as one key.
pub fn key(record: &Value, fields: &[&str]) -> Vec<Value> {
    fields
        .iter()
        .map(|field| record.get(field).clone())
        .collect()
}

/// Function names root first, or one `[unknown]`.
pub fn stack_names(record: &Value) -> Value {
    let names: Vec<Value> = record["args"]["frames"]
        .items()
        .iter()
        .map(|frame| frame["function"].clone())
        .collect();

    if names.is_empty() {
        crate::list!["[unknown]"]
    } else {
        Value::List(names)
    }
}

fn int(value: &Value) -> Option<i128> {
    if matches!(value, Value::Int(_) | Value::Big(_)) {
        value.as_i128()
    } else {
        None
    }
}

fn valid_span(record: &Value) -> bool {
    int(&record["timestamp_ns"]).is_some()
        && int(&record["duration_ns"]).is_some_and(|duration| duration > 0)
}

/// When the record ended, in ns.
pub fn end(record: &Value) -> i128 {
    start(record).saturating_add(record["duration_ns"].as_i128().unwrap_or(0))
}

fn start(record: &Value) -> i128 {
    record["timestamp_ns"].as_i128().unwrap_or(0)
}

/// Stacks by weight, heaviest first.
pub fn ranked(weights: &Counter) -> Value {
    let rows = weights
        .most_common()
        .into_iter()
        .map(|(stack, weight)| obj! { "frames" => stack, "weight" => weight });
    Value::List(rows.collect())
}

struct Thread {
    /// `key_of` of the thread ids (`tid`, `thread_start_ticks`), computed once.
    ids_key: String,
    cpu: bool,
    ends: Vec<i128>,
    earliest_remaining: Vec<i128>,
    rows: Vec<usize>,
}

/// Stack samples per process, per thread and kind, ordered by end.
struct StackIndex {
    threads: HashMap<String, Vec<Thread>>,
}

impl StackIndex {
    fn new(records: &[Value]) -> Self {
        let mut groups: Ordered<Vec<usize>> = Ordered::new();

        for (index, record) in records.iter().enumerate() {
            let kind = record["kind"].s();

            if kind == "stack-cpu" || kind == "stack-off_cpu" {
                let group = crate::list![Value::List(key(record, &THREAD)), kind];
                groups.entry(group, Vec::new).push(index);
            }
        }

        let mut threads: HashMap<String, Vec<Thread>> = HashMap::new();

        for (group, mut rows) in groups.into_items() {
            let thread = group[0].items().to_vec();
            // perf-ok: stable order matters (ties keep input order)
            rows.sort_by_key(|row| end(&records[*row]));
            let ends = rows.iter().map(|row| end(&records[*row])).collect();
            let mut earliest_remaining: Vec<_> =
                rows.iter().map(|row| start(&records[*row])).collect();
            for i in (1..earliest_remaining.len()).rev() {
                earliest_remaining[i - 1] = earliest_remaining[i - 1].min(earliest_remaining[i]);
            }

            let cpu = group[1].s() == "stack-cpu";
            let ids_key = key_of(&Value::List(thread[2..].to_vec()));
            threads
                .entry(key_of(&Value::List(thread[..2].to_vec())))
                .or_default()
                .push(Thread {
                    ids_key,
                    cpu,
                    ends,
                    earliest_remaining,
                    rows,
                });
        }

        Self { threads }
    }

    fn matches(&self, records: &[Value], window: &Value) -> Vec<usize> {
        let mut found = Vec::new();

        if key(window, &IDENTITY).iter().any(Value::is_null) {
            return found;
        }

        let first = start(window);
        let finish = end(window);
        let participants = std::iter::once(window).chain(window["args"]["participants"].items());

        for participant in participants {
            let owner = key_of(&Value::List(key(participant, &IDENTITY)));
            let wanted = (!participant["tid"].is_null())
                .then(|| key_of(&Value::List(key(participant, &THREAD[2..]))));

            for thread in self.threads.get(&owner).into_iter().flatten() {
                if wanted
                    .as_ref()
                    .is_some_and(|wanted| *wanted != thread.ids_key)
                {
                    continue;
                }

                let from = if thread.cpu {
                    thread.ends.partition_point(|end| *end < first)
                } else {
                    thread.ends.partition_point(|end| *end <= first)
                };

                for (row, earliest) in thread.rows[from..]
                    .iter()
                    .zip(&thread.earliest_remaining[from..])
                {
                    if *earliest >= finish {
                        break;
                    }
                    if start(&records[*row]) >= finish {
                        continue;
                    }

                    found.push(*row);
                }
            }
        }

        found
    }
}

/// `(windows, causes)`.
pub fn graphs(records: &[Value], evidence: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let index = StackIndex::new(records);
    let mut graph_rows = Vec::new();
    let mut overlap: Ordered<Vec<(i128, i128)>> = Ordered::new();

    for window in evidence {
        if !WINDOWS.contains(&window["kind"].s()) || !valid_span(window) {
            continue;
        }

        let mut weights: Ordered<Counter> = Ordered::new();
        let mut seen = std::collections::HashSet::new();
        let cause = &window["args"]["cause"];

        for row in index.matches(records, window) {
            if !seen.insert(row) {
                continue;
            }

            let record = &records[row];
            let kind = record["kind"].s();
            let frames = stack_names(record);
            let lower = start(window).max(start(record));
            let upper = end(window).min(end(record));

            let weight = if kind == "stack-cpu" {
                1
            } else {
                upper - lower
            };
            let mut group = key(record, &THREAD);
            group.extend([record["args"]["component"].clone(), kind.into()]);
            let group = Value::List(group);
            weights
                .entry(group.clone(), Counter::new)
                .add(frames.clone(), weight);

            if cause.truthy() {
                let identity = crate::list![cause, group, frames, row];
                overlap.entry(identity, Vec::new).push((lower, upper));
            }
        }

        let threads = weights
            .iter()
            .map(|(group, weights)| Value::Dict(graph(group, weights)))
            .collect::<Vec<_>>();
        graph_rows.push(obj! { "window" => window, "threads" => threads });
    }

    let mut causes: Ordered<Counter> = Ordered::new();

    for (identity, intervals) in overlap.into_items() {
        let group = &identity[1];
        let cpu = group
            .items()
            .last()
            .is_some_and(|kind| kind.s() == "stack-cpu");
        let weight = if cpu { 1 } else { union_duration(intervals) };
        causes
            .entry(crate::list![&identity[0], group], Counter::new)
            .add(identity[2].clone(), weight);
    }

    let causes = causes
        .iter()
        .map(|(identity, weights)| {
            let mut row = Dict::new();
            row.insert("cause", identity[0].clone());
            row.extend(graph(&identity[1], weights));
            Value::Dict(row)
        })
        .collect();

    (graph_rows, causes)
}

fn union_duration(mut intervals: Vec<(i128, i128)>) -> i128 {
    let mut duration = 0;
    let mut boundary = 0;
    intervals.sort_unstable();

    for (start, finish) in intervals {
        duration += (finish - start.max(boundary)).max(0);
        boundary = boundary.max(finish);
    }

    duration
}

fn graph(group: &Value, weights: &Counter) -> Dict {
    let mut row = Dict::new();
    let names = THREAD.iter().copied().chain(["component", "kind"]);

    for (name, value) in names.zip(group.items()) {
        row.insert(name, value.clone());
    }

    let cpu = group
        .items()
        .last()
        .is_some_and(|kind| kind.s() == "stack-cpu");
    row.insert("unit", if cpu { "samples" } else { "ns" });
    row.insert("stacks", ranked(weights));

    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_merges_overlaps() {
        assert_eq!(union_duration(vec![(5, 10), (0, 3), (8, 12)]), 10);
    }
}

#[test]
fn enclosing_wait_after_shorter_later_wait() {
    let span = |start, duration| obj! {"kind"=>"stack-off_cpu","timestamp_ns"=>start,"duration_ns"=>duration,"pid"=>1,"process_start_ticks"=>1};
    let rows = [span(20, 1), span(0, 30)];
    assert_eq!(StackIndex::new(&rows).matches(&rows, &span(5, 5)), [1]);
}
