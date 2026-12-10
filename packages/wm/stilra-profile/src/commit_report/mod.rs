//! Per-surface commit rate and wake attribution (commit_report.py).
//!
//! `surface-queued` only fires for fence- or timing-deferred commits; `surface-commit` fires for
//! every validated commit, so desync-subsurface and immediate commits show up. Wake attribution
//! joins each commit to the main-loop `event-handler` span that contains it: a wake that carries
//! no commit is a frame, GPU or timer wake, not a client one.

mod markdown;

use crate::analysis::{Key, key};
use crate::events::{Applied, Events};
use crate::json::{Dict, Value};
use crate::{obj, spanmap};
use std::collections::{HashMap, HashSet};

pub use markdown::markdown;

const KINDS: [&str; 4] = ["none", "shm", "dmabuf", "solid"];
const FLAGS: [&str; 4] = ["fenced", "subsurface", "sync", "held"];

/// Python `event.get("args", {}).get(f"arg{index}", 0) or 0`.
fn arg(event: &Value, index: usize) -> Value {
    let value = &event["args"][format!("arg{index}").as_str()];

    if value.truthy() {
        value.clone()
    } else {
        Value::Int(0)
    }
}

/// Values counted in first-seen order (Python `Counter`).
fn bump(rows: &mut Vec<(String, i64)>, name: &str, by: i64) {
    match rows.iter_mut().find(|(seen, _)| seen == name) {
        Some((_, count)) => *count += by,
        None => rows.push((name.to_owned(), by)),
    }
}

struct SurfaceRow {
    surface: Value,
    commits: i64,
    wakes: HashSet<usize>,
    kinds: Vec<(String, i64)>,
    flags: Vec<(String, i64)>,
    pid: Value,
}

struct ClientRow {
    pid: Value,
    commits: i64,
    wakes: HashSet<usize>,
    surfaces: HashSet<Key>,
}

fn per_wake(count: i64, wakes: usize) -> Value {
    if wakes == 0 {
        Value::Null
    } else {
        Value::Float(count as f64 / wakes as f64)
    }
}

fn counts(rows: &[(String, i64)]) -> Dict {
    rows.iter()
        .map(|(name, count)| (name.clone(), Value::Int(*count)))
        .collect()
}

fn wake_table(handlers: &[&Value], seconds: f64) -> Vec<Value> {
    let mut tokens: Vec<(Value, i64)> = Vec::new();
    let mut index: HashMap<Key, usize> = HashMap::new();

    for event in handlers {
        let token = arg(event, 0);
        let slot = *index.entry(key(&token)).or_insert_with(|| {
            tokens.push((token, 0));
            tokens.len() - 1
        });
        tokens[slot].1 += 1;
    }

    tokens.sort_by_key(|t| std::cmp::Reverse(t.1));

    tokens
        .into_iter()
        .take(16)
        .map(|(token, count)| {
            let source = spanmap::token_name(token.as_i128().unwrap_or(0));
            obj! {
                "token" => token,
                "source" => source,
                "count" => count,
                "per_s" => count as f64 / seconds,
            }
        })
        .collect()
}

/// `surfaces` is report.json `surfaces` (the Python caller passed `{surface_id: app_id}`).
pub fn summarize(
    events: &Events,
    surfaces: &Value,
    seconds: f64,
    applied: &Applied,
    presented: usize,
) -> Value {
    let apps: HashMap<Key, &Value> = surfaces
        .items()
        .iter()
        .map(|row| (key(&row["surface_id"]), &row["app_id"]))
        .collect();
    let commits = events.get("surface-commit");
    let mut handlers: Vec<&Value> = events
        .get("event-handler")
        .iter()
        .map(|event| &**event)
        .filter(|event| event.has("dur"))
        .collect();
    handlers.sort_by(|a, b| {
        a["ts"]
            .f()
            .partial_cmp(&b["ts"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if handlers.is_empty() || seconds <= 0.0 {
        return Value::Null;
    }

    let starts: Vec<f64> = handlers.iter().map(|event| event["ts"].f()).collect();
    let mut rows: Vec<SurfaceRow> = Vec::new();
    let mut row_index: HashMap<Key, usize> = HashMap::new();
    let mut clients: Vec<ClientRow> = Vec::new();
    let mut client_index: HashMap<Key, usize> = HashMap::new();

    for event in commits {
        let (surface, pid, flags) = (arg(event, 0), arg(event, 1), arg(event, 2).i());
        let ts = event["ts"].f();
        let index = starts.partition_point(|start| *start <= ts);
        let inside = index > 0 && ts <= starts[index - 1] + handlers[index - 1]["dur"].f();
        let slot = *row_index.entry(key(&surface)).or_insert_with(|| {
            let zero = Value::Int(0);
            rows.push(SurfaceRow {
                surface: surface.clone(),
                commits: 0,
                wakes: HashSet::new(),
                kinds: Vec::new(),
                flags: Vec::new(),
                pid: zero,
            });
            rows.len() - 1
        });
        let row = &mut rows[slot];
        row.commits += 1;

        if pid.truthy() {
            row.pid = pid.clone();
        }

        bump(&mut row.kinds, KINDS[(flags & 3) as usize], 1);

        for (bit, name) in FLAGS.iter().enumerate() {
            bump(&mut row.flags, name, flags >> (bit + 2) & 1);
        }

        let slot = *client_index.entry(key(&pid)).or_insert_with(|| {
            clients.push(ClientRow {
                pid: pid.clone(),
                commits: 0,
                wakes: HashSet::new(),
                surfaces: HashSet::new(),
            });
            clients.len() - 1
        });
        let client = &mut clients[slot];
        client.commits += 1;
        client.surfaces.insert(key(&surface));

        if inside {
            row.wakes.insert(index - 1);
            client.wakes.insert(index - 1);
        }
    }

    let carrying: HashSet<usize> = clients
        .iter()
        .flat_map(|client| client.wakes.iter().copied())
        .collect();
    let total = commits.len();
    let turns = handlers.len();
    let per = |count: usize| {
        if count == 0 {
            Value::Null
        } else {
            Value::Float(turns as f64 / count as f64)
        }
    };

    obj! {
        "window_s" => seconds,
        "commits" => total,
        "commits_per_s" => total as f64 / seconds,
        "wakes" => turns,
        "wakes_per_s" => turns as f64 / seconds,
        "wakes_without_commit" => turns - carrying.len(),
        "wake_tokens" => wake_table(&handlers, seconds),
        "presented_frames" => presented,
        "turns_per_frame" => per(presented),
        "turns_per_commit" => per(total),
        "surfaces" => surface_table(&rows, &apps, applied, seconds),
        "clients" => client_table(&clients, seconds),
    }
}

/// The busiest surfaces first, as report rows (top 12).
fn surface_table(
    rows: &[SurfaceRow],
    apps: &HashMap<Key, &Value>,
    applied: &Applied,
    seconds: f64,
) -> Vec<Value> {
    let mut surface_rows: Vec<(i64, Value)> = rows
        .iter()
        .map(|row| {
            let wakes = row.wakes.len();
            let done = row
                .surface
                .as_i64()
                .map_or(0, |surface| applied.count(surface)) as i64;
            let row_value = obj! {
                "surface_id" => &row.surface,
                "app_id" => apps.get(&key(&row.surface)).map_or(Value::Null, |app| (*app).clone()),
                "pid" => &row.pid,
                "commits" => row.commits,
                "commits_per_s" => row.commits as f64 / seconds,
                "wakes" => wakes,
                "commits_per_wake" => per_wake(row.commits, wakes),
                "applied" => done,
                "coalesced" => (row.commits - done).max(0),
                "kinds" => counts(&row.kinds),
                "flags" => counts(&row.flags),
            };

            (row.commits, row_value)
        })
        .collect();
    surface_rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    surface_rows
        .into_iter()
        .take(12)
        .map(|(_, row)| row)
        .collect()
}

/// The busiest clients first, as report rows (top 8).
fn client_table(clients: &[ClientRow], seconds: f64) -> Vec<Value> {
    let mut client_rows: Vec<(i64, Value)> = clients
        .iter()
        .map(|row| {
            let wakes = row.wakes.len();
            let value = obj! {
                "pid" => &row.pid,
                "surfaces" => row.surfaces.len(),
                "commits" => row.commits,
                "commits_per_s" => row.commits as f64 / seconds,
                "wakes" => wakes,
                "wakes_per_s" => wakes as f64 / seconds,
                "commits_per_wake" => per_wake(row.commits, wakes),
            };

            (row.commits, value)
        })
        .collect();
    client_rows.sort_by_key(|r| std::cmp::Reverse(r.0));

    client_rows
        .into_iter()
        .take(8)
        .map(|(_, row)| row)
        .collect()
}
