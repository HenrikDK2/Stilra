//! Settled idle windows and cold start in private sessions (suite part of bench_idle.py).

use super::launch::{Io, Opts};
use super::resources::Edge;
use super::session::Session;
use super::{Ctx, Results};
use crate::common::Result;
use std::thread::sleep;
use std::time::Duration;

const IDLE_SETTLE: Duration = Duration::from_millis(100);
const IDLE_SECONDS: u64 = 2;
const STARTUP_SAMPLES: usize = 4;

/// Time fresh compositor processes through their first headless frame.
pub fn cold_start(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut samples = Vec::new();

    for _ in 0..STARTUP_SAMPLES {
        let mut session = Session::start(ctx, Opts::new(1))?;
        let trace = session
            .finish(ctx)
            .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
        let first = trace
            .iter()
            .find(|e| e.name == "frame")
            .ok_or("no frame in the cold-start trace")?;
        samples.push((first.stamp - session.started_ns) as f64);
    }

    Ok(vec![("Cold first frame".into(), samples)])
}

/// Measure a settled, mapped client with no input or updates.
fn settled(ctx: &mut Ctx, seconds: u64) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let client = session.spawn(
        &bench,
        &["surface", "ready-keys"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    client.receive(Some("shown"), ctx.timeout)?;
    // The first callback can reach the client before startup has drained.
    sleep(IDLE_SETTLE);
    ctx.observe(session.wm.pid(), Edge::Start)?;
    sleep(Duration::from_secs(seconds));
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok(vec![("Idle".into(), Vec::new())])
}

pub fn idle(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    settled(ctx, IDLE_SECONDS)
}

pub fn short_idle(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    settled(ctx, 1)
}
