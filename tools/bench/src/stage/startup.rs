//! Real app launches in private headless sessions, cold and warm cache (port of bench_startup.py).

use super::kids::wait_exit;
use super::launch::{Io, Opts};
use super::runner::tempdir;
use super::session::Session;
use super::startup_app::{application, env_value};
use super::startup_log::{Deadline, LogTail, first_surface};
use super::startup_panel::{lock_sample, panel_sample};
use super::trace::clock_ns;
use super::xrun::{XRun, following, trace_times};
use super::{Ctx, Results};
use crate::common::Result;
use std::fs;
use std::path::Path;
use std::time::Duration;

const APP_DEADLINE: Duration = Duration::from_secs(20);
const POPUP_MARKER: &str = "popup-frame-ready";
const DRAWER_MARKER: &str = "drawer-glass";

/// (label, command, role pattern of the first surface); no command means the Print key.
const APPLICATIONS: [(&str, &[&str], &str); 9] = [
    ("Files", &["files"], r#"app_id=Some\("files"\)"#),
    (
        "OSD power menu",
        &["osd", "power"],
        r#"namespace="osd-power""#,
    ),
    (
        "foot",
        &["foot", "-o", "cursor.blink=no", "cat"],
        r#"app_id=Some\("foot"\)"#,
    ),
    (
        "Alacritty",
        &["alacritty", "-e", "cat"],
        r#"app_id=Some\("Alacritty"\)"#,
    ),
    (
        "GTK",
        &["zenity", "--entry", "--text=Startup"],
        r#"app_id=Some\("[^"]*zenity"#,
    ),
    (
        "Qt",
        &["kdialog", "--inputbox", "Startup"],
        r#"app_id=Some\("[^"]*kdialog"#,
    ),
    (
        "Firefox",
        &["firefox", "--offline", "--no-remote"],
        r#"app_id=Some\("[^"]*firefox"#,
    ),
    ("Seek", &["stilra-seek"], r#"namespace="stilra-seek""#),
    ("screenshot editor", &[], r#"namespace="screenshot""#),
];

fn push(results: &mut Results, name: String, value: f64) {
    match results.iter_mut().find(|(known, _)| *known == name) {
        Some((_, values)) => values.push(value),
        None => results.push((name, vec![value])),
    }
}

/// Run `measure` once to fill the cache, then `count` times each for a cold and a warm cache.
fn cache_samples(
    ctx: &mut Ctx,
    results: &mut Results,
    label: &str,
    stages: &[&str],
    count: usize,
    measure: &mut dyn FnMut(&mut Ctx) -> Result<Vec<f64>>,
) -> Result<()> {
    let directory = tempdir("wm-app-cache")?;
    let outcome = (|| {
        ctx.cache = Some(directory.clone());
        measure(ctx)?;

        for (mode, cache) in [("Cold", None), ("Warm", Some(directory.clone()))] {
            ctx.cache = cache;

            for _ in 0..count {
                let durations = measure(ctx)?;

                if durations.len() != stages.len() {
                    return Err(format!("{label}: {} stages measured", durations.len()));
                }

                for (stage, duration) in stages.iter().zip(durations) {
                    push(results, format!("{mode} {label} to {stage}"), duration);
                }
            }
        }

        Ok(())
    })();
    ctx.cache = None;
    let _ = fs::remove_dir_all(&directory);

    outcome
}

/// Start the client that acknowledges the compositor's first callback.
fn callback(session: &mut Session, ctx: &Ctx) -> Result<super::lines::Kid> {
    let bench = session.bench.clone();
    let client = session.spawn(
        &bench,
        &["surface", "ready-keys"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    client.receive(Some("shown"), ctx.timeout)?;

    Ok(client)
}

/// Connect, first commit, first map and first compositor frame of one launch, from its start.
fn launch_sample(ctx: &mut Ctx, command: &[&str], role: &str, label: &str) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(1))?;
    let _callback = callback(&mut session, ctx)?;
    let mut log =
        LogTail::new(Path::new(&env_value(&session, "XDG_STATE_HOME")?).join("stilra/logs/wm.log"));
    let deadline = Deadline::new(APP_DEADLINE, &format!("{label} startup"));

    let (start, _app) = if command.is_empty() {
        (session.send("Print")?, None)
    } else {
        let (program, args, env) = application(&session, command)?;
        let start = clock_ns()?;
        let kid = session.spawn(&program, &args, &env, [Io::Pipe, Io::Log, Io::Log])?;

        (start, Some(kid))
    };

    let (connect, commit, mapped) = first_surface(&mut log, role, start, &deadline)?;
    let mut capture = session.spawn(
        Path::new("grim"),
        &["-g", "0,0 1x1", "-"],
        &[],
        [Io::Null, Io::Null, Io::Log],
    )?;

    if !wait_exit(&mut capture, ctx.timeout)?.success() {
        return Err(format!("{label} frame capture failed"));
    }

    if command.is_empty() {
        session.send("Escape")?;
    }

    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
    let frame = trace
        .iter()
        .find(|event| event.name == "frame" && event.stamp >= mapped)
        .ok_or("no compositor frame after the first map")?;
    let from = |at: i64| (at - start) as f64;

    Ok(vec![
        from(connect),
        from(commit),
        from(mapped),
        from(frame.stamp),
    ])
}

fn xwayland_sample(ctx: &mut Ctx) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(1))?;
    let _first = callback(&mut session, ctx)?;
    let run = XRun::new(&session)?;
    let start = clock_ns()?;
    let (_client, connect) = run.client(&mut session, "keys", 0)?;
    let _second = callback(&mut session, ctx)?;
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
    let times = trace_times(&trace);
    let request = following(&times, "x_map_request", connect)?;
    let mapped = following(&times, "map", request)?;
    let frame = following(&times, "frame", mapped)?;
    let from = |at: i64| (at - start) as f64;

    Ok(vec![
        from(connect),
        from(request),
        from(mapped),
        from(frame),
    ])
}

/// Split fresh process startup at socket readiness and the first client callback.
pub fn startup_timeline(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut results = Vec::new();
    let stages = [
        "socket ready",
        "first compositor frame",
        "first client callback",
    ];
    let mut sample = |ctx: &mut Ctx| -> Result<Vec<f64>> {
        let mut session = Session::start(ctx, Opts::new(1))?;
        let _client = callback(&mut session, ctx)?;
        let acknowledged = clock_ns()? - session.started_ns;
        let ready = session.startup_ns as f64;
        let trace = session
            .finish(ctx)
            .map_err(|e| format!("{e}\n{}", session.log_tail()))?;
        let first = trace
            .iter()
            .find(|event| event.name == "frame")
            .ok_or("no compositor frame in the startup trace")?;

        Ok(vec![
            ready,
            (first.stamp - session.started_ns) as f64,
            acknowledged as f64,
        ])
    };

    cache_samples(ctx, &mut results, "startup", &stages, count, &mut sample)?;

    Ok(results)
}

pub fn app_startup(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut results = Vec::new();
    let stages = [
        "Wayland connect",
        "first commit",
        "first map",
        "first compositor frame",
    ];

    for (label, command, role) in APPLICATIONS {
        let mut sample = |ctx: &mut Ctx| launch_sample(ctx, command, role, label);
        cache_samples(ctx, &mut results, label, &stages, count, &mut sample)?;
    }

    let x11 = [
        "X11 connect",
        "X11 MapRequest",
        "first map",
        "first compositor frame",
    ];
    cache_samples(
        ctx,
        &mut results,
        "XWayland",
        &x11,
        count,
        &mut xwayland_sample,
    )?;
    let mut tooltip = |ctx: &mut Ctx| panel_sample(ctx, None, POPUP_MARKER);
    let callback_stage = ["first client callback"];
    cache_samples(
        ctx,
        &mut results,
        "panel tooltip",
        &callback_stage,
        count,
        &mut tooltip,
    )?;
    let drawn = ["first draw acknowledgment"];
    cache_samples(
        ctx,
        &mut results,
        "lock screen",
        &drawn,
        count,
        &mut lock_sample,
    )?;

    Ok(results)
}

pub fn panel_startup(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut results = Vec::new();
    let stage = ["first client callback"];
    let mut calendar = |ctx: &mut Ctx| panel_sample(ctx, Some("Super+n"), POPUP_MARKER);
    cache_samples(
        ctx,
        &mut results,
        "panel calendar",
        &stage,
        count,
        &mut calendar,
    )?;
    let mut dashboard = |ctx: &mut Ctx| panel_sample(ctx, Some("Super+s"), DRAWER_MARKER);
    cache_samples(
        ctx,
        &mut results,
        "panel dashboard",
        &stage,
        count,
        &mut dashboard,
    )?;

    Ok(results)
}

/// The greeter-to-desktop timeline needs the greetd, D-Bus and PipeWire fixtures that lived in
/// `scripts/journey`; they were removed with the Python journeys, so the Python row fails to
/// import at the base too. Left for a port onto the Rust journey harness.
pub fn desktop_startup(_ctx: &mut Ctx, _count: usize) -> Result<Results> {
    Err(
        "desktop_startup: its greetd, D-Bus and PipeWire fixtures (scripts/journey) are gone; \
         the Python row cannot import them either"
            .into(),
    )
}
