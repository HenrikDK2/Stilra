//! HDR and nested-scale commit workloads (rest of desktop_commit.py).

use crate::common::Result;
use crate::stage::commit::{Hdr, commit_frames};
use crate::stage::launch::{Io, Opts};
use crate::stage::session::{Session, WARMUP};
use crate::stage::trace::frames;
use crate::stage::{Ctx, Results};
use std::path::PathBuf;
use std::process::Command;

pub use crate::stage::commit::client_frames;
pub use crate::stage::commit::client_frames_scaled;

const SCALE: &str = "output {\n scale = 1.5\n}\n";
const IO: [Io; 3] = [Io::Null, Io::Pipe, Io::Log];

pub fn hdr_sdr(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let latency = commit_frames(ctx, count, Hdr::Sdr, false)?.0;

    Ok(vec![("Client commit/frame".into(), latency)])
}

pub fn hdr_pq(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let latency = commit_frames(ctx, count, Hdr::Pq, false)?.0;

    Ok(vec![("Client commit/frame (PQ)".into(), latency)])
}

/// Commit stamps of a `surface commits` client until `needed` arrived.
fn commit_stamps(client: &crate::stage::lines::Kid, ctx: &Ctx, needed: usize) -> Result<Vec<i64>> {
    let mut starts: Vec<i64> = Vec::new();

    while starts.len() < needed {
        let line = client.receive(None, ctx.timeout)?;

        if let Some(rest) = line.strip_prefix("commit ") {
            let stamp = rest.split_whitespace().next().and_then(|s| s.parse().ok());
            starts.push(stamp.ok_or_else(|| format!("commit stamp in {line:?}"))?);
        }
    }

    Ok(starts)
}

/// Commit to the outer frame through a nested compositor at host scale 1.5.
pub fn nested_scaled(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let config = ctx
        .var("WM_BENCH_CONFIG")
        .ok_or("WM_BENCH_CONFIG is not set")?
        .to_owned();
    let inner = std::fs::read_to_string(&config).map_err(|e| format!("{config}: {e}"))?;
    std::fs::write(&config, format!("{inner}{SCALE}")).map_err(|e| e.to_string())?;
    let mut opts = Opts::new(count + WARMUP);
    opts.wallpaper = false;
    let mut host = Session::start(ctx, opts)?;
    let nested_config = host.path.join("inner.config");
    let nested_trace = host.path.join("nested.trace");
    std::fs::write(&nested_config, inner).map_err(|e| e.to_string())?;
    let wm = ctx
        .var("WM_BENCH_WM")
        .map_or_else(|| ctx.exe.with_file_name("wm"), PathBuf::from);
    let args: Vec<String> = [
        "--backend",
        "nested",
        "--socket",
        "inner",
        "--config",
        &nested_config.display().to_string(),
        "--trace",
        &nested_trace.display().to_string(),
    ]
    .map(String::from)
    .to_vec();
    let mut child = host.spawn(&wm, &args, &[], IO)?;
    child.receive(Some("inner"), ctx.timeout)?;
    let bench = host.bench.clone();
    let display = [("WAYLAND_DISPLAY".to_owned(), "inner".to_owned())];
    let client = host.spawn(&bench, &["surface", "commits"], &display, IO)?;
    let starts = commit_stamps(&client, ctx, count + WARMUP + 1)?;
    let _ = Command::new("kill")
        .args(["-TERM", &child.pid().to_string()])
        .status();
    let status = child.child.wait().map_err(|e| e.to_string())?;

    if !status.success() {
        return Err(format!("nested compositor exited with {status}"));
    }

    let trace_text = std::fs::read_to_string(&nested_trace).map_err(|e| e.to_string())?;

    if !trace_text.contains(" output-scale 1.5@") {
        return Err("nested trace lacks output-scale 1.5".into());
    }

    let trace = host
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", host.log_tail()))?;
    let last = *starts.last().ok_or("no commits")?;
    let latency = frames(&trace, &starts[..starts.len() - 1], Some(last))?;

    Ok(vec![(
        "Client commit/host frame (nested scale 1.5)".into(),
        latency,
    )])
}
