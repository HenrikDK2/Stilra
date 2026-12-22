//! Every term of a test filter in .github/workflows must still match a test.
//!
//! nextest runs what the rest of a filter matches, so a term that names a moved or renamed test
//! ends a CI check without a word. Each `test`, `package`, `binary_id` and `binary` term has to
//! match a test that its command selects and that the terms joined to it with `&` allow.
//!
//! The tests come from `cargo nextest list` with the arguments of `test-crates`, so the gate runs
//! this after its tests, when everything is built.

mod command;
mod filter;

use crate::common::json::Json;
use crate::common::{Result, finish, git, repo};
use crate::ops::list_tests;
use command::commands;
use std::process::ExitCode;

/// One test and the program it is in.
struct Test {
    package: String,
    binary_id: String,
    binary: String,
    kind: String,
    name: String,
    ignored: bool,
}

fn tests(list: &Json) -> Result<Vec<Test>> {
    let mut tests = Vec::new();

    for (binary_id, suite) in list.get("rust-suites").fields() {
        let text = |key: &str| suite.get(key).as_str().unwrap_or_default().to_owned();

        for (name, case) in suite.get("testcases").fields() {
            tests.push(Test {
                package: text("package-name"),
                binary_id: binary_id.clone(),
                binary: text("binary-name"),
                kind: text("kind"),
                name: name.clone(),
                ignored: case.get("ignored").as_bool() == Some(true),
            });
        }
    }

    if tests.is_empty() {
        return Err("check-ci-filters: nextest lists no test".into());
    }

    Ok(tests)
}

/// What is wrong with the filters of the workflow `file`, one line each.
fn problems(file: &str, text: &str, tests: &[Test]) -> Vec<String> {
    let mut problems = Vec::new();

    for command in commands(text) {
        let Some(expression) = &command.filter else {
            continue;
        };
        let place = format!("{file}:{}", command.line);

        match filter::parse(expression) {
            Ok(filter) => {
                let selected: Vec<&Test> = tests.iter().filter(|t| command.selects(t)).collect();
                problems.extend(
                    filter
                        .dead_terms(&selected)
                        .into_iter()
                        .map(|term| format!("{place}: `{term}` matches no test")),
                );
            }
            Err(error) => problems.push(format!("{place}: {error}")),
        }
    }

    problems
}

fn check() -> Result<()> {
    let tests = tests(&list_tests()?)?;
    let files = git::working_files(&[".github/workflows"])?;
    let mut found = Vec::new();

    for file in &files {
        let text =
            std::fs::read_to_string(repo::root().join(file)).map_err(|e| format!("{file}: {e}"))?;
        found.extend(problems(file, &text, &tests));
    }

    if found.is_empty() {
        println!("check-ci-filters: ok ({} workflows)", files.len());
        return Ok(());
    }

    Err(format!(
        "CI test filters (docs/development/testing.md):\n  {}",
        found.join("\n  ")
    ))
}

pub fn run(_: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests;
