//! Output-local workloads in a two-output headless session (port of bench_multimonitor.py).

use super::launch::{Io, Opts};
use super::lines::Kid;
use super::logtail::{LogTail, compositor_log};
use super::pointer::{PointerClient, parse_size};
use super::resources::Edge;
use super::session::{Session, TraceEvent, WARMUP};
use super::trace::{clock_ns, first_event_stamp, frames};
use super::{Ctx, Results};
use crate::common::Result;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

const SECOND: &str = "output WM-2 {\n scale = 1.5\n";
const FRAME_60HZ: Duration = Duration::from_nanos(1_000_000_000 / 60);
const RELOAD_TIMEOUT: Duration = Duration::from_secs(10);
const MIXED: (f64, f64) = (1920.0, 1080.0);

/// The mode of the second output differs when `WM_MULTIMONITOR_MIXED` is set.
fn mixed() -> bool {
    std::env::var_os("WM_MULTIMONITOR_MIXED").is_some_and(|value| !value.is_empty())
}

fn quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);

    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}

/// Run `work` in a session of two outputs; returns what it returns.
fn outputs<T>(
    ctx: &mut Ctx,
    dump: Option<&Path>,
    work: impl FnOnce(&mut Ctx, &Path, &str) -> Result<T>,
) -> Result<T> {
    let config = PathBuf::from(
        ctx.var("WM_BENCH_CONFIG")
            .ok_or("WM_BENCH_CONFIG is not set")?,
    );
    let mut secondary = SECOND.to_owned();

    if mixed() {
        secondary.push_str(" mode = 1920x1080@60\n");
    }

    fs::write(&config, format!("{secondary}}}\n")).map_err(|e| e.to_string())?;
    let launcher = config.with_extension("launch");
    let wm = ctx
        .var("WM_BENCH_WM")
        .map_or_else(|| ctx.exe.with_file_name("wm"), PathBuf::from);
    let mut words = vec![wm.display().to_string(), "--outputs".into(), "2".into()];

    if let Some(dump) = dump {
        words.extend(["--dump".to_owned(), dump.display().to_string()]);
    }

    let command: Vec<String> = words.iter().map(|word| quote(word)).collect();
    fs::write(
        &launcher,
        format!("#!/bin/sh\nexec {} \"$@\"\n", command.join(" ")),
    )
    .map_err(|e| e.to_string())?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let name = launcher.display().to_string();

    ctx.scoped(&[("WM_BENCH_WM", &name)], |ctx| {
        work(ctx, &config, &secondary)
    })
}

fn session(ctx: &mut Ctx, trace: usize) -> Result<Session> {
    let mut opts = Opts::new(trace);
    opts.wallpaper = false;

    Session::start(ctx, opts)
}

fn finish(session: &mut Session, ctx: &mut Ctx) -> Result<Vec<TraceEvent>> {
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))
}

fn commits(session: &mut Session) -> Result<Kid> {
    let bench = session.bench.clone();
    let env = [
        ("WM_BENCH_DAMAGE".to_owned(), "line".to_owned()),
        ("WM_BENCH_CONTENT".to_owned(), "terminal".to_owned()),
    ];

    session.spawn(
        &bench,
        &["surface", "commits"],
        &env,
        [Io::Null, Io::Pipe, Io::Log],
    )
}

fn commit_stamp(line: &str) -> Option<i64> {
    let mut words = line.split_whitespace();

    (words.next() == Some("commit")).then(|| words.next()?.parse().ok())?
}

fn next_commit(client: &Kid, timeout: Duration) -> Result<i64> {
    loop {
        let line = client.receive(None, timeout)?;

        if let Some(stamp) = commit_stamp(&line) {
            return Ok(stamp);
        }
    }
}

/// Commit gaps of every client after the warmup, all clients read concurrently.
fn gaps(
    ctx: &mut Ctx,
    session: &Session,
    mut clients: Vec<Kid>,
    count: usize,
) -> Result<Vec<Vec<f64>>> {
    let timeout = ctx.timeout;
    let mut previous = Vec::new();

    for client in &clients {
        previous.push(next_commit(client, timeout)?);
    }

    let (sender, receiver) = mpsc::channel();

    for (slot, client) in clients.iter_mut().enumerate() {
        let lines = client.out.take().ok_or("commit client has no output")?;
        let sender = sender.clone();
        std::thread::spawn(move || {
            while let Ok(line) = lines.next(timeout, "output cadence") {
                if let Some(stamp) = commit_stamp(&line)
                    && sender.send((slot, stamp)).is_err()
                {
                    return;
                }
            }
        });
    }

    drop(sender);
    let mut samples = vec![Vec::new(); clients.len()];
    let mut seen = vec![0; clients.len()];
    let mut measuring = false;

    while samples.iter().any(|row| row.len() < count) {
        let (slot, stamp) = receiver
            .recv_timeout(timeout)
            .map_err(|_| "waiting for output cadence".to_owned())?;

        if measuring && samples[slot].len() < count {
            samples[slot].push((stamp - previous[slot]) as f64);
        }

        previous[slot] = stamp;
        seen[slot] += 1;

        if !measuring && seen.iter().all(|n| *n >= WARMUP) {
            ctx.observe(session.wm.pid(), Edge::Start)?;
            measuring = true;
        }
    }

    Ok(samples)
}

pub fn cadence(ctx: &mut Ctx, count: usize) -> Result<Results> {
    outputs(ctx, None, |ctx, _, _| {
        let mut session = session(ctx, 0)?;
        let primary = commits(&mut session)?;
        next_commit(&primary, ctx.timeout)?;
        session.send("Super+2")?;
        let secondary = commits(&mut session)?;
        let mut rows = gaps(ctx, &session, vec![primary, secondary], count)?;
        finish(&mut session, ctx)?;
        let second = rows.pop().unwrap_or_default();
        let first = rows.pop().unwrap_or_default();

        Ok(vec![
            ("Mixed cadence WM-1".to_owned(), first),
            ("Mixed cadence WM-2".to_owned(), second),
        ])
    })
}

pub fn single_busy(ctx: &mut Ctx, count: usize) -> Result<Results> {
    outputs(ctx, None, |ctx, _, _| {
        let mut session = session(ctx, 0)?;
        let client = commits(&mut session)?;
        let mut rows = gaps(ctx, &session, vec![client], count)?;
        finish(&mut session, ctx)?;

        Ok(vec![(
            "WM-1 cadence with WM-2 idle".to_owned(),
            rows.remove(0),
        )])
    })
}

pub fn drag(ctx: &mut Ctx, count: usize) -> Result<Results> {
    outputs(ctx, None, |ctx, _, _| {
        let mut session = session(ctx, count + WARMUP)?;
        let (width, height) = parse_size(&ctx.size)?;
        let bench = session.bench.clone();
        let window = session.spawn(
            &bench,
            &["surface", "ready-keys"],
            &[],
            [Io::Null, Io::Pipe, Io::Log],
        )?;
        window.receive(Some("shown"), ctx.timeout)?;
        session.send("Super+t")?;

        let (second_width, second_height) = if mixed() {
            MIXED
        } else {
            (width as f64, height as f64)
        };
        let combined = width + (second_width / 1.5).round() as i64;
        session.set_env("WM_BENCH_SIZE", &format!("{combined}x{height}"));
        let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
        let y = height.min((second_height / 1.5).round() as i64) / 2;
        pointer.command(&format!("drag left {} {}", width / 2, height / 2))?;
        let mut starts = Vec::new();

        for index in 0..count + WARMUP {
            // Pace the input source at 60 Hz so every motion can produce a frame.
            sleep(FRAME_60HZ);
            let x = width + if index % 2 == 1 { 120 } else { -120 };
            starts.push(pointer.command(&format!("move {x} {y}"))?);
        }

        sleep(FRAME_60HZ);
        let end = pointer.command("button left up")?;
        let trace = finish(&mut session, ctx)?;
        let samples = frames(&trace, &starts, Some(end))?;

        Ok(vec![("Cross-output drag motion/frame".to_owned(), samples)])
    })
}

/// Edit the config, wait for the reload and for a dumped frame.
fn reload(config: &Path, source: &str, lines: &mut LogTail, pid: u32, dump: &Path) -> Result<()> {
    let edited = config.with_extension("edit");
    fs::write(&edited, source).map_err(|e| e.to_string())?;
    let end = Instant::now() + RELOAD_TIMEOUT;
    fs::rename(&edited, config).map_err(|e| e.to_string())?;
    let line = lines.until(
        &["configuration reload finished"],
        RELOAD_TIMEOUT,
        "output reload",
    )?;

    if !String::from_utf8_lossy(&line).contains("result=\"ok\"") {
        return Err("output reload did not succeed".into());
    }

    // The compositor renames a finished dump into place (a new inode); the old file stays so
    // that the compositor pays the cost of replacing it, as with the Python driver.
    let before = fs::metadata(dump).map(|meta| meta.ino()).ok();
    Command::new("kill")
        .args(["-USR1", &pid.to_string()])
        .status()
        .map_err(|e| e.to_string())?;

    loop {
        let now = fs::metadata(dump).map(|meta| meta.ino()).ok();

        if now.is_some() && now != before {
            return fs::read(dump).map(drop).map_err(|e| e.to_string());
        }

        if Instant::now() > end {
            return Err("timed out waiting for the frame dump".into());
        }

        sleep(Duration::from_micros(200));
    }
}

/// Scenario of a multimonitor row (the name `drag` also exists in the single-output area).
pub fn lookup(name: &str) -> Option<super::Scenario> {
    match name {
        "cadence" => Some(cadence),
        "single_busy" => Some(single_busy),
        "drag" => Some(drag),
        "replug" => Some(replug),
        _ => None,
    }
}

pub fn replug(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let config = PathBuf::from(
        ctx.var("WM_BENCH_CONFIG")
            .ok_or("WM_BENCH_CONFIG is not set")?,
    );
    let dump = config.with_extension("ppm");

    outputs(ctx, Some(&dump), |ctx, config, secondary| {
        let mut session = session(ctx, count + WARMUP)?;
        let state = session.env.iter().find(|(k, _)| k == "XDG_STATE_HOME");
        let state = state
            .map(|(_, v)| v.clone())
            .ok_or("session has no XDG_STATE_HOME")?;
        let mut lines = LogTail::open(compositor_log(&state));
        let pid = session.wm.pid();
        let mut starts = Vec::new();

        for index in 0..count + WARMUP {
            let off = format!("{secondary} enabled = no\n}}\n");
            reload(config, &off, &mut lines, pid, &dump)?;
            let start = clock_ns()?;
            reload(config, &format!("{secondary}}}\n"), &mut lines, pid, &dump)?;

            if index >= WARMUP {
                starts.push(start);
            }
        }

        let trace = finish(&mut session, ctx)?;
        let last = trace.last().map_or(0, |event| event.stamp) + 1;
        let mut samples = Vec::new();

        for (index, start) in starts.iter().enumerate() {
            let end = starts.get(index + 1).copied().unwrap_or(last);
            let added = first_event_stamp(&trace, "output-added", *start, Some(end), false)?;
            let frame = first_event_stamp(&trace, "frame", added, Some(end), false)?;
            samples.push((frame - start) as f64);
        }

        Ok(vec![("Output replug/first frame".to_owned(), samples)])
    })
}
