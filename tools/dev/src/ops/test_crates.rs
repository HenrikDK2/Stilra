//! `test-crates`: resolve crate names, then run nextest (and doctests) for them in the sandbox
//! (port of test-crates.py).
//!
//! NAME is a package name (`stilra-wlclient`), a short name (`wlclient`) or a crate directory.
//! An unknown name fails before cargo starts and lists the nearest matches. `--changed` tests
//! the crates affected by the working tree against main. Doctests run in a second pass only for
//! library crates whose sources contain examples; `--no-doc` skips that pass.

use super::scope::{affected_by, branch_changes};
use super::test_packages::{packages, resolve};
use super::verdict_base::changes_since_green;
use super::{test_cache, test_cache_run};
use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::{Result, repo};
use std::process::{Command, ExitCode};

const FEATURE_PACKAGE: &str = "stilra-sys";

/// Package spellings, `--changed`, and the remaining cargo/nextest arguments.
fn parse(arguments: &[String]) -> (Vec<String>, bool, Vec<String>) {
    let (mut names, mut rest, mut changed) = (Vec::new(), Vec::new(), false);
    let mut iterator = arguments.iter();

    while let Some(argument) = iterator.next() {
        if argument == "--" {
            rest.push(argument.clone());
            rest.extend(iterator.cloned());
            break;
        }

        if argument == "--since-green" || argument == "--changed" {
            changed = true;
        } else if argument == "-p" || argument == "--package" {
            names.push(iterator.next().cloned().unwrap_or_default());
        } else if let Some(value) = argument.strip_prefix("--package=") {
            names.push(value.to_string());
        } else if argument.starts_with("-p") && argument.len() > 2 {
            names.push(argument[2..].to_string());
        } else {
            rest.push(argument.clone());
        }
    }

    (names, changed, rest)
}

fn has_doctests(package: &Package) -> bool {
    let library = package
        .targets
        .iter()
        .flat_map(|t| &t.kinds)
        .any(|k| matches!(k.as_str(), "lib" | "rlib" | "proc-macro"));

    if !library {
        return false;
    }

    crate::common::scan::files_with_extension(&package.directory().join("src"), "rs")
        .iter()
        .any(|path| {
            let text =
                String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned();

            text.lines().any(|line| {
                let line = line.trim_start();

                (line.starts_with("///") || line.starts_with("//!")) && line[3..].contains("```")
            })
        })
}

/// `STILRA_TEST_PROFILE=bench-fast` reuses the stress-batch build; the default is `dev`.
fn test_profile() -> String {
    std::env::var("STILRA_TEST_PROFILE")
        .ok()
        .filter(|p| matches!(p.as_str(), "dev" | "bench-fast"))
        .unwrap_or_else(|| "dev".into())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// `-p` scope and nextest filter terms: a set without the feature's package adds it and filters its tests out.
fn scope_and_terms(selected: &[String]) -> (Vec<String>, Vec<String>) {
    let mut scope: Vec<String> = selected
        .iter()
        .flat_map(|name| ["-p".to_string(), name.clone()])
        .collect();
    let mut terms = Vec::new();

    if scope.is_empty() {
        scope = strings(&["--workspace"]);
    } else if !selected.iter().any(|s| s == FEATURE_PACKAGE) {
        scope.extend(strings(&["-p", FEATURE_PACKAGE]));
        terms.push(format!("not package({FEATURE_PACKAGE})"));
    }

    (scope, terms)
}

/// The `cargo nextest list` argv that the cache keys on: the run's scope and filters, JSON out.
/// Cargo arguments must match `nextest_command` exactly (no `--config`): the list runs in the same
/// sandbox, and any difference invalidates the shared build (a full rebuild per run) or fails it.
pub(super) fn list_command(
    selected: &[String],
    filters: &[String],
    positional: &[String],
) -> Vec<String> {
    let (scope, mut terms) = scope_and_terms(selected);
    let mut command = strings(&[
        "cargo",
        "nextest",
        "list",
        "--cargo-profile",
        &test_profile(),
        "--features",
        "stilra-sys/test-switches",
        "--locked",
        "--message-format",
        "json",
    ]);
    command.extend(scope);

    filters::append_filters(&mut command, &mut terms, filters);
    command.extend(positional.iter().cloned());

    command
}

/// Every test of the workspace as `cargo nextest list` prints it, from the build of `test-crates`.
pub(crate) fn list_tests() -> Result<Json> {
    test_cache_run::list(&list_command(&[], &[], &[])).ok_or("cargo nextest list failed".into())
}

/// The nextest argv. A `-p` set without the feature's package adds it and filters its tests out.
fn nextest_command(
    selected: &[String],
    filters: &[String],
    positional: &[String],
    threads: &str,
    skipped: &[&str],
) -> Vec<String> {
    let (scope, mut terms) = scope_and_terms(selected);

    if !skipped.is_empty() {
        terms.push(test_cache::exclusion(skipped));
    }

    let mut command = strings(&[
        "cargo",
        "nextest",
        "run",
        "--cargo-profile",
        &test_profile(),
        "--features",
        "stilra-sys/test-switches",
        "--locked",
    ]);

    // nextest refuses the options of a run beside `--no-run`.
    if !filters.iter().any(|filter| filter == "--no-run") {
        command.extend(strings(&[
            "--no-fail-fast",
            "--retries",
            "0",
            "--no-tests",
            if positional.is_empty() && !filters::selects_tests(filters) {
                "pass"
            } else {
                "fail"
            },
            "--test-threads",
            threads,
            "--status-level",
            "retry",
            "--final-status-level",
            "fail",
        ]));
    }

    command.extend(scope);
    filters::append_filters(&mut command, &mut terms, filters);
    command.extend(positional.iter().cloned());

    command
}

/// Test threads default to every core; agents never limit them.
fn all_threads() -> String {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .to_string()
}

fn sandboxed(name: &str, command: &[String], timeout: &str) -> i32 {
    let threads = std::env::var("RUST_TEST_THREADS").unwrap_or_else(|_| all_threads());
    let mut wrapped = strings(&["-k", "10", timeout, "tools/scripts/dev/run", name, "--"]);
    wrapped.extend(strings(&["tools/scripts/dev/sandbox", "env"]));
    wrapped.push(format!("RUST_TEST_THREADS={threads}"));
    wrapped.extend(command.iter().cloned());

    Command::new("timeout")
        .args(&wrapped)
        .current_dir(repo::root())
        .status()
        .map_or(127, |s| s.code().unwrap_or(-1))
}

pub fn run(arguments: &[String]) -> ExitCode {
    let split = arguments
        .iter()
        .position(|a| a == "--")
        .unwrap_or(arguments.len());
    let (options, tail) = arguments.split_at(split);
    if options.iter().any(|a| a == "--quick") {
        return quick::run(arguments);
    }

    regular(options, tail)
}

fn regular(options: &[String], tail: &[String]) -> ExitCode {
    let run_docs = options
        .iter()
        .rev()
        .find(|a| *a == "--doc" || *a == "--no-doc")
        .is_none_or(|a| a == "--doc");
    let rest_args: Vec<String> = options
        .iter()
        .filter(|a| !matches!(a.as_str(), "--doc" | "--no-doc" | "--no-cache"))
        .cloned()
        .collect();
    let (names, changed, rest) = parse(&rest_args);

    let packages = match packages() {
        Ok(list) => list,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };

    let (mut selected, errors) = resolve(&names, &packages);

    if !errors.is_empty() {
        for error in errors {
            eprintln!("test-crates: {error}");
        }

        return ExitCode::from(2);
    }

    if changed && names.is_empty() {
        // `--since-green` (the verdict loop): only what changed since the last green verdict.
        let since = options.iter().any(|a| a == "--since-green");

        let known = if since {
            changes_since_green().map(|(_, changes)| changes)
        } else {
            None
        };

        let selection = match known {
            Some(list) => affected_by(&list, &packages),
            None => branch_changes().and_then(|changes| affected_by(&changes, &packages)),
        };

        match selection {
            Some(crates) if crates.is_empty() => {
                println!("test-crates: no affected crates");
                return ExitCode::SUCCESS;
            }
            Some(crates) => selected = crates.into_iter().collect(),
            None => selected.clear(),
        }
    }

    let filters = rest.as_slice();
    let timeout = std::env::var("FLOW_TEST_TIMEOUT").unwrap_or_else(|_| "1800".into());
    let threads = std::env::var("RUST_TEST_THREADS").unwrap_or_else(|_| all_threads());
    let cached = (!options.iter().any(|a| a == "--no-cache" || a == "--no-run"))
        .then(|| {
            let key_arguments = [filters, tail].concat();
            let list = list_command(&selected, filters, tail);

            test_cache_run::plan(&list, &key_arguments, &packages)
        })
        .flatten();
    let skipped = cached
        .as_ref()
        .map_or(Vec::new(), |plan| plan.skipped_ids());

    if let Some(plan) = cached.as_ref().filter(|plan| plan.hit_any()) {
        println!("{}", plan.summary());
    }

    let started = std::time::Instant::now();
    let mut code = if cached
        .as_ref()
        .is_some_and(|plan| plan.hit_any() && plan.remaining == 0)
    {
        0
    } else {
        let nextest = nextest_command(&selected, filters, tail, &threads, &skipped);
        let host = journey::prebuild(&packages, &selected, options, &timeout);

        if host == 0 {
            sandboxed("test-crates", &nextest, &timeout)
        } else {
            host
        }
    };

    if let Some(plan) = &cached {
        plan.record(code, started.elapsed());
    }

    let docs: Vec<&String> = packages
        .iter()
        .filter(|p| (selected.is_empty() || selected.contains(&p.name)) && has_doctests(p))
        .map(|p| &p.name)
        .collect();

    if run_docs && !docs.is_empty() && !tail.iter().any(|a| !a.starts_with('-')) {
        let mut doc = strings(&["cargo", "flow-test", "--quiet", "--locked", "--doc"]);
        doc.extend(
            docs.iter()
                .flat_map(|name| ["-p".to_string(), (*name).clone()]),
        );
        doc.extend(tail.iter().cloned());
        let doc_code = sandboxed("test-crates-doc", &doc, &timeout);

        if doc_code != 0 {
            code = doc_code;
        }
    }

    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

mod filters;
mod journey;
mod quick;

#[cfg(test)]
mod tests;
