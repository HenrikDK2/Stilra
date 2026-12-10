//! Motion-to-frame latency through a held pointer grab (port of bench_drag.py drag_latency).

use super::{failures_json, finish_session, num, wm_error};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::Ctx;
use crate::stage::launch::Opts;
use crate::stage::pointer::{MOTION_PERIOD, PointerClient, parse_size, sweep};
use crate::stage::report::{obj, stats};
use crate::stage::resources::cpu_time;
use crate::stage::session::{Session, WARMUP};
use std::fs;
use std::thread::sleep;

/// Timestamps of every `frame` event in a compositor trace.
pub fn frame_stamps(trace: &str) -> Vec<i64> {
    trace
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let stamp = parts.next()?;

            (parts.next()? == "frame")
                .then(|| stamp.parse().ok())
                .flatten()
        })
        .collect()
}

/// Latency from each motion to the first frame at or after it; motions without one are missing.
pub fn frame_latencies(frames: &[i64], sent: &[i64]) -> Vec<f64> {
    sent.iter()
        .filter_map(|stamp| {
            let index = frames.partition_point(|frame| frame < stamp);

            frames.get(index).map(|frame| (frame - stamp) as f64)
        })
        .collect()
}

/// Scheduler runtime of the compositor, in nanoseconds: every thread, else the main thread.
fn runtime(pid: u32, all_threads: bool) -> Result<i64> {
    if all_threads {
        return cpu_time(pid);
    }

    let text = fs::read_to_string(format!("/proc/{pid}/schedstat")).map_err(|e| e.to_string())?;

    text.split_whitespace()
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| "schedstat".to_owned())
}

/// Time pointer motion to the next frame while a button grab is held.
pub fn drag_latency(
    ctx: &mut Ctx,
    iterations: usize,
    load: bool,
    scenario: &str,
    smoke: bool,
    all_threads: bool,
) -> Result<Json> {
    let warmup = if smoke { 0 } else { WARMUP };
    let size = ctx.size.clone();
    let mut session = Session::start(ctx, Opts::new(iterations + warmup))?;
    let run = Motions {
        count: iterations,
        load,
        scenario,
        warmup,
        all_threads,
    };

    let outcome = grab(ctx, &mut session, &run);
    let (cpu, sent) = outcome.map_err(|e| wm_error(&session, e))?;
    let trace = fs::read_to_string(session.path.join("trace")).map_err(|e| e.to_string())?;

    if scenario == "drag-tile-preview" && !trace.contains(" tile-drop ") {
        return Err("preview drag did not tile the window".into());
    }

    let samples = frame_latencies(&frame_stamps(&trace), &sent);
    let missing = iterations - samples.len();

    let failures = if missing > 0 {
        vec![("missing_frame".to_owned(), missing)]
    } else {
        Vec::new()
    };

    Ok(obj(vec![
        ("scenario", Json::Str(scenario.to_owned())),
        ("size", Json::Str(size)),
        ("requested", num(iterations)),
        ("attempted", num(sent.len())),
        ("metrics_ns", obj(vec![("send_frame", stats(&samples))])),
        (
            "wm_cpu_ns_per_motion",
            Json::Num(cpu as f64 / iterations as f64),
        ),
        ("failures", failures_json(&failures)),
        ("malformed_lines", num(0)),
    ]))
}

struct Motions<'a> {
    count: usize,
    load: bool,
    scenario: &'a str,
    warmup: usize,
    all_threads: bool,
}

/// Drive the grab; the compositor CPU time of the measured motions and their send stamps.
fn grab(ctx: &mut Ctx, session: &mut Session, run: &Motions) -> Result<(i64, Vec<i64>)> {
    let Motions {
        count,
        load,
        scenario,
        warmup,
        all_threads,
    } = *run;

    if load {
        session.workers()?;
    }

    let size = ctx.size.clone();
    let (x, y) = session.grab_target(ctx.timeout, &size, scenario)?;
    let mut pointer = PointerClient::start(session, ctx.timeout)?;

    let button = if scenario == "resize-visible-edge" {
        "right"
    } else {
        "left"
    };
    let pid = session.wm.pid();

    pointer.command(&format!("drag {button} {x} {y}"))?;

    if scenario == "drag-tile-preview" {
        pointer.command("key 42 down")?;
        pointer.command("key 42 up")?;
    }

    let (width, _) = parse_size(&size)?;
    let (mut before, mut sent) = (0, Vec::new());

    for (index, position) in sweep(x, width, count + warmup).into_iter().enumerate() {
        if index == warmup {
            before = runtime(pid, all_threads)?;
        }

        // One motion per frame period, like a mouse; the sample is the first frame after it.
        sleep(MOTION_PERIOD);
        let stamp = pointer.command(&format!("move {position} {y}"))?;

        if index >= warmup {
            sent.push(stamp);
        }
    }

    let cpu = runtime(pid, all_threads)? - before;

    // Let the last motion's frame happen before the session ends.
    sleep(MOTION_PERIOD * 4);
    pointer.command(&format!("button {button} up"))?;
    finish_session(ctx, session)?;

    Ok((cpu, sent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_picked_at_or_after_each_motion() {
        let trace = "10 frame a\n12 key_in 1:1\n20 frame b\nbroken\n30 frame c\n";
        let frames = frame_stamps(trace);

        assert_eq!(frames, [10, 20, 30]);
        assert_eq!(frame_latencies(&frames, &[10, 11, 25, 31]), [0.0, 9.0, 5.0]);
    }

    #[test]
    fn nearest_rank_percentiles() {
        let samples: Vec<f64> = (1..=100).map(f64::from).collect();
        let text = stats(&samples).write();

        assert_eq!(
            text,
            r#"{"n":100,"min":1,"p50":50,"p95":95,"p99":99,"max":100}"#
        );
        assert_eq!(
            stats(&[]).write(),
            r#"{"n":0,"min":null,"p50":null,"p95":null,"p99":null,"max":null}"#
        );
    }
}
