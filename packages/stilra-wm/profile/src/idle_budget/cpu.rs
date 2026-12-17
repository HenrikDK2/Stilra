//! Top functions overall and per wakeup source from one `*.cpu.json`.

use crate::idle_symbols::resolve;
use crate::json::{Dict, Value};
use crate::obj;
use crate::py::{round, str_of};
use crate::spanmap;
use crate::tally::{Counter, Ordered, key_of};
use std::collections::{HashMap, HashSet};

pub const TOP: usize = 20;
const FOREIGN: [&str; 5] = [
    "/rustc/",
    "/nix/store/",
    "/usr/",
    ".cargo/registry",
    ".cargo/git",
];

/// Source in this repository, as opposed to std, dependencies and system libraries.
fn is_ours(file: &str) -> bool {
    !file.is_empty() && !FOREIGN.iter().any(|part| file.contains(part))
}

fn thread_name(threads: &Value, tid: &Value) -> String {
    let entry = &threads[str_of(tid).as_str()];

    if entry.truthy() {
        str_of(&entry[0])
    } else {
        str_of(tid)
    }
}

/// Per-thread CPU seconds (user + system) since thread start, busiest first.
fn thread_cpu(threads: &Value) -> Vec<Value> {
    let mut rows: Vec<(&Value, f64)> = threads
        .entries()
        .map(|(_, entry)| (&entry[0], (entry[1].f() + entry[2].f()) / 100.0))
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|left, right| right.1.total_cmp(&left.1));
    let rows = rows.into_iter().filter(|row| row.1 != 0.0).take(TOP);

    rows.map(|(name, seconds)| obj! { "thread" => name, "cpu_s" => seconds })
        .collect()
}

/// Nearest in-repo frame above a library function, as `function file:line`.
fn caller(counts: Option<&Counter>) -> Value {
    let Some(top) = counts.and_then(|counts| {
        counts
            .most_common()
            .first()
            .map(|(frame, _)| (*frame).clone())
    }) else {
        return Value::Null;
    };

    format!(
        "{} {}:{}",
        str_of(&top[0]),
        str_of(&top[1]),
        str_of(&top[2])
    )
    .into()
}

#[derive(Default)]
struct Bucket {
    samples: i64,
    own_frames: Counter,
    total: Counter,
    own: Ordered<Counter>,
}

fn rows(bucket: &Bucket, hz: f64, limit: usize) -> Vec<Value> {
    let ranked = bucket.own_frames.most_common();

    ranked
        .into_iter()
        .take(limit)
        .map(|(frame, count)| {
            obj! {
                "function" => &frame[0],
                "file" => &frame[1],
                "line" => &frame[2],
                "self_samples" => count,
                "self_cpu_s" => round(count as f64 / hz, 3),
                "total_samples" => bucket.total.count(frame),
                "called_from" => caller(bucket.own.get(frame)),
            }
        })
        .collect()
}

/// Count each distinct frame once per sampled stack, even through recursion.
fn inclusive(bucket: &Bucket) -> Vec<Value> {
    bucket
        .total
        .most_common()
        .into_iter()
        .take(TOP)
        .map(|(frame, count)| {
            obj! {
                "function" => &frame[0], "file" => &frame[1], "line" => &frame[2],
                "total_samples" => count, "self_samples" => bucket.own_frames.count(frame),
            }
        })
        .collect()
}

/// Every source bucket summed into one, in `ordered` order.
fn merged(ordered: &[(&Value, &Bucket)]) -> Bucket {
    let mut overall = Bucket::default();

    for (_, bucket) in ordered {
        overall.samples += bucket.samples;
        overall.own_frames.update(&bucket.own_frames);
        overall.total.update(&bucket.total);

        for (frame, callers) in bucket.own.iter() {
            overall
                .own
                .entry(frame.clone(), Counter::new)
                .update(callers);
        }
    }

    overall
}

/// Count one sample's resolved frames, leaf first, into its source bucket.
fn tally(bucket: &mut Bucket, frames: Vec<&Value>) {
    bucket.samples += 1;

    if let Some(leaf) = frames.first() {
        bucket.own_frames.add((*leaf).clone(), 1);
        let own = frames.iter().find(|frame| is_ours(frame[1].s()));

        if let Some(own) = own.filter(|own| key_of(own) != key_of(leaf)) {
            bucket
                .own
                .entry((*leaf).clone(), Counter::new)
                .add((*own).clone(), 1);
        }
    }

    let mut distinct = HashSet::new();

    for frame in frames {
        if distinct.insert(key_of(frame)) {
            bucket.total.add(frame.clone(), 1);
        }
    }
}

/// Python `summarize_cpu(data, names, duration_s, problems)`.
pub fn summarize_cpu(
    data: &Value,
    names: &HashMap<String, String>,
    duration_s: f64,
    problems: &mut Vec<String>,
) -> Value {
    let table = if data["samples"].truthy() {
        resolve(data, problems)
    } else {
        HashMap::new()
    };
    let threads = &data["threads"];
    let stacks = data["stacks"].items();
    let component = data["component"].s();
    let unknown = vec![crate::list!["?", "", 0]];
    let mut sources: Ordered<Bucket> = Ordered::new();
    let mut kernel = 0_i64;

    for sample in data["samples"].items() {
        let (tid, token) = (&sample[1], &sample[3]);
        let Some(stack) = sample[2]
            .as_i64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| stacks.get(id))
        else {
            continue;
        };

        let label = if token.truthy() {
            names.get(&key_of(token)).cloned().unwrap_or_default()
        } else {
            format!(
                "thread {} (no dispatch or token 0)",
                thread_name(threads, tid)
            )
        };

        let label = if label.is_empty() {
            spanmap::source_label(component, "", token.as_i128())
        } else {
            label
        };
        let mut frames: Vec<&Value> = Vec::new();

        for (depth, address) in stack.items().iter().enumerate() {
            let address = address.as_i128().unwrap_or(0);
            let address = if depth > 0 { address - 1 } else { address };
            frames.extend(table.get(&address).unwrap_or(&unknown));
        }

        kernel += i64::from(sample[4].as_i64() == Some(1));
        tally(sources.entry(label.into(), Bucket::default), frames);
    }

    let mut ordered: Vec<(&Value, &Bucket)> = sources.iter().collect();
    // perf-ok: stable order matters (ties keep input order)
    ordered.sort_by_key(|row| std::cmp::Reverse(row.1.samples));
    let overall = merged(&ordered);

    let hz_value = &data["hz"];
    let hz = if hz_value.truthy() { hz_value.f() } else { 1.0 };
    let samples = overall.samples as f64;

    let percent = if duration_s != 0.0 {
        Value::Float(round(100.0 * samples / hz / duration_s, 3))
    } else {
        Value::Null
    };
    let by_source: Vec<Value> = ordered
        .iter()
        .take(12)
        .map(|(label, bucket)| {
            obj! {
                "source" => *label,
                "samples" => bucket.samples,
                "cpu_s" => round(bucket.samples as f64 / hz, 3),
                "top" => rows(bucket, hz, 10),
            }
        })
        .collect();
    let mut summary = Dict::new();

    for key in ["component", "pid", "status", "hz"] {
        summary.insert(key, data[key].clone());
    }

    summary.insert("samples", overall.samples);
    // Absent in captures from before kernel sampling: the split is then unknown.
    summary.insert("kernel_included", data["kernel_included"].clone());
    summary.insert("kernel_samples", kernel);
    summary.insert(
        "kernel_percent",
        if overall.samples != 0 {
            Value::Float(round(100.0 * kernel as f64 / samples, 1))
        } else {
            Value::Null
        },
    );
    summary.insert("cpu_s", round(samples / hz, 3));
    summary.insert("cpu_percent", percent);
    summary.insert("lost", data["lost"].clone());
    summary.insert("uncovered_threads", data["uncovered_threads"].clone());
    summary.insert("thread_cpu", thread_cpu(threads));
    summary.insert("dropped_rows", data["dropped_rows"].clone());
    summary.insert("top", rows(&overall, hz, TOP));
    summary.insert("by_source", by_source);
    summary.insert("inclusive", inclusive(&overall));
    Value::Dict(summary)
}

#[test]
fn inclusive_costs_keep_non_leaf_callers_above_hot_leaves() {
    let mut bucket = Bucket::default();
    let leaf = crate::list!["lookup", "map.rs", 3];
    let parent = crate::list!["cleanup", "state.rs", 7];
    bucket.own_frames.add(leaf.clone(), 6);
    bucket.total.add(leaf, 6);
    bucket.total.add(parent, 7);
    let ranked = inclusive(&bucket);
    assert_eq!(ranked[0]["function"].s(), "cleanup");
    assert_eq!(ranked[0]["total_samples"].i(), 7);
    assert_eq!(ranked[0]["self_samples"].i(), 0);
    assert_eq!(ranked[1]["self_samples"].i(), 6);
}
