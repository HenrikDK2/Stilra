//! Every term of a test filter in .github/workflows must still match a test.
//!
//! nextest runs what the rest of a filter matches, so a term that names a moved or renamed test
//! ends a CI check without a word. Each `test`, `package`, `binary_id` and `binary` term has to
//! match a test that its command selects and that the terms joined to it with `&` allow.

mod command;
mod filter;

use super::Test;
use crate::common::{Result, git, repo};
use command::commands;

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

/// What is wrong with the filters of all workflows.
pub fn check(tests: &[Test]) -> Result<Vec<String>> {
    let mut found = Vec::new();

    for file in git::working_files(&[".github/workflows"])? {
        let text = std::fs::read_to_string(repo::root().join(&file))
            .map_err(|e| format!("{file}: {e}"))?;
        found.extend(problems(&file, &text, tests));
    }

    Ok(found)
}

#[cfg(test)]
mod tests;
