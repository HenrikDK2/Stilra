//! `bench-tearing`: fullscreen video frame CPU and idle resources on private headless outputs.

use crate::client::Pipes;
use crate::common::{Result, finish};
use crate::session::Session;
use crate::stats::{Row, median, percentile};
use crate::{slot, steps};
use std::path::PathBuf;
use std::process::ExitCode;

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let bin = PathBuf::from(
        args.first()
            .ok_or("usage: bench-tearing BIN_DIR [--smoke] [--kms-fake]")?,
    );
    let bin = bin
        .canonicalize()
        .map_err(|e| format!("{}: {e}", bin.display()))?;
    let count = if args.iter().any(|a| a == "--smoke") {
        1
    } else {
        100
    };
    let kms = args.iter().any(|a| a == "--kms-fake");
    slot::claim()?;

    for size in SIZES {
        for policy in ["off", "on"] {
            let row = if kms {
                measure_kms(&bin, size, policy, count)?
            } else {
                measure(&bin, size, policy, count)?
            };
            row.print();
        }
    }

    Ok(())
}

fn client_pipes() -> Pipes {
    Pipes {
        stdin: true,
        stdout: true,
        stderr: false,
    }
}

fn has(events: &[Vec<String>], first: &str, second: Option<&str>) -> bool {
    events.iter().any(|row| {
        row.first().is_some_and(|f| f == first)
            && second.is_none_or(|s| row.get(1).is_some_and(|v| v == s))
    })
}

fn measure(bin: &std::path::Path, size: &str, policy: &str, count: usize) -> Result<Row> {
    let env = [
        ("WM_BENCH_CONTENT", "video"),
        ("WM_BENCH_SIZE", size),
        ("WM_BENCH_COMPOSE", "1"),
    ];
    let config = format!("allow-tearing = {policy}\n");
    let mut session = Session::start(bin, &["--size", size], &env, Some(&config))?;
    let mut client = session.bench_tool(&["surface", "step", "tearing"], client_pipes())?;
    client.wait_stdout("shown")?;
    let measured = steps::drive(&session, &mut client, count)?;
    let (pss, wakes) = steps::idle_window(session.wm_pid)?;
    let events = session.finish()?;
    let expected = if policy == "on" { "async" } else { "vsync" };

    if !has(&events, "present", Some("path=direct")) {
        return Err("no direct present in trace".into());
    }

    let flip = events
        .iter()
        .rev()
        .find(|row| row.first().is_some_and(|f| f == "flip"));

    if flip.and_then(|row| row.get(1)).map(String::as_str) != Some(expected) {
        return Err(format!("last flip is not {expected}"));
    }

    let compose: Vec<f64> = events
        .iter()
        .filter(|row| row.first().is_some_and(|f| f == "compose-ns"))
        .filter_map(|row| row.get(1)?.parse::<f64>().ok().map(|v| v / 1000.0))
        .collect();
    let compose = compose[compose.len().saturating_sub(count)..].to_vec();

    if compose.len() != count {
        return Err(format!(
            "expected {count} compose-ns rows, got {}",
            compose.len()
        ));
    }

    Ok(Row::default()
        .text("size", size)
        .text("mode", expected)
        .float("compose_p50_us", median(&compose))
        .float("compose_p99_us", percentile(&compose, 0.99))
        .float("cpu_p50_us", median(&measured.cpu_us))
        .float("cpu_p99_us", percentile(&measured.cpu_us, 0.99))
        .int("pss_kib", pss)
        .int("idle_wakeups", wakes))
}

/// Commit to callback with software pixels and the fake DRM clock.
fn measure_kms(bin: &std::path::Path, size: &str, policy: &str, count: usize) -> Result<Row> {
    let env = [("WM_BENCH_CONTENT", "video"), ("WM_BENCH_SIZE", size)];
    let args = [
        "--size",
        size,
        "--renderer",
        "software",
        "--planes",
        "default",
        "--kms-fake",
        "clock",
        "--vrr",
        policy,
    ];
    let mut session = Session::start(bin, &args, &env, Some(""))?;
    let mut client = session.bench_tool(&["surface", "step", "tearing"], client_pipes())?;
    client.wait_stdout("shown")?;
    let measured = steps::drive(&session, &mut client, count)?;
    let (pss, wakes) = steps::idle_window(session.wm_pid)?;
    let events = session.finish()?;
    let vrr = if policy == "on" { "1" } else { "0" };

    if !has(&events, "kms-vrr", Some(vrr)) || !has(&events, "present_kernel_ns", None) {
        return Err("trace lacks kms-vrr or present_kernel_ns rows".into());
    }

    Ok(Row::default()
        .text("size", size)
        .text("mode", &format!("kms-fake-vrr-{policy}"))
        .float("callback_p50_us", median(&measured.wall_us))
        .float("callback_p99_us", percentile(&measured.wall_us, 0.99))
        .float("cpu_p50_us", median(&measured.cpu_us))
        .float("cpu_p99_us", percentile(&measured.cpu_us, 0.99))
        .int("pss_kib", pss)
        .int("idle_wakeups", wakes))
}
