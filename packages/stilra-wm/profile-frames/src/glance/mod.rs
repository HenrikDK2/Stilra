//! Ranked findings, episodes and missing evidence: the report's "At a glance" layer.

mod hotspots;
mod markdown;
mod missing;

use crate::diag_stats::{Context, Ordered, window_stats};
use crate::episodes::{self, Episode, UNKNOWN};
use crate::json::{Dict, Value};
use crate::num;
use crate::obj;
use crate::py::{repr, round};
use crate::rule_text::Finding;
use crate::rules::{WINDOW_RULES, Window};
use crate::rules_global::GLOBAL_RULES;
use crate::spanmap;
use std::collections::HashMap;
use std::path::Path;

pub use markdown::markdown;

const DEADLINE_ENTRIES: &[(&str, &[&str])] = &[
    ("compose_over_budget", &["compose"]),
    ("repaint_timer_late", &["repaint-scheduled"]),
    ("fence", &["fence"]),
    ("scanout", &["presentation-feedback"]),
];
const MIN_EPISODE_NS: i64 = 1_000_000_000;
// An episode-scoped finding wins over the whole-capture one when it holds this share of the cost.
const EPISODE_PREFERENCE: f64 = 0.5;

fn key_of(finding: &Dict) -> String {
    let culprit = finding.get("culprit").cloned().unwrap_or_default();
    let pick = ["surface", "pid", "output"]
        .iter()
        .map(|key| &culprit[*key])
        .find(|value| value.truthy());
    let value = pick.cloned().unwrap_or_else(|| culprit["output"].clone());

    format!(
        "{}\0{}",
        finding.get("rule").map_or(String::new(), repr),
        repr(&value)
    )
}

fn deadline_findings(data: &Value) -> Vec<Dict> {
    let mut found = Vec::new();

    for row in data["findings"]
        .items()
        .iter()
        .filter(|row| row["kind"].s() == "deadline")
    {
        let cause = row["cause"].s();
        let names = DEADLINE_ENTRIES
            .iter()
            .find(|entry| entry.0 == cause)
            .map_or(&[][..], |entry| entry.1);
        let cost = num::mul(&row["count"], &row["score"]);
        let numbers = obj! { "count" => &row["count"], "cause" => &row["cause"] };
        let mut dict = Finding::new("deadline", 3, cost, row["evidence"].s().to_owned(), numbers)
            .culprit(obj! { "output" => &row["output"] })
            .entries(spanmap::entries(names))
            .make();
        dict.insert("symptom", row["evidence"].clone());
        dict.insert("cause", row["cause"].clone());
        found.push(dict);
    }

    found
}

/// CPU percent of one core per process over [begin, end) from consecutive samples.
fn process_cpu(context: &Context, begin: i64, end: i64) -> Value {
    let ticks = context.capture["clock_ticks"].f();
    let mut totals: Ordered<String, (Value, f64)> = Ordered::default();
    let mut names: HashMap<String, &Value> = HashMap::new();
    let pair =
        |process: &Value| format!("{}\0{}", repr(&process["pid"]), repr(&process["started"]));

    for window in context.samples.windows(2) {
        let (before, after) = (&window[0], &window[1]);
        let (start, stop) = (before["mono_ns"].i(), after["mono_ns"].i());
        let (low, high) = (start.max(begin), stop.min(end));

        if high <= low {
            continue;
        }

        let weight = (high - low) as f64 / (stop - start) as f64;
        let old: HashMap<String, &Value> = before["processes"]
            .items()
            .iter()
            .map(|p| (pair(p), p))
            .collect();

        for process in after["processes"].items() {
            let Some(previous) = old.get(&pair(process)) else {
                continue;
            };

            let now = num::add(&process["utime"], &process["stime"]);
            let then = num::add(&previous["utime"], &previous["stime"]);
            let used = num::sub(&now, &then).f().max(0.0);
            let pid = pair(process);
            totals
                .entry(pid.clone(), || (process["pid"].clone(), 0.0))
                .1 += used / ticks * weight;
            names.insert(pid, process);
        }
    }

    let seconds = (end - begin) as f64 / 1e9;
    let mut rows: Vec<(f64, Value)> = totals
        .iter()
        .map(|(key, (pid, value))| {
            let percent = round(100.0 * value / seconds, 1);
            (
                percent,
                obj! { "pid" => pid, "name"=>&names[key]["name"],"started"=>&names[key]["started"], "cpu_percent" => percent },
            )
        })
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    Value::List(rows.into_iter().map(|row| row.1).collect())
}

fn first_max<'a>(rows: impl Iterator<Item = &'a Dict>) -> Option<&'a Dict> {
    let cost = |row: &Dict| row.get("cost_ms").map_or(0.0, Value::f);
    rows.fold(None, |best, row| match best {
        Some(current) if cost(row) <= cost(current) => Some(current),
        _ => Some(row),
    })
}

fn select(found: Vec<Dict>) -> Vec<Dict> {
    let mut groups: Ordered<String, Vec<Dict>> = Ordered::default();

    for finding in found {
        groups.entry(key_of(&finding), Vec::new).push(finding);
    }

    let cost = |row: &Dict| row.get("cost_ms").map_or(0.0, Value::f);
    let tier = |row: &Dict| row.get("tier").map_or(0, Value::i);
    let mut chosen: Vec<Dict> = Vec::new();

    for rows in groups.values() {
        let Some(mut best) = first_max(rows.iter()) else {
            continue;
        };

        let scoped = rows
            .iter()
            .filter(|row| row.get("episode").is_some_and(Value::truthy));

        if let Some(local) = first_max(scoped)
            && cost(local) >= EPISODE_PREFERENCE * cost(best)
        {
            best = local;
        }

        chosen.push(best.clone());
    }

    // perf-ok: stable order matters (ties keep input order)
    chosen.sort_by(|a, b| {
        tier(b).cmp(&tier(a)).then_with(|| {
            cost(b)
                .partial_cmp(&cost(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });

    chosen
}

fn window_findings(context: &Context, episodes: &[Episode], values: &[Value]) -> Vec<Dict> {
    let whole = window_stats(context, context.start, context.end);
    let window = Window {
        begin: context.start,
        end: context.end,
        stats: &whole,
    };

    let mut found: Vec<Dict> = WINDOW_RULES
        .iter()
        .flat_map(|rule| rule(context, &window, None))
        .collect();

    for (episode, value) in episodes.iter().zip(values) {
        if episode.end - episode.begin >= MIN_EPISODE_NS
            && !["idle", UNKNOWN].contains(&episode.label.as_str())
        {
            let window = Window {
                begin: episode.begin,
                end: episode.end,
                stats: &episode.stats,
            };

            for rule in WINDOW_RULES {
                found.extend(rule(context, &window, Some(value)));
            }
        }
    }

    found
}

/// report.json `diagnosis` over the `diagnosis` bucket in `context`. Its `surfaces` object is
/// keyed by the surface id as a string.
pub fn diagnose(directory: &Path, context: Context<'_>, data: &Value) -> Value {
    let found_episodes = if context.spans.is_empty() {
        Vec::new()
    } else {
        episodes::detect(&context)
    };
    let values: Vec<Value> = found_episodes.iter().map(Episode::to_value).collect();
    let mut found = window_findings(&context, &found_episodes, &values);

    for rule in GLOBAL_RULES {
        found.extend(rule(&context, data, &found_episodes, &values));
    }

    found.extend(deadline_findings(data));
    let described: Vec<Value> = found_episodes
        .iter()
        .map(|episode| {
            let mut row = episodes::describe(&context, episode);

            let processes = if context.samples.len() > 1 {
                process_cpu(&context, episode.begin, episode.end)
            } else {
                Value::Null
            };
            row.insert("processes", processes);
            Value::Dict(row)
        })
        .collect();
    let ranked: Vec<Value> = select(found)
        .into_iter()
        .enumerate()
        .map(|(index, mut finding)| {
            finding.insert("rank", index + 1);
            Value::Dict(finding)
        })
        .collect();
    let surfaces: Dict = context
        .identities
        .iter()
        .map(|(surface, row)| (surface.to_string(), row.clone()))
        .collect();

    obj! {
        "surfaces" => surfaces,
        "hotspots" => hotspots::summarize(&context, data),
        "findings" => ranked,
        "episodes" => described,
        "missing_evidence" => missing::missing(&context, data, directory),
        "stage_legend" => obj! {
            "cpu" => "main-thread elapsed self time including descheduling",
            "wait" => "asynchronous wait, not CPU (fence, syncobj-wait, repaint-wait)",
        },
    }
}

#[test]
fn process_costs_split_reused_pids() {
    let samples:Vec<_>=(0..4_i64).map(|i|obj!{"mono_ns"=>i*1000000000,"processes"=>vec![obj!{"pid"=>3,"started"=>i/2,"name"=>if i<2{"first"}else{"second"},"utime"=>i,"stime"=>0}]}).collect();
    let capture = obj! {"clock_ticks"=>100};
    let context = Context::new(&[], &capture, &Value::Null, &samples, &[]);
    let cpu = process_cpu(&context, 0, 3000000000);
    assert_eq!(cpu.items().len(), 2);
    assert_ne!(cpu[0]["started"], cpu[1]["started"]);
}
