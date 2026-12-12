//! The client mix keeps committing even at rest. Only credit WM motion sampled
//! at submission and paired with the completion of that same headless frame.
use super::{Phase, phase::ms};
use crate::common::json::Json;

struct Frame {
    submitted: i64,
    completed: i64,
    retiles: usize,
    active: bool,
}

fn frames(events: &[Json], unmatched: &mut Vec<i64>) -> Vec<Frame> {
    // The headless backend allows one in-flight submission.
    let mut pending = None;
    events
        .iter()
        .filter_map(|event| {
            let kind = event.get("name").as_str()?;
            if !matches!(kind, "headless-motion" | "headless-composited")
                || event.get("ph").as_str()? != "i"
            {
                return None;
            }
            let args = event.get("args");
            let seq = args.get("arg0").as_f64()? as u64;
            let at = (event.get("ts").as_f64()? * 1000.0).round() as i64;
            if kind == "headless-motion" {
                let retiles = args.get("arg1").as_f64()? as usize;
                let active = args.get("arg2").as_f64()? == 1.0;
                pending = Some((seq, at, retiles, active));
                return None;
            }
            let Some((_, start, retiles, active)) = pending
                .take()
                .filter(|(id, start, ..)| *id == seq && *start <= at)
            else {
                unmatched.push(at);
                return None;
            };
            Some(Frame {
                submitted: start,
                completed: at,
                retiles,
                active,
            })
        })
        .collect()
}

pub(super) fn summary(
    rows: &mut Vec<String>,
    phases: &[Phase],
    events: &[Json],
    mut complete: bool,
) {
    let Some(animation) = phases.iter().find(|p| p.name == "animations") else {
        return;
    };
    let mut unmatched = Vec::new();
    let frames = frames(events, &mut unmatched);
    rows.extend([
        "\nHeadless completions matched to WM motion at submission. Overlap means at least two tiles moving together. Gaps are between completions within each phase.\n".into(),
        "| phase | matched | WM active | overlap | peak retiles | gap p50 ms | p99 ms | max ms |".into(),
        "|---|---:|---:|---:|---:|---:|---:|---:|".into(),
    ]);
    let mut intervals = Vec::new();
    let mut settled = false;
    let mut idle = 0;
    for phase in phases.iter().filter(|p| {
        matches!(
            p.name,
            "animations" | "animation recovery" | "settle" | "idle"
        )
    }) {
        complete &= !unmatched.iter().any(|at| phase.window.contains(at));
        let group: Vec<_> = frames
            .iter()
            .filter(|frame| phase.window.contains(&frame.completed))
            .collect();
        let gaps: Vec<_> = group
            .windows(2)
            .map(|p| (p[1].completed - p[0].completed) as f64 / 1e6)
            .collect();
        let active = group.iter().filter(|f| f.active).count();
        let peak = group.iter().map(|f| f.retiles).max().unwrap_or(0);
        let mut overlap = 0;
        for frame in &group {
            if frame.active && frame.retiles >= 2 {
                overlap += 1;
                if phase.name == "animations" && phase.window.contains(&frame.submitted) {
                    let step = phase
                        .sent
                        .partition_point(|&sent| sent <= frame.submitted as u64);
                    if step > 0 && intervals.last() != Some(&step) {
                        intervals.push(step);
                    }
                }
            }
        }
        if phase.name == "animation recovery" {
            settled = group
                .last()
                .is_some_and(|frame| phase.window.contains(&frame.submitted) && !frame.active);
        } else if phase.name == "idle" {
            idle = active;
        }
        rows.push(format!(
            "| {} | {} | {active} | {overlap} | {peak} | {} | {} | {} |",
            phase.name,
            group.len(),
            ms(&gaps, 0.5),
            ms(&gaps, 0.99),
            ms(&gaps, 1.0)
        ));
    }
    let sent = animation.sent.len();
    let span = intervals
        .last()
        .zip(intervals.first())
        .map_or(0, |(last, first)| last - first);
    let status = if !complete {
        "incomplete (check trace and frame coverage)"
    } else if intervals.len() < 3 || span < sent / 2 {
        "incomplete (need sustained overlapping motion on two or more tiled windows)"
    } else if !settled {
        "incomplete (no resting WM frame at the end of recovery)"
    } else if idle != 0 {
        "incomplete (WM motion during idle)"
    } else {
        "confirmed"
    };
    rows.push(format!(
        "\nAnimation coverage {status}. Overlapping motion in {}/{sent} input intervals.",
        intervals.len()
    ));
}
