//! Config reload and autostart latency workloads (port of desktop_config.py).

use crate::common::Result;
use crate::stage::launch::Opts;
use crate::stage::pointer::Surface;
use crate::stage::session::{Session, WARMUP};
use crate::stage::trace::clock_ns;
use crate::stage::{Ctx, Results};
use std::fs;
use std::path::Path;

/// Config writes: stamp of each save and of each `config ok`, and the trace.
struct Saves {
    starts: Vec<i64>,
    applied: Vec<i64>,
    trace: Vec<crate::stage::session::TraceEvent>,
}

/// Replace the config file n + WARMUP times; time each until the compositor acknowledges.
fn saves(ctx: &mut Ctx, count: usize, autostart: bool) -> Result<Saves> {
    let path = ctx
        .var("WM_BENCH_CONFIG")
        .ok_or("WM_BENCH_CONFIG is not set")?
        .to_owned();
    let path = Path::new(&path);
    let base = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut opts = Opts::new(count + WARMUP);
    opts.messages = true;
    let mut session = Session::start(ctx, opts)?;
    let timeout = ctx.timeout;
    session.surface(timeout, Surface::default())?;
    let mut starts = Vec::new();

    for index in 0..count + WARMUP {
        let mut text = format!("{base}gaps {{\n outer = {}\n}}\n", index % 2);

        if autostart {
            let launch = "/bin/sh -c \"echo started >&2\"";
            text.push_str(&format!("app bench{index} {{\n start = {launch}\n}}\n"));
        }

        let staged = path.with_extension("new");
        fs::write(&staged, text).map_err(|e| e.to_string())?;
        starts.push(clock_ns()?);
        fs::rename(&staged, path).map_err(|e| e.to_string())?;
        session.wm.receive(Some("config ok"), timeout)?;

        if autostart {
            session.wm.receive(Some("started"), timeout)?;
        }
    }

    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
    let applied: Vec<i64> = trace
        .iter()
        .filter(|e| e.name == "config" && e.arg == "ok")
        .map(|e| e.stamp)
        .collect();

    if applied.len() != starts.len() {
        return Err("config acknowledgement count".into());
    }

    Ok(Saves {
        starts,
        applied,
        trace,
    })
}

fn tail(pairs: impl Iterator<Item = (i64, i64)>) -> Vec<f64> {
    pairs.map(|(a, b)| (b - a) as f64).skip(WARMUP).collect()
}

pub fn reload_config(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let run = saves(ctx, count, false)?;
    let pairs = run.starts.iter().copied().zip(run.applied.iter().copied());

    Ok(vec![("Config reload".into(), tail(pairs))])
}

pub fn autostart(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let run = saves(ctx, count, true)?;
    let launched: Vec<i64> = run
        .trace
        .iter()
        .filter(|e| e.name == "autostart")
        .map(|e| e.stamp)
        .collect();

    if launched.len() != run.applied.len() {
        return Err("autostart count differs from config acknowledgements".into());
    }

    Ok(vec![(
        "Autostart".into(),
        tail(run.applied.iter().copied().zip(launched)),
    )])
}
