//! `bench-stage2`: repeat-based baselines in private headless sessions (port of bench_stage2.py).

use super::args::{Args, Role};
use super::build::{build_snapshot, git_revision};
use super::measure::Plan;
use super::report::{hostname_hash, make_stage2_report, write_report};
use super::runner::{REPEATS, SAMPLES, capture_rows};
use super::suite::{MINIMAL_SAMPLES, area_accepts_selection, scenario_names};
use crate::common::Result;
use crate::common::json::Json;
use crate::slot;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DIRECTORY: &str = "docs/performance/benchmarks";

fn destination(args: &Args, suffix: &str) -> Result<PathBuf> {
    if !args.only.is_empty() && args.output.is_none() {
        return Err("error: --only requires --output for the partial report".into());
    }

    Ok(args.output.clone().unwrap_or_else(|| {
        Path::new(DIRECTORY).join(format!("stage2-{}{suffix}.json", hostname_hash()))
    }))
}

fn suffix(args: &Args) -> String {
    let mut suffix = String::new();

    if args.software_only {
        suffix.push_str("-software");
    }

    if args.stage.gpu_dmabuf {
        suffix = "-gpu-dmabuf".into();
    }

    if args.stage.smoke {
        suffix.push_str("-smoke");
    }

    if args.full {
        suffix.push_str("-full");
    }

    if let Some(area) = &args.area {
        suffix.push('-');
        suffix.push_str(area);
    }

    suffix
}

fn check(args: &Args) -> Result<()> {
    if args.stage.input_trace && args.release_dir.is_some() {
        return Err(
            "error: --input-trace builds its own release and cannot use --release-dir".into(),
        );
    }

    if args.stage.gpu_dmabuf && !args.only.is_empty() {
        return Err("error: --only cannot be used with --gpu-dmabuf".into());
    }

    if args.stage.gpu_dmabuf && args.area.is_some() {
        return Err("error: --gpu-dmabuf runs without --area".into());
    }

    let startup = scenario_names(Some("startup"));

    if args.area.is_none() && args.only.iter().any(|o| startup.contains(&o.as_str())) {
        return Err("error: startup scenarios require --area startup".into());
    }

    if let Some(area) = args.area.as_deref()
        && !args.only.is_empty()
        && !area_accepts_selection(area, &args.only)
    {
        return Err("error: --only with --area requires workloads from the selected area".into());
    }

    Ok(())
}

/// Hold the host slot and run the real work in the sandbox, then publish its report.
fn run_sandboxed(args: &Args, destination: &Path) -> Result<()> {
    slot::claim()?;
    fs::create_dir_all(".target").map_err(|e| e.to_string())?;
    let directory = PathBuf::from(format!(".target/stage2-{}", std::process::id()));
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let report = directory.join("stage2.json");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut forwarded: Vec<String> = std::env::args().skip(2).collect();
    forwarded.retain(|a| a != "--sandbox");
    let _ = args;
    let mut command = Command::new("scripts/dev/sandbox");
    command
        .arg(&me)
        .arg("bench-stage2")
        .args(&forwarded)
        .args(["--inner", "--keep-checkpoint", "--output"])
        .arg(&report)
        .env("WM_BENCH_REVISION", git_revision());
    slot::mark_child(&mut command);
    let status = command
        .status()
        .map_err(|e| format!("scripts/dev/sandbox: {e}"))?;

    if status.success() {
        let text = fs::read_to_string(&report).map_err(|e| e.to_string())?;
        write_report(destination, &Json::parse(&text)?)?;
        let _ = fs::remove_dir_all(&directory);

        return Ok(());
    }

    let kept: Vec<_> = fs::read_dir(&directory)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with(".partial.jsonl"))
                .collect()
        })
        .unwrap_or_default();

    for checkpoint in &kept {
        eprintln!("Stage 2 checkpoint retained at {}", checkpoint.display());
    }

    if kept.is_empty() {
        let _ = fs::remove_dir_all(&directory);
    }

    Err(format!("sandboxed stage 2 run failed: {status}"))
}

pub fn run(args: &Args) -> Result<()> {
    check(args)?;
    let expanded = args.full || !args.only.is_empty() || args.stage.gpu_dmabuf;
    let destination = destination(args, &suffix(args))?;

    if args.role == Role::Outer {
        return run_sandboxed(args, &destination);
    }

    let (mut count, repeats) = if args.stage.smoke {
        (8, 1)
    } else {
        (if expanded { SAMPLES } else { MINIMAL_SAMPLES }, REPEATS)
    };

    if args.stage.smoke && args.area.as_deref() == Some("startup") {
        count = 1;
    }

    let renderers: Vec<&str> = if args.stage.gpu_dmabuf {
        vec!["vulkan"]
    } else if args.software_only {
        vec!["software"]
    } else {
        vec!["software", "vulkan"]
    };
    let out = std::env::temp_dir().join(format!("stage2-{}", std::process::id()));
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let result = (|| {
        let snapshot = build_snapshot(
            &out,
            args.stage.input_trace,
            args.release_dir.as_deref(),
            args.area.as_deref(),
            &args.only,
        )?;
        slot::claim()?;
        let plan = Plan {
            renderers: &renderers,
            count,
            repeats,
            only: &args.only,
            full: args.full,
            area: args.area.as_deref(),
            first: 1,
            sizes: &args.sizes,
            gpu_dmabuf: args.stage.gpu_dmabuf,
        };

        let rows = capture_rows(&out, &snapshot, &plan)?;
        let report = make_stage2_report(&snapshot, &renderers, count, repeats, rows, expanded)?;

        write_report(&destination, &report)
    })();
    let _ = fs::remove_dir_all(&out);

    result
}
