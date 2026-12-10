//! Information-loss guards and simulator validation (`token-ledger guards|validate`).
//!
//! A token lever that hides information shows up as more work later: the same path or command
//! read again, a call repeated after a refusal or an empty result, gates failing at merge.
//! `guards` prints these rates per session so before/after ledgers can be compared next to their
//! cost; `validate` checks the replay assumptions on the recorded ledger itself.

use super::ledger_walk::{Call, Ratios, fit_ratios, isolated_steps};
use crate::common::rx::re;
use std::collections::{HashMap, HashSet};

const READS: [&str; 2] = ["docs", "file reads"];
const MISS_BYTES: i64 = 200;
const NEAR: i64 = 3;

#[derive(Default)]
pub struct Guards {
    calls: f64,
    reads: f64,
    re_reads: f64,
    near: f64,
    retries: f64,
    miss: f64,
    pub refusals: f64,
    errors: f64,
}

/// Counters: reads, re-reads, near re-reads, retries, misses followed by a retry, refusals.
pub fn session_guards(calls: &[Call]) -> Guards {
    let mut out = Guards::default();
    let (mut last_read, mut last_use) = (HashMap::<&str, i64>::new(), HashMap::<&str, i64>::new());
    let (mut step, mut last_result) = (0_i64, None::<&super::ledger_row::Row>);

    for call in calls {
        step += 1;

        for event in call
            .events
            .iter()
            .filter(|event| event.kind == "tool_result")
        {
            out.refusals += f64::from(u8::from(event.cls == "refusal"));
            out.errors += f64::from(u8::from(event.cls == "error"));
        }

        for event in call
            .events
            .iter()
            .filter(|event| event.kind == "tool_use" && !event.key.is_empty())
        {
            let key = event.key.as_str();

            if READS.contains(&event.cls.as_str()) {
                out.reads += 1.0;

                if let Some(before) = last_read.get(key) {
                    out.re_reads += 1.0;
                    out.near += f64::from(u8::from(step - before <= NEAR));
                }

                last_read.insert(key, step);
            }

            if step - last_use.get(key).copied().unwrap_or(-NEAR - 1) <= NEAR {
                out.retries += 1.0;
            }

            last_use.insert(key, step);
        }

        for event in &call.events {
            if event.kind == "tool_result" {
                last_result = Some(event);
            } else if let (Some(result), "tool_use") = (last_result, event.kind.as_str()) {
                let small = (result.bytes < MISS_BYTES && READS.contains(&result.cls.as_str()))
                    || ["error", "refusal"].contains(&result.cls.as_str());
                out.miss += f64::from(u8::from(small && result.name == event.name));
                last_result = None;
            }
        }
    }

    out.calls = calls.len() as f64;

    out
}

fn add(total: &mut Guards, one: &Guards) {
    total.calls += one.calls;
    total.reads += one.reads;
    total.re_reads += one.re_reads;
    total.near += one.near;
    total.retries += one.retries;
    total.miss += one.miss;
    total.refusals += one.refusals;
    total.errors += one.errors;
}

fn line(name: &str, guards: &Guards) -> String {
    let per = 100.0
        / if guards.calls == 0.0 {
            1.0
        } else {
            guards.calls
        };

    format!(
        "{name:<8} {:5} {:5.1} {:7.1} {:4.1} {:5.1} {:10.1} {:7.1} {:5.1}",
        guards.calls,
        guards.reads * per,
        guards.re_reads * per,
        guards.near * per,
        guards.retries * per,
        guards.miss * per,
        guards.refusals * per,
        guards.errors * per
    )
}

/// Oldest first: (merged tags, how many merged without an earlier FAILED mention).
pub fn first_merge(subjects: &[String]) -> (Vec<String>, usize) {
    let failed_pattern = re(concat!(
        r"\b([A-Z][A-Z0-9]{1,6})\b(?: [\w#]+){0,3}? (?:merge |gate(?: #\d)? )?FAILED|",
        r"\b([A-Z][A-Z0-9]{1,6}) failed gate|\b([A-Z][A-Z0-9]{1,6}) landed .*gate-failed"
    ));
    let merged_pattern = re(r"^lead: ([A-Z][A-Z0-9]{1,6}) MERGED");
    let (mut failed, mut merged, mut green) = (HashSet::<String>::new(), Vec::new(), 0);

    for subject in subjects {
        for hit in failed_pattern.captures_iter(subject) {
            if let Some(tag) = (1..=3).find_map(|group| hit.get(group)) {
                failed.insert(tag.as_str().to_string());
            }
        }

        if let Some(found) = merged_pattern.captures(subject) {
            let tag = found[1].to_string();
            green += usize::from(!failed.contains(&tag));
            merged.push(tag);
        }
    }

    (merged, green)
}

fn gate_first_merge() -> (Vec<String>, usize) {
    let output = std::process::Command::new("git")
        .args([
            "log",
            "origin/main",
            "--since=2026-12-08",
            "--reverse",
            "--format=%s",
        ])
        .output();
    let text = output
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let subjects: Vec<String> = text.lines().map(str::to_string).collect();

    first_merge(&subjects)
}

pub fn guards(sessions: &[(String, Vec<Call>)]) -> Vec<String> {
    let mut lines = vec![
        "session  calls reads re-read near retry miss>retry refusal error  (per 100 calls)"
            .to_string(),
    ];
    let mut total = Guards::default();
    let mut ordered: Vec<&(String, Vec<Call>)> = sessions.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));

    for (session, calls) in ordered {
        let one = session_guards(calls);
        add(&mut total, &one);
        lines.push(line(session, &one));
    }

    lines.push(line("total", &total));
    let (merged, green) = gate_first_merge();

    if !merged.is_empty() {
        let share = green as f64 / merged.len() as f64;
        lines.push(format!(
            "gate green at first merge: {green}/{} ({:.0}%)",
            merged.len(),
            share * 100.0
        ));
    }

    lines
}

/// Replay assumptions checked on the ledger: additive cache and bytes->tokens out of sample.
pub fn validate(sessions: &[(String, Vec<Call>)]) -> Vec<String> {
    let (mut pairs, mut exact) = (0, 0);

    for (_, calls) in sessions {
        for pair in calls.windows(2) {
            let (prev, call) = (&pair[0], &pair[1]);

            if !call.cause.is_empty() || call.compacted || call.gap > 300.0 {
                continue;
            }

            pairs += 1;
            let expected = (prev.row.cache_read + prev.row.cache_write + prev.row.input) as f64;
            exact += usize::from((call.row.cache_read as f64 - expected).abs() <= 0.01 * expected);
        }
    }

    let mut lines = vec![format!(
        "additive cache: read[j+1] = context[j] within 1 % on {exact}/{pairs} warm steps"
    )];
    let mut steps: Vec<_> = sessions
        .iter()
        .flat_map(|(_, calls)| isolated_steps(calls))
        .collect();
    steps.sort_by(|left, right| left.3.total_cmp(&right.3));
    let half = steps.len() / 2;
    let (train, test) = steps.split_at(half);

    if train.len() < 5 {
        lines.push(format!(
            "bytes/token: {} isolated steps, too few to validate",
            steps.len()
        ));

        return lines;
    }

    let ratios = fit_ratios(train);
    let fitted: Vec<String> = ratios
        .iter()
        .map(|(source, ratio)| {
            format!(
                "{} {ratio:.2}",
                source.strip_prefix("result:").unwrap_or(source)
            )
        })
        .collect();
    lines.push(format!(
        "bytes/token fitted on the first {half} isolated steps: {}",
        fitted.join(", ")
    ));
    lines.push("held-out steps: source, n, predicted Ktok, measured Ktok, error".to_string());
    lines.extend(held_out(test, &ratios));

    lines
}

fn held_out(test: &[super::ledger_walk::Step], ratios: &Ratios) -> Vec<String> {
    let mut by_source: Vec<(String, (usize, f64, f64))> = Vec::new();

    for (source, size, measured, _) in test {
        let fallback = ratios.get("*").copied().unwrap_or(1.0);
        let ratio = ratios.get(source).copied().unwrap_or(fallback);

        match by_source.iter_mut().find(|(name, _)| name == source) {
            Some((_, slot)) => *slot = (slot.0 + 1, slot.1 + size / ratio, slot.2 + measured),
            None => by_source.push((source.clone(), (1, size / ratio, *measured))),
        }
    }

    let signed = |value: f64| format!("{value:+.1}%");
    let mut lines = Vec::new();
    let (predicted, measured) = by_source
        .iter()
        .fold((0.0, 0.0), |sum, (_, v)| (sum.0 + v.1, sum.1 + v.2));
    let mut ranked: Vec<&(String, (usize, f64, f64))> = by_source.iter().collect();
    ranked.sort_by(|left, right| right.1.2.total_cmp(&left.1.2));

    for (source, (count, guess, truth)) in ranked.into_iter().take(8) {
        let error = if *truth == 0.0 {
            0.0
        } else {
            guess / truth - 1.0
        };
        lines.push(format!(
            "  {source:<34} {count:5} {:8.1} {:8.1} {:>6}",
            guess / 1e3,
            truth / 1e3,
            signed(error * 100.0)
        ));
    }

    lines.push(format!(
        "  all {} held-out steps: {}",
        test.len(),
        signed((predicted / measured - 1.0) * 100.0)
    ));

    lines
}
