//! `health`: fast static tree health in one process, no tree builds or tests.
//!
//! Format and scoped Clippy run as child processes in the background while the in-process
//! rules share one file list; every rule runs, failing rules are listed first.

use super::lint::run_command;
use std::process::ExitCode;
use std::time::Instant;

const RULES: &[(&str, &[&str])] = &[
    ("opt-lint", &["opt", "lint"]),
    ("check-audited-hashes", &["check-audited-hashes"]),
    ("check-docs", &["lint", "docs"]),
    ("check-lines", &["check-lines"]),
    ("check-harness", &["check-harness"]),
    ("check-build-shape", &["check-build-shape"]),
];

pub fn run(_args: &[String]) -> ExitCode {
    let mut pass = Vec::new();
    let mut fail = Vec::new();

    std::thread::scope(|scope| {
        let run = |args: &[&str]| {
            let start = Instant::now();
            let ok = run_command(args).is_ok();
            (ok, start.elapsed().as_secs())
        };
        let classify = |name: &str, outcome: std::thread::Result<(bool, u64)>| match outcome {
            Ok((ok, secs)) => (ok, format!("{name} ({secs}s)")),
            Err(_) => (false, format!("{name} panicked")),
        };
        let mut save = |(ok, line)| if ok { pass.push(line) } else { fail.push(line) };
        let background =
            ["fmt-check", "lint-touched"].map(|name| (name, scope.spawn(move || run(&[name]))));
        for (name, args) in RULES {
            save(classify(name, std::panic::catch_unwind(|| run(args))));
        }
        for (name, handle) in background {
            save(classify(name, handle.join()));
        }
    });

    for line in &fail {
        eprintln!("FAIL {line}");
    }

    for line in &pass {
        println!("PASS {line}");
    }

    if fail.is_empty() {
        ExitCode::SUCCESS
    } else {
        eprintln!("health: FAILED");

        ExitCode::FAILURE
    }
}
