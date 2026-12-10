//! Stage-2 screen-sharing copy workloads (port of bench_capture.py).

use super::launch::{Io, Opts};
use super::pointer::Surface;
use super::session::{Session, WARMUP};
use super::{Ctx, Results};
use crate::common::Result;

const ENVIRONMENT: [(&str, &str); 2] = [("WM_BENCH_CONTENT", "photo"), ("WM_BENCH_DAMAGE", "full")];

/// Time the compositor copy for full-output SHM sharing.
fn capture_copy(ctx: &mut Ctx, count: usize, kind: &str) -> Result<Results> {
    let samples = ctx.scoped(&ENVIRONMENT, |ctx| copy_samples(ctx, count, kind))?;

    let operation = if kind == "shm" {
        "Output share copy".to_owned()
    } else {
        format!("Share copy ({kind})")
    };

    Ok(vec![(
        operation,
        samples.into_iter().skip(WARMUP).collect(),
    )])
}

fn copy_samples(ctx: &mut Ctx, count: usize, kind: &str) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;
    let animated = Surface {
        animate: true,
        ..Surface::default()
    };

    session.surface(ctx.timeout, animated)?;
    let helper = session.bench.with_file_name("examples").join("flow-client");
    let mode = format!("capture-{kind}");
    let mut args = vec![mode.as_str(), "-"];

    if kind == "window" {
        args.push("");
    }

    let mut client = session.spawn(&helper, &args, &[], [Io::Pipe, Io::Pipe, Io::Merge])?;
    let ready = client.receive(None, ctx.timeout)?;

    if !ready.starts_with("capture ready ") {
        return Err(format!("capture setup failed: {ready}"));
    }

    for _ in 0..count + WARMUP {
        client.write("f\n")?;
        client.receive(Some("capture requested"), ctx.timeout)?;
        let delivery = client.receive(None, ctx.timeout)?;

        if !delivery.starts_with("captured ") {
            return Err(format!("capture failed: {delivery}"));
        }
    }

    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok(trace
        .iter()
        .filter(|e| e.name == "capture-frame")
        .filter_map(|e| {
            let rest = e.arg.split_once("copy-ns=")?.1;
            rest.split_whitespace().next()?.parse().ok()
        })
        .collect())
}

pub fn capture_shm(ctx: &mut Ctx, count: usize) -> Result<Results> {
    capture_copy(ctx, count, "shm")
}

pub fn capture_sealed(ctx: &mut Ctx, count: usize) -> Result<Results> {
    capture_copy(ctx, count, "sealed")
}

pub fn capture_window(ctx: &mut Ctx, count: usize) -> Result<Results> {
    capture_copy(ctx, count, "window")
}
