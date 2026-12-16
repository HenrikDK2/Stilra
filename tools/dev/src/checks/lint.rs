//! `lint lint|preflight|docs`: every repository rule in one run, all failures reported together.

use super::cargo_runs::clippy;
use super::rustfmt::run_format;
use super::scope::{Changes, Directories, affected_crates, changed_files, directories};
use super::{crates, deps};
use crate::common::cargo::{self, Package};
use crate::common::{Result, repo};
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, ExitCode, Output};
use std::thread::JoinHandle;

struct Rules {
    failed: Vec<String>,
    /// Dev-tool children started ahead in parallel; `tool` replays them in rule order.
    started: HashMap<String, JoinHandle<std::io::Result<Output>>>,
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

    /// Run one dev-tool command as a child so its output streams in order.
    fn tool(&mut self, name: &str, args: &[&str]) {
        match self.started.remove(name) {
            Some(handle) => self.run(name, || replay(name, handle)),
            None => self.run(name, || run_child(&current_exe()?, args)),
        };
    }

    /// Start independent dev-tool rules at once; their output is printed in rule order later.
    fn start(&mut self, rules: &[(&str, &[&str])]) {
        let Ok(program) = current_exe() else { return };

        for (name, args) in rules {
            let program = program.clone();
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
            let handle = std::thread::spawn(move || {
                Command::new(program)
                    .args(args)
                    .current_dir(repo::root())
                    .output()
            });
            self.started.insert((*name).to_string(), handle);
        }
    }
}

fn replay(name: &str, handle: JoinHandle<std::io::Result<Output>>) -> Result<()> {
    let output = handle
        .join()
        .map_err(|_| format!("{name}: rule thread panicked"))?
        .map_err(|error| format!("{name}: {error}"))?;
    let _ = std::io::stdout().write_all(&output.stdout);
    let _ = std::io::stderr().write_all(&output.stderr);

    if output.status.success() {
        Ok(())
    } else {
        Err(String::new())
    }
}

fn current_exe() -> Result<String> {
    let path = std::env::current_exe().map_err(|error| error.to_string())?;

    Ok(path.to_string_lossy().into_owned())
}

fn run_child(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .current_dir(repo::root())
        .status()
        .map_err(|error| format!("{program}: {error}"))?;

    if status.success() {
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
    let mut tools: Vec<(&str, &[&str])> = vec![
        ("virtual clock time", &["check-vclock"]),
        ("unsettled frames", &["check-unsettled"]),
        ("own desktop", &["check-desktop"]),
        ("label ellipses", &["check-ellipsis"]),
        ("test switches", &["check-test-switches"]),
        ("build shape", &["check-build-shape"]),
        ("ui home", &["check-ui-home"]),
        ("line limit", &["check-lines"]),
        ("guard rails", &["check-guards"]),
        ("opt switch lifetimes", &["opt", "lint"]),
        ("python style", &["check-python"]),
        ("docs", &["check-docs"]),
        ("docs synchronization", &["check-docs-sync"]),
    ];
    if mode != "docs" {
        tools.push(("code quality", &["check-quality"]));
    }
    rules.start(&tools);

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
        ("performance patterns", "check-perf"),
        ("test switches", "check-test-switches"),
        ("build shape", "check-build-shape"),
        ("ui home", "check-ui-home"),
        ("line limit", "check-lines"),
        ("guard rails", "check-guards"),
    ] {
        rules.tool(name, &[command]);
    }
    rules.tool("opt switch lifetimes", &["opt", "lint"]);

    if let Some(packages) = &packages {
        rules.run("dependency policy", || deps::check(packages));
    }

    rules.tool("python style", &["check-python"]);

    if mode != "docs" {
        rules.tool("code quality", &["check-quality"]);
    }

    rules.tool("docs", &["check-docs"]);
    rules.tool("docs synchronization", &["check-docs-sync"]);

    let references = packages
        .as_ref()
        .and_then(|packages| rules.run("crate graph", || crates::verify(packages)));

    if mode != "docs" {
        rules.run("shaders", || {
            run_child("./tools/scripts/checks/shaders", &[])
        });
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

    let mut rules = Rules {
        failed: Vec::new(),
        started: HashMap::new(),
    };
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
