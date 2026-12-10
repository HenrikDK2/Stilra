//! Fullscreen game rows: commit-to-present and fixed-refresh flips (port of desktop_zero_copy.py).

use super::launch::{Io, Opts};
use super::session::{Session, TraceEvent, WARMUP};
use super::trace::frames;
use super::{Ctx, Results};
use crate::common::Result;

pub const FULLSCREEN_ENV: [(&str, &str); 2] =
    [("WM_BENCH_CONTENT", "video"), ("WM_BENCH_DAMAGE", "full")];
/// GPU clients open Vulkan, which requires implicit layers off (stilra-sys loader).
pub const GPU_ENV: (&str, &str) = ("VK_LOADER_LAYERS_DISABLE", "*");
const FIXED_PERIOD: i64 = 1_000_000 / 120 * 1000;

#[derive(Clone, Copy, PartialEq)]
pub enum Kms {
    Plane,
    Clock,
}

#[derive(Clone, Copy)]
pub struct Game {
    pub kms: Kms,
    pub load: bool,
    pub mapped: bool,
}

fn numbers(trace: &[TraceEvent], name: &str) -> Vec<i64> {
    let parse = |e: &TraceEvent| e.arg.trim().parse().ok();

    trace
        .iter()
        .filter(|e| e.name == name)
        .filter_map(parse)
        .collect()
}

/// Match one simulated flip to each span between consecutive timestamps.
pub fn fixed_flips(trace: &[TraceEvent], starts: &[i64]) -> Result<Vec<i64>> {
    let modes: Vec<&str> = trace
        .iter()
        .filter(|e| e.name == "kms-vrr")
        .map(|e| e.arg.as_str())
        .collect();
    let paths: Vec<&str> = trace
        .iter()
        .filter(|e| e.name == "present" && e.arg.starts_with("path="))
        .map(|e| e.arg.as_str())
        .collect();

    if modes.is_empty() || modes.iter().any(|m| *m != "0") || paths.last() != Some(&"path=direct") {
        return Err(format!(
            "expected fixed-refresh direct presentation, saw {modes:?} and {paths:?}"
        ));
    }

    let (first, last) = (starts[0], starts[starts.len() - 1]);
    let flips: Vec<i64> = numbers(trace, "present_kernel_ns")
        .into_iter()
        .filter(|f| *f >= first && *f < last)
        .collect();
    let spans = starts.windows(2).zip(&flips);

    if flips.len() != starts.len() - 1 || spans.into_iter().any(|(w, f)| !(w[0] <= *f && *f < w[1]))
    {
        return Err("expected one fixed-refresh flip per measured span".into());
    }

    Ok(flips)
}

fn deadlines(trace: &[TraceEvent]) -> Vec<i64> {
    numbers(trace, "kms-repaint-deadline")
}

/// Index of the first element not below `value` in a sorted list.
pub fn lower_bound(sorted: &[i64], value: i64) -> usize {
    sorted.partition_point(|x| *x < value)
}

/// Split each fake flip interval at the client's commit stamp.
fn fixed_frames(trace: &[TraceEvent], starts: &[i64]) -> Result<(Vec<f64>, Vec<f64>, Vec<f64>)> {
    let starts = &starts[WARMUP - 1..];
    let flips = fixed_flips(trace, starts)?;
    let intervals: Vec<i64> = flips.windows(2).map(|w| w[1] - w[0]).collect();
    let prepare: Vec<i64> = starts[1..starts.len() - 1]
        .iter()
        .zip(&flips)
        .map(|(begin, stamp)| begin - stamp)
        .collect();
    let missed: Vec<i64> = flips
        .iter()
        .zip(&intervals)
        .filter(|(_, cost)| **cost > FIXED_PERIOD + 1000)
        .map(|(stamp, _)| *stamp)
        .collect();
    let late = prepare
        .iter()
        .filter(|c| **c >= FIXED_PERIOD + 1000)
        .count();
    let timers = deadlines(trace);
    let armed = missed
        .iter()
        .filter(|s| lower_bound(&timers, **s) < lower_bound(&timers, **s + FIXED_PERIOD))
        .count();
    let fps = intervals.len() as f64 * 1e9 / intervals.iter().sum::<i64>() as f64;
    eprintln!(
        "{fps:.2} fps, missed first vblank: {}/{}, commit already late: {late}, repaint timer \
         armed for missed vblank: {armed}",
        missed.len(),
        intervals.len()
    );
    let float = |values: Vec<i64>| values.into_iter().map(|v| v as f64).collect();
    let flip = flips[1..]
        .iter()
        .zip(&starts[1..])
        .map(|(stamp, begin)| (stamp - begin) as f64)
        .collect();

    Ok((flip, float(intervals), float(prepare)))
}

/// Read `commit` stamps until `needed` are collected.
pub fn collect_commits(client: &super::lines::Kid, ctx: &Ctx, needed: usize) -> Result<Vec<i64>> {
    let mut starts = Vec::new();

    while starts.len() < needed {
        let line = client.receive(None, ctx.timeout)?;

        if let Some(rest) = line.strip_prefix("commit ") {
            let stamp = rest.split_whitespace().next().and_then(|s| s.parse().ok());
            starts.push(stamp.ok_or_else(|| format!("commit line {line:?}"))?);
        }
    }

    Ok(starts)
}

fn environment(game: Game) -> Vec<(&'static str, &'static str)> {
    let mut vars = FULLSCREEN_ENV.to_vec();
    vars.push(("WM_BENCH_BUFFER", "shm"));
    vars.push(("WM_BENCH_SHM_MAPPED", if game.mapped { "1" } else { "0" }));

    match game.kms {
        Kms::Plane => vars.push(("WM_BENCH_KMS_FAKE", "1")),
        Kms::Clock => vars.push(("WM_BENCH_KMS_FAKE", "clock")),
    }

    vars
}

/// Game row: fullscreen opaque client commit to present, direct and on shm buffers.
pub fn game_latency(ctx: &mut Ctx, count: usize, game: Game) -> Result<Results> {
    let vars = environment(game);
    let (trace, starts) = ctx.scoped(&vars, |ctx| run(ctx, count, game))?;

    if game.kms == Kms::Clock {
        let (flip, interval, prepare) = fixed_frames(&trace, &starts)?;
        let suffix = format!(
            "{}{}",
            if game.mapped { " (mapped SHM)" } else { "" },
            if game.load { " (CPU load)" } else { "" }
        );

        return Ok(vec![
            (format!("Fixed game commit->flip{suffix}"), flip),
            (format!("Fixed game flip interval{suffix}"), interval),
            (
                format!("Fixed game previous flip->client commit{suffix}"),
                prepare,
            ),
        ]);
    }

    let paths: Vec<&str> = trace
        .iter()
        .filter(|e| e.name == "present")
        .map(|e| e.arg.as_str())
        .collect();

    // The wallpaper presents directly before the client maps; the game path is the last one.
    if paths.last() != Some(&"path=direct") {
        return Err(format!("expected path=direct last, saw {paths:?}"));
    }

    let name = if game.load {
        "Game commit->present (CPU load)"
    } else {
        "Game commit->present"
    };
    let latency = frames(&trace, &starts[..starts.len() - 1], starts.last().copied())?;

    Ok(vec![(name.into(), latency)])
}

fn run(ctx: &mut Ctx, count: usize, game: Game) -> Result<(Vec<TraceEvent>, Vec<i64>)> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;

    if game.load {
        session.workers()?;
    }

    let bench = session.bench.clone();
    let args = ["surface", "commits", "fullscreen"];
    let client = session.spawn(&bench, &args, &[], [Io::Null, Io::Pipe, Io::Log])?;
    let starts = collect_commits(&client, ctx, count + WARMUP + 1)?;
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok((trace, starts))
}
