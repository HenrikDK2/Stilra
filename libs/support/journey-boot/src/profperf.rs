//! Tier-2 profiler cases (full suite only: real-time sampling, a heavy report): `profile-motion`
//! (a pointer burst is counted per event), `profile-idle` (an idle window burns almost no CPU
//! and the profiler's own cost stays under budget) and `profile-gpu` (a Vulkan job outlier is
//! attributed to its submit site, dependency, pass, pipeline and allocation).
//! Each drives the real `stilra-profile` CLI inside the sandbox and checks `report.json`.

use crate::host::Host;
use crate::minijson::{self, Json};
use crate::profkey::{install_profiler, settle};
use crate::proflogs::{Case, with_desktop};
use crate::session::{Desktop, Options};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

const BURST_EVENTS: u64 = 120;
const FRAME_NS: u64 = 16_666_667;
const IDLE_SECONDS: u64 = 15;
const F1: u32 = 59;

pub const MOTION: Case = Case {
    name: "profile-motion",
    doc: "docs/behavior/behavior-diagnostics.md#diagnostics",
    risk: "the profiler counts no pointer events, no frames per motion, or no cursor path and \
           cursor-only refusal reason for a 60 ev/s burst over a terminal",
    run: run_motion,
};

pub const IDLE: Case = Case {
    name: "profile-idle",
    doc: "docs/behavior/behavior-diagnostics.md#diagnostics",
    risk: "an idle desktop burns CPU, the profiler's resource sampler costs 0.05% of a core or \
           more, or wakeup sources and timers lose their call sites",
    run: run_idle,
};

pub(crate) fn fail(what: impl std::fmt::Display) -> io::Error {
    io::Error::other(what.to_string())
}

pub(crate) fn need(condition: bool, what: impl FnOnce() -> String) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| fail(what()))
}

/// A report file of the finished capture, parsed.
pub(crate) fn report(directory: &std::path::Path, name: &str) -> io::Result<Json> {
    let text = fs::read_to_string(directory.join(name))?;

    minijson::parse(&text).ok_or_else(|| fail(format!("{name} is not valid JSON")))
}

/// `stilra-profile start --no-perf`: the capture directory on the host.
pub(crate) fn start(desktop: &mut Desktop) -> io::Result<PathBuf> {
    let out = desktop.run_command(
        "profile-start",
        &["sh", "-c", "stilra-profile start --no-perf 2>&1"],
    )?;
    let inside = out.trim();
    let relative = inside.strip_prefix("/home/journey/").ok_or_else(|| {
        fail(format!(
            "capture directory {inside:?} is outside the case home"
        ))
    })?;

    Ok(desktop.dir.home.join(relative))
}

pub(crate) fn stop(desktop: &mut Desktop) -> io::Result<()> {
    desktop
        .run_command("profile-stop", &["stilra-profile", "stop"])
        .map(drop)
}

pub(crate) fn options(name: &str, index: usize, config: String) -> Options {
    Options {
        name: format!("{name}-{index}"),
        config,
        desktop_entries: Vec::new(),
        env: Vec::new(),
    }
}

pub(crate) fn session(
    host: &Host,
    options: Options,
    body: impl FnOnce(&mut Desktop) -> io::Result<()>,
) -> io::Result<()> {
    with_desktop(
        host,
        &options,
        |desktop| install_profiler(host, desktop),
        |desktop, ()| body(desktop),
    )
}

pub(crate) fn wait_app_matching(
    desktop: &mut Desktop,
    timeout: Duration,
    matches: impl Fn(&str) -> bool,
) -> io::Result<()> {
    desktop
        .control()
        .wait_windows(timeout, |windows| {
            windows.iter().any(|window| matches(&window.app_id))
        })
        .map(drop)
}

/// Like [`session`], with a preparation step before the compositor starts.
pub(crate) fn session_with(
    host: &Host,
    options: Options,
    prepare: impl FnOnce(&Desktop) -> io::Result<()>,
    body: impl FnOnce(&mut Desktop) -> io::Result<()>,
) -> io::Result<()> {
    with_desktop(host, &options, prepare, |desktop, ()| body(desktop))
}

pub(crate) fn wait_app(desktop: &mut Desktop, app_id: &str) -> io::Result<()> {
    desktop
        .control()
        .wait_windows(Duration::from_secs(15), |windows| {
            windows.iter().any(|window| window.app_id == app_id)
        })
        .map(drop)
}

fn run_motion(host: &Host, index: usize) -> io::Result<()> {
    let config = format!(
        "keybinds {{\n Mod+F1 = spawn foot --maximized -a profile-motion {}\n}}\n",
        host.shell.display()
    );

    session(host, options("profile-motion", index, config), |desktop| {
        let directory = start(desktop)?;
        crate::proflogs::chord(desktop.control(), &[125, F1])?;
        wait_app(desktop, "profile-motion")?;

        for step in 0..BURST_EVENTS {
            let control = desktop.control();
            control.pointer_motion(400.0 + 40.0 * (step % 2) as f64, 300.0 + (step % 7) as f64)?;
            control.advance_clock(FRAME_NS)?;
        }

        stop(desktop)?;
        motion_checks(&directory)
    })
}

fn motion_checks(directory: &std::path::Path) -> io::Result<()> {
    let data = report(directory, "report.json")?;
    let text = fs::read_to_string(directory.join("report.md"))?;
    need(!data.is_empty("idle_motion"), || {
        "report.json carries no idle_motion section".into()
    })?;
    need(text.contains("## Idle budget: motion"), || {
        "report.md lacks the motion budget".into()
    })?;
    let positive = |path: &str| {
        data.num(&format!("idle_motion.totals.{path}"))
            .unwrap_or(0.0)
            > 0.0
    };

    let totals = |path: &str| {
        data.num(&format!("idle_motion.totals.{path}"))
            .unwrap_or(-1.0)
    };

    // Every injected motion is one wm `pointer-motion` stamp: a dropped or double-counted
    // event changes the per-event budget the report divides by.
    need(totals("motion_events") == BURST_EVENTS as f64, || {
        format!(
            "motion events {} != {BURST_EVENTS} injected",
            totals("motion_events")
        )
    })?;
    let windows = data.items("idle_motion.windows");
    let busy: Vec<&Json> = windows
        .iter()
        .filter(|row| row.num("motion_per_s").unwrap_or(0.0) > 0.0)
        .collect();
    need(!busy.is_empty(), || "no window carries motion".into())?;
    need(
        busy.iter()
            .any(|row| row.num("motion_per_s").unwrap_or(0.0) >= 30.0),
        || format!("busiest window under 30 ev/s: {busy:?}"),
    )?;
    need(
        busy.iter()
            .all(|row| row.num("frames_per_motion").is_some()),
        || format!("a busy window has no frames_per_motion: {busy:?}"),
    )?;
    need(positive("cpu_us_per_motion"), || {
        "no CPU per motion event".into()
    })?;
    need(positive("frames"), || "no frames counted".into())?;
    need(
        totals("full_composes") + totals("damaged_composes") + totals("redraws_without_damage")
            == totals("frames"),
        || "compose kinds do not add up to the frame count".into(),
    )?;
    need(!data.is_empty("idle_motion.totals.cursor_paths"), || {
        "no cursor path recorded".into()
    })?;

    need(!data.is_empty("idle_motion.totals.refusals"), || {
        "no cursor-only refusal reason recorded".into()
    })
}

fn run_idle(host: &Host, index: usize) -> io::Result<()> {
    session(
        host,
        options("profile-idle", index, String::new()),
        |desktop| {
            settle(desktop)?;
            let directory = start(desktop)?;

            // Real sampling needs real time; the virtual clock follows it one second at a time so
            // the profiler's elapsed time is the window.
            for _ in 0..IDLE_SECONDS {
                thread::sleep(Duration::from_secs(1));
                desktop.control().advance_clock(1_000_000_000)?;
            }

            stop(desktop)?;
            let trim = desktop.run_command("profile-trim", &["stilra-profile", "trim"])?;
            idle_checks(&directory, &trim)
        },
    )
}

/// `rss A -> B MiB (+-C), anon ... heap held/live`: B must not exceed A by more than 0.5 MiB.
fn trim_ok(trim: &str) -> Option<bool> {
    let rest = trim.trim().strip_prefix("rss ")?;
    let (before, rest) = rest.split_once(" -> ")?;
    let after = rest.split_whitespace().next()?;

    Some(after.parse::<f64>().ok()? <= before.parse::<f64>().ok()? + 0.5)
}

fn idle_checks(directory: &std::path::Path, trim: &str) -> io::Result<()> {
    need(trim_ok(trim) == Some(true), || {
        format!("trim grew the resident set or printed an unknown line: {trim:?}")
    })?;
    let cpu = report(directory, "wm.cpu.json")?;
    let wakeups = report(directory, "wm.wakeups.json")?;
    let text = fs::read_to_string(directory.join("report.md"))?;
    let status = cpu.text("status").unwrap_or("");
    need(!status.is_empty(), || "wm.cpu.json has no status".into())?;
    need(text.contains("## Idle budget"), || {
        "report.md lacks the idle budget".into()
    })?;

    if status.starts_with("unavailable") {
        need(
            status.contains("perf_event_open") || status.contains("mmap"),
            || format!("sampler unavailable without a reason: {status}"),
        )?;
    } else {
        let hz = cpu.num("hz").unwrap_or(0.0);
        need(hz > 0.0 && !cpu.is_empty("maps"), || {
            "sampler reports no rate or maps".into()
        })?;
        let samples = cpu.items("samples").len() as f64;
        let percent = 100.0 * samples / hz / IDLE_SECONDS as f64;
        need(percent < 2.0, || {
            format!("{samples} samples in a {IDLE_SECONDS} s idle window ({percent:.2}%)")
        })?;
    }

    need(!wakeups.is_empty("sources"), || "no wakeup sources".into())?;
    need(
        wakeups
            .items("timers")
            .iter()
            .all(|timer| !timer.is_empty("file") && !timer.is_empty("line")),
        || "a timer lacks its call site".into(),
    )?;
    let handled: Vec<&Json> = wakeups
        .items("sources")
        .iter()
        .filter(|source| source.num("dispatches").unwrap_or(0.0) > 0.0)
        .collect();
    need(!handled.is_empty(), || {
        "no source handled a dispatch".into()
    })?;
    need(
        handled.iter().all(|source| {
            source.num("no_work_dispatches") <= source.num("dispatches")
                && source.num("cpu_p50_ns") <= source.num("cpu_max_ns")
        }),
        || format!("per-dispatch numbers inconsistent: {handled:?}"),
    )?;
    // An idle wm wakes for the harness (its clock steps and profile requests) and a few
    // follow-up timers: about 10 other dispatches in the window. A periodic idle wakeup of
    // 2 Hz or more breaks the bound; the CPU budget above alone missed a 20 Hz no-op timer.
    let harness = ["wayland clients", "profile control"];
    let idle_wakes: f64 = handled
        .iter()
        .filter(|source| !harness.contains(&source.text("name").unwrap_or("")))
        .map(|source| source.num("dispatches").unwrap_or(0.0))
        .sum();
    need(idle_wakes <= 2.0 * IDLE_SECONDS as f64, || {
        let counts: Vec<String> = handled
            .iter()
            .map(|source| {
                let name = source.text("name").unwrap_or("?");
                format!("{name}={}", source.num("dispatches").unwrap_or(0.0))
            })
            .collect();
        format!("{idle_wakes} non-harness dispatches in a {IDLE_SECONDS} s idle window: {counts:?}")
    })?;
    need(text.contains("CPU per dispatch"), || {
        "report.md lacks CPU per dispatch".into()
    })?;
    // The budget is for idle (docs/performance/profiling.md): ticks at the idle cadence only.
    // The whole-run figure also holds the busy session start at full rate, and its CPU time
    // grew past 0.05% (0.052%) when other jobs shared the host. Not bounded here: the full-rate
    // cost while the session is busy.
    let cpu_ns = wakeups
        .num("profiler.sampler.idle_cpu_ns")
        .unwrap_or(f64::MAX);
    let elapsed = wakeups
        .num("profiler.sampler.idle_elapsed_ns")
        .unwrap_or(0.0);
    need(elapsed >= 5e9, || {
        format!("the sampler spent {elapsed} ns at its idle cadence in a {IDLE_SECONDS} s window")
    })?;
    // An idle heavy tick comes once per 30 s (`IDLE_HEAVY_EVERY`) and may miss the window:
    // charge its mean cost over that period on top, counting one twice when it did not.
    let heavy_ticks = wakeups.num("profiler.sampler.heavy_ticks").unwrap_or(0.0);
    let heavy_ns = wakeups.num("profiler.sampler.heavy_cpu_ns").unwrap_or(0.0);

    let heavy = if heavy_ticks > 0.0 {
        heavy_ns / heavy_ticks / 30e9
    } else {
        0.0
    };
    let cost = 100.0 * (cpu_ns / elapsed + heavy);

    need(cost < 0.05, || {
        format!("resource sampler used {cost:.3}% of a core while idle")
    })
}
