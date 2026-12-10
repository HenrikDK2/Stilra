//! Fixed-refresh virtual key to flip rows with stage attribution (port of desktop_game.py).

use super::game::{FULLSCREEN_ENV, GPU_ENV, fixed_flips, lower_bound};
use super::launch::{Io, Opts};
use super::session::{Session, TraceEvent, WARMUP};
use super::trace::clock_ns;
use super::{Ctx, Results};
use crate::common::Result;

const PERIOD: i64 = 1_000_000_000 / 120;

#[derive(Clone, Copy, PartialEq)]
pub enum Damage {
    Full,
    Cell,
}

#[derive(Clone, Copy)]
pub struct Input {
    pub load: bool,
    pub damage: Damage,
    pub mapped: bool,
    pub gpu: bool,
}

#[derive(Default)]
struct Stamps {
    presses: Vec<i64>,
    receipts: Vec<i64>,
    commits: Vec<i64>,
    callbacks: Vec<i64>,
    feedback: Vec<(i64, i64)>,
    render_done: Vec<i64>,
}

pub fn game_fixed_input(ctx: &mut Ctx, count: usize, input: Input) -> Result<Results> {
    let cell = input.damage == Damage::Cell;
    let damage = if cell { "cell" } else { "full" };
    let mut vars = vec![
        FULLSCREEN_ENV[0],
        ("WM_BENCH_KMS_FAKE", "clock"),
        (
            "WM_BENCH_BUFFER",
            if input.gpu { "gpu-game" } else { "shm" },
        ),
        ("WM_BENCH_DAMAGE", damage),
        ("WM_BENCH_SHM_MAPPED", if input.mapped { "1" } else { "0" }),
    ];

    if input.gpu {
        vars.push(GPU_ENV);
    }

    let (trace, stamps, end) = ctx.scoped(&vars, |ctx| run(ctx, count, input))?;
    let presses = &stamps.presses[WARMUP..];
    let mut boundaries = presses.to_vec();
    boundaries.push(end);
    let flips = fixed_flips(&trace, &boundaries)?;

    if input.gpu {
        let reported: Vec<i64> = stamps.feedback[WARMUP..].iter().map(|f| f.0).collect();

        if reported != flips {
            return Err("presentation feedback differs from fake KMS flips".into());
        }
    }

    report_misses(&trace, &stamps, &flips, count);
    let stages = stages(&trace, &stamps, &flips, end)?;
    let suffix = format!(
        "{}{}{}{}",
        if cell { " (cell)" } else { "" },
        if input.gpu { " (GPU DMA-BUF)" } else { "" },
        if input.mapped { " (mapped SHM)" } else { "" },
        if input.load { " (CPU load)" } else { "" }
    );

    rows(&stages, &stamps, &trace, &flips, (&suffix, input.gpu))
}

fn run(ctx: &mut Ctx, count: usize, input: Input) -> Result<(Vec<TraceEvent>, Stamps, i64)> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;

    if input.load {
        session.workers()?;
    }

    let bench = session.bench.clone();
    let args = ["surface", "key-frames", "fullscreen"];
    let client = session.spawn(&bench, &args, &[], [Io::Null, Io::Pipe, Io::Log])?;
    client.receive(Some("shown"), ctx.timeout)?;
    let mut stamps = Stamps::default();

    for _ in 0..count + WARMUP {
        stamps.presses.push(session.send("a")?);
        let (mut received, mut commit) = (0, 0);

        for _ in 0..2 {
            let line = client.receive(None, ctx.timeout)?;
            let (name, value) = line.split_once(' ').ok_or("input response line")?;
            let value = value
                .trim()
                .parse()
                .map_err(|_| format!("stamp {line:?}"))?;

            match name {
                "received" => received = value,
                "commit" => commit = value,
                _ => return Err(format!("unexpected response line {line:?}")),
            }
        }

        stamps.receipts.push(received);
        stamps.commits.push(commit);
        let line = client.receive(None, ctx.timeout)?;
        callback(&line, input.gpu, &mut stamps)?;
        client.receive(Some("shown"), ctx.timeout)?;
    }

    let end = clock_ns()?;
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok((trace, stamps, end))
}

fn callback(line: &str, gpu: bool, stamps: &mut Stamps) -> Result<()> {
    let mut parts = line.split_whitespace();

    if parts.next() != Some("callback") {
        return Err(format!("expected frame callback, got {line}"));
    }

    let values: Vec<i64> = parts
        .map(|p| p.parse().map_err(|_| format!("callback {line:?}")))
        .collect::<Result<_>>()?;
    stamps
        .callbacks
        .push(*values.first().ok_or("callback stamp")?);

    if gpu {
        let [_, flip, sequence, direct, done] = values[..] else {
            return Err(format!("GPU callback fields in {line:?}"));
        };

        if direct == 0 {
            return Err("GPU game did not present directly".into());
        }

        if done == 0 {
            return Err("GPU completion fence has no signal timestamp at feedback".into());
        }

        stamps.render_done.push(done);
        stamps.feedback.push((flip, sequence));
    }

    Ok(())
}

fn report_misses(trace: &[TraceEvent], stamps: &Stamps, flips: &[i64], count: usize) {
    let commits = &stamps.commits[WARMUP..];
    let presses = &stamps.presses[WARMUP..];
    let missed: Vec<(i64, i64)> = presses
        .iter()
        .zip(commits)
        .zip(flips)
        .filter(|((key, _), flip)| **flip - **key > PERIOD)
        .map(|((key, commit), flip)| (*commit, flip - (flip - key - 1) / PERIOD * PERIOD))
        .collect();
    let ready: Vec<(i64, i64)> = missed.iter().copied().filter(|(c, g)| c < g).collect();
    let timers: Vec<(i64, i64)> = trace
        .iter()
        .filter(|e| e.name == "kms-repaint-deadline")
        .filter_map(|e| Some((e.arg.trim().parse().ok()?, e.stamp)))
        .collect();
    let deadlines: Vec<i64> = timers.iter().map(|t| t.0).collect();
    let prepared: Vec<i64> = trace
        .iter()
        .filter(|e| e.name == "kms-ready")
        .map(|e| e.stamp)
        .collect();
    let armed = ready
        .iter()
        .filter(|(c, g)| lower_bound(&deadlines, *c) < lower_bound(&deadlines, *g))
        .count();
    let early = ready.iter().filter(|(c, g)| g - c > 1_000_000).count();
    eprintln!(
        "missed next refresh {}/{count}, client commit after first missed vblank {}, timer \
         targeting missed vblank {armed}, commit over 1 ms before missed vblank {early}",
        missed.len(),
        missed.len() - ready.len()
    );

    if !prepared.is_empty() {
        let available = ready
            .iter()
            .filter(|(c, g)| lower_bound(&prepared, *c) < lower_bound(&prepared, *g))
            .count();
        eprintln!(
            "wm ready at first missed vblank {available}/{}",
            missed.len()
        );
    }

    for (commit, grid) in &ready {
        let index = lower_bound(&deadlines, *commit);

        if let Some((deadline, dispatched)) = timers.get(index).filter(|t| t.0 < *grid) {
            eprintln!(
                "missed repaint timer dispatched {:.3} ms after deadline, {:.3} ms before vblank",
                (dispatched - deadline) as f64 / 1e6,
                (grid - dispatched) as f64 / 1e6
            );
        }
    }
}

type Stage = (&'static str, Vec<i64>);

/// Matching trace stamps, one per key press within `[first press, end)`.
fn matching(
    trace: &[TraceEvent],
    presses: &[i64],
    end: i64,
    event: (&str, Option<&str>),
) -> Result<Vec<i64>> {
    let found: Vec<i64> = trace
        .iter()
        .filter(|e| e.name == event.0 && event.1.is_none_or(|a| e.arg == a))
        .filter(|e| presses[0] <= e.stamp && e.stamp < end)
        .map(|e| e.stamp)
        .collect();
    let limits = presses.iter().skip(1).chain(std::iter::once(&end));
    let aligned = presses
        .iter()
        .zip(limits)
        .zip(&found)
        .all(|((a, b), t)| a <= t && t < b);

    if found.len() != presses.len() || !aligned {
        return Err(format!("unmatched {} in key response", event.0));
    }

    Ok(found)
}

fn stages(trace: &[TraceEvent], stamps: &Stamps, flips: &[i64], end: i64) -> Result<Vec<Stage>> {
    let presses = &stamps.presses[WARMUP..];
    let find = |name, argument| matching(trace, presses, end, (name, argument));
    let traced = trace.iter().any(|e| e.name == "kms-latch");
    let mut stages: Vec<Stage> = vec![
        ("virtual key", presses.to_vec()),
        ("dispatch", find("key_in", Some("30:1"))?),
    ];

    if traced {
        stages.push(("queued", find("keyboard-queued", Some("30"))?));
        stages.push(("flush", find("keyboard-flush", None)?));
    }

    stages.push(("received", stamps.receipts[WARMUP..].to_vec()));
    stages.push(("commit", stamps.commits[WARMUP..].to_vec()));

    if traced {
        stages.push(("ready", find("kms-ready", None)?));
        stages.push(("latch", find("kms-latch", None)?));
    } else {
        stages.push(("frame", find("frame", None)?));
    }

    stages.push(("flip", flips.to_vec()));

    Ok(stages)
}

fn elapsed(from: i64, to: i64, target: &str) -> Result<f64> {
    // Kernel flip timestamps discard sub-microsecond precision.
    if target == "flip" && to - from > -1000 && to < from {
        return Ok(0.0);
    }

    if to < from {
        return Err(format!("{target} precedes its input by {} ns", from - to));
    }

    Ok((to - from) as f64)
}

fn rows(
    stages: &[Stage],
    stamps: &Stamps,
    trace: &[TraceEvent],
    flips: &[i64],
    (suffix, gpu): (&str, bool),
) -> Result<Results> {
    let callbacks: Stage = ("callback", stamps.callbacks[WARMUP..].to_vec());
    let at = |name: &str| stages.iter().find(|s| s.0 == name).ok_or("missing stage");
    let traced = trace.iter().any(|e| e.name == "kms-latch");
    let scanout = stages.get(stages.len() - 2).ok_or("scanout stage")?;
    let mut pairs: Vec<(&Stage, &Stage)> = stages.windows(2).map(|w| (&w[0], &w[1])).collect();

    if traced {
        pairs.push((at("commit")?, scanout));
    }

    if gpu {
        pairs.push((at("commit")?, &stages[stages.len() - 1]));
    }

    pairs.push((&stages[0], &stages[stages.len() - 1]));
    pairs.push((&stages[stages.len() - 1], &callbacks));
    let mut result: Results = Vec::new();

    for ((source, begin), (target, finish)) in pairs {
        let name = format!("Fixed game {source}->{target}{suffix}");
        let values = begin
            .iter()
            .zip(finish)
            .map(|(a, b)| elapsed(*a, *b, target))
            .collect::<Result<Vec<_>>>()?;

        match result.iter_mut().find(|row| row.0 == name) {
            Some(row) => row.1 = values,
            None => result.push((name, values)),
        }
    }

    if gpu {
        let done = &stamps.render_done[WARMUP..];
        let values = done
            .iter()
            .zip(flips)
            .map(|(d, f)| elapsed(*d, *f, "flip"))
            .collect::<Result<Vec<_>>>()?;
        result.push((format!("Fixed game render done->flip{suffix}"), values));
        let feedback = &stamps.feedback;
        let interval = feedback[WARMUP - 1..]
            .windows(2)
            .map(|w| (w[1].0 - w[0].0) as f64)
            .collect();
        result.push((format!("Fixed game flip interval{suffix}"), interval));
    }

    Ok(result)
}
