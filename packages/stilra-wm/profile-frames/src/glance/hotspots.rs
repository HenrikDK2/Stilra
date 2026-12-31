//! Threshold-independent main-thread paths, using the same self-time as diagnosis.
#[cfg(test)]
mod tests;

use crate::diag_stats::Context;
use crate::json::Value;
use crate::{obj, spanmap};
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Default)]
struct Cost {
    count: usize,
    total: i128,
    peak: i64,
    at: i64,
}

impl Cost {
    fn observe(&mut self, elapsed: i64, at: i64) {
        if self.count == 0 || elapsed > self.peak {
            self.peak = elapsed;
            self.at = at;
        }
        self.count += 1;
        self.total += i128::from(elapsed);
    }

    fn row(&self, name: &str) -> Value {
        obj! {
            "span" => name, "stage" => spanmap::stage(name),
            "entries" => spanmap::entries(&[name]),
            "count" => self.count, "self_ns" => self.total,
            "peak_self_ns" => self.peak, "peak_start_ns" => self.at,
        }
    }
}

fn ranked(mut rows: Vec<Value>) -> Vec<Value> {
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by_key(|row| std::cmp::Reverse(row["self_ns"].as_i128()));
    rows
}

fn window(context: &Context, start: i64, end: i64) -> Value {
    let mut paths = BTreeMap::<_, Cost>::new();
    let mut owners = BTreeMap::<_, Cost>::new();
    for index in context.window_spans(start, end) {
        let span = context.spans[index];
        let name = span["name"].s();
        if !context.is_main(span) || !matches!(spanmap::kind(name), Some("cpu" | "wait")) {
            continue;
        }
        let elapsed = context.exclusive[index].max(0);
        let at = context.starts[index];
        paths.entry(name).or_default().observe(elapsed, at);
        if matches!(
            name,
            "client-commit" | "surface-full-upload" | "surface-damage-upload"
        ) && let Some(id) = span["args"]["arg0"].as_i128()
        {
            owners.entry((name, id)).or_default().observe(elapsed, at);
        }
    }
    let by_kind = |kind| {
        ranked(
            paths
                .iter()
                .filter(|(name, _)| spanmap::kind(name) == Some(kind))
                .map(|(name, cost)| cost.row(name))
                .collect(),
        )
    };
    let mut owners: Vec<_> = owners.into_iter().collect();
    // perf-ok: stable order matters (ties keep input order)
    owners.sort_by_key(|(_, cost)| std::cmp::Reverse(cost.total));
    let surfaces: Vec<_> = owners
        .into_iter()
        .map(|((name, id), cost)| {
            let mut row = cost.row(name);
            row.set("owner", context.identify(id));
            row
        })
        .collect();
    obj! {
        "start_ns" => start, "end_ns" => end,
        "prepare_draw" => paths.get("prepare-draw").map(|cost| cost.row("prepare-draw")),
        "handlers" => paths.get("event-handler").map(|cost| cost.count),
        "work" => by_kind("cpu"), "wait" => by_kind("wait"), "surfaces" => surfaces,
    }
}

fn interval(context: &Context, phase: &Value, previous: i64) -> Option<(i64, i64)> {
    let capture = context.capture;
    if capture["clock_domain"].s() != crate::host::CLOCK_DOMAIN
        || capture["wm_pid"].i() <= 0
        || capture["start_mono_ns"].i() <= 0
        || phase["status"].s() != "observed"
        || phase["checkpoints"]["identity_status"].s() != "matched"
    {
        return None;
    }
    let start = i64::try_from(phase["start_ns"].as_i128()?).ok()?;
    let end = i64::try_from(phase["end_ns"].as_i128()?).ok()?;
    (previous <= start && start < end && end <= context.end).then_some((start, end))
}

pub(super) fn summarize(context: &Context, data: &Value) -> Value {
    let Some(tid) = context.main_tid.filter(|id| id.as_i128().is_some()) else {
        return obj! {"status" => "unavailable", "reason" => "No event-handler thread ID"};
    };
    let mut previous = context.start;
    let phases: Vec<_> = data["memory"]["phase_diagnostics"]["phases"]["rows"].items().iter()
        .map(|phase| {
            let mut row = if let Some((start,end)) = interval(context,phase,previous) {
                previous = end;
                window(context,start,end)
            } else {
                obj! {"status" => "unavailable", "reason" => "Unverified, overlapping or out-of-capture interval"}
            };
            row.set("name", phase["name"].clone());
            row
        }).collect();
    obj! {
        "status" => "retained", "tid" => tid,
        "capture" => window(context,context.start,context.end),
        "phases" => phases,
    }
}

fn line(row: &Value) -> String {
    let count = row["count"].f();
    let us = row["self_ns"].f() / 1000.;
    let owner = row["owner"]["label"].s();
    let suffix = if owner.is_empty() {
        String::new()
    } else {
        format!(" · {}", owner.replace(['\n', '\r', '`'], " "))
    };
    format!(
        "{}{} · {:.3} ms · calls {} · mean {:.2} µs · peak {:.2} µs at {} ns · {}",
        row["span"].s(),
        suffix,
        us / 1000.,
        row["count"].i(),
        us / count,
        row["peak_self_ns"].f() / 1000.,
        row["peak_start_ns"].i(),
        row["entries"][0].s()
    )
}

fn dispatch(window: &Value) -> String {
    let count = window["handlers"].as_i128();
    let handlers = count.map_or_else(|| "unknown".into(), |n| n.to_string());
    let mut text = format!("handlers {handlers}");
    let draw = &window["prepare_draw"];
    if let Some(n) = count
        && !draw.is_null()
    {
        let us = draw["self_ns"].f() / 1000.;
        // Writing to a `String` cannot fail.
        write!(
            text,
            " · prepare-draw {:.2} µs/call · {:.2} µs/handler",
            us / draw["count"].f(),
            us / n as f64
        )
        .unwrap_or_default();
    }
    text
}

pub(super) fn markdown(data: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## WM main-thread hotspots".into()];
    if data["status"].s() != "retained" {
        lines.push(format!("Unavailable. {}", data["reason"].s()));
        return lines;
    }
    lines.push("Retained elapsed self time includes descheduling. Spans group by monotonic start without clipping. Surface rows overlap work. Missing rows are unknown. See diagnosis.hotspots for phase rankings and mapped entry points.".into());
    lines.push(format!("- Capture · {}", dispatch(&data["capture"])));
    for (key, label) in [("work", "Work"), ("wait", "Wait"), ("surfaces", "Surface")] {
        let rows = data["capture"][key].items();
        if rows.is_empty() {
            lines.push(format!("- {label} unavailable"));
        }
        for row in rows.iter().take(3) {
            lines.push(format!("- {label} · {}", line(row)));
        }
    }
    for phase in data["phases"].items() {
        let name = phase["name"].s().replace(['\n', '\r'], " ");
        if phase["status"].s() == "unavailable" {
            lines.push(format!("- {name} unavailable · {}", phase["reason"].s()));
            continue;
        }
        let top = phase["work"]
            .items()
            .first()
            .map_or_else(|| "work unavailable".into(), line);
        lines.push(format!("- {name} · {} · {top}", dispatch(phase)));
    }
    lines
}
