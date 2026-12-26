//! Scoped `cargo clippy` and per-package `cargo check`.

use super::scope::changes::changed_since;
use super::scope::{affected_members, affected_set, branch_changes, directories, owner};
use crate::common::cargo::{self, Package};
use crate::common::{Result, git, process};
use std::collections::BTreeSet;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

/// Clippy over `affected` (None: the whole workspace). Nothing to do for an empty set.
pub fn clippy(affected: Option<&BTreeSet<String>>) -> Result<()> {
    if affected.is_some_and(BTreeSet::is_empty) {
        println!("clippy: no affected crates");

        return Ok(());
    }

    let mut args = vec!["clippy", "--quiet", "--locked"];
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
    let Err(message) = result else {
        return ExitCode::SUCCESS;
    };
    if !message.is_empty() {
        eprintln!("{message}");
    }

    ExitCode::FAILURE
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
    package
        .targets
        .iter()
        .flat_map(|target| &target.kinds)
        .any(|kind| {
            matches!(
                kind.as_str(),
                "bin" | "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "proc-macro"
            )
        })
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

    if names.is_empty() {
        println!("Package checks: nothing to check");

        return Ok(());
    }

    let start = Instant::now();
    let mut failed = Vec::new();

    for name in &names {
        if !passes_alone(name)? {
            failed.push(name.as_str());
        }
    }

    println!(
        "Package checks: {} crates {} in {:.2}s",
        names.len(),
        if failed.is_empty() {
            "passed"
        } else {
            "FAILED"
        },
        start.elapsed().as_secs_f64()
    );

    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("check-packages: failed: {}", failed.join(", ")))
    }
}

/// `cargo check` of one package with its own features. One call selecting several packages under
/// package unification links crates against two builds of one dependency, which fails with
/// "multiple different versions of crate". `-Z` fails loudly on a Cargo without the feature.
fn passes_alone(name: &str) -> Result<bool> {
    let status = Command::new("cargo")
        .args(["check", "--locked", "--quiet", "--keep-going"])
        .args(["-Z", "feature-unification", "-p", name])
        .env("CARGO_RESOLVER_FEATURE_UNIFICATION", "package")
        .current_dir(crate::common::repo::root())
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("check-packages: cargo: {error}"))?;

    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_package_library_is_checked_with_its_own_features() {
        let package = Package {
            name: "standalone".into(),
            edition: "2024".into(),
            manifest: "packages/library/Cargo.toml".into(),
            dependencies: Vec::new(),
            targets: vec![cargo::Target {
                name: "standalone".into(),
                kinds: vec!["lib".into()],
                doctest: true,
                source: "packages/library/src/lib.rs".into(),
            }],
        };
        assert!(checked(&package));
    }
}
