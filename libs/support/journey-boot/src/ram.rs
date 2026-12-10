//! RAM bench: boot the real desktop in a sandbox and sample per-process memory at each state.
//!
//! Replaces `scripts/bench/bench_ram.py`. Run through `just bench-ram`; see [`crate::ram_cli`].
//! States the Rust harness cannot boot yet are listed in [`NOT_MEASURED`], never dropped.

use crate::agent_client::Exit;
use crate::host::Host;
use crate::proflogs::{KEY_ENTER, chord, script};
use crate::ram_extra as extra;
use crate::ram_out::{Phase, Scenario};
use crate::ram_proc::{Row, record_peak, snapshot};
use crate::session::{Desktop, Options};
use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;

pub const SIZES: &[&str] = &["1920x1080", "5120x1440"];
pub const RENDERERS: &[&str] = &["vulkan", "software"];
const STEP: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(250);

const KEY_ESC: u32 = 1;
const KEY_CTRL: u32 = 29;
const KEY_2: u32 = 3;
const KEY_PRINT: u32 = 99;
const KEY_SHIFT: u32 = 42;
const KEY_SUPER: u32 = 125;
const KEY_A: u32 = 30;
const KEY_E: u32 = 18;
const KEY_N: u32 = 49;
const KEY_D: u32 = 32;

fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos())
}

/// Background sampler of per-process peaks (every 100 ms, like the Python monitor).
struct Monitor {
    stop: Arc<AtomicBool>,
    peaks: Arc<Mutex<BTreeMap<u32, Row>>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Monitor {
    fn start(namespace: u64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peaks = Arc::new(Mutex::new(BTreeMap::new()));
        let (flag, shared) = (stop.clone(), peaks.clone());
        let thread = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                let rows = snapshot(namespace, false);

                if let Ok(mut peaks) = shared.lock() {
                    record_peak(&mut peaks, &rows);
                }

                pause(Duration::from_millis(100));
            }
        });

        Self {
            stop,
            peaks,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> Vec<Row> {
        self.stop.store(true, Ordering::Relaxed);

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }

        self.peaks
            .lock()
            .map(|peaks| peaks.values().cloned().collect())
            .unwrap_or_default()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// One scenario to run.
pub struct Spec {
    pub pair: usize,
    pub size: String,
    pub renderer: &'static str,
    pub version: String,
    pub greeter_only: bool,
}

fn options(name: &str, size: &str, renderer: &str) -> Options {
    Options {
        name: name.into(),
        config: String::new(),
        desktop_entries: Vec::new(),
        env: vec![
            ("STILRA_HEADLESS_SIZE", size.into()),
            ("WM_BENCH_SIZE", size.into()),
            ("STILRA_HEADLESS_RENDERER", renderer.into()),
        ],
    }
}

/// Rows right after the trigger, then once the compositor is idle (as the Python `capture`).
fn capture(desktop: &mut Desktop, name: &'static str, timings: Vec<(&'static str, u128)>) -> Phase {
    let namespace = desktop.namespace();
    let active = snapshot(namespace, true);
    let deadline = monotonic_ns() + STEP.as_nanos() as u64;

    loop {
        pause(SETTLE);

        if desktop.control().idle().unwrap_or(true) || monotonic_ns() > deadline {
            break;
        }
    }

    Phase {
        name,
        active,
        settled: snapshot(namespace, true),
        timings,
    }
}

fn wait_process(desktop: &Desktop, comm: &str) -> io::Result<()> {
    let deadline = monotonic_ns() + STEP.as_nanos() as u64;

    while desktop.processes(comm).is_empty() {
        if monotonic_ns() > deadline {
            return Err(io::Error::other(format!("{comm} never started")));
        }

        pause(Duration::from_millis(5));
    }

    Ok(())
}

fn wait_app(desktop: &mut Desktop, app: &str, count: usize) -> io::Result<()> {
    desktop.control().wait_windows(STEP, |windows| {
        windows.iter().filter(|window| window.app_id == app).count() >= count
    })?;

    Ok(())
}

/// A real X11 client on the compositor's private display (the retired `wm-bench xsurface` run).
fn xwayland_client(desktop: &mut Desktop) -> io::Result<()> {
    let stem = std::fs::read_dir(&desktop.dir.runtime)?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .find_map(|name| {
            let stem = name.strip_prefix("wm-X")?.strip_suffix(".auth")?;
            stem.rsplit_once('-')
                .map(|(_, compositor)| compositor.to_owned())
        })
        .ok_or_else(|| io::Error::other("the compositor wrote no X authority file"))?;
    desktop.spawn_client(
        "xclient",
        &[],
        &["wm-bench", "xsurface", &stem, "keys", "0"],
    )?;
    desktop.first_line("xclient", STEP)?;

    desktop.wait_line("xclient", "enter", STEP)
}

fn desktop_phases(desktop: &mut Desktop, phases: &mut Vec<Phase>) -> io::Result<()> {
    let started = monotonic_ns();
    desktop.start_session()?;
    let ready = u128::from(monotonic_ns() - started);
    wait_process(desktop, "panel")?;
    wait_process(desktop, "wallpaper")?;
    phases.push(capture(desktop, "idle", vec![("session_ready_ns", ready)]));

    let start = monotonic_ns();
    extra::notify(desktop, 1)?;
    extra::wait_wm_log(desktop, "namespace=\"notifications\"", 1)?;
    let mapped = u128::from(monotonic_ns() - start);
    phases.push(capture(desktop, "notification", vec![("map_ns", mapped)]));

    let photos = extra::photos(desktop)?;
    desktop.spawn_client("files", &[("WM_FILES_TRACE", "1")], &["files", photos])?;
    wait_app(desktop, "files", 1)?;
    chord(desktop.control(), &[KEY_CTRL, KEY_2])?;
    extra::until("thumbnails", || {
        desktop
            .log_tail("files.log", 1 << 20)
            .contains("files-thumbnails-filled")
    })?;
    phases.push(capture(desktop, "thumbnails", Vec::new()));

    extra::notify(desktop, 3)?;
    phases.push(capture(desktop, "notifications", Vec::new()));

    chord(desktop.control(), &[KEY_SUPER, KEY_N])?;
    phases.push(capture(desktop, "panel-popup", Vec::new()));
    chord(desktop.control(), &[KEY_ESC])?;

    let start = monotonic_ns();
    chord(desktop.control(), &[KEY_PRINT])?;
    extra::wait_wm_log(desktop, "namespace=\"screenshot\"", 1)?;
    let mapped = u128::from(monotonic_ns() - start);
    phases.push(capture(
        desktop,
        "screenshot",
        vec![("screenshot_map_ns", mapped)],
    ));
    chord(desktop.control(), &[KEY_ESC])?;

    for index in 0..4 {
        let app = format!("--app-id=ram-foot-{index}");
        desktop.spawn_client(&format!("foot-{index}"), &[], &["foot", &app, "cat"])?;
        wait_app(desktop, &format!("ram-foot-{index}"), 1)?;
    }

    phases.push(capture(desktop, "five-windows", Vec::new()));
    xwayland_client(desktop)?;
    phases.push(capture(desktop, "xwayland", Vec::new()));
    chord(desktop.control(), &[KEY_SUPER, KEY_D])?;

    let start = monotonic_ns();
    desktop.spawn_client("osd", &[], &["osd", "power"])?;
    wait_process(desktop, "osd")?;
    let mapped = u128::from(monotonic_ns() - start);
    phases.push(capture(desktop, "osd", vec![("map_ns", mapped)]));
    chord(desktop.control(), &[KEY_ESC])?;

    let start = monotonic_ns();
    script(
        desktop,
        "lock-helper",
        "#!/bin/sh\ncat >/dev/null\nexit 0\n",
    )?;
    let helper = [
        ("LOCK_HELPER", "/home/journey/lock-helper"),
        ("LOCK_USER", "journey"),
    ];
    desktop.spawn_client("lock", &helper, &["lock"])?;
    desktop.wait_line("lock", "drawn", STEP)?;
    let drawn = u128::from(monotonic_ns() - start);
    phases.push(capture(desktop, "lock", vec![("drawn_ns", drawn)]));
    chord(desktop.control(), &[KEY_A])?;
    chord(desktop.control(), &[KEY_ENTER])?;

    desktop.signal("TERM", "files")?;
    phases.push(capture(desktop, "files-exited", Vec::new()));

    chord(desktop.control(), &[KEY_SUPER, KEY_SHIFT, KEY_E])?;
    let exit = desktop.session_exit(STEP)?;

    if exit != Exit::Code(0) {
        return Err(io::Error::other(format!("log out ended {exit:?}")));
    }

    phases.push(Phase {
        name: "logged-out",
        active: snapshot(desktop.namespace(), true),
        settled: Vec::new(),
        timings: Vec::new(),
    });

    Ok(())
}

fn greeter_phases(desktop: &mut Desktop) -> io::Result<Vec<Phase>> {
    let started = monotonic_ns();
    desktop.start_greeter(&[("WM_TEST_ANIMATIONS", "off")])?;
    desktop.wait_line("greeter", "drawn", STEP)?;
    let drawn = u128::from(monotonic_ns() - started);
    let namespace = desktop.namespace();
    let active = snapshot(namespace, true);
    pause(SETTLE);

    Ok(vec![Phase {
        name: "greeter",
        active,
        settled: snapshot(namespace, true),
        timings: vec![("greeter_drawn_ns", drawn)],
    }])
}

/// One scenario in a fresh sandbox. `greeter_only` stops at the drawn greeter.
pub fn measure(host: &Host, spec: &Spec) -> io::Result<Scenario> {
    let Spec {
        pair,
        size,
        renderer,
        version,
        greeter_only,
    } = spec;
    let greeter_only = *greeter_only;
    let started_at_ns = now_ns();
    let name = format!("ram-{version}-{renderer}-{pair}");
    let mut desktop = Desktop::prepare(host, &options(&name, size, renderer))?;
    let monitor = Monitor::start(desktop.namespace());
    let mut phases = Vec::new();

    let outcome = if greeter_only {
        greeter_phases(&mut desktop).map(|done| phases = done)
    } else {
        desktop_phases(&mut desktop, &mut phases)
    };
    let peaks = monitor.finish();

    if let Err(error) = outcome {
        {
            let last = phases.last().map_or("none", |phase| phase.name);
            let logs = format!(
                "{error} (after phase {last})\n--- session-1.log\n{}\n--- wm.log\n{}",
                desktop.log_tail("session-1.log", 1500),
                desktop.log_tail("wm.log", 2500),
            );
            let _ = desktop.teardown();

            return Err(io::Error::new(error.kind(), logs));
        }
    }

    desktop.teardown()?;

    Ok(Scenario {
        pair: *pair,
        size: size.clone(),
        renderer,
        version: version.clone(),
        binaries: host.binaries.display().to_string(),
        greeter_only,
        phases,
        peaks,
        started_at_ns,
        finished_at_ns: now_ns(),
    })
}

/// Block for `time` on a timer fd (the harness reads no wall-clock sleep).
pub(crate) fn pause(time: Duration) {
    let Ok(poll) = Poll::new() else { return };
    let Ok(timer) = Timer::registered(&poll, 1) else {
        return;
    };

    if timer.set(time.as_nanos() as u64).is_ok() {
        let _ = poll.wait();
    }
}
