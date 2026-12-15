//! `bench-screenshot`: screenshot latency, Return in the Print picker until the PNG is written
//! (port of scripts/bench/bench-screenshot).
//!
//! Real headless wm and wm-portal at 1080p and 5120x1440, each repeated; prints median and range
//! in ms. Usage: bench-screenshot BIN_DIR [repeats] | BIN_DIR --suite SIZE RENDERER COUNT
//! (JSON rows: the portal flow, then the local `screenshot --full` client).

pub(crate) mod picker;

use crate::capture_run::summary::nearest_rank;
use crate::client::{Pipes, Proc};
use crate::common::rx::re;
use crate::common::{Result, finish};
use crate::fixture_io::{Scratch, finished_names, wait_match, wait_new_name};
use crate::frame::wait_exit;
use crate::session::Session;
use crate::slot;
use crate::stats::median;
use crate::umbrella::flow::send_keys;
use picker::picker_session;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const SIZES: [(usize, usize); 2] = [(1920, 1080), (5120, 1440)];
const NAME_TIMEOUT: Duration = Duration::from_secs(10);
const SURFACE_PIPES: Pipes = Pipes {
    stdin: false,
    stdout: true,
    stderr: false,
};

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn renderer_env(renderer: Option<&str>) -> Vec<(&'static str, Option<&'static str>)> {
    if renderer == Some("vulkan") {
        vec![("WM_VK_RENDER_NODE", Some("0"))]
    } else {
        Vec::new()
    }
}

/// A fullscreen photo the shot captures; returns once it is shown.
fn show_photo(session: &mut Session, bin: &Path, size: &str) -> Result<Proc> {
    let env = [
        ("WM_BENCH_CONTENT".to_owned(), "photo".to_owned()),
        ("WM_BENCH_SIZE".to_owned(), size.to_owned()),
    ];
    let mut surface = session.spawn(
        &bin.join("wm-bench"),
        &["surface", "ready-keys"],
        &env,
        SURFACE_PIPES,
    )?;
    wait_match(
        surface.stdout.as_mut().ok_or("surface stdout")?,
        re("^shown$"),
    )?;

    // The caller keeps the pipe open: the surface prints again when keys arrive.
    Ok(surface)
}

/// One portal screenshot: nanoseconds from Return until the PNG exists, and its size in bytes.
fn once(bin: &Path, size: (usize, usize), renderer: Option<&str>) -> Result<(i64, i64)> {
    let pictures = Scratch::new("wm-shots-").map_err(|e| e.to_string())?;
    let folder = pictures.path().join("Screenshots");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let directory = pictures.path().display().to_string();
    let mut env = vec![
        ("XDG_PICTURES_DIR", Some(directory.as_str())),
        ("WAYLAND_DEBUG", None),
    ];
    env.extend(renderer_env(renderer));
    let mut shot = picker_session(bin, size, renderer, &env)?;
    let _surface = show_photo(&mut shot.session, bin, &format!("{}x{}", size.0, size.1))?;
    shot.open_screenshot_picker()?;
    send_keys(&mut shot.session, &["ctrl+1"])?;
    shot.released()?;
    send_keys(&mut shot.session, &["1"])?;
    shot.released()?;
    let seen = finished_names(&folder, ".png");
    let start = Instant::now();
    send_keys(&mut shot.session, &["Return"])?;
    let name = wait_new_name(&folder, ".png", &seen, NAME_TIMEOUT)?;
    let elapsed = start.elapsed().as_nanos() as i64;
    shot.wait_log(r"-> wm_share_v1@\d+\.still_source")?;
    shot.wait_log(r"-> wm_share_session_v1@\d+\.stop")?;
    let bytes = fs::metadata(folder.join(name))
        .map_err(|e| e.to_string())?
        .len();

    Ok((elapsed, bytes as i64))
}

/// `count` local `screenshot --full` runs: nanoseconds until the PNG exists, and its bytes.
fn local_shots(bin: &Path, size: &str, renderer: &str, count: usize) -> Result<Vec<(i64, i64)>> {
    let env = renderer_env(Some(renderer));
    let mut session =
        Session::start_env(bin, &["--size", size, "--renderer", renderer], &env, None)?;
    let _surface = show_photo(&mut session, bin, size)?;
    let folder = session.path.join("pictures/Screenshots");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let mut shots = Vec::new();

    for _ in 0..count {
        let seen = finished_names(&folder, ".png");
        let start = Instant::now();
        let client = session.spawn(&bin.join("screenshot"), &["--full"], &[], no_pipes())?;
        let name = wait_new_name(&folder, ".png", &seen, NAME_TIMEOUT)?;
        let elapsed = start.elapsed().as_nanos() as i64;

        if wait_exit(client.pid, NAME_TIMEOUT)? != 0 {
            return Err("screenshot client failed".into());
        }

        let path = folder.join(name);
        let bytes = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        fs::remove_file(&path).map_err(|e| e.to_string())?;
        shots.push((elapsed, bytes as i64));
    }

    Ok(shots)
}

fn no_pipes() -> Pipes {
    Pipes {
        stdin: false,
        stdout: false,
        stderr: false,
    }
}

/// `{"n": .., "min": .., "p50": .., "p95": .., "p99": .., "max": ..}` in json.dumps layout.
pub fn summary_json(values: &[i64]) -> String {
    let rank =
        |percentile| nearest_rank(values, percentile).map_or("null".into(), |v| v.to_string());
    let edge = |last: bool| {
        let value = if last {
            values.iter().max()
        } else {
            values.iter().min()
        };

        value.map_or("null".into(), ToString::to_string)
    };

    format!(
        "{{\"n\": {}, \"min\": {}, \"p50\": {}, \"p95\": {}, \"p99\": {}, \"max\": {}}}",
        values.len(),
        edge(false),
        rank(50),
        rank(95),
        rank(99),
        edge(true)
    )
}

/// One suite row: operation name, latency and PNG size summaries.
pub fn suite_row(operation: &str, shots: &[(i64, i64)]) -> String {
    let latency: Vec<i64> = shots.iter().map(|shot| shot.0).collect();
    let bytes: Vec<i64> = shots.iter().map(|shot| shot.1).collect();

    format!(
        "{{\"operation\": \"{operation}\", \"latency_ns\": {}, \"png_bytes\": {}}}",
        summary_json(&latency),
        summary_json(&bytes)
    )
}

/// The default report line of one size (milliseconds, median and range).
pub fn size_line(size: (usize, usize), shots: &[(i64, i64)]) -> String {
    let mut times: Vec<f64> = shots
        .iter()
        .map(|shot| shot.0 as f64 / 1_000_000.0)
        .collect();
    times.sort_by(f64::total_cmp);

    format!(
        "{}x{}: median {:.0} ms, min {:.0}, max {:.0}, png {} KiB",
        size.0,
        size.1,
        median(&times),
        times[0],
        times[times.len() - 1],
        shots[0].1 / 1024
    )
}

fn suite(bin: &Path, size: &str, renderer: &str, count: usize) -> Result<()> {
    let (width, height) = size.split_once('x').ok_or("SIZE is not WxH")?;
    let output = |text: &str| {
        text.parse::<usize>()
            .map_err(|e| format!("SIZE {size}: {e}"))
    };

    let output = (output(width)?, output(height)?);
    let portal = (0..count)
        .map(|_| once(bin, output, Some(renderer)))
        .collect::<Result<Vec<_>>>()?;
    println!("{}", suite_row("Portal screenshot to file", &portal));
    let local = local_shots(bin, size, renderer, count)?;
    println!("{}", suite_row("Local screenshot to file", &local));

    Ok(())
}

fn body(args: &[String]) -> Result<()> {
    let usage = "usage: bench-screenshot BIN_DIR [repeats] | BIN_DIR --suite SIZE RENDERER COUNT";
    let directory = args.first().ok_or(usage)?;
    let bin: PathBuf = PathBuf::from(directory)
        .canonicalize()
        .map_err(|e| format!("{directory}: {e}"))?;

    if args.get(1).map(String::as_str) == Some("--suite") {
        let [size, renderer, count] = &args[2..] else {
            return Err(usage.into());
        };

        let count = count.parse().map_err(|e| format!("COUNT: {e}"))?;

        return suite(&bin, size, renderer, count);
    }

    slot::claim()?;

    let repeats: usize = match args.get(1) {
        Some(text) => text.parse().map_err(|e| format!("repeats: {e}"))?,
        None => 5,
    };

    for size in SIZES {
        let shots = (0..repeats)
            .map(|_| once(&bin, size, None))
            .collect::<Result<Vec<_>>>()?;

        if shots.is_empty() {
            return Err("repeats must be positive".into());
        }

        println!("{}", size_line(size, &shots));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_rows_match_the_python_json_layout() {
        let row = suite_row(
            "Local screenshot to file",
            &[(300, 10), (100, 12), (200, 11)],
        );

        assert_eq!(
            row,
            concat!(
                r#"{"operation": "Local screenshot to file", "latency_ns": "#,
                r#"{"n": 3, "min": 100, "p50": 200, "p95": 300, "p99": 300, "max": 300}, "#,
                r#""png_bytes": {"n": 3, "min": 10, "p50": 11, "p95": 12, "p99": 12, "#,
                r#""max": 12}}"#
            )
        );
        assert!(summary_json(&[]).contains("\"n\": 0, \"min\": null"));
    }

    #[test]
    fn size_line_reports_median_range_and_kib() {
        let shots = [(30_000_000, 20_480), (10_000_000, 1), (20_000_000, 2)];

        assert_eq!(
            size_line((1920, 1080), &shots),
            "1920x1080: median 20 ms, min 10, max 30, png 20 KiB"
        );
    }
}
