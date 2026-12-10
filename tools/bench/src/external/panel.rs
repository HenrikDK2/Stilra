//! `bench-panel`: rail startup, workspace hover redraws, memory and idle in one release run
//! (port of scripts/bench/bench-panel).

use super::deadline::Deadline;
use super::panel_fixture::{DOCK, fixture};
use super::panel_io::{Panel, Profile, percentile, schedstat};
use super::panel_run::{Startup, scenario};
use super::panel_steps::Mode;
use super::panel_switch;
use super::pulse::{Pulse, endpoint};
use super::wait_match;
use crate::client::Pipes;
use crate::common::json::Json;
use crate::common::{Result, finish};
use crate::session::Session;
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const STDERR: Pipes = Pipes {
    stdin: false,
    stdout: false,
    stderr: true,
};

const USAGE: &str = concat!(
    "usage: bench-panel RELEASE [--layout] [--workspace] [--smoke] [--services] [--profile] ",
    "[--suite SAMPLES] [--size 1920x1080|5120x1440]"
);

/// Seconds until the clock's next minute wakeup.
fn until_minute() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();

    60.0 - now.as_secs_f64() % 60.0
}

/// What one run measures; `--workspace` wins over `--layout`, as in the Python tool.
#[derive(Default, PartialEq, Clone, Copy)]
enum Scenario {
    #[default]
    Hover,
    Layout,
    Workspace,
}

#[derive(Default)]
struct Options {
    scenario: Scenario,
    smoke: bool,
    services: bool,
    profile: bool,
    suite: Option<usize>,
    size: Option<String>,
}

fn parse(args: &[String]) -> Result<(String, Options)> {
    let mut options = Options::default();
    let mut release = None;
    let mut rest = args.iter();

    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--layout" if options.scenario == Scenario::Hover => {
                options.scenario = Scenario::Layout
            }
            "--layout" => {}
            "--workspace" => options.scenario = Scenario::Workspace,
            "--smoke" => options.smoke = true,
            "--services" => options.services = true,
            "--profile" => options.profile = true,
            "--suite" => {
                let value = rest.next().ok_or(USAGE)?;
                options.suite = Some(value.parse().map_err(|_| format!("{USAGE}\nbad SAMPLES"))?);
            }
            "--size" => {
                let value = rest.next().ok_or(USAGE)?;

                if !SIZES.contains(&value.as_str()) {
                    return Err(format!(
                        "{USAGE}\nerror: argument --size: invalid choice {value:?}"
                    ));
                }

                options.size = Some(value.clone());
            }
            flag if flag.starts_with("--") => return Err(format!("{USAGE}\nunrecognized {flag}")),
            path => release = Some(path.to_owned()),
        }
    }

    Ok((release.ok_or(USAGE)?, options))
}

/// One `--suite` run as the stage-2 adapter reads it.
pub fn suite(release: &Path, size: &str, services: bool, count: usize) -> Result<Json> {
    let _deadline = Deadline::arm(90, "panel benchmark");
    let options = Options {
        services,
        suite: Some(count),
        ..Options::default()
    };

    measure(release, size, &options)?.ok_or_else(|| "panel suite gave no result".to_owned())
}

pub fn run(args: &[String]) -> std::process::ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let (release, options) = parse(args)?;
    let release = Path::new(&release)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let sizes: Vec<&str> = match &options.size {
        Some(size) => vec![size.as_str()],
        None => SIZES.to_vec(),
    };

    for size in sizes {
        let _deadline = Deadline::arm(90, "panel benchmark");

        if options.scenario != Scenario::Hover {
            let workspace = options.scenario == Scenario::Workspace;
            panel_switch::switches(&release, size, options.smoke, workspace)?;

            if workspace {
                panel_switch::geometry(&release, size, options.smoke)?;
            }
        } else {
            if let Some(result) = measure(&release, size, &options)? {
                println!("{}", result.write());
            }
        }
    }

    Ok(())
}

#[derive(Default)]
struct Progress {
    commits: u64,
    frames: u64,
    total: u64,
    longest: u64,
    startup: Option<u64>,
    idle: bool,
}

/// Wait for the first frame, the drained icon queue and the committed repaints.
fn settle_icons(panel: &mut Panel, start: Instant) -> Result<Startup> {
    let progress = RefCell::new(Progress::default());
    let stream = panel.proc.stderr.as_mut().ok_or("panel stderr")?;

    wait_match(stream, "icon load", |text| {
        let mut state = progress.borrow_mut();

        if text.starts_with("full-redraw ") || text.starts_with("widget-redraw ") {
            state.commits += 1;
        } else if text.starts_with("panel-frame-ready") {
            state.frames += 1;
            state
                .startup
                .get_or_insert(start.elapsed().as_nanos() as u64);
        } else if let Some(step) = text.strip_prefix("icon-step ") {
            let elapsed: u64 = step
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            state.total += elapsed;
            state.longest = state.longest.max(elapsed);
        } else if text.starts_with("panel-icons-idle") {
            state.idle = true;
        }

        state.idle && state.startup.is_some() && state.frames == state.commits
    })?;
    let state = progress.into_inner();

    Ok(Startup {
        cold: 0,
        startup: state.startup.unwrap_or(0),
        stall: state.longest,
        total: state.total,
    })
}

/// Voluntary switches in a two second quiet interval (the clock wakes once per minute).
pub fn idle_switches(pid: u32) -> Result<u64> {
    let remaining = until_minute();

    if remaining < 2.25 {
        std::thread::sleep(Duration::from_secs_f64(remaining + 0.25));
    }

    let before = schedstat(pid)?.1;
    std::thread::sleep(Duration::from_secs(2));

    Ok(schedstat(pid)?.1 - before)
}

fn kill_group(pid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

/// Volume updates through a private Pulse endpoint (`--services`).
fn volume_updates(
    panel: &mut Panel,
    peer: &mut Pulse,
    size: &str,
    options: &Options,
) -> Result<()> {
    panel.line("^(widget|full)-redraw ")?;
    panel.line("panel-frame-ready")?;
    let stages = options.profile.then(|| {
        Profile::new(
            ["dispatch", "rail", "slot-copy"]
                .map(|s| (s.to_owned(), 0))
                .into(),
        )
    });
    let (mut samples, before) = (Vec::new(), schedstat(panel.pid())?.0);

    for index in 0..if options.smoke { 2 } else { 100 } {
        peer.update(if index % 2 == 0 { 16384 } else { 65536 })?;
        samples.push(panel.wait_redraw(1, stages.as_ref())?.0);
    }

    let cpu = schedstat(panel.pid())?.0 - before;
    samples.sort_unstable();

    for (stage, total) in stages.iter().flat_map(|s| s.borrow().clone()) {
        println!(
            "{size}: {stage}={:.2}us/update",
            total as f64 / samples.len() as f64 / 1000.0
        );
    }

    println!(
        "{size}: volume cpu={:.2}us/update p50={:.2}us p99={:.2}us",
        cpu as f64 / samples.len() as f64 / 1000.0,
        percentile(&samples, 0.50) as f64 / 1000.0,
        percentile(&samples, 0.99) as f64 / 1000.0
    );

    Ok(())
}

fn measure(release: &Path, size: &str, options: &Options) -> Result<Option<Json>> {
    // A quiet interval excludes the clock's intentional minute wakeup.
    let remaining = until_minute();

    if options.suite.is_none() && !options.smoke && remaining < 20.0 {
        std::thread::sleep(Duration::from_secs_f64(remaining));
    }

    let mut env = vec![("WM_PANEL_MEASURE", "1"), ("WM_BENCH_SIZE", size)];

    if options.profile {
        env.push(("WM_PANEL_PROFILE", "1"));
    }

    let mut session = Session::start(release, &["--size", size], &env, None)?;
    // Use the same mixed PNG, SVG and missing icons on every host.
    let data = session.join("data");
    fixture(&data)?;
    let config = session.join("panel-config");
    fs::write(
        &config,
        format!("panel {{\n    dock = {}\n}}\n", DOCK.join(" ")),
    )
    .map_err(|e| e.to_string())?;
    let at = |name: &Path| name.display().to_string();
    let vars = [
        ("XDG_DATA_HOME".to_owned(), at(&data)),
        ("XDG_DATA_DIRS".to_owned(), at(&data)),
        ("XDG_CACHE_HOME".to_owned(), at(&session.join("cache"))),
    ];
    let args = ["--config".to_owned(), at(&config)];
    let binary = release.join("panel");
    // The first panel starts without a font index cache and leaves one behind.
    let start = Instant::now();
    let mut cold = Panel {
        proc: session.spawn(&binary, &args, &vars, STDERR)?,
    };

    cold.line("panel-frame-ready")?;
    let cold_startup = start.elapsed().as_nanos() as u64;
    kill_group(cold.pid());
    let listener = options
        .services
        .then(|| endpoint(&session.path))
        .transpose()?;
    let start = Instant::now();
    let mut panel = Panel {
        proc: session.spawn(&binary, &args, &vars, STDERR)?,
    };

    let mut started = settle_icons(&mut panel, start)?;
    started.cold = cold_startup;
    let mut peer = None;

    if let Some(listener) = &listener {
        let mut connected = Pulse::connected(listener)?;
        volume_updates(&mut panel, &mut connected, size, options)?;
        peer = Some(connected);
    }

    let mode = Mode {
        size,
        smoke: options.smoke,
        services: options.services,
        suite: options.suite,
    };

    let result = scenario(&mut session, &mut panel, &mode, &started)?;
    drop(peer);

    Ok(result)
}
