//! Explain the existing selectors before cache lookup. Never run or mark a stage.
use super::{gate, scope};
use crate::checks::{
    self,
    scope::{self as lint, changes},
};
use crate::common::{
    cargo::{self, Package},
    repo,
};
use std::collections::BTreeSet;
use std::process::ExitCode;

type Names = BTreeSet<String>;

fn list(label: &str, names: &Names) {
    if names.is_empty() {
        println!("{label}: none");
    } else {
        println!(
            "{label}: {}",
            names
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

fn branch() -> Option<lint::Changes> {
    let Some((reference, base)) = changes::branch_base() else {
        println!("base: no usable main or origin/main merge base; lint uses HEAD edits");
        return None;
    };
    println!("base: {reference} at merge base {base}");
    match changes::changed_since(&base) {
        Ok(paths) if paths.is_empty() => {
            println!("branch: empty delta; full test and package fallback")
        }
        Ok(paths) => return Some(paths),
        Err(error) => println!("branch: unknown delta ({error}); full test and package fallback"),
    }
    None
}

fn describe_paths(branch: Option<&lint::Changes>, edits: Option<&lint::Changes>) {
    let mut paths = BTreeSet::new();
    paths.extend(branch.into_iter().flatten());
    paths.extend(edits.into_iter().flatten());
    let exempt = checks::read_exempt();
    if let Err(error) = &exempt {
        println!("line budgets unavailable: {error}");
    }
    for path in paths {
        let source = match (
            branch.is_some_and(|p| p.contains(path)),
            edits.is_some_and(|p| p.contains(path)),
        ) {
            (true, true) => "branch + working tree",
            (true, false) => "branch",
            _ => "working tree",
        };
        let budget = path
            .to_str()
            .and_then(|name| checks::budget(name, exempt.as_ref().ok()?))
            .map_or_else(String::new, |(used, limit)| {
                if used > limit {
                    format!("; {} over {limit}", used - limit)
                } else {
                    format!("; {} code lines left of {limit}", limit - used)
                }
            });
        println!("  {path:?} ({source}{budget})");
    }
}

fn documentation(reference: Option<&str>) {
    let mut count = 0;
    let result = checks::obligations(reference, |path, owners, covered| {
        count += 1;
        let status = if covered { "covered" } else { "missing" };
        let guides = if owners.is_empty() {
            "README.md or docs/development/architecture.md".to_string()
        } else {
            owners.join(", ")
        };
        println!("  docs {status}: {path:?} -> {guides}");
        Ok(())
    });
    match result {
        Err(error) => println!("docs blocked: {error}"),
        Ok(()) if count == 0 => println!("docs: no companion required"),
        Ok(()) => println!(
            "docs: owning guide or docs/development/development-log.md for internal work; review relevance"
        ),
    }
}

fn packages(
    branch: Option<&lint::Changes>,
    tests: Option<&Names>,
    members: &[Package],
    references: &lint::References,
) {
    let dirs = lint::directories(members);
    let select = |paths: &lint::Changes| lint::affected_crates(paths, members, &dirs, references);
    let lint = lint::changed_files();
    match lint.as_ref().and_then(select) {
        Some(names) => list("lint Clippy", &names),
        None => println!("lint Clippy: workspace (global input, unowned Rust or unknown changes)"),
    }

    let affected = branch.and_then(select);
    let checks = members
        .iter()
        .filter(|package| checks::checked(package))
        .filter(|package| {
            affected
                .as_ref()
                .is_none_or(|names| names.contains(&package.name))
        })
        .map(|package| package.name.clone())
        .collect();
    list("just check-packages (separate)", &checks);

    let Some(paths) = tests else {
        println!("tests: workspace (unavailable, empty or non-UTF-8 branch)");
        return;
    };
    let mut causes = Vec::new();
    match scope::explain(
        paths,
        members,
        references,
        repo::root(),
        |name, kind, source| {
            causes.push(format!("  {name} <- {kind} {source:?}"));
        },
    ) {
        Ok(names) => {
            list("tests", &names);
            for cause in causes {
                println!("{cause}");
            }
        }
        Err(reason) => println!("tests: workspace ({reason})"),
    }
}

pub(super) fn run(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("usage: check-plan");
        return ExitCode::from(2);
    }
    println!("Advisory: just gate --changed before caches. No stages executed.");
    let branch = branch();
    let edits = changes::changed_since("HEAD");
    if let Err(error) = &edits {
        println!("working tree unknown: {error}");
    }
    describe_paths(branch.as_ref(), edits.as_ref().ok());
    let tests = branch.as_ref().and_then(scope::text_paths);
    println!("lint: rustfmt, repository checks, docs sync, shaders and Clippy");
    documentation(None);
    if let Ok(base) = std::env::var("STILRA_BASE_SHA") {
        println!("Agent policy CI docs (--base {base:?}), separate from local selectors:");
        documentation(Some(&base));
    }
    if let Err(error) = cargo::packages().and_then(|members| {
        let references = checks::verified_references(&members, false)?;
        packages(branch.as_ref(), tests.as_ref(), &members, &references);
        Ok(())
    }) {
        println!("selection blocked: {error}\nDo not narrow checks.");
    }
    println!("Test runner: cargo-nextest and applicable doctests in the sandbox.");
    if gate::journey_needed(&tests) {
        println!("journey: required (session, shared input or full fallback)");
    } else {
        println!("journey: outside changed session scope");
    }
    println!(
        "Full gate keeps all tests and normal journeys. Hosted CI and verdict have separate rules."
    );
    ExitCode::SUCCESS
}
