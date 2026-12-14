//! Idle windows of the desktop processes and of the wallpaper slideshow (port of
//! bench_energy_idle.py): the rows are the companions' scheduler counters.

use super::energy::wait_until;
use super::idle_services::{Peers, desktop, greeter, services};
use super::launch::{Io, Opts};
use super::resources::{Edge, Window};
use super::session::Session;
use super::{Ctx, Results};
use crate::common::Result;
use std::time::{Duration, Instant};

const SETTLE: Duration = Duration::from_millis(250);
const IDLE: Duration = Duration::from_secs(2);
const SLIDESHOW: Duration = Duration::from_millis(3500);

/// Sample a named process; a start edge opens a fresh window for the name.
fn observe_named(ctx: &mut Ctx, name: &str, pid: u32, edge: Edge) -> Result<()> {
    let Some(window) = ctx.window.as_mut() else {
        return Ok(());
    };

    if edge == Edge::Start {
        window.companions.retain(|(known, _)| known != name);
        window
            .companions
            .push((name.to_owned(), Window::new(false)));
    }

    match window
        .companions
        .iter_mut()
        .find(|(known, _)| known == name)
    {
        Some((_, companion)) => companion.sample(pid, edge, true),
        None => Err(format!("no idle window for {name}")),
    }
}

/// Let the processes settle, then measure `length` of idle time for each.
fn idle_window(ctx: &mut Ctx, processes: &Peers, length: Duration) -> Result<()> {
    wait_until(Instant::now() + SETTLE);

    for (name, pid) in processes {
        observe_named(ctx, name, *pid, Edge::Start)?;
    }

    wait_until(Instant::now() + length);

    for (name, pid) in processes {
        observe_named(ctx, name, *pid, Edge::End)?;
    }

    Ok(())
}

fn session(ctx: &mut Ctx) -> Result<Session> {
    let mut opts = Opts::new(0);
    opts.wallpaper = false;

    Session::start(ctx, opts)
}

/// Rank idle desktop processes by scheduler runtime and voluntary switches.
pub fn idle_desktop(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = session(ctx)?;
    let mut keep = Vec::new();
    let (env, bus, mut processes) = services(ctx, &mut session, &mut keep)?;
    processes.extend(desktop(ctx, &mut session, &mut keep, &env, &bus)?);
    let (greeter_pid, _greetd) = greeter(ctx, &mut session, &mut keep)?;
    processes.push(("greeter".to_owned(), greeter_pid));
    idle_window(ctx, &processes, IDLE)?;
    let bench = session.bench.with_file_name("lock");
    let lock = session.spawn(&bench, &[] as &[&str], &[], [Io::Null, Io::Pipe, Io::Log])?;
    lock.receive(Some("drawn"), ctx.timeout)?;
    idle_window(ctx, &vec![("lock".to_owned(), lock.pid())], IDLE)?;

    Ok(Vec::new())
}

/// A slideshow wallpaper that changes slides every three seconds.
pub fn idle_slideshow(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = session(ctx)?;
    let slides = session.path.join("slides");
    super::wallpaper::slides(ctx, &ctx.exe, &slides, |error| {
        format!("{}: {error}", ctx.exe.display())
    })?;
    let slides = slides.display().to_string();
    let program = ctx.exe.with_file_name("wallpaper");
    let args = [
        "-i",
        &slides,
        "--order",
        "sorted",
        "--interval",
        "3s",
        "--transition",
        "fade",
        "--duration",
        "0ms",
    ];
    let debug = [("WAYLAND_DEBUG".to_owned(), "client".to_owned())];
    let mut wallpaper = session.spawn(&program, &args, &debug, [Io::Null, Io::Log, Io::Pipe])?;
    session.wait_layer(&mut wallpaper)?;
    let peers = vec![("slideshow".to_owned(), wallpaper.pid())];
    idle_window(ctx, &peers, SLIDESHOW)?;
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok(Vec::new())
}
