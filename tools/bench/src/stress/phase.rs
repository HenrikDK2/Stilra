//! Stress diagnostics beside the unmodified profile report.
use super::Input;
use super::evidence::{cursor, frames, switches};
use crate::common::{Result, json::Json};
use crate::proc::{cpu_time, sample};
use crate::stage::trace::clock_ns;
use crate::{stats, stress_spans};
use std::fs;
use std::ops::Range;
use std::path::Path;

pub(super) struct Phase {
    pub name: &'static str,
    pub window: Range<i64>,
    pub cpu_ns: Option<u64>,
    pub pss_kib: Option<i64>,
    pub lags: Vec<f64>,
    pub sent: Vec<u64>,
}

pub(super) fn measure(
    name: &'static str,
    pid: u32,
    input: &mut Input,
    body: impl FnOnce(&mut Input) -> Result<()>,
) -> Result<Phase> {
    let (cpu, start) = (cpu_time(pid)?, clock_ns()?);
    body(input)?;
    let end = clock_ns()?;
    Ok(Phase {
        name,
        window: start..end,
        cpu_ns: cpu_time(pid)?.checked_sub(cpu),
        pss_kib: sample(pid).ok().map(|sample| sample.pss_kib),
        lags: std::mem::take(&mut input.lags),
        sent: std::mem::take(&mut input.sent),
    })
}

fn ms(values: &[f64], fraction: f64) -> String {
    if values.is_empty() {
        return "-".into();
    }
    format!("{:.2}", stats::percentile(values, fraction))
}

impl Phase {
    fn row(&self) -> String {
        let wall = (self.window.end - self.window.start) as f64 / 1e9;
        let cpu = self.cpu_ns.map_or("-".into(), |ns| {
            let cpu = ns as f64 / 1e9;
            format!("{cpu:.2} ({:.1}% core)", 100.0 * cpu / wall)
        });
        let pss = self
            .pss_kib
            .map_or("-".into(), |kib| format!("{:.1}", kib as f64 / 1024.0));
        let hitches = self.lags.iter().filter(|v| **v > 50.0).count();
        format!(
            "| {} | {} | {} | {wall:.2} | {cpu} | {pss} | {} | {} | {} | {} | {hitches} |",
            self.name,
            self.window.start,
            self.window.end,
            self.lags.len(),
            ms(&self.lags, 0.5),
            ms(&self.lags, 0.95),
            ms(&self.lags, 1.0)
        )
    }

    fn switches(&self, events: &[Json]) -> String {
        let result = if self.name == "cursor A/B" {
            cursor(events, &self.sent, &self.lags)
        } else {
            switches(events, &self.sent)
        };
        let sent = self.sent.len();
        let changed = result.latency_ms.len();
        let expected = sent.saturating_sub(1);
        let status = if result.dispatched != sent {
            "missing dispatch"
        } else if changed != sent {
            "incomplete focus"
        } else if result.returns != expected {
            "pair changed"
        } else {
            "complete"
        };
        format!(
            "| {} | {sent} | {} | {changed} | {}/{expected} | {} | {} | {} | {status} |",
            self.name,
            result.dispatched,
            result.returns,
            result.late,
            ms(&result.latency_ms, 0.5),
            ms(&result.latency_ms, 0.99)
        )
    }

    fn activity(&self, events: &[Json]) -> String {
        let mut handlers = 0;
        let mut commits = 0;
        let mut input = 0;
        for event in events {
            let Some(us) = event.get("ts").as_f64() else {
                continue;
            };
            if !self.window.contains(&((us * 1000.0).round() as i64)) {
                continue;
            }
            match event.get("name").as_str() {
                Some("event-handler") => handlers += 1,
                Some("client-commit") => commits += 1,
                Some("pointer-motion" | "key-dispatch" | "pointer-button-dispatch") => input += 1,
                _ => {}
            }
        }
        format!("{handlers} | {commits} | {input}")
    }
}

fn coverage(folder: &Path) -> Result<()> {
    let text = fs::read_to_string(folder.join("profiler.json")).map_err(|e| e.to_string())?;
    let profile = Json::parse(&text)?;
    match profile.get("trace_rings").get("overwritten").as_f64() {
        Some(0.0) => Ok(()),
        Some(n) => Err(format!("{n} overwritten trace entries")),
        None => Err("trace loss counters missing".into()),
    }
}

fn shell_summary(rows: &mut Vec<String>, phases: &[Phase], events: &[Json]) {
    if let Some(dashboard) = phases.iter().find(|p| p.name == "Dashboard") {
        rows.push(
            "\nInteractive run with panel and animations enabled. Compare only with matching runs."
                .into(),
        );
        let restored = super::evidence::focus_restored(&dashboard.window, events);
        rows.push(format!(
            "Dashboard opened and dismissed. Focus restoration: {restored}."
        ));
        rows.push(if phases.iter().any(|p| p.name == "Super+W") {
            "Super+W cycled occupied workspaces and released Super.".into()
        } else {
            "Super+W skipped (fewer than two workspaces requested or populated).".into()
        });
        rows.push(if phases.iter().any(|p| p.name == "app preview") {
            "Dock preview opened and a live image was hovered.".into()
        } else {
            "Dock preview skipped (no visible running tile).".into()
        });
    }
}

fn diagnostics(folder: &Path, phases: &[Phase], events: &[Json]) -> Vec<String> {
    let mut rows = vec![
        "# WM stress".into(),
        "CPU and end PSS include profiling. Lag measures pointer roundtrips. A dash means unavailable.".into(),
        String::new(),
        "| phase | start mono ns | end mono ns | wall s | wm CPU s | PSS MiB | probes | lag p50 ms | p95 | max | > 50 ms |".into(),
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|".into(),
    ];
    rows.extend(phases.iter().map(Phase::row));
    if let Err(error) = coverage(folder) {
        rows.push(format!(
            "WARNING: incomplete coverage ({error}). Counts are observations only."
        ));
    }
    if !events.is_empty() {
        rows.extend([
            "\nSend to WM focus change. Cursor trials require motion and focus within the same roundtrip. Late means after the next input. Reversals require the same two nonempty surfaces.\n".into(),
            "| trial | sent | dispatched | changed | reversals | late | p50 ms | p99 ms | coverage |".into(),
            "|---|---:|---:|---:|---:|---:|---:|---:|---|".into(),
        ]);
        for name in ["cursor A/B", "focus A/B", "workspace"] {
            if let Some(phase) = phases.iter().find(|p| p.name == name) {
                rows.push(phase.switches(events));
            } else {
                rows.push(format!("| {name} | - | - | - | - | - | - | - | skipped |"));
            }
        }
    }

    shell_summary(&mut rows, phases, events);
    let log = fs::read_to_string(folder.join("frames.jsonl"))
        .map_err(|e| e.to_string())
        .and_then(|text| frames(&text));
    if let Ok(log) = &log {
        let expected = events
            .iter()
            .filter(|e| e.get("name").as_str() == Some("output-frame"))
            .count();
        if !events.is_empty() && log.len() != expected {
            rows.push(format!(
                "\nWARNING: frame coverage mismatch ({} rows, {expected} output-frame events).",
                log.len()
            ));
        }
    }
    if let Err(error) = &log {
        rows.push(format!(
            "Frame evidence unavailable (frames.jsonl: {error})"
        ));
    }
    rows.extend([
        "\nHeadless frames by frame_ns. Compose misses measure budget overruns. Input-to-present unavailable. Clients can keep animating during no-input intervals.\n".into(),
        "| phase | handlers | commits | input events | frames | misses by reason | compose samples | compose p99 ms | max ms | presented timestamps |".into(),
        "|---|---:|---:|---:|---:|---|---:|---:|---:|---:|".into(),
    ]);
    let mut attributed = 0;
    for phase in phases {
        let activity = if events.is_empty() {
            "- | - | -".into()
        } else {
            phase.activity(events)
        };
        let details = match &log {
            Ok(log) => {
                let frame = log.summary(phase.window.clone());
                attributed += frame.count;
                let reasons = frame
                    .misses
                    .iter()
                    .map(|(name, n)| format!("{name} ×{n}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let reasons = if frame.count == 0 {
                    "-".into()
                } else if reasons.is_empty() {
                    "0".into()
                } else {
                    reasons
                };
                format!(
                    "{} | {reasons} | {} | {} | {} | {}",
                    frame.count,
                    frame.compose_ms.len(),
                    ms(&frame.compose_ms, 0.99),
                    ms(&frame.compose_ms, 1.0),
                    frame.presented
                )
            }
            Err(_) => "- | - | - | - | - | -".into(),
        };
        rows.push(format!("| {} | {activity} | {details} |", phase.name));
    }
    if let Ok(log) = log
        && attributed < log.len()
    {
        rows.push(format!(
            "\n{} frames outside phase intervals (including sampling gaps).",
            log.len() - attributed
        ));
    }
    rows
}

pub(super) fn report(
    folder: &Path,
    out: &Path,
    phases: &[Phase],
    unconfirmed: usize,
) -> Result<()> {
    let kept = stress_spans::keep(folder, out)?;
    let trace = stress_spans::trace(&kept);
    let events = match &trace {
        Ok(trace) => match trace.get("traceEvents").items() {
            [] => trace.items(),
            events => events,
        },
        Err(_) => &[],
    };
    let mut rows = diagnostics(&kept, phases, events);
    if unconfirmed > 0 {
        rows.push(format!("\nWARNING: {unconfirmed} fillers had no keyboard enter before the workspace boundary. Placement unconfirmed."));
    }
    if events.is_empty() {
        rows.push(format!(
            "WM trace unavailable: {}",
            trace.err().unwrap_or("no trace events".into())
        ));
    } else {
        println!("Main-thread wall spans, including waits and overlapping work");
        for row in stress_spans::table(events, 10) {
            println!("{row}");
        }
    }
    // The just recipe tails the last 64 lines. Keep phase diagnostics together at the end.
    stress_spans::glance(&kept);
    let path = kept.join("stress.md");
    let text = rows.join("\n") + "\n";
    println!("{text}stress: {}", path.display());
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}
