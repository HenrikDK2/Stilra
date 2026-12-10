//! Input, pointer and window-event workloads (port of desktop.py).

use super::launch::{Io, Opts};
use super::pointer::{MOTION_PERIOD, PointerClient, Surface, parse_size, sweep};
use super::session::{Session, WARMUP};
use super::trace::{clock_ns, first_event_stamp, frames};
use super::{Ctx, Results};
use crate::common::Result;
use std::process::Command;
use std::thread::sleep;

fn finish(session: &mut Session, ctx: &mut Ctx) -> Result<Vec<super::session::TraceEvent>> {
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))
}

fn number(line: &str, expected: &str) -> Result<i64> {
    let mut parts = line.split_whitespace();

    if parts.next() != Some(expected) {
        return Err(format!("unexpected client line {line:?}"));
    }

    parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| format!("no stamp in {line:?}"))
}

fn dropped(samples: Vec<f64>) -> Vec<f64> {
    samples.into_iter().skip(WARMUP).collect()
}

pub fn keys(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let client = session.spawn(
        &bench,
        &["surface", "keys"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    client.receive(Some("enter"), ctx.timeout)?;
    let mut samples = Vec::new();

    for _ in 0..n + WARMUP {
        let sent = session.send("a")?;
        let line = client.receive(None, ctx.timeout)?;
        samples.push((number(&line, "key")? - sent) as f64);
    }

    finish(&mut session, ctx)?;

    Ok(vec![("Key press".into(), dropped(samples))])
}

/// Pointer motion spans; with a held button, the span ends at the next frame.
fn pointer(ctx: &mut Ctx, n: usize, button: Option<&str>, grab: &str) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(n + WARMUP))?;
    let size = ctx.size.clone();
    let (x, y) = session.grab_target(ctx.timeout, &size, grab)?;
    let mut client = PointerClient::start(&mut session, ctx.timeout)?;

    if let Some(button) = button {
        client.command(&format!("drag {button} {x} {y}"))?;
    }

    let (width, _) = parse_size(&size)?;
    let mut spans = Vec::new();

    for position in sweep(x + 1, width, n + WARMUP) {
        sleep(MOTION_PERIOD);
        let start = client.command(&format!("move {position} {y}"))?;
        spans.push((start, clock_ns()?));
    }

    if let Some(button) = button {
        // Let the last motion's frame happen before the session ends.
        sleep(MOTION_PERIOD * 4);
        client.command(&format!("button {button} up"))?;
    }

    let trace = finish(&mut session, ctx)?;
    let mut out = Vec::new();

    for (start, end) in spans.into_iter().skip(WARMUP) {
        out.push(if button.is_some() {
            (first_event_stamp(&trace, "frame", start, None, true)? - start) as f64
        } else {
            (end - start) as f64
        });
    }

    Ok(out)
}

pub fn motion(ctx: &mut Ctx, n: usize) -> Result<Results> {
    Ok(vec![(
        "Pointer motion".into(),
        pointer(ctx, n, None, "motion")?,
    )])
}

pub fn drag(ctx: &mut Ctx, n: usize) -> Result<Results> {
    Ok(vec![(
        "Float drag".into(),
        pointer(ctx, n, Some("left"), "drag")?,
    )])
}

pub fn drag_over_tile(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let samples = pointer(ctx, n, Some("left"), "drag-over-tile")?;

    Ok(vec![("Float drag over tile".into(), samples)])
}

pub fn resize_visible_edge(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let samples = pointer(ctx, n, Some("right"), "resize-visible-edge")?;

    Ok(vec![("Float resize at visible edge".into(), samples)])
}

pub fn motion_delivery(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let target = session.spawn(
        &bench,
        &["surface", "ready-motion"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    let mut entered = false;

    loop {
        let event = target.receive(None, ctx.timeout)?;

        if event == "shown" {
            break;
        }

        entered |= event == "pointer-enter";
    }

    let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
    let (width, height) = parse_size(&ctx.size)?;
    let (x, y) = (width / 2, height / 2);
    // Enter the tile before timing motions within it.
    pointer.command(&format!("move {x} {y}"))?;

    if !entered {
        target.receive(Some("pointer-enter"), ctx.timeout)?;
    }

    let mut spans = Vec::new();

    for index in 0..n + WARMUP {
        let sent = pointer.command(&format!("move {} {y}", x + 1 + (index as i64 % 2)))?;

        loop {
            let stamp = number(&target.receive(None, ctx.timeout)?, "motion")?;

            if stamp >= sent {
                spans.push((stamp - sent) as f64);
                break;
            }
        }
    }

    finish(&mut session, ctx)?;

    Ok(vec![("Pointer motion delivery".into(), dropped(spans))])
}

pub fn resize(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(n + WARMUP))?;
    let (width, height) = parse_size(&ctx.size)?;
    let (x, y) = (width / 2, height / 2);
    let bench = session.bench.clone();

    let extra = if ctx.var("WM_BENCH_CONTENT").is_some() {
        Vec::new()
    } else {
        vec![("WM_BENCH_CONTENT".to_owned(), "browser".to_owned())]
    };
    let surface = session.spawn(
        &bench,
        &["surface", "resize-frames"],
        &extra,
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
    surface.receive(Some("shown"), ctx.timeout)?;
    pointer.command(&format!("drag right {x} {y}"))?;
    let mut starts = Vec::new();

    // Wait for the resized buffer before sending the next motion or quitting.
    for position in sweep(x - 8, width, n + WARMUP) {
        starts.push(pointer.command(&format!("move {position} {y}"))?);
        surface.receive(Some("shown"), ctx.timeout)?;
    }

    let end = pointer.command("button right up")?;
    let trace = finish(&mut session, ctx)?;

    Ok(vec![(
        "Float resize".into(),
        frames(&trace, &starts, Some(end))?,
    )])
}

pub fn workspace(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(n + WARMUP))?;
    let timeout = ctx.timeout;
    let first = session.surface(timeout, Surface::default())?;
    session.send("Super+2")?;
    first.receive(Some("leave"), timeout)?;
    let second = session.surface(timeout, Surface::default())?;
    let mut starts = Vec::new();

    for index in 0..n + WARMUP {
        let (client, key) = if index % 2 == 1 {
            (&second, "Super+2")
        } else {
            (&first, "Super+1")
        };
        starts.push(session.send(key)?);
        client.receive(Some("enter"), timeout)?;
    }

    let trace = finish(&mut session, ctx)?;

    Ok(vec![(
        "Workspace switch".into(),
        frames(&trace, &starts, None)?,
    )])
}

pub fn lifecycle(ctx: &mut Ctx, n: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(n + WARMUP))?;
    let timeout = ctx.timeout;
    let anchor = session.surface(timeout, Surface::default())?;
    let (mut map_done, mut unmap_starts) = (Vec::new(), Vec::new());

    for _ in 0..n + WARMUP {
        let mut client = session.surface(timeout, Surface::default())?;
        anchor.receive(Some("leave"), timeout)?;
        unmap_starts.push(clock_ns()?);
        let _ = Command::new("kill")
            .args(["-TERM", &client.pid().to_string()])
            .status();
        client.child.wait().map_err(|e| e.to_string())?;
        anchor.receive(Some("enter"), timeout)?;
        map_done.push(clock_ns()?);
    }

    let trace = finish(&mut session, ctx)?;
    let (mut mapped, mut unmapped) = (Vec::new(), Vec::new());

    for index in WARMUP..map_done.len() {
        let unmap_start = unmap_starts[index];
        let begin =
            first_event_stamp(&trace, "map", map_done[index - 1], Some(unmap_start), false)?;
        let frame = first_event_stamp(&trace, "frame", begin, Some(unmap_start), false)?;
        let unmap = first_event_stamp(&trace, "frame", unmap_start, Some(map_done[index]), true)?;
        mapped.push((frame - begin) as f64);
        unmapped.push((unmap - unmap_start) as f64);
    }

    Ok(vec![
        ("Window map".into(), mapped),
        ("Window unmap".into(), unmapped),
    ])
}
