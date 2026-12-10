//! Startup, idle and active resource measurement of the compositor (port of driver_resources.py).

use super::procs::{Groups, descendants, window};
use super::{finish_session, num, wm_error};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::Ctx;
use crate::stage::launch::{Io, Opts};
use crate::stage::lines::Kid;
use crate::stage::pointer::Surface;
use crate::stage::report::{obj, stats};
use crate::stage::session::{Session, WORKERS};
use regex_lite::Regex;
use std::fs;
use std::thread::sleep;
use std::time::Duration;

const STARTUP_SAMPLES: usize = 20;
const IDLE_WINDOW: Duration = Duration::from_secs(30);
const ACTIVE_FRAMES: &str = "512 frames";
const ACTIVE_TIMEOUT: Duration = Duration::from_secs(12);
const DEFAULT_TICKS: usize = 100;

/// Block until the terminal client receives its first frame-callback `done`.
pub fn wait_for_first_presentation(client: &Kid, timeout: Duration) -> Result<()> {
    let request = Regex::new(r"\.frame\(new id wl_callback[#@](\d+)").map_err(|e| e.to_string())?;
    let mut callback = None;

    loop {
        let line = client.receive(None, timeout)?;

        if let (None, Some(found)) = (&callback, request.captures(&line)) {
            callback = Some(found[1].to_owned());
        }

        if let Some(id) = &callback {
            let done = format!("wl_callback#{id}.done");
            let done_at = format!("wl_callback@{id}.done");

            if line.contains(&done) || line.contains(&done_at) {
                return Ok(());
            }
        }
    }
}

/// Scheduler clock ticks per second (`getconf CLK_TCK`).
fn clock_ticks() -> usize {
    std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()
        .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse().ok())
        .unwrap_or(DEFAULT_TICKS)
}

/// Startup times, idle and active counter windows, and artifact sizes.
pub fn resources(ctx: &mut Ctx) -> Result<Json> {
    let mut starts = Vec::new();

    for _ in 0..STARTUP_SAMPLES {
        let mut session = Session::start(ctx, Opts::new(0))?;
        starts.push(session.startup_ns as f64);
        finish_session(ctx, &mut session)?;
    }

    let mut session = Session::start(ctx, Opts::new(0))?;
    let outcome = measure(ctx, &mut session);
    let (idle, active) = outcome.map_err(|e| wm_error(&session, e))?;
    let size = |name: &str| fs::metadata(session.bench.with_file_name(name)).map(|m| m.len());
    let sizes = obj(vec![
        (
            "wm",
            Json::Num(size("wm").map_err(|e| e.to_string())? as f64),
        ),
        (
            "wm-bench",
            Json::Num(size("wm-bench").map_err(|e| e.to_string())? as f64),
        ),
    ]);

    Ok(obj(vec![
        ("startup_ns", stats(&starts)),
        ("first_start_ns", Json::Num(starts[0])),
        ("idle", idle),
        ("active", active),
        ("clock_ticks_per_second", num(clock_ticks())),
        ("workers", num(WORKERS)),
        ("animated_surfaces", num(1)),
        ("artifact_bytes", sizes),
    ]))
}

/// The idle window with a terminal client, then the active window with an animated surface.
fn measure(ctx: &mut Ctx, session: &mut Session) -> Result<(Json, Json)> {
    let terminal = session.path.join("terminal");
    // No anchor or resize: wait for foot to receive its first presentation callback.
    let env = [("WAYLAND_DEBUG".to_owned(), "client".to_owned())];
    let client = session.spawn(
        &terminal,
        &[] as &[&str],
        &env,
        [Io::Null, Io::Pipe, Io::Merge],
    )?;

    wait_for_first_presentation(&client, ctx.timeout)?;

    let foot = client.pid();
    let mut family = vec![foot];
    family.extend(descendants(foot)?);
    let keyboard = session.keyboard_pid().ok_or("no keyboard stream")?;
    let mut groups: Groups = vec![
        ("wm".to_owned(), vec![session.wm.pid()]),
        (format!("foot+child ({foot})"), family),
        (
            "bench clients".to_owned(),
            vec![keyboard, std::process::id()],
        ),
    ];
    let idle = window(&groups, || {
        sleep(IDLE_WINDOW);
        Ok(())
    })?;
    let mut workers = session.workers()?;
    let progress = Surface {
        animate: true,
        progress: true,
        ..Surface::default()
    };

    let mut load = session.surface(ctx.timeout, progress)?;

    workers.push(load.pid());
    groups[2].1.extend(workers);

    let active = window(&groups, || {
        load.write("start\n")?;
        load.receive(Some(ACTIVE_FRAMES), ACTIVE_TIMEOUT)
            .map(|_| ())
    })?;

    finish_session(ctx, session)?;

    Ok((idle, active))
}
