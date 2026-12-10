//! Desktop-operations report rows and the cost ranking (ports of desktop_report.py and
//! cost_ranking.py). The rows come from private headless sessions, three runs per cell.

mod commit;
mod config;
mod ranking;
mod ranking_cost;
mod ranking_input;
mod ranking_text;
mod resources;
mod wallpaper;

use super::stage::report::stats;
use super::stage::{Ctx, Scenario, desktop};
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub use ranking::write_cost_ranking;

const EFFECTS: &str = "window {\n opacity = 80%\n blur = 20\n}\n";
const OUTPUT_SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const RUNS: usize = 3;
const QUICK_ITERATIONS: usize = 8;
const FULL_ITERATIONS: usize = 100;

/// A registered workload; `hdr` workloads run only without effects.
struct Entry {
    name: &'static str,
    run: Scenario,
    hdr: bool,
}

const fn plain(name: &'static str, run: Scenario) -> Entry {
    Entry {
        name,
        run,
        hdr: false,
    }
}

const fn hdr(name: &'static str, run: Scenario) -> Entry {
    Entry {
        name,
        run,
        hdr: true,
    }
}

/// Registration order of the Python modules.
const SCENARIOS: [Entry; 22] = [
    plain("keys", desktop::keys),
    plain("motion", desktop::motion),
    plain("drag", desktop::drag),
    plain("drag_over_tile", desktop::drag_over_tile),
    plain("resize", desktop::resize),
    plain("resize_visible_edge", desktop::resize_visible_edge),
    plain("workspace", desktop::workspace),
    plain("lifecycle", desktop::lifecycle),
    plain("reload_config", config::reload_config),
    plain("autostart", config::autostart),
    plain("client_frames", commit::client_frames),
    plain("client_frames_scaled", commit::client_frames_scaled),
    plain("client_frames_nested_scaled", commit::nested_scaled),
    hdr("client_frames_hdr_sdr", commit::hdr_sdr),
    hdr("client_frames_hdr_pq", commit::hdr_pq),
    plain("wallpaper", wallpaper::wallpaper),
    plain("focus", resources::focus),
    plain("startup", resources::startup),
    plain("idle", resources::idle),
    plain("active_cpu", resources::active_cpu),
    hdr("active_cpu_hdr", resources::active_cpu_hdr),
    plain("layout", resources::layout),
];

/// One summary row: the stats fields sit beside the cell keys.
fn row(operation: &str, cell: (&str, &str, usize), hdr: bool, samples: &[f64]) -> Json {
    let (size, effects, run) = cell;
    let text = |value: &str| Json::Str(value.to_owned());
    let mut fields = vec![
        ("operation".to_owned(), text(operation)),
        ("size".to_owned(), text(size)),
        ("effects".to_owned(), text(effects)),
        ("run".to_owned(), Json::Num(run as f64)),
    ];

    if hdr {
        fields.push(("hdr".to_owned(), text("on")));
    }

    fields.extend(stats(samples).fields().iter().cloned());

    Json::Obj(fields)
}

fn valid(operation: &str, samples: &[f64]) -> Result<()> {
    if samples.is_empty() || samples.iter().any(|s| *s < 0.0) {
        return Err(format!("invalid samples: {operation}"));
    }

    Ok(())
}

/// Feed every row to `sink` as soon as its run completes.
fn measure(
    exe: &Path,
    quick: bool,
    only: &[String],
    sink: &mut dyn FnMut(Json) -> Result<()>,
) -> Result<()> {
    let iterations = if quick {
        QUICK_ITERATIONS
    } else {
        FULL_ITERATIONS
    };
    let directory = std::env::temp_dir().join(format!("desktop-rows-{}", std::process::id()));
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let config = directory.join("config");
    let mut ctx = Ctx::new(exe.to_owned());
    ctx.set("WM_BENCH_CONFIG", &config.display().to_string());
    ctx.set("WM_BENCH_COMPOSE", "1");
    let outcome = cells(&mut ctx, &config, iterations, only, sink);
    let _ = fs::remove_dir_all(&directory);

    outcome
}

fn cells(
    ctx: &mut Ctx,
    config: &Path,
    iterations: usize,
    only: &[String],
    sink: &mut dyn FnMut(Json) -> Result<()>,
) -> Result<()> {
    for size in OUTPUT_SIZES {
        ctx.size = size.to_owned();

        for effects in ["off", "on"] {
            for entry in &SCENARIOS {
                if (entry.hdr && effects != "off")
                    || (!only.is_empty() && !only.iter().any(|o| o == entry.name))
                {
                    continue;
                }

                for run in 1..=RUNS {
                    let text = if effects == "on" { EFFECTS } else { "" };
                    fs::write(config, text).map_err(|e| e.to_string())?;
                    let values = (entry.run)(ctx, iterations).map_err(|e| {
                        format!("{e}\n{}, {size}, effects {effects}, run {run}", entry.name)
                    })?;

                    for (operation, samples) in values {
                        valid(&operation, &samples)?;
                        sink(row(&operation, (size, effects, run), entry.hdr, &samples))?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Every row of the desktop report for `exe` (the wm-bench binary).
pub fn desktop_rows(exe: &Path, quick: bool, only: &[String]) -> Result<Vec<Json>> {
    let mut rows = Vec::new();
    measure(exe, quick, only, &mut |row| {
        rows.push(row);

        Ok(())
    })?;

    Ok(rows)
}

fn rows_body(args: &[String]) -> Result<()> {
    let usage = "usage: bench-desktop-rows BINARY [--quick] [--only SCENARIO...]";
    let binary = args.first().ok_or(usage)?;
    let exe = PathBuf::from(binary)
        .canonicalize()
        .map_err(|e| format!("{binary}: {e}"))?;
    let quick = args.iter().any(|a| a == "--quick");
    let only: Vec<String> = args
        .iter()
        .skip_while(|a| *a != "--only")
        .skip(1)
        .take_while(|a| !a.starts_with("--"))
        .cloned()
        .collect();

    measure(&exe, quick, &only, &mut |row| {
        println!("{}", row.write());

        Ok(())
    })
}

pub fn rows_command(args: &[String]) -> ExitCode {
    crate::common::finish(rows_body(args))
}

fn ranking_body(args: &[String]) -> Result<()> {
    let usage = "usage: bench-cost-ranking MACHINE_JSON --output F --label L [--competitors]";
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|at| args.get(at + 1))
    };

    let machine = args.first().filter(|a| !a.starts_with("--")).ok_or(usage)?;
    let output = value("--output").map_or(
        "docs/performance/benchmarks/cost-ranking.md",
        String::as_str,
    );
    let label = value("--label").map_or("Desktop benchmark", String::as_str);
    let competitors = args.iter().any(|a| a == "--competitors");

    write_cost_ranking(Path::new(machine), Path::new(output), label, competitors)
}

pub fn ranking_command(args: &[String]) -> ExitCode {
    crate::common::finish(ranking_body(args))
}
