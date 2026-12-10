//! Scenario mode of `bench-ab`: alternate private headless runs of two compositor builds and
//! print the median table (port of `compare` and `run` of scripts/bench/bench-ab).

use super::options::{COMMIT, COMMIT_PQ, COMMIT_SDR};
use super::prepare::{self, Side, Worktrees};
use super::renderer;
use super::table::{self, Heading, Run};
use crate::common::Result;
use crate::driver::{GRAB_SCENARIOS, measure_cpu};
use crate::stage::commit::{Hdr, commit_frames};
use crate::stage::{Ctx, public as stage};
use std::path::{Path, PathBuf};

const EFFECTS: &str = "window {\n opacity = 80%\n blur = 20\n}\n";

/// One scenario run: the two sides, the scenario and its settings.
pub struct Job {
    pub sides: [String; 2],
    pub scenario: String,
    pub size: String,
    pub effects: bool,
    pub load: bool,
    pub pairs: usize,
    pub iterations: usize,
    pub renderer: Option<String>,
    pub helper: Option<PathBuf>,
    pub flow_client: Option<PathBuf>,
}

/// One measurement of the scenario on `wm`: send-to-frame stats and compositor CPU per frame.
fn run_once(ctx: &mut Ctx, job: &Job, wm: &Path) -> Result<Run> {
    let wm = prepare::executable(wm).map_err(|e| e.to_string())?;
    ctx.set("WM_BENCH_WM", &wm.display().to_string());
    let name = job.scenario.as_str();

    if COMMIT.contains(&name) {
        let hdr = match name {
            COMMIT_SDR => Hdr::Off,
            COMMIT_PQ => Hdr::Pq,
            _ => Hdr::Sdr,
        };

        let (samples, cpu) = commit_frames(ctx, job.iterations, hdr, true)?;

        return Ok(Run {
            stats: stage::stats(&samples),
            cpu_ns: cpu.unwrap_or(0.0),
        });
    }

    let result = measure_cpu(ctx, name, job.iterations, job.load)?;

    let key = if GRAB_SCENARIOS.contains(&name) {
        "wm_cpu_ns_per_motion"
    } else {
        "wm_cpu_ns_per_frame"
    };
    let stats = result.get("metrics_ns").get("send_frame").clone();
    let lost = !result.get("failures").fields().is_empty()
        || result
            .get("malformed_lines")
            .as_f64()
            .is_some_and(|n| n != 0.0)
        || stats.get("n").as_f64() != Some(job.iterations as f64);

    if lost {
        return Err(format!(
            "{name} lost samples for {}: {}",
            wm.display(),
            result.write()
        ));
    }

    Ok(Run {
        stats,
        cpu_ns: result.get(key).as_f64().unwrap_or(0.0),
    })
}

/// Executables of both sides, built once per revision, plus the shared clients.
struct Prepared {
    wm: [PathBuf; 2],
    labels: [String; 2],
    helper: PathBuf,
    flow_client: Option<PathBuf>,
}

fn prepare_binaries(job: &Job, scratch: &Path, worktrees: &mut Worktrees) -> Result<Prepared> {
    let mut built: Vec<(String, PathBuf)> = Vec::new();
    let mut sides: Vec<(PathBuf, String)> = Vec::new();

    for (letter, spec) in ["A", "B"].into_iter().zip(&job.sides) {
        let Side {
            wm,
            label,
            revision,
        } = prepare::resolve(spec).map_err(|e| e.to_string())?;

        let path = match (wm, revision) {
            (Some(path), _) => path,
            (None, Some(revision)) => match built.iter().find(|(known, _)| *known == revision) {
                Some((_, path)) => path.clone(),
                None => {
                    let directory = scratch.join(letter);
                    let path = prepare::build_revision(&revision, &directory, worktrees)
                        .map_err(|e| e.to_string())?;
                    built.push((revision, path.clone()));
                    path
                }
            },
            (None, None) => return Err(format!("{spec}: neither a path nor a commit")),
        };

        sides.push((path, label));
    }

    // Use the same input clients on both sides.
    let (helper, flow) = prepare::build_shared_helpers(
        job.helper.as_deref(),
        job.flow_client.as_deref(),
        job.scenario == COMMIT_PQ,
    )
    .map_err(|e| e.to_string())?;
    let helper = prepare::executable(&helper).map_err(|e| e.to_string())?;
    let [(first, first_label), (second, second_label)] =
        <[_; 2]>::try_from(sides).map_err(|_| "two sides".to_owned())?;

    Ok(Prepared {
        wm: [first, second],
        labels: [first_label, second_label],
        helper,
        flow_client: flow,
    })
}

/// The run context: private config, wallpaper cache and the renderer under observation.
fn context(job: &Job, prepared: &Prepared, scratch: &Path) -> Result<Ctx> {
    let mut ctx = Ctx::new(prepared.helper.clone());

    for (name, value) in std::env::vars() {
        if name.starts_with("WM_BENCH_") && name != "WM_BENCH_SIZE" && name != "WM_BENCH_EXE" {
            ctx.set(&name, &value);
        }
    }

    if job.scenario == COMMIT_PQ {
        let flow = prepared
            .flow_client
            .as_deref()
            .ok_or("missing flow client")?;
        let flow = prepare::executable(flow).map_err(|e| e.to_string())?;
        ctx.set("WM_BENCH_FLOW_CLIENT", &flow.display().to_string());
    }

    let config = scratch.join("config");

    let text = if job.effects {
        format!("wallpaper = off\n{EFFECTS}")
    } else {
        String::new()
    };
    std::fs::write(&config, text).map_err(|e| format!("{}: {e}", config.display()))?;
    ctx.set("WM_BENCH_CONFIG", &config.display().to_string());
    ctx.set("WM_BENCH_COMPOSE", "1");
    ctx.wallpapers = Some(scratch.join("wallpapers"));
    ctx.size = job.size.clone();
    ctx.renderers = Some(Vec::new());

    if let Some(name) = &job.renderer {
        ctx.set("WM_BENCH_RENDERER", name);
    }

    Ok(ctx)
}

fn save(directory: &Path, text: &str, labels: &[String], pairs: &[Vec<Run>]) -> Result<()> {
    std::fs::create_dir_all(directory).map_err(|e| format!("{}: {e}", directory.display()))?;

    for (name, content) in [
        ("report.md", text.to_owned()),
        ("runs.json", table::runs_json(labels, pairs)),
    ] {
        std::fs::write(directory.join(name), content).map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn measure_in(job: &Job, report_dir: Option<&Path>, scratch: &Path) -> Result<u8> {
    let mut worktrees = Worktrees::default();
    let prepared = stage::phase("prepare A/B binaries", || {
        prepare_binaries(job, scratch, &mut worktrees)
    })?;
    let mut ctx = context(job, &prepared, scratch)?;
    // Alternate which side runs first in each pair to cancel drift.
    let mut pairs: Vec<Vec<Run>> = vec![Vec::new(), Vec::new()];

    for pair in 0..job.pairs {
        for side in if pair % 2 == 0 { [0, 1] } else { [1, 0] } {
            pairs[side].push(run_once(&mut ctx, job, &prepared.wm[side])?);
        }
    }

    let heading = Heading {
        scenario: &job.scenario,
        size: &job.size,
        pairs: job.pairs,
        iterations: job.iterations,
        effects: job.effects,
        load: job.load,
    };

    let seen = ctx.renderers.take().unwrap_or_default();
    let (line, failure) = renderer::line(job.renderer.as_deref(), &seen);
    let report = format!(
        "{}{line}\n",
        table::comparison(&heading, &prepared.labels, &pairs)
    );
    print!("{report}");

    if let Some(directory) = report_dir {
        save(directory, &report, &prepared.labels, &pairs)?;
    }

    match failure {
        Some(message) => {
            eprintln!("{message}");

            Ok(1)
        }
        None => Ok(0),
    }
}

/// Run the scenario in a scratch directory; the exit code (1 when the renderer did not apply).
pub fn measure(job: &Job, report_dir: Option<&Path>) -> Result<u8> {
    let scratch = stage::tempdir("wm-bench-ab")?;
    let outcome = measure_in(job, report_dir, &scratch);
    let _ = std::fs::remove_dir_all(scratch);

    outcome
}
