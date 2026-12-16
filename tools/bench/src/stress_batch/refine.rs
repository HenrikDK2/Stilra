//! Adaptive stage of `stress-batch`.

use super::{Options, adaptive, design, execute, foldover, pair, report};
use crate::common::Result;
use crate::common::json::Json;
use std::process::{Command, ExitStatus};

/// Adaptive stage: ABBA blocks for switches within reach until resolved or the budget is spent.
pub fn run(o: &Options, dir: &std::path::Path, mut used: usize) -> Result<ExitStatus> {
    let budget = adaptive::Budget {
        max_runs: o.max_runs,
        max_secs: o.max_minutes * 60.0,
    };
    let started = std::time::Instant::now();
    let mut status = None;
    for round in 0.. {
        let reach = report::in_reach(dir, o.target_se / 100.0)?;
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
        let names: Vec<&str> = picked.iter().map(|s| o.names[*s].as_str()).collect();
        println!(
            "adaptive: round {} ABBA blocks for {}",
            round + 1,
            names.join(", ")
        );
        let rows: Vec<design::Run> = picked
            .iter()
            .flat_map(|s| pair::abba(*s, round, o.names.len()))
            .collect();
        let (extra, run_status) = execute(o, &rows)?;
        foldover::append(dir, &extra, &rows, used)?;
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
        o.max_runs, elapsed, budget.max_secs, o.target_se
    );
    foldover::edit(dir, |fields| {
        fields.push((
            "budget".into(),
            Json::Obj(vec![
                ("target_se".into(), Json::Num(o.target_se / 100.0)),
                ("max_runs".into(), Json::Num(o.max_runs as f64)),
                ("elapsed_s".into(), Json::Num(elapsed)),
            ]),
        ));
    })?;
    match status {
        Some(s) => Ok(s),
        None => Command::new("true").status().map_err(|e| e.to_string()),
    }
}
