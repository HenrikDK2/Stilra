//! `gate`: lint, shipped builds, affected tests and journeys in parallel slots, one summary.
//!
//! `--changed` limits tests to crates the branch affects and runs the tier-2 `journey-boot gate`
//! when session code or shared build inputs changed. A clean tree that already passed a stage
//! with the same inputs skips it (`gate_cache`); `--no-cache` forces every stage. Output is one
//! line per stage and two for the failures; failure excerpts go to `.target/logs/gate-summary.log`, stage logs to
//! `.target/logs/gate-*.log`, and those of the last failed gate stay in `.target/logs/failed-gate`.

use super::gate_cache::{GateCache, LINT_COMMAND};
use super::gate_run::{Cpus, pinned, run_logged};
use super::gate_summary::{Stage, render};
use super::scope::{branch_changes, session_input};
use super::util::{allowed_cpus, logs_dir, record_timing, target_dir};
use super::{gate_evidence, gate_full};
use crate::common::Result;
use crate::common::args::Args;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Instant, SystemTime};

const BOOT_PREFIXES: [&str; 11] = [
    "libs/support/journey-boot/",
    "libs/platform/",
    "packages/stilra-wm/",
    "packages/stilra-greeter/",
    "packages/stilra-lock/",
    "packages/stilra-notifications/",
    "packages/stilra-panel/",
    "packages/stilra-files/",
    "examples/",
    "Cargo.lock",
    "rust-toolchain.toml",
];

/// The stages of a normal gate that run side by side, in the order of its summary.
const STAGES: [&str; 4] = ["lint", "shipped", "tests", "journey"];

type Plan = Vec<(&'static str, Vec<String>)>;

/// Session code or shared build/environment inputs; None (no change list) means full.
pub(super) fn journey_needed(changes: &Option<BTreeSet<String>>) -> bool {
    changes.as_ref().is_none_or(|paths| {
        paths.iter().any(|path| {
            session_input(path) || BOOT_PREFIXES.iter().any(|prefix| path.starts_with(prefix))
        })
    })
}

/// `Some((journey cpus, other cpus))` on hosts of four or more CPUs, else None.
fn cpu_split() -> Option<(Cpus, Cpus)> {
    let cpus = allowed_cpus();

    if cpus.len() < 4 {
        return None;
    }

    if std::env::var("GATE_CPU_SPLIT").as_deref() == Ok("1") {
        return Some((Some(cpus[..2].to_vec()), Some(cpus[2..].to_vec())));
    }

    Some((None, None))
}

fn execute(name: &str, command: &[String], cpus: &Cpus) -> (i32, f64, PathBuf) {
    let log = logs_dir().join(format!("gate-{name}.log"));
    let start = Instant::now();
    let code = run_logged(pinned(command, cpus), &log);
    let seconds = start.elapsed().as_secs_f64();
    record_timing(&format!("gate-{name}"), seconds, code);

    (code, seconds, log)
}

fn work(name: &str, command: &[String], cache: &GateCache, cpus: &Cpus) -> Stage {
    let (code, seconds, log) = execute(name, command, cpus);

    if code == 0 {
        let scope: Vec<&str> = command.iter().map(String::as_str).collect();
        cache.record(name, &scope, seconds);
    }

    Stage {
        code,
        seconds,
        log: Some(log),
        note: String::new(),
    }
}

fn build_plan(narrow: bool, skip: &[&str]) -> Result<Plan> {
    let changes = if narrow { branch_changes() } else { None };
    // Through the wrapper: a refresh or the test build may replace this executable meanwhile.
    let mut tests = vec![LINT_COMMAND[0].to_string(), "test-crates".to_string()];

    if narrow {
        tests.push("--changed".into());
    }

    let lint = LINT_COMMAND.iter().map(|s| s.to_string()).collect();
    let shipped = vec![LINT_COMMAND[0].to_string(), "check-shipped".to_string()];
    let mut plan: Plan = vec![("lint", lint), ("shipped", shipped), ("tests", tests)];

    if journey_needed(&changes) {
        plan.push(("journey", vec!["just".into(), "journey".into()]));
    }

    // perf-ok: small bounded `skip`; linear scan beats building an index
    plan.retain(|(name, _)| !skip.contains(name));

    Ok(plan)
}

/// What runs after green full tests: it reads the names of all tests from their build.
fn list_plan() -> Plan {
    let command = [LINT_COMMAND[0], "check-test-list"].map(str::to_string);

    vec![("list", command.into())]
}

/// Run every stage of `plan` that the cache cannot answer; results in plan order.
fn run_plan(plan: &Plan, cache: &GateCache) -> Vec<(String, Stage)> {
    let mut results: Vec<(String, Option<Stage>)> = Vec::new();
    let mut runnable = Vec::new();

    for (name, command) in plan {
        let scope: Vec<&str> = command.iter().map(String::as_str).collect();

        if let Some(seconds) = cache.hit(name, &scope) {
            let note = format!("cached (passed in {seconds} s)");
            let stage = Stage {
                code: 0,
                seconds: 0.0,
                log: None,
                note,
            };

            results.push((name.to_string(), Some(stage)));
        } else {
            results.push((name.to_string(), None));
            runnable.push((*name, command));
        }
    }

    let split = cpu_split();
    let journey_cpus = split.as_ref().and_then(|s| s.0.clone());
    let others = split.as_ref().and_then(|s| s.1.clone());
    let cpus_for = |name: &str| {
        if name == "journey" {
            journey_cpus.clone()
        } else {
            others.clone()
        }
    };

    let finished: Vec<(String, Stage)> = if split.is_some() {
        std::thread::scope(|threads| {
            #[expect(
                clippy::needless_collect,
                reason = "perf-ok: every thread starts before the first join"
            )]
            let handles: Vec<_> = runnable
                .iter()
                .map(|(name, command)| {
                    let cpus = cpus_for(name);

                    threads.spawn(move || (name.to_string(), work(name, command, cache, &cpus)))
                })
                .collect();

            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        })
    } else {
        let one = |(name, command): &(&str, &Vec<String>)| {
            (
                name.to_string(),
                work(name, command, cache, &cpus_for(name)),
            )
        };

        runnable.iter().map(one).collect()
    };

    for (name, stage) in finished {
        if let Some(slot) = results.iter_mut().find(|(known, _)| *known == name) {
            slot.1 = Some(stage);
        }
    }

    results
        .into_iter()
        .filter_map(|(name, stage)| Some((name, stage?)))
        .collect()
}

/// Stages after a green normal gate, one at a time: full-only journeys, then the VM test.
fn run_full_stages() -> Vec<(String, Stage)> {
    gate_full::stages()
        .into_iter()
        .map(|(name, command)| {
            let (code, seconds, log) = execute(name, &command, &None);
            let reduced = (name == "vm-test" && code == 0)
                .then(|| gate_full::reduced_line(&log))
                .flatten();
            let stage = Stage {
                code,
                seconds,
                log: Some(log),
                note: reduced.unwrap_or_default(),
            };

            (name.to_string(), stage)
        })
        .collect()
}

fn gate(args: &[String]) -> Result<i32> {
    let parsed = Args::parse(args, &["--skip"], &["--changed", "--no-cache", "--full"])?;
    let (narrow, skip) = (parsed.flag("--changed"), parsed.values("--skip"));
    let full = parsed.flag("--full");

    if full && narrow {
        return Err("--full runs everything: drop --changed".into());
    }

    if let Some(bad) = skip.iter().find(|s| !STAGES.contains(s)) {
        return Err(format!("--skip: invalid choice: {bad}"));
    }

    let (start, began) = (Instant::now(), SystemTime::now());
    // A ref movement while planning must invalidate cache use and publication.
    let cache = GateCache::new(target_dir().join("gate-cache"), !parsed.flag("--no-cache"));
    let plan = build_plan(narrow, &skip)?;
    let mut ordered = run_plan(&plan, &cache);

    let tested = |(name, stage): &(String, Stage)| name == "tests" && stage.code == 0;

    if !narrow && ordered.iter().any(tested) {
        ordered.extend(run_plan(&list_plan(), &cache));
    }

    if full && ordered.iter().all(|(_, stage)| stage.code == 0) {
        ordered.extend(run_full_stages());
    }

    let status = ordered
        .iter()
        .map(|(_, s)| s.code)
        .find(|c| *c != 0)
        .unwrap_or(0);
    let skipped: Vec<&str> = STAGES
        .into_iter()
        .filter(|name| !plan.iter().any(|(known, _)| known == name))
        .collect();
    let details = logs_dir().join("gate-summary.log");
    let verdict = if status == 0 { "ok" } else { "FAILED" };
    let reduced = ordered
        .iter()
        .any(|(_, stage)| stage.note.starts_with(gate_full::REDUCED_MARK));
    let scope = match (narrow, full, reduced) {
        (true, ..) => "changed",
        (_, true, true) => "full; vm-test REDUCED, not a full pass",
        (_, true, false) => "full+vm",
        _ => "full",
    };

    let seconds = start.elapsed().as_secs_f64();
    let (lines, detail) = render(verdict, scope, seconds, &skipped, &ordered, &details);
    let mut all = lines.clone();
    all.extend(detail);
    std::fs::write(&details, all.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("{}", lines.join("\n"));

    if status != 0 {
        // Without the copy the verdict still stands.
        match gate_evidence::keep(&logs_dir(), &ordered, began) {
            Ok(folder) => println!("  kept until the next failure: {}", folder.display()),
            Err(error) => eprintln!("gate: logs not kept: {error}"),
        }
    }

    Ok(status)
}

pub fn run(args: &[String]) -> ExitCode {
    match gate(args) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This executable's own path ends in ` (deleted)` once a refresh or build replaced it.
    #[test]
    fn the_tests_stage_starts_through_the_wrapper() {
        let plan = build_plan(false, &["lint", "shipped", "journey"]).unwrap();
        assert_eq!(
            plan,
            [("tests", vec![LINT_COMMAND[0].into(), "test-crates".into()])]
        );
    }

    #[test]
    fn shipped_builds_are_checked_whatever_changed() {
        for narrow in [false, true] {
            let plan = build_plan(narrow, &[]).unwrap();
            assert!(
                plan.contains(&(
                    "shipped",
                    vec![LINT_COMMAND[0].into(), "check-shipped".into()]
                )),
                "{plan:?}"
            );
        }
    }

    #[test]
    fn journey_selection() {
        assert!(journey_needed(&None));
        for path in [
            "docs/development/testing.md",
            "README.md",
            "libs/support/json/src/lib.rs",
        ] {
            assert!(!journey_needed(&Some([path.to_owned()].into())), "{path}");
        }
        for path in [
            "libs/support/journey-boot/src/main.rs",
            "libs/platform/sys/src/lib.rs",
            "packages/stilra-wm/main/src/lib.rs",
            "packages/stilra-greeter/src/main.rs",
            "packages/stilra-lock/src/main.rs",
            "packages/stilra-notifications/src/main.rs",
            "packages/stilra-panel/src/main.rs",
            "packages/stilra-files/src/main.rs",
            "examples/panel-fixtures.rs",
            "Cargo.lock",
            "rust-toolchain.toml",
        ] {
            assert!(journey_needed(&Some([path.to_owned()].into())), "{path}");
        }
    }

    #[test]
    fn shared_build_inputs_cannot_skip_session_journeys() {
        for path in [
            ".justfile",
            "Cargo.toml",
            "flake.nix",
            "flake.lock",
            "rust-toolchain",
            ".cargo/config.toml",
            "nix/devshell.nix",
            "tools/scripts/dev/sandbox",
            "tools/dev/src/main.rs",
            ".github/workflows/ci.yml",
            "libs/support/json/Cargo.toml",
            "libs/support/json/build.rs",
        ] {
            assert!(journey_needed(&Some([path.to_owned()].into())), "{path}");
        }
    }
}
