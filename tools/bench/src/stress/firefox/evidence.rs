//! The app IDs come from settled scenes. Trace motion alone identifies neither client.
use super::{Pair, Phase};
use crate::common::json::Json;
use std::fs;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Ticks {
    wm: u64,
    machine: u64,
}

impl Ticks {
    pub fn read(pid: u32) -> Option<Self> {
        Self::parse(
            &fs::read_to_string(format!("/proc/{pid}/stat")).ok()?,
            &fs::read_to_string("/proc/stat").ok()?,
        )
    }

    // Same fields as Task Manager. The first eight aggregate fields already
    // include guest time. Count process utime/stime only, excluding children.
    pub fn parse(process: &str, system: &str) -> Option<Self> {
        let mut fields = process.rsplit_once(')')?.1.split_whitespace().skip(11);
        let user = fields.next()?.parse::<u64>().ok()?;
        let wm = user.checked_add(fields.next()?.parse().ok()?)?;
        let mut cpu = system.lines().next()?.split_whitespace();
        if cpu.next()? != "cpu" {
            return None;
        }
        let machine = (0..8).try_fold(0u64, |sum, _| sum.checked_add(cpu.next()?.parse().ok()?))?;
        Some(Self { wm, machine })
    }

    pub fn since(self, before: Self) -> Option<f64> {
        let machine = self.machine.checked_sub(before.machine)?;
        let wm = self.wm.checked_sub(before.wm)?;
        (machine > 0).then_some(100. * wm as f64 / machine as f64)
    }
}

#[derive(Default)]
pub(super) struct Observed {
    pub dispatch_ms: Vec<f64>,
    pub latency_ms: Vec<f64>,
    pub motions: usize,
    pub changes: usize,
    pub interference: bool,
}

impl Observed {
    pub fn complete(&self, sent: usize, expected: usize) -> bool {
        !self.interference
            && self.motions == sent
            && self.dispatch_ms.len() == sent
            && self.changes == expected
            && self.latency_ms.len() == expected
    }
}

fn stamp(event: &Json) -> Option<i64> {
    Some((event.get("ts").as_f64()? * 1000.).round() as i64)
}

/// An event with its time in nanoseconds.
type Stamped<'a> = (i64, &'a Json);

fn instant(event: &Json, name: &str) -> bool {
    event.get("name").as_str() == Some(name) && event.get("ph").as_str() == Some("i")
}

pub(super) fn observe(phase: &Phase, events: &[Json], pair: &Pair) -> Observed {
    let mut result = Observed::default();
    let mut relevant: Vec<Stamped> = Vec::new();
    for event in events {
        let Some(at) = stamp(event).filter(|at| phase.window.contains(at)) else {
            continue;
        };
        match event.get("name").as_str() {
            Some("pointer-motion") => result.motions += 1,
            Some("focus-change") => result.changes += 1,
            Some("key-dispatch" | "pointer-button-dispatch") => result.interference = true,
            Some("pointer-dispatch") if event.get("args").get("arg1").as_f64() == Some(1.) => {}
            _ => continue,
        }
        relevant.push((at, event));
    }

    // The injector waits for a Wayland roundtrip before sending the next move.
    // Require motion, dispatch with that protocol timestamp, then that exact
    // directed focus change. A late transition in the pacing gap cannot qualify.
    for (index, (&sent, lag)) in phase.sent.iter().zip(&phase.lags).enumerate() {
        let start = sent as i64;
        let reply = start + (lag * 1e6).round() as i64;
        let mut interval = relevant
            .iter()
            .copied()
            .filter(|(at, _)| (start..=reply).contains(at));
        let Some((moved, _)) = interval
            .next()
            .filter(|(_, e)| instant(e, "pointer-motion"))
        else {
            continue;
        };
        let Some((dispatched, _)) = interval.next().filter(|(at, e)| {
            e.get("name").as_str() == Some("pointer-dispatch")
                && e.get("ph").as_str() == Some("X")
                && e.get("args").get("arg0").as_f64() == Some(f64::from((sent / 1_000_000) as u32))
                && *at >= moved
        }) else {
            continue;
        };
        result.dispatch_ms.push((dispatched - start) as f64 / 1e6);
        let Some((changed, change)) = interval.next().filter(|(_, e)| instant(e, "focus-change"))
        else {
            continue;
        };
        let args = change.get("args");
        let (from, to) = if index.is_multiple_of(2) {
            (pair.firefox, pair.manager)
        } else {
            (pair.manager, pair.firefox)
        };
        if args.get("arg0").as_f64() == Some(from as f64)
            && args.get("arg1").as_f64() == Some(to as f64)
            && args.get("arg2").as_f64() == Some(2.)
            && changed >= dispatched
            && interval.next().is_none()
        {
            result.latency_ms.push((changed - start) as f64 / 1e6);
        }
    }
    result
}

pub(super) fn trace_covers(trace: &Json, phases: &[Phase], pid: u32) -> bool {
    let profile = trace.get("profile");
    let bounds = profile
        .get("start_ns")
        .as_f64()
        .zip(profile.get("end_ns").as_f64());
    trace.get("processId").as_f64() == Some(f64::from(pid))
        && trace.get("droppedEvents").as_f64() == Some(0.)
        && trace.get("overwrittenEvents").as_f64() == Some(0.)
        && profile.get("lane_exhausted").as_f64() == Some(0.)
        && profile.get("clock_domain").as_str() == Some("linux-clock-monotonic")
        && bounds.is_some_and(|(start, end)| {
            phases
                .iter()
                .all(|phase| start <= phase.window.start as f64 && end >= phase.window.end as f64)
        })
}

fn wall_ns(phase: &Phase) -> f64 {
    (phase.window.end - phase.window.start) as f64
}

pub(super) fn summary(
    rows: &mut Vec<String>,
    phases: &[Phase],
    shares: &[Option<f64>],
    events: &[Json],
    pair: &Pair,
) -> bool {
    use super::{CONTROL, CROSS, INTERVAL, MOVES, phase::ms};
    rows.extend([
        format!("\n{MOVES} alternating motions per active phase, {} ms target interval. \
            Measured rates use phase wall time. Latencies start at injection. \
            WM machine % uses process ticks / aggregate CPU ticks as in Task Manager. \
            Core % below uses WM scheduler time / elapsed time. Both include profiling.\n",
            INTERVAL.as_millis()),
        "| phase | WM machine % | sent | moves/s | interval p50 ms | p99 | dispatched | dispatch p99 ms | focus events | exact switches | switches/s | focus p50 ms | p99 |".into(),
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|".into(),
    ]);
    let mut valid = true;
    let mut cost = None;
    for (phase, share) in phases.iter().zip(shares) {
        let result = observe(phase, events, pair);
        let sent = phase.sent.len();
        let count = result.latency_ms.len();
        let expected = if phase.name == CROSS { MOVES } else { 0 };
        let active = matches!(phase.name, CONTROL | CROSS);
        valid &= sent == if active { MOVES } else { 0 };
        valid &= result.complete(sent, expected);
        let seconds = wall_ns(phase) / 1e9;
        let intervals: Vec<_> = phase
            .sent
            .windows(2)
            .map(|w| w[1].saturating_sub(w[0]) as f64 / 1e6)
            .collect();
        let percent = share.map_or("-".into(), |v| format!("{v:.3}"));
        rows.push(format!(
            "| {} | {percent} | {sent} | {:.2} | {} | {} | {} | {} | {} | {count} | {:.2} | {} | {} |",
            phase.name, sent as f64 / seconds, ms(&intervals, 0.5), ms(&intervals, 0.99),
            result.dispatch_ms.len(), ms(&result.dispatch_ms, 0.99), result.changes,
            count as f64 / seconds, ms(&result.latency_ms, 0.5), ms(&result.latency_ms, 0.99)
        ));
        if phase.name == CROSS && count > 0 {
            cost = phase.cpu_ns.map(|ns| ns as f64 / 1e6 / count as f64);
        }
    }
    let cost = cost.map_or("-".into(), |ms| format!("{ms:.3}"));
    rows.push(format!(
        "\nGross WM CPU ms per exact switch: {cost}. Includes all work during crossing.\n"
    ));
    valid
}

/// Match the WM's observed Wayland owners against both launched clients. In
/// particular a wm-bench surface with a Firefox app ID cannot stand in for it.
pub(super) fn owners_match(identity: &Json, pair: &Pair, pids: [u32; 2]) -> bool {
    let owner = |id: i64, role: &str, pid: u32| {
        identity
            .get("surfaces")
            .items()
            .iter()
            .find(|row| {
                row.get("id").as_f64() == Some(id as f64)
                    && row.get("role").as_str() == Some("toplevel")
                    && row.get("app_id").as_str() == Some(role)
                    && row.get("pid").as_f64() == Some(f64::from(pid))
            })
            .and_then(|row| row.get("exe").as_str())
    };
    matches!(
        owner(pair.firefox, pair.role, pids[0]),
        Some("firefox" | "firefox-bin" | "firefox-esr" | ".firefox-wrapped")
    ) && owner(pair.manager, super::MANAGER, pids[1]) == Some(super::MANAGER)
}
