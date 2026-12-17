//! Scoped `cargo clippy` and per-package `cargo check`.

use super::scope::changes::changed_since;
use super::scope::{affected_members, affected_set, branch_changes, directories, owner};
use crate::common::cargo::{self, Package};
use crate::common::{Result, git, process};
use std::collections::BTreeSet;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

// Only metadata is emitted by these commands. A commit-only change must not recheck
// every user of stilra-log. Isolate its build script from the normal 32-unit build,
// otherwise alternating checks and builds invalidate each other's revision stamps.
fn metadata_config(profile: &'static str) -> [&'static str; 4] {
    [
        "--config",
        r#"env.STILRA_BUILD_COMMIT="check""#,
        "--config",
        profile,
    ]
}

/// Clippy over `affected` (None: the whole workspace). Nothing to do for an empty set.
pub fn clippy(affected: Option<&BTreeSet<String>>) -> Result<()> {
    if affected.is_some_and(BTreeSet::is_empty) {
        println!("clippy: no affected crates");

        return Ok(());
    }

    let mut args = vec!["clippy", "--quiet", "--locked", "--profile", "flow"];
    args.extend(metadata_config(
        "profile.flow.package.stilra-log.codegen-units=1",
    ));
    let names: Vec<&str> = affected.into_iter().flatten().map(String::as_str).collect();

    if names.is_empty() {
        args.push("--workspace");
    }

    for name in &names {
        args.extend(["-p", name]);
    }

    args.extend(["--all-targets", "--", "-D", "warnings"]);

    if process::passes("cargo", &args)? {
        Ok(())
    } else {
        Err(String::new())
    }
}

fn exit(result: Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

pub fn run_clippy(_args: &[String]) -> ExitCode {
    let affected = affected_set(branch_changes().as_ref());

    exit(clippy(affected.as_ref()))
}

/// `lint-touched`: clippy for only the crates that own files changed against origin/dev.
pub fn run_touched(_args: &[String]) -> ExitCode {
    exit(touched())
}

fn touched() -> Result<()> {
    let base = git::output(&["merge-base", "origin/dev", "HEAD"])
        .map_err(|error| format!("lint-touched: no origin/dev to compare with: {error}"))?;
    let changes = changed_since(&base)?;
    let dirs = directories(&cargo::packages()?);
    let names: BTreeSet<String> = changes
        .iter()
        .filter_map(|path| owner(path, &dirs).map(|member| member.name.clone()))
        .collect();

    clippy(Some(&names))?;
    println!("lint-touched ok ({} crates)", names.len());

    Ok(())
}

fn checked(package: &Package) -> bool {
    package.has_bin()
        || package
            .directory()
            .strip_prefix(crate::common::repo::root())
            .is_ok_and(|relative| relative.starts_with("libs"))
}

fn check_one(name: &str) -> (bool, String) {
    // Honor Cargo configuration and CARGO_BUILD_JOBS on constrained machines.
    let args = ["check", "--locked", "--quiet", "-p", name];
    let output = Command::new("cargo")
        .args(args)
        .args(metadata_config(
            "profile.dev.package.stilra-log.codegen-units=1",
        ))
        .current_dir(crate::common::repo::root())
        .stdin(Stdio::null())
        .output();

    match output {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            let text = text.trim().to_string();

            let mut report = if text.is_empty() {
                String::new()
            } else {
                format!("{name}:\n{text}")
            };

            if !out.status.success() {
                let code = out.status.code().unwrap_or(-1);
                let line = format!("{name}: cargo check failed ({code})");
                report = if report.is_empty() {
                    line
                } else {
                    format!("{report}\n{line}")
                };
            }

            (out.status.success(), report)
        }
        Err(error) => (false, format!("{name}: cargo: {error}")),
    }
}

/// `check-packages [--scoped]`: every library and binary crate checked with its own features.
pub fn run_packages(args: &[String]) -> ExitCode {
    exit(packages(args.iter().any(|arg| arg == "--scoped")))
}

fn packages(scoped: bool) -> Result<()> {
    let members = cargo::packages()?;
    let mut names: Vec<String> = members
        .iter()
        .filter(|package| checked(package))
        .map(|package| package.name.clone())
        .collect();
    names.sort_unstable();

    if scoped
        && let Some(affected) =
            branch_changes().and_then(|files| affected_members(&files, &members))
    {
        names.retain(|name| affected.contains(name));
        println!("Package checks scoped to {} affected crates", names.len());
    }

    let start = Instant::now();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (ok, report) = check_one(name);
                    results.lock().unwrap().push((name.clone(), ok, report));
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap_or_default();
    results.sort_unstable();
    let passed = results.iter().filter(|(_, ok, _)| *ok).count();

    for (_, _, report) in &results {
        if !report.is_empty() {
            println!("{report}");
        }
    }

    println!(
        "Package checks: {passed}/{} passed in {:.2}s",
        results.len(),
        start.elapsed().as_secs_f64()
    );

    if passed == results.len() {
        Ok(())
    } else {
        Err(String::new())
    }
}
