//! The profiler's span table against the sources and the trace contract, without building it.
//!
//! The table (packages/stilra-wm/profile-frames/src/spanmap/data) names the function behind each
//! span, so moving or renaming one breaks it. `stilra-profile`'s `span_map` test compares the same
//! things, but only once the profiler is built. The table is read as Rust tokens: as a data file it
//! would have to be parsed by the profiler while it runs.

use super::report::locate;
use crate::common::rustlex::{Kind, Token, lex};
use crate::common::{Result, finish, git, repo};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

const TABLES: [&str; 2] = [
    "packages/stilra-wm/profile-frames/src/spanmap/data/spans_head.rs",
    "packages/stilra-wm/profile-frames/src/spanmap/data/spans_tail.rs",
];
const CONTRACT: &str = "docs/reference/trace.md";
/// The profiler's crates hold span names as strings of their own, so they cannot show that a span
/// is emitted.
const PROFILER: [&str; 10] = [
    "packages/stilra-wm/profile/",
    "packages/stilra-wm/profile-base/",
    "packages/stilra-wm/profile-symbols/",
    "packages/stilra-wm/profile-proc/",
    "packages/stilra-wm/profile-memory/",
    "packages/stilra-wm/profile-frames/",
    "packages/stilra-wm/profile-gpu/",
    "packages/stilra-wm/profile-stacks/",
    "packages/stilra-wm/profile-trace/",
    "packages/stilra-wm/profile-report-cli/",
];

struct Span {
    name: String,
    /// File and function.
    entries: Vec<(String, String)>,
}

/// The rows `(name, kind, stage, &[(file, function), ...])` of a table.
fn spans(table: &str) -> Result<Vec<Span>> {
    let mut spans = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut depth = 0;

    for Token {
        kind, value, line, ..
    } in lex(table)
    {
        match (kind, value.as_str()) {
            (Kind::Punct, "(") => depth += 1,
            (Kind::Punct, ")") => {
                depth -= 1;

                // `pub(super)` holds no text.
                if depth == 0 && !words.is_empty() {
                    let mut row = std::mem::take(&mut words).into_iter();
                    let (Some(name), Some(_), Some(_)) = (row.next(), row.next(), row.next())
                    else {
                        return Err(format!("line {line}: a span needs name, kind and stage"));
                    };
                    let rest: Vec<String> = row.collect();
                    let (pairs, odd) = rest.as_chunks::<2>();

                    if pairs.is_empty() || !odd.is_empty() {
                        return Err(format!(
                            "line {line}: `{name}` needs pairs of file and function"
                        ));
                    }

                    let entries = pairs
                        .iter()
                        .cloned()
                        .map(|[file, function]| (file, function));
                    spans.push(Span {
                        name,
                        entries: entries.collect(),
                    });
                }
            }
            (Kind::Str, text) => words.push(text.trim_matches('"').to_owned()),
            _ => {}
        }
    }

    if spans.is_empty() {
        return Err("no span found".into());
    }

    Ok(spans)
}

/// Names of the rows after the contract's `# Span source map` heading.
fn documented(contract: &str) -> BTreeSet<&str> {
    contract
        .split_once("# Span source map")
        .map_or("", |(_, section)| section)
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split_once("` |"))
        .map(|(name, _)| name)
        .collect()
}

fn declares(text: &str, function: &str) -> bool {
    let mut after_fn = false;
    let mut found = false;
    crate::common::rustlex::lex_each(text, |kind, start, end| {
        if matches!(kind, Kind::Doc | Kind::Cmt) {
            return;
        }

        let token = &text[start..end];
        found |=
            after_fn && kind == Kind::Id && token.strip_prefix("r#").unwrap_or(token) == function;
        after_fn = kind == Kind::Id && token == "fn";
    });
    found
}

/// What is wrong with one span, given the text of each entry file and all product sources.
fn span_problems(
    span: &Span,
    read: impl Fn(&str) -> Option<String>,
    sources: &[String],
) -> Vec<String> {
    let mut problems = Vec::new();
    let quoted = format!("\"{}\"", span.name);

    for (file, function) in &span.entries {
        match read(file) {
            None => problems.push(format!("{file} is missing")),
            Some(text) if !declares(&text, function) => {
                problems.push(format!("{file} has no function `{function}`"));
            }
            Some(_) => {}
        }
    }

    if !sources.iter().any(|source| source.contains(&quoted)) {
        problems.push("no source emits it".into());
    }

    problems
}

fn check() -> Result<()> {
    let root = repo::root();
    let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
    let required = |file: &str| read(file).ok_or_else(|| format!("{file}: cannot read"));
    let contract = required(CONTRACT)?;
    let sources: Vec<String> = git::working_files(&["packages", "libs"])?
        .iter()
        .filter(|file| Path::new(file).extension().is_some_and(|e| e == "rs"))
        .filter(|file| !PROFILER.iter().any(|crate_| file.starts_with(crate_)))
        .filter_map(|file| read(file))
        .collect();
    let mut unclaimed = documented(&contract);
    let mut found = Vec::new();

    for table in TABLES {
        for span in spans(&required(table)?).map_err(|e| format!("{table}: {e}"))? {
            let mut problems = span_problems(&span, read, &sources);

            if !unclaimed.remove(span.name.as_str()) {
                problems.push(format!("{CONTRACT} does not list it"));
            }

            let place = locate(table, &format!("\"{}\"", span.name));
            found.extend(
                problems
                    .iter()
                    .map(|p| format!("{place} `{}`: {p}", span.name)),
            );
        }
    }

    for name in unclaimed {
        let place = locate(CONTRACT, &format!("| `{name}` |"));
        found.push(format!("{place} `{name}`: the span table has no such span"));
    }

    if found.is_empty() {
        return Ok(());
    }

    Err(format!("span map:\n  {}", found.join("\n  ")))
}

pub fn run(_: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod declaration_tests {
    use super::*;

    #[test]
    fn comments_and_strings_cannot_declare_a_span_source() {
        assert!(!declares(
            r#"/* fn removed() {} */ const NOTE: &str = "fn removed";"#,
            "removed"
        ));
        assert!(!declares("// fn removed() {}", "removed"));
        assert!(declares("fn /* keep */ r#removed() {}", "removed"));
    }
}
