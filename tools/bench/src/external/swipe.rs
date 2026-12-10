//! `bench-swipe`: live touchpad preview on private 120 Hz outputs with a committing client
//! (port of scripts/bench/bench_swipe.py).

use super::clock::{monotonic_ns, sleep_until};
use super::deadline::Deadline;
use super::pad::{Finger, Pad};
use super::swipe_rows::summarize;
use super::{Cli, exact_line, number, positive};
use crate::client::Pipes;
use crate::session::Session;
use crate::stage::public::{Edge, Window, affinity, hostname_hash, obj, pretty, tempdir, text};

use crate::common::json::Json;
use crate::common::{Result, finish};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
pub const RENDERERS: [&str; 2] = ["software", "vulkan"];
const REFRESH: u64 = 120;
pub const PERIOD: u64 = 1_000_000_000 / REFRESH;
const BACKGROUND: [u8; 3] = [21, 24, 30];
const FINGERS: [i32; 3] = [300, 500, 700];

/// What one measured cell runs.
pub struct Cell<'a> {
    pub release: &'a Path,
    pub wm: &'a Path,
    pub size: &'a str,
    pub renderer: &'a str,
    pub samples: usize,
    pub run: usize,
}

/// Keep the offset negative and moving, without switching workspaces.
fn drive(pad: &mut Pad, count: usize) -> Result<u64> {
    let start = monotonic_ns();
    let fingers = |offset: i32| -> Vec<Finger> {
        FINGERS
            .iter()
            .enumerate()
            .map(|(slot, x)| (slot as i32, x - offset, 300))
            .collect()
    };

    let down: Vec<Finger> = FINGERS
        .iter()
        .enumerate()
        .map(|(slot, x)| (slot as i32, *x, 300))
        .collect();
    pad.down(start / 1000, &down)?;

    for index in 0..count {
        let deadline = start + (index as u64 + 1) * PERIOD / 2;
        sleep_until(deadline);

        let offset = if index < 3 {
            40 * (index as i32 + 1)
        } else {
            120 + ((index as i32 - 3) % 200 - 100).abs()
        };

        pad.motion(deadline / 1000, &fingers(offset))?;
    }

    Ok(start)
}

pub type Trace = Vec<Vec<String>>;

fn record(cell: &Cell) -> Result<(Trace, Vec<(String, Json)>)> {
    let directory = tempdir("wm-flow")?;
    let result = record_in(cell, &directory);
    let _ = fs::remove_dir_all(&directory);

    result
}

fn record_in(cell: &Cell, directory: &Path) -> Result<(Trace, Vec<(String, Json)>)> {
    let fifo = directory.join("touchpad");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .map_err(|e| format!("mkfifo: {e}"))?;

    if !made.success() {
        return Err(format!("mkfifo {} failed", fifo.display()));
    }

    let evdev = format!("touchpad:Test Touchpad:{}", fifo.display());
    let env = [("WM_TEST_EVDEV", evdev.as_str()), ("WM_BENCH_COMPOSE", "1")];
    let refresh = REFRESH.to_string();
    let options = [
        "--size",
        cell.size,
        "--renderer",
        cell.renderer,
        "--refresh",
        &refresh,
        "--trace-events",
        "65536",
    ];
    let mut session = Session::start_with(
        cell.release,
        cell.wm,
        &options,
        &env.map(|(name, value)| (name, Some(value))),
        Some(""),
    )?;
    let tool = cell.release.join("wm-bench");
    let client_env = [
        ("WM_BENCH_SIZE".to_owned(), cell.size.to_owned()),
        ("WM_BENCH_CONTENT".to_owned(), "video".to_owned()),
    ];
    let pipes = Pipes {
        stdin: true,
        stdout: true,
        stderr: false,
    };

    let mut client = session.spawn(&tool, &["surface", "gated", "1"], &client_env, pipes)?;
    client.send("start\n")?;
    exact_line(client.stdout.as_mut().ok_or("client stdout")?, "1 frames")?;
    let mut pad = Pad::open(&fifo)?;
    let mut window = Window::new(false);
    window.sample(session.wm_pid, Edge::Start, false)?;
    // Keep sending at touchpad rate through missed flips on wide outputs.
    let mut periods = cell.samples;

    if cell.size != SIZES[0] {
        let minimum = if cell.renderer == "software" {
            8 * REFRESH as usize
        } else {
            REFRESH as usize
        };
        periods = minimum.max(cell.samples * 2);
    }

    let start = drive(&mut pad, (periods + 20) * 2)?;
    let end = monotonic_ns();
    window.sample(session.wm_pid, Edge::End, false)?;
    let (width, height) = super::size_of(cell.size)?;
    let frame = session.frame()?;

    if frame.pixel(width - 64, height / 2)? != BACKGROUND {
        return Err("swipe frame: background pixel differs".into());
    }

    pad.up(end / 1000, &[0, 1, 2])?;
    let rows = session.finish_stamped()?;
    let kept = rows
        .into_iter()
        .filter(|row| {
            row.first()
                .and_then(|stamp| stamp.parse::<u64>().ok())
                .is_some_and(|stamp| start + 5 * PERIOD <= stamp && stamp < end)
        })
        .collect();

    Ok((kept, window.metrics))
}

/// Measure one cell under its time budget and summarize its rows.
pub fn measure(cell: &Cell) -> Result<Vec<Json>> {
    let seconds = 20 + 2 * cell.samples as u64 / REFRESH;
    let (trace, resources) = {
        let _deadline = Deadline::arm(seconds, cell.renderer);
        record(cell)?
    };

    summarize(&trace, &resources, cell)
}

/// `(p99, missed)` like the Python progress line, `None` for an absent value.
fn progress(row: &Json) -> String {
    let show = |value: &Json| match value {
        Json::Null => "None".to_owned(),
        other => other.write(),
    };

    format!(
        "({}, {})",
        show(row.get("latency_ns").get("p99")),
        show(row.get("missed"))
    )
}

fn machine() -> Json {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();

    obj(vec![
        ("host", text(&hostname_hash())),
        ("kernel", text(kernel.trim())),
        ("cpus", Json::Arr(affinity())),
    ])
}

/// Print the rows (`--stream-rows`) and the progress line.
fn emit(cli: &Cli, cell: (usize, &str, &str, usize), rows: &[Json]) {
    let (index, size, renderer, run) = cell;
    let summary = rows.iter().map(progress).collect::<Vec<_>>().join(", ");
    let line = format!("{index} {size} {renderer} {run} [{summary}]");

    if cli.stream_rows {
        for row in rows {
            println!("{}", row.write());
        }

        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let cli = Cli::parse(args, "bench-swipe", &SIZES, &RENDERERS)?;
    let release = cli.release.canonicalize().map_err(|e| e.to_string())?;

    let wms: Vec<PathBuf> = if cli.binaries.is_empty() {
        vec![release.join("wm")]
    } else {
        cli.binaries.clone()
    };

    if wms.len() != cli.outputs.len() {
        return Err("error: provide one output path per binary".into());
    }

    positive(cli.samples, "samples")?;
    positive(cli.repeats, "repeats")?;
    let sizes: Vec<&str> = SIZES
        .into_iter()
        .filter(|size| cli.sizes.is_empty() || cli.sizes.iter().any(|s| s == size))
        .collect();
    let renderers: Vec<&str> = RENDERERS
        .into_iter()
        .filter(|name| cli.renderers.is_empty() || cli.renderers.iter().any(|s| s == name))
        .collect();
    let mut reports = Vec::new();

    for wm in &wms {
        let bytes = fs::metadata(wm)
            .map_err(|e| format!("{}: {e}", wm.display()))?
            .len();
        reports.push((bytes, Vec::<Json>::new()));
    }

    for run in 1..=cli.repeats {
        for size in &sizes {
            for renderer in &renderers {
                let order: Vec<usize> = if run % 2 == 1 {
                    (0..wms.len()).collect()
                } else {
                    (0..wms.len()).rev().collect()
                };

                for index in order {
                    let cell = Cell {
                        release: &release,
                        wm: &wms[index],
                        size,
                        renderer,
                        samples: cli.samples,
                        run,
                    };

                    let rows = measure(&cell)?;
                    emit(&cli, (index, size, renderer, run), &rows);
                    reports[index].1.extend(rows);
                }
            }
        }

        for ((bytes, rows), output) in reports.iter().zip(&cli.outputs) {
            let report = obj(vec![
                ("schema", number(1.0)),
                ("repeats", number(cli.repeats as f64)),
                ("samples", number(cli.samples as f64)),
                (
                    "renderers",
                    Json::Arr(renderers.iter().map(|r| text(r)).collect()),
                ),
                ("machine", machine()),
                ("binary_bytes", number(*bytes as f64)),
                ("rows", Json::Arr(rows.clone())),
            ]);
            fs::write(output, pretty(&report) + "\n")
                .map_err(|e| format!("{}: {e}", output.display()))?;
        }
    }

    Ok(())
}
