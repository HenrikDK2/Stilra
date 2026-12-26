//! Every term of a test filter in .github/workflows must still match a test.
//!
//! nextest runs what the rest of a filter matches, so a term that names a moved or renamed test
//! ends a CI check without a word. Each `test`, `package`, `binary_id` and `binary` term has to
//! match a test that its command selects and that the terms joined to it with `&` allow.

mod command;
mod filter;

use super::Test;
use crate::common::{Result, git, repo};
use crate::ops::UNIT_FILTER;
use command::commands;

fn filter_problems(place: &str, expression: &str, tests: &[&Test]) -> Vec<String> {
    match filter::parse(expression) {
        Ok(filter) => filter
            .dead_terms(tests)
            .into_iter()
            .map(|term| format!("{place}: `{term}` matches no test"))
            .collect(),
        Err(error) => vec![format!("{place}: {error}")],
    }
}

fn affected_unit_problems(tests: &[Test]) -> Vec<String> {
    // The affected package set varies by push. Validate against every package it could select.
    let runnable = tests
        .iter()
        .filter(|test| !test.ignored)
        .collect::<Vec<_>>();
    filter_problems(
        ".github/workflows/fast.yml (affected units)",
        UNIT_FILTER,
        &runnable,
    )
}

/// What is wrong with the filters of the workflow `file`, one line each.
fn problems(file: &str, text: &str, tests: &[Test]) -> Vec<String> {
    let mut problems = Vec::new();

    for command in commands(text) {
        let place = format!("{file}:{}", command.line);
        if let Some(error) = &command.problem {
            problems.push(format!("{place}: {error}"));
            continue;
        }

        let Some(expression) = &command.filter else {
            continue;
        };
        let selected: Vec<&Test> = tests.iter().filter(|t| command.selects(t)).collect();
        problems.extend(filter_problems(&place, expression, &selected));
    }

    problems
}

/// What is wrong with the filters of all workflows.
pub fn check(tests: &[Test]) -> Result<Vec<String>> {
    let mut found = affected_unit_problems(tests);

    for file in git::working_files(&[".github/workflows"])? {
        let text = std::fs::read_to_string(repo::root().join(&file))
            .map_err(|e| format!("{file}: {e}"))?;
        found.extend(problems(&file, &text, tests));
    }

    Ok(found)
}

#[cfg(test)]
mod tests;
