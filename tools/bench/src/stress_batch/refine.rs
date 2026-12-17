//! Adaptive stage of `stress-batch`.

use super::{Options, adaptive, design, extend, foldover, pair, report};
use crate::common::Result;
use crate::common::json::Json;
use std::process::{Command, ExitStatus};

/// Adaptive stage: ABBA blocks for switches within reach until resolved or the budget is spent.
pub fn run(options: &Options, dir: &std::path::Path, mut used: usize) -> Result<ExitStatus> {
    let budget = adaptive::Budget {
        max_runs: options.max_runs,
        max_secs: options.max_minutes * 60.0,
    };
    let started = std::time::Instant::now();
    let mut status = None;
    for round in 0.. {
        let reach = report::in_reach(dir, options.target_se / 100.0)?;
        let picked = adaptive::plan(&reach, used, started.elapsed().as_secs_f64(), budget);
        if picked.is_empty() {
            let why = if reach.is_empty() {
                "all effects resolved"
            } else {
                "budget spent"
            };
            println!("adaptive: {why} after {round} rounds");
            break;
        }
        let names: Vec<&str> = picked.iter().map(|s| options.names[*s].as_str()).collect();
        println!(
            "adaptive: round {} ABBA blocks for {}",
            round + 1,
            names.join(", ")
        );
        let rows: Vec<design::Run> = picked
            .iter()
            .flat_map(|s| pair::abba(*s, round, options.names.len()))
            .collect();
        // The round is in design.json before its first block runs.
        let run_status = extend(options, dir, &rows, false)?;
        used += rows.len();
        let done = run_status.success();
        status = Some(run_status);
        if !done {
            break;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "adaptive budget: {used} of {} runs, {:.0} of {:.0} s, target SE {}%",
        options.max_runs, elapsed, budget.max_secs, options.target_se
    );
    foldover::edit(dir, |fields| {
        fields.push((
            "budget".into(),
            Json::Obj(vec![
                ("target_se".into(), Json::Num(options.target_se / 100.0)),
                ("max_runs".into(), Json::Num(options.max_runs as f64)),
                ("elapsed_s".into(), Json::Num(elapsed)),
            ]),
        ));
    })?;
    match status {
        Some(s) => Ok(s),
        None => Command::new("true").status().map_err(|e| e.to_string()),
    }
}
