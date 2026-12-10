//! Client commit-to-frame workloads (port of desktop_commit.py).

use super::launch::{Io, Opts};
use super::session::{Session, WARMUP};
use super::trace::frames;
use super::{Ctx, Results};
use crate::common::Result;

/// HDR output of a commit workload; `Sdr` keeps the SDR client, `Pq` runs the PQ patch client.
#[derive(Clone, Copy, PartialEq)]
pub enum Hdr {
    Off,
    Sdr,
    Pq,
}

/// Commit-to-frame latencies and, when asked, compositor CPU ns per commit.
pub fn commit_frames(
    ctx: &mut Ctx,
    n: usize,
    hdr: Hdr,
    measure_cpu: bool,
) -> Result<(Vec<f64>, Option<f64>)> {
    let mut opts = Opts::new(n + WARMUP);
    opts.hdr = hdr != Hdr::Off;
    let mut session = Session::start(ctx, opts)?;
    let bench = session.bench.clone();
    let io = [Io::Null, Io::Pipe, Io::Log];

    let client = if hdr == Hdr::Pq {
        let default = bench.with_file_name("examples").join("flow-client");
        let helper = std::env::var_os("WM_BENCH_FLOW_CLIENT").map_or(default, Into::into);

        session.spawn(&helper, &["color-patch-bench"], &[], io)?
    } else {
        session.spawn(&bench, &["surface", "commits"], &[], io)?
    };
    let mut starts: Vec<i64> = Vec::new();
    let mut before = 0;

    while starts.len() < n + WARMUP + 1 {
        let line = client.receive(None, ctx.timeout)?;

        if let Some(stamp) = line.strip_prefix("commit ") {
            starts.push(
                stamp
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .ok_or("commit stamp")?,
            );

            if starts.len() == WARMUP + 1 && measure_cpu {
                before = super::resources::cpu_time(session.wm.pid())?;
            }
        }
    }

    let cpu = if measure_cpu {
        Some((super::resources::cpu_time(session.wm.pid())? - before) as f64 / n as f64)
    } else {
        None
    };
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
    let last = *starts.last().ok_or("no commits")?;
    let latency = frames(&trace, &starts[..starts.len() - 1], Some(last))?;

    Ok((latency, cpu))
}

/// The compose-CPU row: commit latency plus compositor CPU per frame.
pub fn compose_cpu(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (latency, cpu) = commit_frames(ctx, count, Hdr::Off, true)?;

    Ok(vec![
        ("Client commit/frame".into(), latency),
        ("Compose CPU/frame".into(), vec![cpu.unwrap_or(0.0)]),
    ])
}

pub fn client_frames(ctx: &mut Ctx, count: usize) -> Result<Results> {
    Ok(vec![(
        "Client commit/frame".into(),
        commit_frames(ctx, count, Hdr::Off, false)?.0,
    )])
}

const SCALED: &str = "output {\n scale = 1.5\n}\n";

/// Append the fractional-scale output block to the run's config.
fn scale_output(ctx: &Ctx) -> Result<()> {
    let config = ctx
        .var("WM_BENCH_CONFIG")
        .ok_or("WM_BENCH_CONFIG is not set")?;
    let text = std::fs::read_to_string(config).map_err(|e| format!("{config}: {e}"))?;

    std::fs::write(config, text + SCALED).map_err(|e| format!("{config}: {e}"))
}

/// Scale-1 client on a 1.5 output: every commit is resampled to physical size.
pub fn client_frames_scaled(ctx: &mut Ctx, count: usize) -> Result<Results> {
    scale_output(ctx)?;
    let latency = commit_frames(ctx, count, Hdr::Off, false)?.0;

    Ok(vec![("Client commit/frame (scale 1.5)".into(), latency)])
}

pub fn video_scaled(ctx: &mut Ctx, count: usize) -> Result<Results> {
    scale_output(ctx)?;
    let (latency, cpu) = commit_frames(ctx, count, Hdr::Off, true)?;

    Ok(vec![
        ("Client commit/frame (scale 1.5)".into(), latency),
        ("Scaled compose CPU/frame".into(), vec![cpu.unwrap_or(0.0)]),
    ])
}

pub fn terminal_line(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let vars = [
        ("WM_BENCH_CONTENT", "terminal"),
        ("WM_BENCH_DAMAGE", "line"),
    ];
    let outcome = ctx.scoped(&vars, |ctx| commit_frames(ctx, count, Hdr::Off, true));

    let (latency, cpu) = outcome?;

    Ok(vec![
        ("Terminal line commit/frame".into(), latency),
        ("Terminal line CPU/frame".into(), vec![cpu.unwrap_or(0.0)]),
    ])
}
