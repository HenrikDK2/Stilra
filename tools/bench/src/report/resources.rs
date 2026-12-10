//! Focus, startup, idle, CPU and layout workloads (port of desktop_resources.py).

use crate::common::Result;
use crate::stage::commit::Hdr;
use crate::stage::launch::{Io, Opts};
use crate::stage::lines::Kid;
use crate::stage::pointer::Surface;
use crate::stage::resources::{counters, cpu_time, fields};
use crate::stage::session::{Session, WARMUP};
use crate::stage::trace::{clock_ns, frames};
use crate::stage::{Ctx, Results};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const IDLE_WINDOW: Duration = Duration::from_secs(1);
const MAX_RESOURCE_SAMPLES: usize = 5;
const ACTIVE_FRAMES: usize = 120;
const ACTIVE_TIMEOUT: Duration = Duration::from_secs(60);
const NS_PER_SECOND: f64 = 1e9;

fn finish(session: &mut Session, ctx: &mut Ctx) -> Result<Vec<crate::stage::session::TraceEvent>> {
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))
}

pub fn focus(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;
    let timeout = ctx.timeout;
    let left = session.surface(timeout, Surface::default())?;
    let right = session.surface(timeout, Surface::default())?;
    left.receive(Some("leave"), timeout)?;
    let mut starts = Vec::new();

    for index in 0..count + WARMUP {
        let (client, key) = if index % 2 == 1 {
            (&right, "Super+Left")
        } else {
            (&left, "Super+Right")
        };
        starts.push(session.send(key)?);
        client.receive(Some("enter"), timeout)?;
    }

    let trace = finish(&mut session, ctx)?;

    Ok(vec![(
        "Focus change".into(),
        frames(&trace, &starts, None)?,
    )])
}

pub fn startup(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut samples = Vec::new();

    for _ in 0..count {
        let mut session = Session::start(ctx, Opts::new(0))?;
        samples.push(session.startup_ns as f64);
        finish(&mut session, ctx)?;
    }

    Ok(vec![("Startup".into(), samples)])
}

pub fn idle(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (mut wakeups, mut pss) = (Vec::new(), Vec::new());
    let mut session = Session::start(ctx, Opts::new(0))?;
    session.surface(ctx.timeout, Surface::default())?;
    let pid = session.wm.pid();

    for _ in 0..count.min(MAX_RESOURCE_SAMPLES) {
        let before = counters(pid)?;
        let start = clock_ns()?;
        std::thread::sleep(IDLE_WINDOW);
        let after = counters(pid)?;
        let elapsed = clock_ns()? - start;
        let memory = fields(Path::new(&format!("/proc/{pid}/smaps_rollup")))?;
        wakeups.push((after.voluntary - before.voluntary) as f64 * NS_PER_SECOND / elapsed as f64);
        pss.push(memory.get("Pss").copied().ok_or("no Pss in smaps_rollup")? as f64);
    }

    finish(&mut session, ctx)?;

    Ok(vec![("Idle wakeups".into(), wakeups), ("PSS".into(), pss)])
}

/// Kill the process group of a bench child and reap it.
fn stop(mut client: Kid) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", client.pid())])
        .status();
    let _ = client.child.wait();
}

/// Compositor CPU ns per second while a client commits at 120 Hz.
fn cpu_under_client(ctx: &mut Ctx, count: usize, hdr: Hdr) -> Result<Results> {
    let mut opts = Opts::new(0);
    opts.hdr = hdr != Hdr::Off;
    let mut session = Session::start(ctx, opts)?;
    let bench = session.bench.clone();
    let frames_arg = ACTIVE_FRAMES.to_string();
    let mut samples = Vec::new();

    for _ in 0..count.min(MAX_RESOURCE_SAMPLES) {
        let io = [Io::Pipe, Io::Pipe, Io::Log];
        let mut client = session.spawn(&bench, &["surface", "gated", &frames_arg], &[], io)?;
        client.receive(Some("enter"), ctx.timeout)?;
        let before = cpu_time(session.wm.pid())?;
        let start = clock_ns()?;
        client.write("start\n")?;
        client.receive(Some(&format!("{ACTIVE_FRAMES} frames")), ACTIVE_TIMEOUT)?;
        let elapsed = clock_ns()? - start;
        let used = cpu_time(session.wm.pid())? - before;
        samples.push(used as f64 * NS_PER_SECOND / elapsed as f64);
        stop(client);
    }

    finish(&mut session, ctx)?;

    Ok(vec![("CPU under 120 Hz client".into(), samples)])
}

pub fn active_cpu(ctx: &mut Ctx, count: usize) -> Result<Results> {
    cpu_under_client(ctx, count, Hdr::Off)
}

pub fn active_cpu_hdr(ctx: &mut Ctx, count: usize) -> Result<Results> {
    cpu_under_client(ctx, count, Hdr::Sdr)
}

/// Super+Tab latencies; cold re-renders the background content before each change.
fn layout_frames(ctx: &mut Ctx, count: usize, cold: bool) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;
    let timeout = ctx.timeout;
    let bench = session.bench.clone();
    let missing = |name: &str, session: &Session| !session.env.iter().any(|(k, _)| k == name);
    let mut extra = Vec::new();

    for (name, value) in [
        ("WM_BENCH_CONTENT", "terminal"),
        ("WM_BENCH_DAMAGE", "line"),
    ] {
        if missing(name, &session) {
            extra.push((name.to_owned(), value.to_owned()));
        }
    }

    let mut background = session.spawn(
        &bench,
        &["surface", "step"],
        &extra,
        [Io::Pipe, Io::Pipe, Io::Log],
    )?;
    background.receive(Some("shown"), timeout)?;
    let browser = Surface {
        content: Some("browser"),
        ..Surface::default()
    };

    session.surface(timeout, browser)?;
    let mut starts = Vec::new();

    for _ in 0..count + WARMUP {
        if cold {
            background.write("next\n")?;
            background.receive(Some("shown"), timeout)?;
        }

        let io = [Io::Null, Io::Pipe, Io::Log];
        let mut key = session.spawn(&bench, &["key", "Super+Tab"], &[], io)?;
        let line = key.receive(None, timeout)?;
        starts.push(line.parse().map_err(|_| format!("key stamp {line:?}"))?);

        if !key.child.wait().map_err(|e| e.to_string())?.success() {
            return Err("layout injection failed".into());
        }
    }

    let trace = finish(&mut session, ctx)?;

    frames(&trace, &starts, None)
}

pub fn layout(ctx: &mut Ctx, count: usize) -> Result<Results> {
    Ok(vec![
        ("Layout change".into(), layout_frames(ctx, count, false)?),
        (
            "Layout change (new content)".into(),
            layout_frames(ctx, count, true)?,
        ),
    ])
}
