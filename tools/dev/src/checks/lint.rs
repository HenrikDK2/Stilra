//! `lint lint|preflight|docs`: every repository rule in one run, all failures reported together.

use super::cargo_runs::clippy;
use super::rustfmt::run_format;
use super::scope::{Changes, Directories, affected_crates, changed_files, directories};
use super::{crates, deps};
use crate::common::Result;
use crate::common::cargo::{self, Package};
use std::process::ExitCode;

struct Rules {
    failed: Vec<String>,
}

impl Rules {
    /// Run a rule to completion; a failure is recorded and the message, if any, printed.
    fn run<T>(&mut self, name: &str, rule: impl FnOnce() -> Result<T>) -> Option<T> {
        match rule() {
            Ok(value) => Some(value),
            Err(message) => {
                if !message.is_empty() {
                    eprintln!("{message}");
                }

                eprintln!("lint: FAILED {name}");
                self.failed.push(name.to_string());

                None
            }
        }
    }

    /// Run one registered dev-tool command in this process: no child startup, and the
    /// shared `git ls-files` list is read once for all of them.
    fn tool(&mut self, name: &str, args: &[&str]) {
        self.run(name, || run_command(args));
    }
}

/// Run a registered command (`args[0]` and its arguments) in this process.
pub(super) fn run_command(args: &[&str]) -> Result<()> {
    let command = super::COMMANDS
        .iter()
        .chain(crate::ops::COMMANDS)
        .chain(crate::scripts::COMMANDS)
        .find(|command| command.name == args[0])
        .ok_or_else(|| format!("unknown command {}", args[0]))?;
    let rest: Vec<String> = args[1..].iter().map(|arg| (*arg).to_string()).collect();

    if format!("{:?}", (command.run)(&rest)) == format!("{:?}", ExitCode::SUCCESS) {
        Ok(())
    } else {
        Err(String::new())
    }
}

fn manifests_changed(changes: Option<&Changes>) -> bool {
    changes.is_none_or(|found| {
        found.iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name == "Cargo.toml" || name == "Cargo.lock")
        })
    })
}

fn preflight(mode: &str, rules: &mut Rules) {
    let changes = changed_files();
    let changes = changes.as_ref();
    let mut packages: Option<Vec<Package>> = None;
    let mut dirs: Option<Directories> = None;

    if mode != "docs" || manifests_changed(changes) {
        packages = rules.run("cargo metadata", cargo::packages);
        dirs = packages.as_deref().map(directories);
    }

    if mode == "lint"
        && let Some(dirs) = &dirs
        && let Some(formatted) = rules.run("rustfmt", || run_format(changes, dirs))
        && !formatted.is_empty()
    {
        let listed: Vec<String> = formatted
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        println!(
            "rustfmt rewrote {} files: {}",
            listed.len(),
            listed.join(", ")
        );
    }

    for (name, command) in [
        ("virtual clock time", "check-vclock"),
        ("unsettled frames", "check-unsettled"),
        ("own desktop", "check-desktop"),
        ("label ellipses", "check-ellipsis"),
        ("unused pub items", "check-dead-pub"),
        ("performance patterns", "check-perf"),
        ("test switches", "check-test-switches"),
        ("build shape", "check-build-shape"),
        ("ui home", "check-ui-home"),
        ("line limit", "check-lines"),
        ("module structure", "check-structure"),
        ("span map", "check-span-map"),
        ("guard rails", "check-guards"),
    ] {
        rules.tool(name, &[command]);
    }
    rules.tool("opt switch lifetimes", &["opt", "lint"]);

    if let Some(packages) = &packages {
        rules.run("dependency policy", || deps::check(packages));
    }

    if mode != "docs" {
        rules.tool("code quality", &["check-quality"]);
    }

    rules.tool("audited hashes", &["check-audited-hashes"]);
    rules.tool("docs", &["check-docs"]);
    rules.tool("docs synchronization", &["check-docs-sync"]);

    let references = packages
        .as_ref()
        .and_then(|packages| rules.run("crate graph", || crates::verify(packages)));

    if mode != "docs" {
        rules.run("shaders", super::shaders::check);
    }

    if mode == "lint"
        && let (Some(dirs), Some(references), Some(packages)) = (&dirs, &references, &packages)
    {
        let affected = changes.and_then(|found| affected_crates(found, packages, dirs, references));
        rules.run("clippy", || clippy(affected.as_ref()));
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let mode = match args {
        [mode] if ["lint", "preflight", "docs"].contains(&mode.as_str()) => mode.as_str(),
        _ => {
            eprintln!("usage: lint lint|preflight|docs");

            return ExitCode::from(2);
        }
    };

    let mut rules = Rules { failed: Vec::new() };
    preflight(mode, &mut rules);

    if !rules.failed.is_empty() {
        eprintln!(
            "lint: {} rules failed: {}",
            rules.failed.len(),
            rules.failed.join(", ")
        );

        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
