//! Short fixed-rate light-load windows for process energy counters (port of bench_energy.py).

use super::launch::{Io, Opts};
use super::logtail::{LogTail, compositor_log};
use super::pointer::{PointerClient, parse_size};
use super::resources::Edge;
use super::session::Session;
use super::{Ctx, Results};
use crate::common::Result;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

const DURATION: Duration = Duration::from_millis(1200);
const FOOT: [&str; 3] = ["-o", "cursor.blink=yes", "/bin/sh"];

/// Sleep until `deadline`: the workload clock, readiness is measured by client events.
pub fn wait_until(deadline: Instant) {
    sleep(deadline.saturating_duration_since(Instant::now()));
}

/// Run `action(index)` at `hz` for the window length.
fn rate(hz: u32, mut action: impl FnMut(usize) -> Result<()>) -> Result<()> {
    let start = Instant::now();
    let count = (DURATION.as_secs_f64() * f64::from(hz)).round() as usize;

    for index in 0..count {
        wait_until(start + Duration::from_secs_f64(index as f64 / f64::from(hz)));
        action(index)?;
    }

    wait_until(start + DURATION);

    Ok(())
}

fn light(label: &str) -> Result<Results> {
    Ok(vec![(label.to_owned(), Vec::new())])
}

/// Open the measured window, run `operation`, end the session.
fn resource_window(
    ctx: &mut Ctx,
    session: &mut Session,
    operation: impl FnOnce(&mut Session) -> Result<()>,
) -> Result<()> {
    ctx.observe(session.wm.pid(), Edge::Start)?;
    operation(session)?;
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok(())
}

pub fn cursor(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let target = session.spawn(
        &bench,
        &["surface", "ready-motion"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    target.receive(Some("shown"), ctx.timeout)?;
    let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
    let (width, height) = parse_size(&ctx.size)?;
    let (x, y) = (width / 2, height / 2);
    pointer.command(&format!("move {x} {y}"))?;

    resource_window(ctx, &mut session, |_| {
        rate(60, |index| {
            pointer.command(&format!("move {} {y}", x + (index % 16) as i64))?;

            Ok(())
        })
    })?;

    light("Light load: cursor at 60 Hz")
}

pub fn video(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let environment = [
        ("WM_BENCH_CONTENT".to_owned(), "video".to_owned()),
        ("WM_BENCH_DAMAGE".to_owned(), "full".to_owned()),
    ];
    let mut client = session.spawn(
        &bench,
        &["surface", "step"],
        &environment,
        [Io::Pipe, Io::Pipe, Io::Log],
    )?;
    client.receive(Some("shown"), ctx.timeout)?;
    let timeout = ctx.timeout;

    resource_window(ctx, &mut session, |_| {
        rate(30, |_| {
            client.write("next\n")?;
            client.receive(Some("shown"), timeout)?;

            Ok(())
        })
    })?;

    light("Light load: video at 30 fps")
}

fn terminal(ctx: &mut Ctx, operation: impl FnOnce(&mut Session) -> Result<()>) -> Result<()> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let state = session
        .env
        .iter()
        .find(|(name, _)| name == "XDG_STATE_HOME")
        .map(|(_, value)| value.clone())
        .ok_or("session has no XDG_STATE_HOME")?;
    let mut log = LogTail::open(compositor_log(&state));
    session.spawn(Path::new("foot"), &FOOT, &[], [Io::Null, Io::Log, Io::Log])?;
    log.until(
        &["app_id=Some(\"foot\")", "first map"],
        ctx.timeout,
        "foot first map",
    )?;

    resource_window(ctx, &mut session, operation)
}

pub fn blink(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    terminal(ctx, |_| {
        sleep(DURATION);

        Ok(())
    })?;

    light("Light load: blinking foot")
}

pub fn typing(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    terminal(ctx, |session| {
        rate(8, |index| {
            let key = ["a", "s", "d", "f"][index % 4];
            session.send(key)?;

            Ok(())
        })
    })?;

    light("Light load: typing in foot")
}
