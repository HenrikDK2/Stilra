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
use crate::common::cargo::Package;
use crate::common::repo;
use std::process::{Command, ExitCode};

const FEATURE_PACKAGE: &str = "stilra-sys";

/// Package spellings, `--changed`, and the remaining cargo/nextest arguments.
fn parse(arguments: &[String]) -> (Vec<String>, bool, Vec<String>) {
    let (mut names, mut rest, mut changed) = (Vec::new(), Vec::new(), false);
    let mut iterator = arguments.iter();

    while let Some(argument) = iterator.next() {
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

/// `STILRA_TEST_PROFILE=bench-fast` reuses the stress-batch build; the default is `flow`.
fn test_profile() -> String {
    std::env::var("STILRA_TEST_PROFILE")
        .ok()
        .filter(|p| matches!(p.as_str(), "flow" | "bench-fast"))
        .unwrap_or_else(|| "flow".into())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The nextest argv. A `-p` set without the feature's package adds it and filters its tests out.
fn nextest_command(
    selected: &[String],
    filters: &[String],
    positional: &[String],
    flags: &[String],
    threads: &str,
) -> Vec<String> {
    let mut scope: Vec<String> = selected
        .iter()
        .flat_map(|name| ["-p".to_string(), name.clone()])
        .collect();
    let mut extra = Vec::new();

    if scope.is_empty() {
        scope = strings(&["--workspace"]);
    } else if !selected.iter().any(|s| s == FEATURE_PACKAGE) {
        scope.extend(strings(&["-p", FEATURE_PACKAGE]));
        extra = strings(&["-E", &format!("not package({FEATURE_PACKAGE})")]);
    }

    let mut command = strings(&[
        "cargo",
        "nextest",
        "run",
        "--cargo-profile",
        &test_profile(),
        "--features",
        "stilra-sys/test-switches",
        "--config",
        "target.x86_64-unknown-linux-gnu.linker='mold-linker'",
        "--locked",
        "--no-fail-fast",
        "--retries",
        "0",
        "--no-tests",
        "pass",
        "--test-threads",
    ]);
    command.push(threads.to_string());
    command.extend(strings(&[
        "--status-level",
        "retry",
        "--final-status-level",
        "fail",
    ]));
    command.extend(scope);
    command.extend(extra);
    command.extend(filters.iter().cloned());
    command.extend(positional.iter().cloned());

    if !flags.is_empty() {
        command.push("--".to_string());
        command.extend(flags.iter().cloned());
    }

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

/// nextest passes with `--no-tests pass`, so a filter that matches nothing is silent: say why.
fn zero_test_hint() {
    let log = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| ".target".into());
    let text = std::fs::read_to_string(repo::root().join(log).join("logs/test-crates.log"))
        .unwrap_or_default();

    if ["Starting 0 tests", "no tests to run", " 0 tests run:"]
        .iter()
        .any(|marker| text.contains(marker))
    {
        eprintln!(
            "hint: no tests matched. Filters match the full test path, which uses `::` \
             (for example `composed::tests`), not `.` or `/`; list candidates with \
             `cargo nextest list -p PACKAGE`."
        );
    }
}

pub fn run(arguments: &[String]) -> ExitCode {
    let run_docs = arguments
        .iter()
        .rev()
        .find(|a| *a == "--doc" || *a == "--no-doc")
        .is_none_or(|a| a == "--doc");
    let rest_args: Vec<String> = arguments
        .iter()
        .filter(|a| *a != "--doc" && *a != "--no-doc")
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
        let since = arguments.iter().any(|a| a == "--since-green");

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
            None => selected = Vec::new(),
        }
    }

    let split = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
    let (filters, tail) = rest.split_at(split);
    let after: &[String] = tail.get(1..).unwrap_or(&[]);
    let positional: Vec<String> = after
        .iter()
        .filter(|a| !a.starts_with('-'))
        .cloned()
        .collect();
    let flags: Vec<String> = after
        .iter()
        .filter(|a| a.starts_with('-'))
        .cloned()
        .collect();
    let timeout = std::env::var("FLOW_TEST_TIMEOUT").unwrap_or_else(|_| "1800".into());
    let threads = std::env::var("RUST_TEST_THREADS").unwrap_or_else(|_| all_threads());
    let nextest = nextest_command(&selected, filters, &positional, &flags, &threads);
    let mut code = sandboxed("test-crates", &nextest, &timeout);
    zero_test_hint();
    let docs: Vec<&String> = packages
        .iter()
        .filter(|p| (selected.is_empty() || selected.contains(&p.name)) && has_doctests(p))
        .map(|p| &p.name)
        .collect();

    if run_docs && !docs.is_empty() && positional.is_empty() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_spellings_parse() {
        let args = strings(&[
            "-p",
            "wm",
            "-pfiles",
            "--package=panel",
            "--changed",
            "filter",
            "--",
            "x",
        ]);
        let (names, changed, rest) = parse(&args);

        assert_eq!(names, ["wm", "files", "panel"]);
        assert!(changed);
        assert_eq!(rest, ["filter", "--", "x"]);
    }

    #[test]
    fn feature_package_is_added_and_filtered() {
        let command = nextest_command(&strings(&["wm"]), &[], &[], &[], "2");
        let text = command.join(" ");

        assert!(
            text.contains("-p wm -p stilra-sys -E not package(stilra-sys)"),
            "{text}"
        );
        assert!(
            nextest_command(&[], &[], &[], &[], "2")
                .join(" ")
                .contains("--workspace")
        );
    }
}
