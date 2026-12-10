//! The wm-bench resource and latency scenarios that feed the report (port of bench_latency.py).

use super::deps::run_driver;
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::{Path, PathBuf};

const FOCUS_ITERATIONS: [usize; 2] = [12, 1000];
const LAUNCH_ITERATIONS: [usize; 2] = [4, 100];
const DRAG_ITERATIONS: [usize; 2] = [32, 1000];
const IDLE_FOCUS_REPEATS: usize = 3;
const LOAD_FOCUS_REPEATS: usize = 1;
const DRAG_GEOMETRIES: [&str; 2] = ["1920x1080", "5120x1440"];
const DRAG_SCENARIOS: [&str; 4] = [
    "drag",
    "drag-over-tile",
    "drag-tile-preview",
    "resize-visible-edge",
];
const RANKED_DRAG: (&str, &str) = ("drag", "5120x1440");
const RANKED_DRAG_REPEATS: usize = 3;
const SYNTHETIC_BLANK_LAUNCH: &str = "synthetic-blank";

/// One named wm-bench latency result.
pub struct LatencyRun {
    pub name: String,
    pub result: Json,
}

/// Runs the driver with the snapshot's native clients.
pub struct BenchRunner {
    pub exe: PathBuf,
    pub out: PathBuf,
    pub size: String,
}

impl BenchRunner {
    pub fn new(exe: &Path, out: &Path, size: &str) -> BenchRunner {
        BenchRunner {
            exe: exe.to_owned(),
            out: out.to_owned(),
            size: size.to_owned(),
        }
    }

    /// One wm-bench command; `stock` drops the benchmark config to measure the default setup.
    pub fn run(&self, args: &[&str], stock: bool) -> Result<Json> {
        let index = fs::read_dir(&self.out).map_err(|e| e.to_string())?.count();
        let path = self.out.join(format!("data{index}.json"));
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();

        run_driver(&self.exe, &self.size, &args, &path, stock)
    }
}

fn launch_label(workload: &Json) -> &'static str {
    let launch = workload.get("WM_BENCH_LAUNCH").as_str();

    if launch == Some(SYNTHETIC_BLANK_LAUNCH) {
        "synthetic-blank launch"
    } else {
        "terminal output launch"
    }
}

/// Focus and launch latency, first on an idle desktop and then under load.
pub fn idle_and_load_runs(
    runner: &BenchRunner,
    quick: bool,
    workload: &Json,
) -> Result<Vec<LatencyRun>> {
    let mode = usize::from(!quick);
    let mut runs = Vec::new();

    for load in [false, true] {
        let focus_repeats = if load {
            LOAD_FOCUS_REPEATS
        } else {
            IDLE_FOCUS_REPEATS
        };
        let plan = [
            ("focus", FOCUS_ITERATIONS[mode], focus_repeats, "focus"),
            ("launch", LAUNCH_ITERATIONS[mode], 1, launch_label(workload)),
        ];

        for (scenario, iterations, repeats, label) in plan {
            for repeat in 0..repeats {
                let count = iterations.to_string();
                let mut args = vec!["latency", "--scenario", scenario, "--iterations", &count];

                if load {
                    args.push("--load");
                }

                let state = if load { "load" } else { "idle" };
                let name = format!("{label} {state} {}", repeat + 1);
                runs.push(LatencyRun {
                    name,
                    result: runner.run(&args, false)?,
                });
            }
        }
    }

    Ok(runs)
}

fn drag_row(geometry: &str, repeat: usize, result: &Json) -> Json {
    let mut fields = vec![
        (
            "operation".to_owned(),
            Json::Str("Output-sized stock drag".into()),
        ),
        ("size".to_owned(), Json::Str(geometry.into())),
        ("effects".to_owned(), Json::Str("off".into())),
        ("run".to_owned(), Json::Num(repeat as f64)),
    ];
    fields.extend(
        result
            .get("metrics_ns")
            .get("send_frame")
            .fields()
            .iter()
            .cloned(),
    );

    Json::Obj(fields)
}

/// Output-sized grab scenarios and the ranked rows of the stock drag for the desktop table.
pub fn drag_runs(runner: &BenchRunner, quick: bool) -> Result<(Vec<LatencyRun>, Vec<Json>)> {
    let iterations = DRAG_ITERATIONS[usize::from(!quick)].to_string();
    let mut runs = Vec::new();
    let mut stock_drag_rows = Vec::new();

    for geometry in DRAG_GEOMETRIES {
        for scenario in DRAG_SCENARIOS {
            let ranked = (scenario, geometry) == RANKED_DRAG;
            let repeats = if ranked { RANKED_DRAG_REPEATS } else { 1 };

            for repeat in 1..=repeats {
                let args = [
                    "latency",
                    "--scenario",
                    scenario,
                    "--size",
                    geometry,
                    "--iterations",
                    &iterations,
                ];
                let result = runner.run(&args, scenario == "drag")?;
                let mut name = format!("{scenario} {geometry}");

                if ranked {
                    name.push_str(&format!(" #{repeat}"));
                    stock_drag_rows.push(drag_row(geometry, repeat, &result));
                }

                runs.push(LatencyRun { name, result });
            }
        }
    }

    Ok((runs, stock_drag_rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_label_follows_workload() {
        let blank = Json::Obj(vec![(
            "WM_BENCH_LAUNCH".into(),
            Json::Str("synthetic-blank".into()),
        )]);

        assert_eq!(launch_label(&blank), "synthetic-blank launch");
        assert_eq!(launch_label(&Json::Obj(vec![])), "terminal output launch");
    }

    #[test]
    fn drag_row_merges_the_send_frame_stats() {
        let frame = Json::Obj(vec![("p50".into(), Json::Num(5.0))]);
        let metrics = Json::Obj(vec![("send_frame".into(), frame)]);
        let result = Json::Obj(vec![("metrics_ns".into(), metrics)]);
        let row = drag_row("1920x1080", 2, &result);

        assert_eq!(row.get("run").as_f64(), Some(2.0));
        assert_eq!(row.get("p50").as_f64(), Some(5.0));
        assert_eq!(row.get("effects").as_str(), Some("off"));
    }
}
