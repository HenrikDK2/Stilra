//! Wallpaper kernel and MPRIS event rows of the components area (port of bench_components.py).

use super::build::{MPRIS_EVENTS, Snapshot, WALLPAPER_KERNELS};
use super::measure::Plan;
use super::report::{obj, stats, text};
use super::resources::counters;
use super::suite::OUTPUT_SIZES;
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const FIXTURE_SEED: &str = "29";
const RESAMPLE_SIZE: &str = "1280x720";
const BASE_TIMEOUT_SECONDS: u64 = 30;
const SAMPLES_PER_TIMEOUT_SECOND: u64 = 4;
/// The child CPU is the last reading before exit, so the poll bounds the unseen tail.
const CPU_POLL: Duration = Duration::from_micros(200);

/// Rows of the kernel examples, after the compositor rows; empty for other areas.
pub fn rows(out: &Path, snapshot: &Snapshot, plan: &Plan) -> Result<Vec<Json>> {
    if plan.area != Some("components") {
        return Ok(Vec::new());
    }

    let wanted = |name: &str| plan.only.is_empty() || plan.only.iter().any(|o| o == name);
    let mut rows = Vec::new();

    if wanted("wallpaper_kernels") {
        rows.extend(wallpaper_rows(out, snapshot, plan)?);
    }

    if wanted("mpris_events") {
        rows.extend(mpris_rows(snapshot, plan)?);
    }

    Ok(rows)
}

fn fixture(snapshot: &Snapshot, path: &Path, size: &str) -> Result<()> {
    if path.exists() {
        return Ok(());
    }

    let status = Command::new(snapshot.wm_bench())
        .args(["wallpaper", size, FIXTURE_SEED])
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("wm-bench wallpaper {size} failed: {status}"))
}

fn wallpaper_rows(out: &Path, snapshot: &Snapshot, plan: &Plan) -> Result<Vec<Json>> {
    let fixtures = out.parent().unwrap_or(out).join("component-fixtures");
    fs::create_dir_all(&fixtures).map_err(|e| e.to_string())?;
    let resample_source = fixtures.join(format!("{RESAMPLE_SIZE}.ppm"));
    fixture(snapshot, &resample_source, RESAMPLE_SIZE)?;
    let kernels = snapshot.directory.join(WALLPAPER_KERNELS);
    let count = plan.count.to_string();
    let sizes = OUTPUT_SIZES
        .iter()
        .filter(|size| plan.sizes.is_empty() || plan.sizes.iter().any(|s| s == **size));
    let mut rows = Vec::new();

    for size in sizes {
        let image = fixtures.join(format!("{size}.ppm"));
        fixture(snapshot, &image, size)?;

        for run in plan.first..=plan.repeats {
            for (operation, title) in [
                ("decode", "Wallpaper PPM decode"),
                ("scale", "Wallpaper native-size placement"),
                ("slide", "Wallpaper first slide paint"),
            ] {
                let mut command = Command::new(&kernels);
                command.args([operation, &count]).arg(&image);
                rows.push(process_row(title, size, run, plan.count, command)?);
            }

            let mut command = Command::new(&kernels);
            command
                .args(["resample", &count])
                .arg(&resample_source)
                .arg(size);
            rows.push(process_row(
                "Wallpaper fill resampling",
                size,
                run,
                plan.count,
                command,
            )?);
        }
    }

    Ok(rows)
}

fn mpris_rows(snapshot: &Snapshot, plan: &Plan) -> Result<Vec<Json>> {
    let events: PathBuf = snapshot.directory.join(MPRIS_EVENTS);
    let mut rows = Vec::new();

    for run in plan.first..=plan.repeats {
        for (operation, title) in [
            ("repeat", "MPRIS repeat metadata"),
            ("change", "MPRIS changed title"),
        ] {
            let mut command = Command::new(&events);
            command.args([operation, &plan.count.to_string()]);
            rows.push(process_row(title, "headless", run, plan.count, command)?);
        }
    }

    Ok(rows)
}

/// Run `command`, which prints one integer sample per line; return its row.
fn process_row(
    title: &str,
    size: &str,
    run: usize,
    count: usize,
    mut command: Command,
) -> Result<Json> {
    let limit = BASE_TIMEOUT_SECONDS + count as u64 / SAMPLES_PER_TIMEOUT_SECOND;
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{command:?}: {e}"))?;
    let end = Instant::now() + Duration::from_secs(limit);
    let mut cpu_ns = 0;

    loop {
        if let Ok(now) = counters(child.id()) {
            cpu_ns = cpu_ns.max(now.cpu_ns);
        }

        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(format!("{title}: {command:?} failed: {status}"));
            }

            break;
        }

        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();

            return Err(format!("{title}: timed out after {limit}s"));
        }

        sleep(CPU_POLL);
    }

    let mut output = String::new();
    child
        .stdout
        .take()
        .ok_or("no child output")?
        .read_to_string(&mut output)
        .map_err(|e| e.to_string())?;
    let samples: Vec<f64> = output
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();

    if samples.len() != count || output.lines().count() != count {
        return Err(format!("{title}: wrong sample count"));
    }

    Ok(obj(vec![
        ("operation", text(title)),
        ("area", text("components")),
        ("size", text(size)),
        ("renderer", text("client")),
        ("effects", text("off")),
        ("run", Json::Num(run as f64)),
        ("latency_ns", stats(&samples)),
        ("cpu_ns", Json::Num(cpu_ns as f64)),
        ("rss_kib", Json::Null),
        ("pss_kib", Json::Null),
        ("wakeups", Json::Null),
        ("gpu_ns", Json::Null),
    ]))
}
