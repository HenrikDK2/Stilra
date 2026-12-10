//! The report modes of `bench` (full report, output-color, effects, capture) and the
//! bench-gpu and bench-screenshot commands. Ports of bench.py's runners, bench_report.py,
//! bench_markdown.py, bench_latency.py and the bench-* executables.

pub mod deps;
mod effects;
mod effects_client;
mod effects_opts;
mod effects_run;
mod effects_trace;
pub(crate) mod flow;
mod gpu;
mod icc;
mod latency;
mod machine;
mod markdown;
mod output_color;
mod output_color_load;
mod report;
#[cfg(test)]
mod report_tests;

use crate::common::Result;
use crate::stage::build::{build_snapshot, profile, target_directory};
use crate::stage::runner::{claim_timed, tempdir};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use gpu::command as gpu_command;

const REEXEC_OUT: &str = "STILRA_BENCH_REPORT_OUT";

/// `cargo` with the bench profile; stdout and stderr are inherited.
fn cargo(args: &[&str], env: &[(&str, &str)]) -> Result<()> {
    let status = Command::new("cargo")
        .args([args[0], "--locked", "--profile", &profile()])
        .args(&args[1..])
        .envs(env.iter().copied())
        .status()
        .map_err(|e| format!("cargo: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cargo {} failed: {status}", args[0]))
}

fn profile_directory() -> Result<PathBuf> {
    Ok(target_directory()?.join(profile()))
}

fn clock_ticks() -> Result<String> {
    let output = Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .map_err(|e| format!("getconf: {e}"))?;

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Pool cost test, then the output color benchmark on fresh builds of the bench profile.
pub fn output_color_mode() -> Result<()> {
    println!("| Kernel | Rows | Threads | p50 ms | p99 ms | CPU ms/frame |");
    let ticks = clock_ticks()?;
    let test = [
        "test",
        "-p",
        "stilra-color",
        "--test",
        "patches",
        "pool_cost",
        "--",
        "--ignored",
        "--nocapture",
    ];
    cargo(&test, &[("WM_BENCH_CLK_TCK", &ticks)])?;
    cargo(&["build", "-p", "wm", "-p", "wm-bench"], &[])?;

    output_color::run(&profile_directory()?, &[])
}

pub fn effects_mode() -> Result<()> {
    cargo(
        &["build", "-p", "wm", "-p", "wm-bench", "-p", "wm-wallpaper"],
        &[],
    )?;

    effects::run(&profile_directory()?, &[])
}

/// The full desktop report. The wallpaper cache variable must reach the in-process drivers, and
/// this process cannot set its own environment, so the work runs in a child with it.
pub fn full_report(quick: bool, release: Option<&Path>, competitors: bool) -> Result<()> {
    let Some(out) = std::env::var_os(REEXEC_OUT).map(PathBuf::from) else {
        let out = tempdir("bench")?;
        let outcome = rerun(&out);
        let _ = fs::remove_dir_all(&out);

        return outcome;
    };

    let snapshot = build_snapshot(&out, false, release, None, &[])?;
    claim_timed()?;

    report::report(quick, &out, &snapshot, competitors)
}

fn rerun(out: &Path) -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let status = Command::new(exe)
        .args(std::env::args().skip(1))
        .env(REEXEC_OUT, out)
        .env("WM_BENCH_WALLPAPER_CACHE", out.join("wallpapers"))
        .status()
        .map_err(|e| e.to_string())?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("bench report failed: {status}"))
}
