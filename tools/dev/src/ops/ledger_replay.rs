//! Counterfactual cost of a lever, replayed on a recorded ledger.
//!
//! Levers (several may be combined):
//!   shrink:SOURCE=BYTES   cap every event whose source starts with SOURCE at BYTES (0 drops it)
//!   drop-calls:TOOL       remove calls whose first tool is TOOL, with their inputs and results
//!   batch-notify:SECONDS  a notification turn starting within SECONDS of the previous one (no
//!                         user turn between) loses its ReadNotifications call and its closing
//!                         text call; the notification results still arrive (batched)
//!   prefix:-TOKENS        shrink the fixed prefix of every call by TOKENS (or -N%)
//!   trim-turns:TRIGGER=N  turns started by TRIGGER ('hook', 'notification') keep their first N
//!                         calls
//!   rotate:LIMIT=FLOOR    once resident context exceeds LIMIT tokens, continue in a fresh
//!                         session holding FLOOR tokens (prefix + handoff brief), written once,
//!                         plus a re-orientation ramp of RAMP_CALLS calls
//!   nobreak:CAUSE         calls that rewrote the cache for CAUSE ('ttl expiry', 'prefix
//!                         change', 'model switch') write only their new events instead
//!
//! Assumptions: timestamps, compaction points and the compaction summary are unchanged; removed
//! bytes cost tokens at the bytes/token ratio fitted per source (`fit_ratios`); a removed call
//! takes the output and its tool results along unless batched; what the remaining calls do is
//! unchanged.

use super::ledger_row::Row;
use super::ledger_walk::{Call, Ratios, cost, fit_ratios, isolated_steps, label, tokens_of, usd};
use crate::common::Result;
use crate::common::rx::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};

/// A rotated session re-orients before it works: calls at the floor context, each writing new
/// state and producing output (estimate from fresh lead starts: 5-10 reads of handoff/state).
const RAMP_CALLS: f64 = 10.0;
const RAMP_WRITE: f64 = 3000.0;
const RAMP_OUTPUT: f64 = 500.0;

pub enum Lever {
    Shrink { source: String, cap: i64 },
    DropCalls(String),
    NoBreak(String),
    TrimTurns { trigger: String, keep: usize },
    Rotate { limit: f64, floor: f64 },
    BatchNotify(f64),
    Prefix { percent: bool, value: f64 },
}

fn number<T: std::str::FromStr>(text: &str, spec: &str) -> Result<T> {
    text.parse()
        .map_err(|_| format!("bad lever {spec:?}: {text:?} is not a number"))
}

pub fn parse(specs: &[String]) -> Result<Vec<Lever>> {
    let mut levers = Vec::new();

    for spec in specs {
        let (kind, arg) = spec.split_once(':').unwrap_or((spec.as_str(), ""));
        let (before, after) = arg.rsplit_once('=').unwrap_or(("", arg));
        levers.push(match kind {
            "shrink" => Lever::Shrink {
                source: before.into(),
                cap: number(after, spec)?,
            },
            "drop-calls" => Lever::DropCalls(arg.into()),
            "nobreak" => Lever::NoBreak(arg.into()),
            "trim-turns" => Lever::TrimTurns {
                trigger: before.into(),
                keep: number(after, spec)?,
            },
            "rotate" => {
                let (limit, floor) = arg.split_once('=').unwrap_or((arg, ""));
                Lever::Rotate {
                    limit: number(limit, spec)?,
                    floor: number(floor, spec)?,
                }
            }
            "batch-notify" => Lever::BatchNotify(number(arg, spec)?),
            "prefix" => {
                let value: f64 = number(arg.trim_end_matches('%'), spec)?;
                Lever::Prefix {
                    percent: arg.ends_with('%'),
                    value: value.abs(),
                }
            }
            _ => return Err(format!("unknown lever {spec:?}; see `token-ledger --help`")),
        });
    }

    Ok(levers)
}

/// Call index -> keep its tool results (batched) or not.
fn dropped_calls(calls: &[Call], levers: &[Lever]) -> HashMap<usize, bool> {
    let mut dropped = HashMap::new();

    for lever in levers {
        match lever {
            Lever::TrimTurns { trigger, keep } => {
                let mut seen: HashMap<usize, usize> = HashMap::new();

                for call in calls
                    .iter()
                    .filter(|call| call.trigger.starts_with(trigger.as_str()))
                {
                    let count = seen.entry(call.turn).or_insert(0);
                    *count += 1;

                    if *count > *keep {
                        dropped.insert(call.index, false);
                    }
                }
            }
            Lever::DropCalls(pattern) => {
                let full = Regex::new(&format!("^(?:{pattern})$")).ok();

                for call in calls {
                    let name = call
                        .row
                        .name
                        .strip_prefix("mcp__claude-code-remote__")
                        .unwrap_or(&call.row.name);

                    if full.as_ref().is_some_and(|regex| regex.is_match(name)) {
                        dropped.insert(call.index, false);
                    }
                }
            }
            Lever::BatchNotify(window) => batch_notify(calls, *window, &mut dropped),
            _ => {}
        }
    }

    dropped
}

fn batch_notify(calls: &[Call], window: f64, dropped: &mut HashMap<usize, bool>) {
    let mut turns: BTreeMap<usize, Vec<&Call>> = BTreeMap::new();
    let mut last: Option<f64> = None;

    for call in calls {
        turns.entry(call.turn).or_default().push(call);
    }

    for turn in turns.values() {
        let head = turn[0];

        if head.trigger == "user message" {
            last = None;
        } else if head.trigger == "notification" {
            if last.is_some_and(|stamp| head.row.ts - stamp <= window) {
                for call in turn
                    .iter()
                    .filter(|call| call.row.name == "ReadNotifications")
                {
                    dropped.insert(call.index, true);
                }

                if turn.len() > 1 && turn[turn.len() - 1].row.name == "text" {
                    dropped.entry(turn[turn.len() - 1].index).or_insert(false);
                }
            }

            last = Some(head.row.ts);
        }
    }
}

fn shrunk(event: &Row, levers: &[Lever]) -> i64 {
    let mut size = event.bytes;

    for lever in levers {
        match lever {
            Lever::Shrink { source, cap } if label(event).starts_with(source.as_str()) => {
                size = size.min(*cap);
            }
            _ => {}
        }
    }

    size
}

#[derive(Default)]
struct Carry {
    removed_old: f64,
    removed_new: f64,
    deferred: f64,
}

/// (cost before, cost after, calls before, calls after) of one session.
pub fn replay_session(
    calls: &[Call],
    levers: &[Lever],
    ratios: Option<&Ratios>,
) -> (f64, f64, usize, usize) {
    let fitted;

    let ratios = match ratios {
        Some(given) => given,
        None => {
            fitted = fit_ratios(&isolated_steps(calls));
            &fitted
        }
    };

    let dropped = dropped_calls(calls, levers);
    let prefix: Vec<(bool, f64)> = levers
        .iter()
        .filter_map(|lever| match lever {
            Lever::Prefix { percent, value } => Some((*percent, *value)),
            _ => None,
        })
        .collect();
    let unbroken: HashSet<&str> = levers
        .iter()
        .filter_map(|lever| match lever {
            Lever::NoBreak(cause) => Some(cause.as_str()),
            _ => None,
        })
        .collect();
    let rotate = levers.iter().find_map(|lever| match lever {
        Lever::Rotate { limit, floor } => Some((*limit, *floor)),
        _ => None,
    });
    let (mut before, mut after, mut carry) = (0.0, 0.0, Carry::default());

    for call in calls {
        let row = &call.row;
        before += cost(row);

        if call.compacted {
            carry.removed_old = 0.0;
            carry.deferred = 0.0;
        }

        let owner = call
            .index
            .checked_sub(1)
            .and_then(|at| dropped.get(&at).copied().map(|keep| (at, keep)));

        for event in &call.events {
            let own = ["call", "tool_use", "tool_result"].contains(&event.kind.as_str())
                && owner.is_some();
            let gone = own && (event.kind != "tool_result" || owner.is_some_and(|(_, keep)| !keep));

            let cut_bytes = if gone {
                event.bytes
            } else {
                event.bytes - shrunk(event, levers)
            };
            carry.removed_new += tokens_of(event, ratios, Some(cut_bytes as f64));
        }

        if dropped.contains_key(&call.index) {
            carry.deferred += (row.cache_write as f64 - carry.removed_new).max(0.0);
            carry.removed_old += carry.removed_new;
            carry.removed_new = 0.0;
            continue;
        }

        let cut: f64 = prefix
            .iter()
            .map(|(percent, value)| {
                if *percent {
                    row.context() as f64 * value / 100.0
                } else {
                    *value
                }
            })
            .sum();
        let context = row.context() as f64;

        let over = |limit: f64| context - carry.removed_old - carry.removed_new > limit;

        if let Some((_, floor)) = rotate.filter(|(limit, _)| over(*limit)) {
            carry = Carry {
                removed_old: context - floor,
                ..Carry::default()
            };
            after += usd(row, Some(0.0), Some((floor - cut).max(0.0)), None);
            after += RAMP_CALLS * usd(row, Some(floor), Some(RAMP_WRITE), Some(RAMP_OUTPUT));
            continue;
        }

        let (read, write) = rewritten(call, calls, (&unbroken, ratios, levers), &carry, cut);
        after += usd(row, Some(read.max(0.0)), Some(write.max(0.0)), None);
        carry.removed_old += carry.removed_new;
        carry.removed_new = 0.0;
        carry.deferred = 0.0;
    }

    (before, after, calls.len(), calls.len() - dropped.len())
}

/// Cache read and write tokens of a surviving call after the levers.
fn rewritten(
    call: &Call,
    calls: &[Call],
    config: (&HashSet<&str>, &Ratios, &[Lever]),
    carry: &Carry,
    cut: f64,
) -> (f64, f64) {
    let (unbroken, ratios, levers) = config;
    let row = &call.row;
    let (mut read, mut write) = (row.cache_read as f64, row.cache_write as f64);

    if !call.cause.is_empty() && !unbroken.contains(call.cause.as_str()) {
        write -= carry.removed_old + carry.removed_new + carry.deferred + cut;
    } else if unbroken.contains(call.cause.as_str()) {
        let mut fresh: f64 = call
            .events
            .iter()
            .map(|event| tokens_of(event, ratios, Some(shrunk(event, levers) as f64)))
            .sum();
        fresh += if call.index > 0 {
            calls[call.index - 1].row.output as f64
        } else {
            0.0
        };
        read = row.context() as f64 - carry.removed_old - carry.removed_new - cut - fresh;
        write = fresh;
    } else {
        read -= carry.removed_old + carry.deferred + cut;
        write += carry.deferred - carry.removed_new;
    }

    (read, write)
}

/// Totals over sessions: cost before/after, calls before/after.
pub fn replay(
    sessions: &[(String, Vec<Call>)],
    specs: &[String],
) -> Result<(f64, f64, usize, usize)> {
    let levers = parse(specs)?;
    let steps: Vec<_> = sessions
        .iter()
        .flat_map(|(_, calls)| isolated_steps(calls))
        .collect();
    let ratios = fit_ratios(&steps);
    let mut totals = (0.0, 0.0, 0, 0);

    for (_, calls) in sessions {
        let one = replay_session(calls, &levers, Some(&ratios));
        totals = (
            totals.0 + one.0,
            totals.1 + one.1,
            totals.2 + one.2,
            totals.3 + one.3,
        );
    }

    Ok(totals)
}
