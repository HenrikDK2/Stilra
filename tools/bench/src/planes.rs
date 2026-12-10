//! `bench-planes`: plane planner cost per frame on private headless outputs (`--planes default`).
//!
//! Scenarios: a fullscreen video (primary scanout) and a tiled video beside two windows (overlay
//! plus composition). Each runs with and without the planner so the wm CPU per frame shows the
//! planner's share.

use crate::client::Pipes;
use crate::common::{Result, finish};
use crate::session::Session;
use crate::stats::{Row, median, percentile};
use crate::{slot, steps};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let bin = PathBuf::from(
        args.first()
            .ok_or("usage: bench-planes BIN_DIR [--smoke]")?,
    );
    let bin = bin
        .canonicalize()
        .map_err(|e| format!("{}: {e}", bin.display()))?;
    let count = if args.iter().any(|a| a == "--smoke") {
        1
    } else {
        200
    };
    slot::claim()?;

    if udmabuf_available() {
        for format in ["nv12", "p010"] {
            yuv_overlay(&bin, format)?;
        }
    }

    for size in ["1920x1080", "5120x1440"] {
        for scenario in ["fullscreen", "tiled"] {
            for planner in [false, true] {
                measure(&bin, size, scenario, planner, count)?.print();
            }
        }
    }

    Ok(())
}

fn udmabuf_available() -> bool {
    if OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/udmabuf")
        .is_ok()
    {
        return true;
    }

    println!("SKIP dma-buf import: /dev/udmabuf unavailable");

    false
}

fn column(events: &[Vec<String>], name: &str) -> Vec<Vec<String>> {
    events
        .iter()
        .filter(|row| row.first().is_some_and(|f| f == name))
        .cloned()
        .collect()
}

/// A hardware-decoded style YUV client must land on an overlay plane.
fn yuv_overlay(bin: &Path, format: &str) -> Result<()> {
    let args = ["--planes", "default", "--kms-fake", "default"];
    let mut session = Session::start(bin, &args, &[("WM_BENCH_COMPOSE", "1")], None)?;
    let mode = format!("dma-yuv:{format}:bt601:limited");
    let helper = session.helper();
    let mut client = session.spawn(
        &helper,
        &["95", &mode],
        &[],
        Pipes {
            stdin: true,
            stdout: false,
            stderr: true,
        },
    )?;
    client.wait_stderr("dma frame")?;
    let events = session.finish()?;
    let timings: Vec<i64> = column(&events, "planes-ns")
        .iter()
        .filter_map(|r| r.get(1)?.parse().ok())
        .collect();

    if !column(&events, "kms")
        .iter()
        .any(|row| row.join(" ").contains("overlay0"))
    {
        return Err(format!("{format}: no kms row on overlay0"));
    }

    let last = timings.last().ok_or("no planes-ns row")?;
    Row::default()
        .text("scenario", format)
        .int("planner_ns", *last)
        .print();

    Ok(())
}

fn measure(bin: &Path, size: &str, scenario: &str, planner: bool, count: usize) -> Result<Row> {
    let env = [
        ("WM_BENCH_CONTENT", "video"),
        ("WM_BENCH_SIZE", size),
        ("WM_BENCH_COMPOSE", "1"),
    ];
    let mut args = vec!["--size", size];

    if planner {
        args.extend(["--planes", "default"]);
    }

    let mut session = Session::start(bin, &args, &env, None)?;
    // Dropping a client closes its stderr pipe and the next log write would kill it.
    let mut keep = Vec::new();

    if scenario == "tiled" {
        keep.push(session.client("95", &[])?);
        keep.push(session.client("61", &[])?);
    }

    let mut surface = vec!["surface", "step"];

    if scenario == "fullscreen" {
        surface.push("tearing");
    }

    let mut client = session.bench_tool(
        &surface,
        Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        },
    )?;
    client.wait_stdout("shown")?;
    let measured = steps::drive(&session, &mut client, count)?;
    let (pss, wakes) = steps::idle_window(session.wm_pid)?;
    let events = session.finish()?;
    let mut row = Row::default()
        .text("size", size)
        .text("scenario", scenario)
        .flag("planner", planner)
        .float("cpu_p50_us", median(&measured.cpu_us))
        .float("cpu_p99_us", percentile(&measured.cpu_us, 0.99))
        .int("pss_kib", pss)
        .int("idle_wakeups", wakes);

    if planner {
        let all: Vec<f64> = column(&events, "planes-ns")
            .iter()
            .filter_map(|r| r.get(1)?.parse::<f64>().ok().map(|v| v / 1000.0))
            .collect();
        let tail = all[all.len().saturating_sub(count)..].to_vec();

        if tail.len() != count {
            return Err(format!(
                "expected {count} planes-ns rows, got {}",
                tail.len()
            ));
        }

        let plan = column(&events, "planes")
            .last()
            .map(|r| r[1..].join(" "))
            .ok_or("no planes row")?;
        row = row
            .text("plan", &plan)
            .float("planner_p50_us", median(&tail))
            .float("planner_p99_us", percentile(&tail, 0.99));
    }

    Ok(row)
}
