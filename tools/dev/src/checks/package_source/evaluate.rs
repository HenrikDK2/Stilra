//! Identity evaluation: the cases run in parallel `nix eval` shards, each with the baseline.

use super::assertions::EXPECTED_FAILURES;
use super::fixtures::Case;
use super::{expression, run};
use crate::common::Result;
use crate::common::json::Json;
use std::path::Path;

const EVAL_SHARDS: usize = 4;

fn failure_check() -> String {
    let failures: Vec<String> = EXPECTED_FAILURES
        .iter()
        .map(|name| Json::Str((*name).into()).write())
        .collect();

    format!(
        "let check = name: candidate: let value = builtins.addErrorContext (\"component source fixture: \" + name) \
         (builtins.deepSeq candidate.snapshot candidate.snapshot); \
         in if builtins.elem name [ {} ] then builtins.tryEval value else {{ success = true; inherit value; }}; \
         in builtins.deepSeq (check \"baseline\" cases.baseline) (builtins.mapAttrs check cases)",
        failures.join(" ")
    )
}

fn evaluate(base: &Path, subset: &[&Case]) -> Result<Json> {
    let expr = expression(base, subset, &failure_check());
    let args = [
        "nix",
        "eval",
        "--impure",
        "--json",
        "--show-trace",
        "--expr",
        &expr,
    ];

    Json::parse(&run(&args, None, None)?)
}

/// Shard `index` of the sorted non-baseline cases, behind the baseline.
fn shard<'a>(cases: &'a [Case], others: &[&'a Case], index: usize) -> Vec<&'a Case> {
    let baseline = cases.iter().filter(|case| case.name == "baseline");

    baseline
        .chain(others.iter().copied().skip(index).step_by(EVAL_SHARDS))
        .collect()
}

pub fn evaluate_identities(base: &Path, cases: &[Case]) -> Result<Json> {
    let mut others: Vec<&Case> = cases
        .iter()
        .filter(|case| case.name != "baseline")
        .collect();
    others.sort_by(|a, b| a.name.cmp(&b.name));
    let shards: Vec<Vec<&Case>> = (0..EVAL_SHARDS)
        .map(|index| shard(cases, &others, index))
        .filter(|subset| subset.len() > 1)
        .collect();
    let parts: Vec<Result<Json>> = std::thread::scope(|scope| {
        #[expect(
            clippy::needless_collect,
            reason = "perf-ok: every shard starts before the first join"
        )]
        let running: Vec<_> = shards
            .iter()
            .map(|subset| scope.spawn(|| evaluate(base, subset)))
            .collect();

        running
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err("nix eval shard panicked".into()))
            })
            .collect()
    });
    let mut merged: Vec<(String, Json)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for part in parts {
        for (name, value) in part?.fields() {
            if seen.insert(name.clone()) {
                merged.push((name.clone(), value.clone()));
            }
        }
    }

    Ok(Json::Obj(merged))
}
