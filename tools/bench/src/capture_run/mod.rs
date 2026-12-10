//! `bench-capture`: output and window capture copy cost on private headless outputs (port of
//! scripts/bench/bench-capture, bench_capture_portal.py and lock_flow.py).
//!
//! Usage: bench-capture RELEASE_DIR [--smoke] [KIND ...]
//! [--ring|--gpu|--hdr|--locked|--per-output|--rotated|--portal-window]
//! KIND is shm, sealed or dmabuf for ext-image-copy-capture, or wlr-shm, wlr-sealed or
//! wlr-dmabuf for wlr-screencopy copy_with_damage. Prints main-thread copy time per delivered
//! frame (p50/p99 µs) per source, content and client buffer kind at 1920x1080 and 5120x1440,
//! then compose cost with and without capture or share, HDR fallback, cursor-only frames, idle
//! wakeups and PSS, and the wm-portal PipeWire stream cost.

mod client;
mod copies;
mod lock;
mod portal;
pub(crate) mod summary;
mod tables;

use crate::common::{Result, finish};
use crate::slot;
use crate::stage::build::{profile, target_directory};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use tables::Plan;

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

/// The `bench capture` mode: build the benchmark binaries, then run on them.
pub fn capture_mode() -> Result<()> {
    let status = Command::new("cargo")
        .args(["build", "--locked", "--profile", &profile()])
        .args([
            "-p",
            "wm",
            "-p",
            "wm-bench",
            "--bins",
            "--example",
            "flow-client",
        ])
        .status()
        .map_err(|e| format!("cargo: {e}"))?;

    if !status.success() {
        return Err(format!("cargo build failed: {status}"));
    }

    let directory = target_directory()?.join(profile());

    execute(&directory, &[])
}

fn body(args: &[String]) -> Result<()> {
    let directory = args
        .first()
        .ok_or("usage: bench-capture RELEASE_DIR [--smoke] [KIND ...] [--ring|--hdr|...]")?;
    let directory = PathBuf::from(directory)
        .canonicalize()
        .map_err(|e| format!("{directory}: {e}"))?;

    execute(&directory, &args[1..])
}

fn execute(bin: &std::path::Path, args: &[String]) -> Result<()> {
    slot::claim()?;
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let smoke = has("--smoke");
    let plan = Plan {
        frames: if smoke { 2 } else { 120 },
        pairs: if smoke { 1 } else { 8 },
    };

    let selected: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .collect();
    let kinds = tables::buffers(&selected);

    if has("--portal-window") {
        tables::portal_window_table(bin, plan.frames)
    } else if has("--ring") {
        tables::ring_table(bin, plan)
    } else if has("--gpu") {
        tables::gpu_rows(bin, plan.frames)
    } else if has("--locked") {
        lock::locked_table(bin, plan.frames)
    } else if has("--rotated") {
        tables::rotated_table(bin, plan, &kinds)
    } else if has("--per-output") {
        tables::per_output_rows(bin, plan.frames)
    } else if has("--hdr") {
        tables::hdr_table(bin, plan.frames)
    } else {
        tables::default_tables(bin, plan, &kinds)
    }
}
