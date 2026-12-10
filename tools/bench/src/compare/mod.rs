//! `bench-compare gate|round`: compare saved Stage 2 runs or measure two releases in pairs
//! (port of scripts/bench/bench_compare.py and `paired_reports` of bench_stage2.py).

mod ab;
mod load;
mod metrics;
mod options;
mod prepare;
mod renderer;
mod scenario;
mod table;

pub use ab::run as run_ab;

use crate::common::Result;
use crate::common::json::Json;
use crate::slot;
use crate::stage::public as stage;
use stage::{Plan, Snapshot};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const STARTUP_PAIRS: usize = 8;

#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Gate,
    Round,
}

#[derive(Default)]
struct Args {
    mode: Mode,
    area: Option<String>,
    full: bool,
    before: PathBuf,
    after: PathBuf,
    release_dirs: bool,
    software_only: bool,
    rows: Vec<String>,
    only: Vec<String>,
    repeats: Option<usize>,
    count: Option<usize>,
}

fn parse(args: &[String]) -> Result<Args> {
    let mut parsed = Args::default();
    let (mode, rest) = args
        .split_first()
        .ok_or("usage: bench-compare [--sandbox] gate|round BEFORE AFTER")?;
    parsed.mode = match mode.as_str() {
        "gate" => Mode::Gate,
        "round" => Mode::Round,
        other => {
            return Err(format!(
                "error: invalid mode {other:?}; choose from gate, round"
            ));
        }
    };
    let mut paths = Vec::new();
    let mut at = 0;
    let value = |at: &mut usize, flag: &str| -> Result<String> {
        *at += 1;
        rest.get(*at)
            .cloned()
            .ok_or_else(|| format!("error: {flag} needs a value"))
    };

    while at < rest.len() {
        match rest[at].as_str() {
            "--area" => parsed.area = Some(stage::checked_area(&value(&mut at, "--area")?)?),
            "--full" => parsed.full = true,
            "--release-dirs" => parsed.release_dirs = true,
            "--software-only" => parsed.software_only = true,
            "--row" => parsed.rows.push(value(&mut at, "--row")?),
            "--only" => parsed.only.push(value(&mut at, "--only")?),
            flag if flag.starts_with('-') => {
                return Err(format!("error: unrecognized argument {flag:?}"));
            }
            path => paths.push(PathBuf::from(path)),
        }

        at += 1;
    }

    let [before, after] = <[PathBuf; 2]>::try_from(paths)
        .map_err(|_| "error: expected BEFORE and AFTER".to_owned())?;
    (parsed.before, parsed.after) = (before, after);

    if (parsed.software_only || parsed.full) && !parsed.release_dirs {
        return Err("error: --software-only and --full require --release-dirs".into());
    }

    let startup = stage::scenario_names(Some("startup"));

    if !parsed.only.is_empty()
        && (!parsed.release_dirs
            || parsed.area.as_deref() != Some("startup")
            || parsed
                .only
                .iter()
                .any(|name| !startup.contains(&name.as_str())))
    {
        return Err(
            "error: --only requires --release-dirs, --area startup and valid startup scenarios"
                .into(),
        );
    }

    Ok(parsed)
}

/// Snapshot each release once and alternate Stage 2 repeats on one slot.
fn paired_reports(out: &Path, args: &Args) -> Result<[Json; 2]> {
    let renderers = stage::renderer_list(args.software_only);
    let (mut repeats, count) = (
        stage::REPEATS,
        if args.full {
            stage::SAMPLES
        } else {
            stage::MINIMAL_SAMPLES
        },
    );
    let mut count = args.count.unwrap_or(count);
    repeats = args.repeats.unwrap_or(repeats);

    if args.area.as_deref() == Some("startup") {
        // A complete launch is one observation. Keep the two sides close in time while
        // covering fresh processes in all eight pairs.
        repeats = repeats.max(STARTUP_PAIRS);
        count = 1;
    }

    let mut snapshots: Vec<(PathBuf, Snapshot)> = Vec::new();

    stage::phase("prepare A/B binaries", || -> Result<()> {
        for (side, release) in ["a", "b"].into_iter().zip([&args.before, &args.after]) {
            let directory = out.join(side);
            fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
            let snapshot = stage::build_snapshot(
                &directory,
                false,
                Some(release),
                args.area.as_deref(),
                &args.only,
            )?;
            snapshots.push((directory, snapshot));
        }

        Ok(())
    })?;
    slot::claim()?;
    let mut rows: [Vec<Json>; 2] = [Vec::new(), Vec::new()];

    for run in 1..=repeats {
        let order = if run % 2 == 1 { [0, 1] } else { [1, 0] };

        for side in order {
            eprintln!("bench side {}, repeat {run}/{repeats}", ["A", "B"][side]);
            let (directory, snapshot) = &snapshots[side];
            let plan = Plan {
                renderers: &renderers,
                count,
                repeats: run,
                only: &args.only,
                full: args.full,
                area: args.area.as_deref(),
                first: run,
                sizes: &[],
                gpu_dmabuf: false,
            };

            rows[side].extend(stage::capture_rows(directory, snapshot, &plan)?);
        }
    }

    let expanded = args.full || !args.only.is_empty();
    let [left, right] = rows;
    let [(_, a), (_, b)] = <[_; 2]>::try_from(snapshots).map_err(|_| "two releases".to_owned())?;

    Ok([
        stage::make_stage2_report(&a, &renderers, count, repeats, left, expanded)?,
        stage::make_stage2_report(&b, &renderers, count, repeats, right, expanded)?,
    ])
}

fn measure_pair(out: &Path, args: &Args) -> Result<(PathBuf, PathBuf)> {
    let reports = paired_reports(out, args)?;
    let paths = (out.join("before.json"), out.join("after.json"));

    for (path, report) in [&paths.0, &paths.1].into_iter().zip(&reports) {
        fs::write(path, report.write()).map_err(|e| format!("{}: {e}", path.display()))?;
    }

    Ok(paths)
}

/// Hold the host slot, then run the measurement in the sandbox; the exit code is the child's.
fn sandboxed() -> Result<u8> {
    slot::claim()?;
    let mut forwarded: Vec<String> = std::env::args().skip(2).collect();
    forwarded.retain(|a| a != "--sandbox");
    let mut command = Command::new("scripts/dev/sandbox");
    command
        .arg(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("bench-compare")
        .args(&forwarded)
        .env("WM_BENCH_REVISION", stage::git_revision());
    slot::mark_child(&mut command);
    let status = command
        .status()
        .map_err(|e| format!("scripts/dev/sandbox: {e}"))?;

    Ok(status.code().map_or(1, |c| c as u8))
}

fn compare(args: &Args) -> Result<u8> {
    let scratch = if args.release_dirs {
        Some(stage::tempdir("bench-compare")?)
    } else {
        None
    };
    let outcome = (|| {
        let (before, after) = match &scratch {
            Some(directory) => measure_pair(directory, args)?,
            None => (args.before.clone(), args.after.clone()),
        };

        let (old, new) = (load::load(&before)?, load::load(&after)?);
        let pairs = metrics::comparison(&old, &new, &args.rows, args.area.as_deref())?;

        if args.mode == Mode::Gate {
            metrics::gate(&pairs)
        } else {
            Ok(metrics::round_report(&pairs))
        }
    })();

    if let Some(directory) = scratch {
        let _ = fs::remove_dir_all(directory);
    }

    outcome
}

pub fn run(args: &[String]) -> ExitCode {
    let sandbox = args.first().is_some_and(|a| a == "--sandbox");
    let rest = if sandbox { &args[1..] } else { args };

    let parsed = match parse(rest) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };

    let mode = if parsed.mode == Mode::Gate {
        "gate"
    } else {
        "round"
    };

    let result = if sandbox && parsed.release_dirs {
        sandboxed()
    } else {
        compare(&parsed)
    };

    match result {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("bench {mode}: {message}");
            ExitCode::from(2)
        }
    }
}
