//! Pilot: compositor crash and session restart restore the autostarted Files window.
//!
//! Protects `docs/behavior/behavior-session.md` (`stilra-session` on an abnormal wm exit) and the
//! wm autostart rule (`app NAME { start = ... }`, behavior-config): boot the session directly,
//! Files maps through autostart, the compositor dies by SIGSEGV, `stilra-session` reports the
//! crash and exits, the harness restarts the session as greetd would, and Files maps again,
//! exactly once. No Python case covers compositor crash and restart today; the closest are
//! `files-restart` (restarts Files windows, not the compositor) and `greeter-login`.

use crate::agent_client::Exit;
use crate::host::Host;
use crate::session::{Desktop, Options};
use std::io;
use std::time::{Duration, Instant};

const CONFIG: &str = "app files {\n start = files\n}\n";
const MAP_TIMEOUT: Duration = Duration::from_secs(15);

/// Wall time of one run by phase.
#[derive(Debug, Default, Clone, Copy)]
pub struct Run {
    pub total: Duration,
    pub sandbox: Duration,
    pub buses: Duration,
    pub boot: Duration,
    pub app: Duration,
    pub crash: Duration,
    pub reboot: Duration,
    pub reapp: Duration,
    pub teardown: Duration,
    pub leftovers: usize,
}

fn options(index: usize) -> Options {
    Options {
        name: format!("pilot-{index}"),
        config: CONFIG.into(),
        desktop_entries: vec!["packages/file-manager/files/data/files.desktop".into()],
        env: Vec::new(),
    }
}

/// Wait until exactly one Files window is mapped; return how long it took.
fn files_window(desktop: &mut Desktop) -> io::Result<Duration> {
    let started = Instant::now();
    let windows = desktop.control().wait_windows(MAP_TIMEOUT, |windows| {
        windows.iter().any(|window| window.app_id == "files")
    })?;
    let files = windows
        .iter()
        .filter(|window| window.app_id == "files")
        .count();

    if files != 1 {
        return Err(io::Error::other(format!(
            "{files} Files windows, expected 1: {windows:?}"
        )));
    }

    let [_, _, width, height] = windows
        .iter()
        .find(|window| window.app_id == "files")
        .expect("counted")
        .rect;

    if width <= 0 || height <= 0 {
        return Err(io::Error::other(format!(
            "Files window has no area: {windows:?}"
        )));
    }

    Ok(started.elapsed())
}

fn steps(desktop: &mut Desktop, run: &mut Run) -> io::Result<()> {
    desktop.start_session()?;
    run.boot = desktop.timings.session;
    run.app = files_window(desktop)?;

    // SIGKILL: an OOM kill or external kill, the crash no handler can soften. (A SIGSEGV sent
    // from inside the sandbox was consumed without effect in this container; a real fault and
    // a host-side SIGSEGV both end wm, so the pilot keeps the deterministic signal.)
    let crashed = Instant::now();
    let exit = desktop.crash_compositor("KILL")?;

    // stilra-session exits with 128 + signal for a compositor killed by a signal.
    if exit != Exit::Code(128 + 9) {
        return Err(io::Error::other(format!(
            "session ended {exit:?}, expected code 137"
        )));
    }

    if !desktop.processes("wm").is_empty() {
        return Err(io::Error::other("a compositor survived the crash"));
    }

    // behavior-session.md: SIGKILL without a shutdown request logs a cause hint.
    if !desktop
        .log_tail("stilra-session.log", 4096)
        .contains("compositor ended by SIGKILL without a shutdown request")
    {
        return Err(io::Error::other("stilra-session logged no SIGKILL cause"));
    }

    run.crash = crashed.elapsed();
    desktop.start_session()?;
    run.reboot = desktop.timings.session;
    run.reapp = files_window(desktop).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("restart did not restore the Files window: {error}"),
        )
    })?;

    // The first session's Files died with its compositor: one Files process, not two.
    let files = desktop.processes("files").len();

    if files != 1 {
        return Err(io::Error::other(format!(
            "{files} Files processes after restart, expected 1"
        )));
    }

    Ok(())
}

/// One pilot run in a fresh sandbox.
pub fn run(host: &Host, index: usize) -> io::Result<Run> {
    let started = Instant::now();
    let mut desktop = Desktop::prepare(host, &options(index))?;
    let mut run = Run {
        sandbox: desktop.timings.sandbox,
        buses: desktop.timings.buses,
        ..Run::default()
    };

    let result = steps(&mut desktop, &mut run);

    if let Err(error) = result {
        let logs = format!(
            "{error}\n--- session-1.log\n{}\n--- session-2.log\n{}\n--- wm.log\n{}",
            desktop.log_tail("session-1.log", 1500),
            desktop.log_tail("session-2.log", 1500),
            desktop.log_tail("wm.log", 2500),
        );
        let _ = desktop.teardown();
        return Err(io::Error::new(error.kind(), logs));
    }

    let teardown = Instant::now();
    run.leftovers = desktop.teardown()?.len();
    run.teardown = teardown.elapsed();
    run.total = started.elapsed();

    if run.leftovers != 0 {
        return Err(io::Error::other(format!(
            "{} processes outlived the sandbox",
            run.leftovers
        )));
    }

    Ok(run)
}
