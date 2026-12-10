//! Effects-off rows of the quick report with an explicit renderer (port of bench-gpu).

use crate::common::Result;
use crate::common::json::Json;
use crate::slot;
use crate::stage::commit::{Hdr, commit_frames};
use crate::stage::launch::{Io, Opts};
use crate::stage::report::{obj, stats, text};
use crate::stage::resources::{Edge, Window, cpu_time, fields};
use crate::stage::runner::tempdir;
use crate::stage::session::Session;
use crate::stage::{Ctx, Results};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const OUTPUT_SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const RUNS_PER_SCENARIO: usize = 3;
const SCENARIO_FRAMES: usize = 8;
const IDLE_WINDOW: Duration = Duration::from_secs(1);
const ACTIVE_FRAMES: usize = 120;
const ACTIVE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESOURCE_SAMPLES: usize = 5;
const GPU_DRIVER: &str = "amdgpu";
const KIB: i64 = 1024;
const GPU_MEMORY_FIELDS: [&str; 2] = ["drm-total-gtt", "drm-total-vram"];

type Measure = fn(&mut Ctx, usize) -> Result<Results>;

/// Full-surface client commit latency and compositor CPU per commit.
fn commit_cost(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (latency, cpu) = commit_frames(ctx, count, Hdr::Off, true)?;

    Ok(vec![
        ("Client commit/frame".into(), latency),
        ("CPU ns/commit".into(), vec![cpu.unwrap_or(0.0)]),
    ])
}

/// Terminal-style single-line damage commit latency and CPU per commit.
fn terminal_line(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let vars = [
        ("WM_BENCH_CONTENT", "terminal"),
        ("WM_BENCH_DAMAGE", "line"),
    ];
    let (latency, cpu) = ctx.scoped(&vars, |ctx| commit_frames(ctx, count, Hdr::Off, true))?;

    Ok(vec![
        ("Terminal line commit/frame".into(), latency),
        (
            "Terminal line CPU ns/commit".into(),
            vec![cpu.unwrap_or(0.0)],
        ),
    ])
}

/// Compositor CPU ns per second while a client commits at 120 Hz.
fn active_cpu(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let frames = ACTIVE_FRAMES.to_string();
    let mut samples = Vec::new();

    for _ in 0..count.min(MAX_RESOURCE_SAMPLES) {
        let mut client = session.spawn(
            &bench,
            &["surface", "gated", &frames],
            &[],
            [Io::Pipe, Io::Pipe, Io::Log],
        )?;
        client.receive(Some("enter"), ctx.timeout)?;
        let before = cpu_time(session.wm.pid())?;
        let start = Instant::now();
        client.write("start\n")?;
        client.receive(Some(&format!("{ACTIVE_FRAMES} frames")), ACTIVE_TIMEOUT)?;
        let elapsed = start.elapsed().as_nanos() as f64;
        let used = cpu_time(session.wm.pid())? - before;
        samples.push(used as f64 * 1e9 / elapsed);
        let _ = client.child.kill();
        let _ = client.child.wait();
    }

    session.finish(ctx)?;

    Ok(vec![("CPU under 120 Hz client".into(), samples)])
}

/// GPU memory in bytes retained by the compositor, summed once per DRM client.
pub fn driver_bytes(pid: u32) -> i64 {
    let mut by_client: BTreeMap<(String, String), i64> = BTreeMap::new();
    let entries = fs::read_dir(format!("/proc/{pid}/fdinfo"))
        .into_iter()
        .flatten()
        .flatten();

    for entry in entries {
        let Ok(content) = fs::read_to_string(entry.path()) else {
            continue;
        };

        let data: BTreeMap<&str, &str> = content
            .lines()
            .filter_map(|line| line.split_once(':').map(|(k, v)| (k, v.trim())))
            .collect();

        if data.get("drm-driver") != Some(&GPU_DRIVER) {
            continue;
        }

        let key = (
            data.get("drm-pdev").unwrap_or(&"").to_string(),
            data.get("drm-client-id").unwrap_or(&"").to_string(),
        );
        let total = GPU_MEMORY_FIELDS
            .iter()
            .filter_map(|name| {
                data.get(name)?
                    .split_whitespace()
                    .next()?
                    .parse::<i64>()
                    .ok()
            })
            .sum::<i64>();
        by_client.insert(key, total * KIB);
    }

    by_client.values().sum()
}

/// Idle wakeups, memory and retained GPU bytes with one mapped client.
fn footprint(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let bench = session.bench.clone();
    let client = session.spawn(
        &bench,
        &["surface", "ready-keys"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    client.receive(Some("shown"), ctx.timeout)?;
    let pid = session.wm.pid();
    let mut window = Window::new(false);
    window.sample(pid, Edge::Start, false)?;
    std::thread::sleep(IDLE_WINDOW);
    window.sample(pid, Edge::End, false)?;
    let metric = |name: &str| {
        window
            .metrics
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.as_f64())
            .unwrap_or(0.0)
    };

    let peak = fields(Path::new(&format!("/proc/{pid}/status")))?
        .get("VmHWM")
        .copied()
        .unwrap_or(0);
    let driver = driver_bytes(pid);
    session.finish(ctx)?;

    Ok(vec![
        ("Idle wakeups/s".into(), vec![metric("wakeups_per_s")]),
        ("Idle PSS KiB".into(), vec![metric("pss_kib")]),
        ("Peak RSS KiB".into(), vec![peak as f64]),
        ("Retained RADV bytes".into(), vec![driver as f64]),
    ])
}

fn print_rows(measurements: Results, size: &str, run: usize) {
    for (name, samples) in measurements {
        let mut fields = vec![
            ("operation", text(&name)),
            ("size", text(size)),
            ("effects", text("off")),
            ("run", Json::Num(run as f64)),
        ];
        let Json::Obj(summary) = stats(&samples) else {
            continue;
        };

        let mut row = obj(std::mem::take(&mut fields));

        if let Json::Obj(items) = &mut row {
            items.extend(summary);
        }

        println!("{}", row.write());
    }
}

/// Print one JSON row per scenario metric, run and output size.
pub fn run(binary: &Path) -> Result<()> {
    let exe = binary
        .canonicalize()
        .map_err(|e| format!("{}: {e}", binary.display()))?;
    let mut ctx = Ctx::new(exe);

    for (name, value) in std::env::vars().filter(|(name, _)| name.starts_with("WM_BENCH_")) {
        ctx.set(&name, &value);
    }

    ctx.set("WM_BENCH_COMPOSE", "1");
    let directory = tempdir("bench-gpu")?;
    let config = directory.join("config");
    fs::write(&config, "").map_err(|e| e.to_string())?;
    ctx.set("WM_BENCH_CONFIG", &config.display().to_string());
    let scenarios: [Measure; 4] = [commit_cost, active_cpu, terminal_line, footprint];
    let outcome = OUTPUT_SIZES.iter().try_for_each(|size| {
        ctx.size = (*size).to_owned();

        scenarios.iter().try_for_each(|scenario| {
            (1..=RUNS_PER_SCENARIO).try_for_each(|run| {
                let rows = scenario(&mut ctx, SCENARIO_FRAMES)?;
                print_rows(rows, size, run);

                Ok::<(), String>(())
            })
        })
    });
    let _ = fs::remove_dir_all(&directory);

    outcome
}

/// `bench-gpu WM_BENCH_BINARY`.
pub fn command(args: &[String]) -> ExitCode {
    crate::common::finish(match args.first() {
        Some(binary) => slot::claim().and_then(|()| run(Path::new(binary))),
        None => Err("usage: bench-gpu WM_BENCH_BINARY".into()),
    })
}
