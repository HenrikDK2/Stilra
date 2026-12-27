//! Ordered editing feedback. No pass cache, doctests or gate/verdict publication.
use super::{
    Package, Result, all_threads, journey, nextest_command, packages, repo, sandboxed, test_profile,
};
use crate::checks::{scope, verified_references};
use crate::common::{args::Args, git};
use crate::ops::scope::{explain, text_paths};
use std::collections::BTreeSet;
use std::process::ExitCode;

mod priority;
mod targets;

type Names = BTreeSet<String>;

struct Phase {
    label: &'static str,
    packages: Names,
    tests: Vec<String>,
}

fn changes(reference: Option<&str>) -> Result<Names> {
    let read = |revision: &str| {
        let commit = git::output(&[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ])?;
        text_paths(&scope::changes::changed_since(&commit)?)
            .ok_or_else(|| "non-UTF-8 path".to_owned())
    };
    let changed = read(reference.unwrap_or("HEAD"))?;
    if reference.is_none() && changed.is_empty() {
        return read("HEAD^");
    }
    Ok(changed)
}

fn plan(
    changed: &Names,
    packages: &[Package],
    references: &scope::References,
) -> Result<Vec<Phase>> {
    let mut owners = Names::new();
    let root = repo::root();
    explain(changed, packages, references, root, |owner, kind, _| {
        if matches!(kind, "owns" | "reads") {
            owners.insert(owner.to_owned());
        }
    })?;
    if owners.is_empty() {
        return Ok(Vec::new());
    }

    let tests = targets::integration(changed, &owners, references);
    let mut phases = vec![Phase {
        label: "quick-owners",
        packages: owners.clone(),
        tests,
    }];
    if phases[0].tests.is_empty() {
        let all = scope::dependents(
            owners.clone(),
            packages,
            &scope::directories(packages),
            references,
            |_, _, _| {},
        );
        let users = all.difference(&owners).cloned().collect::<Names>();
        if !users.is_empty() {
            phases.push(Phase {
                label: "quick-consumers",
                packages: users,
                tests: Vec::new(),
            });
        }
    }

    Ok(phases)
}

impl Phase {
    fn execute(&self, packages: &[Package], changed: &Names, list: bool) -> Result<i32> {
        let selected = self.packages.iter().cloned().collect::<Vec<_>>();
        let names = if selected.is_empty() {
            "workspace".to_owned()
        } else {
            selected.join(", ")
        };

        let order = priority::settings(self.label, &self.packages, changed);
        println!("{}: {names} {}", self.label, self.tests.join(" "));
        if list {
            if !order.is_empty() {
                println!("{order}");
            }

            return Ok(0);
        }

        let timeout = std::env::var("FLOW_TEST_TIMEOUT").unwrap_or_else(|_| "1800".into());
        let profile = test_profile();
        if journey::required(packages, &selected, &self.tests) {
            let build = journey::prebuild(&profile, &timeout);
            if build != 0 {
                return Ok(build);
            }
        }

        let threads = std::env::var("RUST_TEST_THREADS").unwrap_or_else(|_| all_threads());
        let mut arguments = self.tests.clone();
        let config = priority::Config::new(&order)?;
        if let Some(path) = &config.path {
            arguments.push("--tool-config-file".into());
            arguments.push(format!("stilra:{}", path.display()));
        }

        let command = nextest_command(&profile, &selected, &arguments, &[], &threads, &[]);
        Ok(sandboxed(self.label, &command, &timeout))
    }
}

fn schedule(
    phases: &[Phase],
    go_on: bool,
    mut execute: impl FnMut(&Phase) -> Result<i32>,
) -> Result<i32> {
    let mut status = 0;
    for phase in phases {
        if status != 0 && !go_on {
            eprintln!("quick: consumers skipped after failure, --go-on runs both groups");
            break;
        }

        let code = execute(phase)?;
        if status == 0 {
            status = code;
        }
    }
    Ok(status)
}

fn quick(arguments: &[String]) -> Result<i32> {
    let options = Args::parse(
        arguments,
        &["--since"],
        &[
            "--quick",
            "--list",
            "--near",
            "--go-on",
            "--no-doc",
            "--no-cache",
        ],
    )?;
    if !options.positional.is_empty() {
        return Err("usage: test-crates --quick [--since REF] [--list] [--near] [--go-on]".into());
    }

    let packages = packages()?;
    let reference = options.value("--since");
    let changed = changes(reference);
    if reference.is_some()
        && let Err(error) = &changed
    {
        return Err(format!("cannot resolve --since: {error}"));
    }

    let planned = changed
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|files| plan(files, &packages, &verified_references(&packages, false)?));
    let mut phases = planned.unwrap_or_else(|reason| {
        eprintln!("quick: using the workspace ({reason})");
        vec![Phase {
            label: "quick-workspace",
            packages: Names::new(),
            tests: Vec::new(),
        }]
    });
    if phases.is_empty() {
        println!("quick: no affected packages");
    }

    if options.flag("--near") {
        phases.truncate(1);
    }

    let files = changed.unwrap_or_default();
    schedule(&phases, options.flag("--go-on"), |phase| {
        phase.execute(&packages, &files, options.flag("--list"))
    })
}

pub(super) fn run(arguments: &[String]) -> ExitCode {
    println!("quick: editing feedback only, run the full gate before review");
    match quick(arguments) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            eprintln!("quick: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests;
