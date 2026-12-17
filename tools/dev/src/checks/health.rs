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
    ("check-agent-context", &["check-agent-context"]),
    ("check-build-shape", &["check-build-shape"]),
];

pub fn run(_args: &[String]) -> ExitCode {
    let fmt = std::thread::spawn(|| {
        let start = Instant::now();
        let ok = run_command(&["fmt-check"]).is_ok();

        ("fmt", ok, String::new(), start.elapsed().as_secs())
    });
    let clippy = std::thread::spawn(|| {
        let start = Instant::now();
        let ok = run_command(&["lint-touched"]).is_ok();

        ("lint-touched", ok, String::new(), start.elapsed().as_secs())
    });
    let mut pass = Vec::new();
    let mut fail = Vec::new();

    for (name, args) in RULES {
        let start = Instant::now();
        let ok = run_command(args).is_ok();
        let line = format!("{name} ({}s)", start.elapsed().as_secs());

        if ok { pass.push(line) } else { fail.push(line) }
    }

    for handle in [fmt, clippy] {
        if let Ok((name, ok, text, secs)) = handle.join() {
            let line = format!("{name} ({secs}s)");

            if ok {
                pass.push(line);
            } else {
                let tail: Vec<&str> = text.lines().rev().take(15).collect();
                eprintln!("--- {name}");

                for row in tail.iter().rev() {
                    eprintln!("  | {row}");
                }

                fail.push(line);
            }
        }
    }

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
