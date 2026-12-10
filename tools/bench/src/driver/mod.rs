//! `bench-driver latency|resources`: the wm-bench measurement drivers (port of driver.py,
//! driver_latency.py, driver_resources.py, bench_drag.py, bench_proc.py).
//!
//! The argument list is the former driver.py argv without the program name; `WM_BENCH_EXE`
//! names the wm-bench binary. `xwayland` still runs in the embedded Python of wm-bench.
//! Gaps against the Python driver: no `WM_BENCH_PHASES` phase report, no `WM_PROFILE` capture,
//! and no SIGTERM handler (std cannot install one without unsafe code), so a terminated
//! driver leaves its session children to the kernel's reaping of their closed pipes.

mod analysis;
mod args;
mod grab;
mod latency;
mod procs;
mod resources;
mod table;

use crate::common::Result;
use crate::common::json::Json;
use crate::stage::Ctx;
use crate::stage::report::pretty;
use crate::stage::session::Session;
pub use args::GRAB_SCENARIOS;
use args::{Args, Command, DEFAULT_SIZE};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Environment variables that change the workload content; recorded in every result.
const WORKLOAD_SETTINGS: [&str; 6] = [
    "WM_BENCH_CONTENT",
    "WM_BENCH_SEED",
    "WM_BENCH_DAMAGE",
    "WM_BENCH_WALLPAPER",
    "WM_BENCH_LAUNCH",
    "WM_BENCH_SHADOW",
];

fn num(value: usize) -> Json {
    Json::Num(value as f64)
}

fn failures_json(failures: &[(String, usize)]) -> Json {
    Json::Obj(
        failures
            .iter()
            .map(|(key, count)| (key.clone(), num(*count)))
            .collect(),
    )
}

/// An error with the tail of the session log attached.
fn wm_error(session: &Session, error: String) -> String {
    format!("{error}\n{}", session.log_tail())
}

/// Quit the compositor cleanly and echo each distinct `content ` log line to stderr.
fn finish_session(ctx: &mut Ctx, session: &mut Session) -> Result<()> {
    session.finish(ctx).map_err(|e| wm_error(session, e))?;
    let log = std::fs::read_to_string(session.path.join("log")).unwrap_or_default();
    let mut seen = BTreeSet::new();

    for line in log.lines().filter(|line| line.starts_with("content ")) {
        if seen.insert(line) {
            eprintln!("{line}");
        }
    }

    Ok(())
}

/// Relative paths resolve against the caller's directory (the tool starts in the repo root).
fn absolute(path: &Path) -> PathBuf {
    match std::env::var_os("PWD") {
        Some(base) if path.is_relative() => PathBuf::from(base).join(path),
        _ => path.to_path_buf(),
    }
}

/// Context of one run: `WM_BENCH_*` variables of the environment, the output size.
fn context(exe: &Path, size: &str, stock: bool) -> Ctx {
    let mut ctx = Ctx::new(exe.to_path_buf());
    ctx.size = size.to_owned();

    for (name, value) in std::env::vars() {
        if name.starts_with("WM_BENCH_") && name != "WM_BENCH_SIZE" && name != "WM_BENCH_EXE" {
            ctx.set(&name, &value);
        }
    }

    if stock {
        ctx.vars.remove("WM_BENCH_CONFIG");
    }

    ctx
}

/// One latency scenario on `ctx`; `flags` are load, smoke and compositor CPU measurement
/// (all threads for grabs).
fn scenario_result(
    ctx: &mut Ctx,
    scenario: &str,
    iterations: usize,
    flags: (bool, bool, bool),
) -> Result<Json> {
    let (load, smoke, cpu) = flags;

    if GRAB_SCENARIOS.contains(&scenario) {
        grab::drag_latency(ctx, iterations, load, scenario, smoke, cpu)
    } else {
        latency::latency(ctx, scenario, iterations, load, cpu)
    }
}

/// Measure `scenario` with compositor CPU on a prepared context (in-process `bench-ab` runs).
pub fn measure_cpu(ctx: &mut Ctx, scenario: &str, iterations: usize, load: bool) -> Result<Json> {
    scenario_result(ctx, scenario, iterations, (load, false, true))
}

/// Run the workload and return its result with `content_overrides` appended.
fn execute(parsed: &Args, exe: &Path, stock: bool) -> Result<Json> {
    let mut ctx = context(exe, &parsed.size, stock);

    let mut result = match &parsed.command {
        Command::Latency {
            scenario,
            iterations,
            load,
            smoke,
            cpu,
        } => scenario_result(&mut ctx, scenario, *iterations, (*load, *smoke, *cpu))?,
        Command::Resources => resources::resources(&mut ctx)?,
    };

    let overrides = WORKLOAD_SETTINGS
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), Json::Str(std::env::var(name).ok()?))))
        .collect();

    if let Json::Obj(fields) = &mut result {
        fields.push(("content_overrides".to_owned(), Json::Obj(overrides)));
    }

    Ok(result)
}

/// True when the result records failures or malformed trace lines.
fn failed(result: &Json) -> bool {
    let failures = !result.get("failures").fields().is_empty();

    failures
        || result
            .get("malformed_lines")
            .as_f64()
            .is_some_and(|count| count > 0.0)
}

/// Run, write the result file and print the table; the result and whether it records failures.
fn drive(parsed: &Args, exe: &Path, stock: bool) -> Result<(Json, bool)> {
    let result = execute(parsed, exe, stock)?;
    let default = PathBuf::from(format!("{}.json", parsed.command.name()));
    let output = absolute(parsed.output.as_ref().unwrap_or(&default));

    std::fs::write(&output, pretty(&result) + "\n")
        .map_err(|e| format!("{}: {e}", output.display()))?;
    println!("{}", table::table(&result));
    let bad = failed(&result);

    Ok((result, bad))
}

/// Run `latency|resources` in process like `BenchRunner.run`: `args` is the driver argv without
/// `--size` and `--output`; the result file lands at `output`, `stock` drops `WM_BENCH_CONFIG`.
/// Errors when the run fails or its result records failures (the Python driver exited 1).
pub fn run_driver(
    exe: &Path,
    size: &str,
    args: &[String],
    output: &Path,
    stock: bool,
) -> Result<Json> {
    let mut parsed = args::parse(args, size)?;
    parsed.size = size.to_owned();
    parsed.output = Some(output.to_path_buf());
    let (result, bad) = drive(&parsed, &absolute(exe), stock)?;

    if bad {
        return Err(format!(
            "bench-driver {} recorded failures",
            parsed.command.name()
        ));
    }

    Ok(result)
}

const USAGE: &str = "usage: stilra-bench bench-driver latency --scenario NAME --iterations N \
    [--load] [--smoke] [--size WxH] [--output PATH]\n       \
    stilra-bench bench-driver resources [--size WxH] [--output PATH]\n\
    environment: WM_BENCH_EXE (wm-bench binary), WM_BENCH_SIZE (default size), WM_BENCH_*";

pub fn run(argv: &[String]) -> ExitCode {
    let default = std::env::var("WM_BENCH_SIZE").unwrap_or_else(|_| DEFAULT_SIZE.to_owned());

    let parsed = match args::parse(argv, &default) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("bench-driver: error: {message}\n{USAGE}");

            return ExitCode::from(2);
        }
    };

    let Some(exe) = std::env::var_os("WM_BENCH_EXE") else {
        eprintln!("bench-driver: WM_BENCH_EXE is not set");

        return ExitCode::FAILURE;
    };

    match drive(&parsed, &absolute(Path::new(&exe)), false) {
        Ok((_, false)) => ExitCode::SUCCESS,
        Ok((_, true)) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");

            ExitCode::FAILURE
        }
    }
}
