//! `stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--auto-foldover] -- STRESS ARGS`:
//! screen several `opt!` switches in one batch on a build lane. Runs are randomized, each wave
//! adds an all-off center run, and every run passes `--opt MASK` to `bench-stress`.
//! `stress-batch --analyze RESULTS_DIR...` redoes the report of a finished batch, or pools several.

mod adaptive;
mod alias;
mod analyze;
mod batch;
mod cause;
mod cells;
mod cli;
mod contend;
mod design;
mod failures;
mod foldover;
mod gauges;
mod hits;
mod lane;
mod metrics;
mod owner;
mod pair;
mod phase_lag;
mod pool;
mod preflight;
mod refine;
mod report;
mod stats;
mod tables;
mod tier;
mod timing;
mod vram;
mod weighted;

use crate::common::json::Json;
use crate::common::{Result, finish};
use design::Kind;
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "usage: stilra-bench stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--target-se PCT] [--max-runs N] [--max-minutes M] [--metric cpu-s|cpu-per-frame|cpu-per-commit|compose-p50|instructions] [--lane NAME] [--seed N] [--no-preflight] [-- STRESS_ARGS...] | --analyze RESULTS_DIR... [--metric M]";

struct Options {
    reference: String,
    names: Vec<String>,
    kind: Kind,
    waves: Option<usize>,
    metric: String,
    lane: String,
    seed: u64,
    auto_foldover: bool,
    preflight: bool,
    target_se: f64,
    max_runs: usize,
    max_minutes: f64,
    stress_args: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut o = Options {
        reference: String::new(),
        names: Vec::new(),
        kind: Kind::Pb,
        waves: None,
        metric: "cpu-s".into(),
        lane: "batch".into(),
        seed: 1,
        auto_foldover: false,
        preflight: true,
        target_se: 3.0,
        max_runs: 64,
        max_minutes: 90.0,
        stress_args: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or(format!("{flag} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--switches" => {
                o.names = value()?
                    .split(',')
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "--design" => {
                o.kind = match value()?.as_str() {
                    "pb" => Kind::Pb,
                    "foldover" => Kind::Foldover,
                    "ofat" => Kind::Ofat,
                    other => return Err(format!("unknown design {other:?}\n{USAGE}")),
                };
            }
            "--replicates" => {
                o.waves = Some(value()?.parse().ok().filter(|n| *n > 0).ok_or(USAGE)?)
            }
            "--metric" => {
                o.metric = value()?;
                if !metrics::PRIMARY.iter().any(|(m, ..)| *m == o.metric) {
                    return Err(format!("unknown metric {:?}\n{USAGE}", o.metric));
                }
            }
            "--auto-foldover" => o.auto_foldover = true,
            "--no-preflight" => o.preflight = false,
            "--target-se" => {
                o.target_se = value()?.parse().ok().filter(|n| *n >= 0.0).ok_or(USAGE)?;
            }
            "--max-runs" => o.max_runs = value()?.parse().map_err(|_| USAGE)?,
            "--max-minutes" => {
                o.max_minutes = value()?.parse().ok().filter(|n| *n > 0.0).ok_or(USAGE)?;
            }
            "--lane" => o.lane = value()?,
            "--seed" => o.seed = value()?.parse().map_err(|_| USAGE)?,
            "--" => {
                o.stress_args = rest.cloned().collect();
                break;
            }
            _ if o.reference.is_empty() && !flag.starts_with("--") => o.reference.clone_from(flag),
            _ => return Err(format!("unexpected argument {flag:?}\n{USAGE}")),
        }
    }
    if o.reference.is_empty() || o.names.is_empty() {
        return Err(USAGE.into());
    }
    if o.stress_args.iter().any(|a| a == "--opt" || a == "--out") {
        return Err("the batch owns --opt and --out".into());
    }
    if crate::stress_probe::probe_only(&o.stress_args) {
        return Err("desktop, focus and hidden-workspace runs write only a coverage table: no CPU, lag, PSS or switch hits; use a mixed workload such as `-- --quick` or `--only panel`".into());
    }
    Ok(o)
}

fn strings(values: impl IntoIterator<Item = String>) -> Json {
    Json::Arr(values.into_iter().map(Json::Str).collect())
}

fn design_json(options: &Options, runs: &[design::Run]) -> Json {
    let kind = match options.kind {
        Kind::Pb => "pb",
        Kind::Foldover => "foldover",
        Kind::Ofat => "ofat",
    };
    let rows = runs.iter().map(design::run_json);
    Json::Obj(vec![
        ("design".into(), Json::Str(kind.into())),
        ("seed".into(), Json::Num(options.seed as f64)),
        ("metric".into(), Json::Str(options.metric.clone())),
        (
            "resolved_revision".into(),
            Json::Str(options.reference.clone()),
        ),
        ("switches".into(), strings(options.names.clone())),
        ("runs".into(), Json::Arr(rows.collect())),
    ])
}

fn run_inner(args: &[String]) -> Result<()> {
    if args.first().is_some_and(|a| a == "--analyze") {
        return cli::analyze(&args[1..]);
    }

    let mut o = parse(args)?;
    let _lane = lane::acquire(&o.lane)?;
    let revision = crate::stress_ref::pin_batch(&o.reference)?;
    println!("stress-batch: {} at {revision}", o.reference);
    o.reference = revision;
    // Owner rule: batches need at least 16 runs per design, so waves repeat the base rows.
    let rows = design::build(o.kind, o.names.len(), 1, o.seed)?.len() - 1;
    let waves = o.waves.unwrap_or_else(|| 16_usize.div_ceil(rows).max(1));
    let runs = design::build(o.kind, o.names.len(), waves, o.seed)?;
    if o.preflight {
        preflight(&o)?;
    }
    println!("stress-batch: {} runs on lane {}", runs.len(), o.lane);
    // The design is written as soon as the first run starts, so a crash keeps the plan.
    let write_design = |dir: &std::path::Path| {
        fs::write(dir.join("design.json"), design_json(&o, &runs).write())
            .map_err(|e| e.to_string())
    };
    let (dir, mut status) = execute(&o, &runs, &mut |dir| write_design(dir))?;
    if !dir.join("design.json").is_file() {
        write_design(&dir)?;
    }
    foldover::note(&dir, &dir, 0)?;
    let mut used = runs.len();
    if o.auto_foldover && o.kind == Kind::Pb && status.success() {
        let found = report::aliases(&dir)?;
        if found.is_empty() {
            println!("auto-foldover: no aliased effects above noise; not needed");
        } else {
            println!(
                "auto-foldover: aliased ({}); running the mirror rows",
                found.join("; ")
            );
            let mirror = foldover::rows(&runs, o.seed);
            status = extend(&o, &dir, &mirror, true)?;
            used += mirror.len();
        }
    }
    if o.target_se > 0.0 && status.success() {
        status = refine::run(&o, &dir, used)?;
    }
    report::write(std::slice::from_ref(&dir), None)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "some runs failed ({status}); report covers the finished runs"
        ))
    }
}

/// Plan `rows` in the batch's `design.json`, run them and adopt their runs into `dir`. The plan
/// is on disk before the first of them starts.
fn extend(
    options: &Options,
    dir: &std::path::Path,
    rows: &[design::Run],
    mirror: bool,
) -> Result<std::process::ExitStatus> {
    let at = if mirror {
        foldover::plan_mirror(dir, rows)?
    } else {
        foldover::plan(dir, rows)?
    };
    let (extra, status) = execute(options, rows, &mut |_| Ok(()))?;
    foldover::adopt(dir, &extra, rows.len(), at)?;
    Ok(status)
}

/// Run the workloads through `bench-stress-ref`; the results directory and the exit status.
fn launch(
    options: &Options,
    workloads: Vec<Vec<String>>,
    on_dir: &mut dyn FnMut(&std::path::Path) -> Result<()>,
) -> Result<(std::path::PathBuf, std::process::ExitStatus)> {
    let scratch = std::path::Path::new(".target/stress-batch");
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let file = scratch.join(format!("workloads-{}.json", std::process::id()));
    let text = Json::Arr(workloads.into_iter().map(strings).collect()).write();
    fs::write(&file, text).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args([
            "bench-stress-ref",
            &options.reference,
            "--lane",
            &options.lane,
            "--profile",
            "bench-fast",
            "--runs",
            "1",
            "--workloads",
        ])
        .arg(&file)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut results = None;
    let (mut announced, mut hook) = (false, Ok(()));
    for line in BufReader::new(child.stdout.take().ok_or("no stdout")?)
        .lines()
        .map_while(|l| l.ok())
    {
        println!("{line}");
        if let Some(dir) = line.strip_prefix("stress: results ") {
            results = Some(dir.trim().to_owned());
        }
        // The first run's console path names the results directory, known before any run ends.
        if !announced
            && let Some(console) = line
                .strip_prefix("stress: run ")
                .and_then(|l| l.split_once("; console "))
            && let Some(dir) = std::path::Path::new(console.1.trim())
                .parent()
                .and_then(std::path::Path::parent)
        {
            announced = true;
            hook = on_dir(dir);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&file);
    hook?;
    let dir = results.ok_or("bench-stress-ref reported no results directory")?;
    Ok((dir.into(), status))
}

/// Run `runs` through `bench-stress-ref`.
fn execute(
    options: &Options,
    runs: &[design::Run],
    on_dir: &mut dyn FnMut(&std::path::Path) -> Result<()>,
) -> Result<(std::path::PathBuf, std::process::ExitStatus)> {
    let workloads = runs.iter().map(|r| {
        let mut a = vec!["--opt".to_owned(), design::mask(&options.names, r)];
        a.extend(options.stress_args.iter().cloned());
        a
    });
    launch(options, workloads.collect(), on_dir)
}

/// One quick run with every switch on: stop with a single reason before the batch spends its budget.
fn preflight(options: &Options) -> Result<()> {
    println!("stress-batch: preflight (build, counters, one quick run)");
    let quick = ["--opt", "all", "--quick"].map(str::to_owned).to_vec();
    let (dir, status) = launch(options, vec![quick], &mut |_| Ok(()))?;
    let (found, tallies) = preflight::inspect(&dir.join("run-001"), status.success())?;
    preflight::verdict(&found)?;
    println!("{}", preflight::zero_hits(&tallies, &options.names));
    println!("stress-batch: preflight passed");
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
