//! Run every corpus case through `report` and check its diagnosis. Cases run on parallel threads; a panicking report counts as
//! `report failed` like the Python exception handler.

use super::case_table::{CASES, Case};
use super::corpus_rows::Scratch;
use super::verdict;
use crate::json::Value;
use crate::py::{repr, str_of};
use crate::report::report;
use std::fs;
use std::io;
use std::thread;

const MAX_REPORT_LINES: usize = 200;

/// Python `top and top[field]`: the field's repr-free text, `None` without a top finding.
fn top_field(top: Option<&Value>, field: &str) -> String {
    top.map_or_else(|| "None".to_owned(), |top| str_of(&top[field]))
}

/// The top-ranked finding: rule, entry fragment and culprit surface.
fn top_errors(case: &Case, rule: &str, diagnosis: &Value) -> Vec<String> {
    let name = case.name;
    let findings = diagnosis["findings"].items();
    let top = findings.first();

    let Some(top) = top.filter(|top| top["rule"].s() == rule) else {
        let ranked = Value::List(findings.iter().map(|row| row["rule"].clone()).collect());
        let found = top_field(top, "rule");
        return vec![format!(
            "{name}: top finding {found}, expected {rule} (ranked {})",
            repr(&ranked)
        )];
    };

    let mut errors = Vec::new();

    if let Some(entry) = case.entry {
        let entries = top["entries"].items();

        if !entries.iter().any(|row| row.s().contains(entry)) {
            let listed = repr(&top["entries"]);
            errors.push(format!("{name}: entries {listed} lack {entry}"));
        }
    }

    if let Some(surface) = case.surface
        && top["culprit"]["surface"].as_i64() != Some(surface)
    {
        let culprit = repr(&top["culprit"]);
        errors.push(format!(
            "{name}: culprit {culprit} is not surface {surface}"
        ));
    }

    errors
}

/// Findings, episode and culprit extras, and the report length of one case.
fn judge(case: &Case, data: &Value, lines: usize) -> Vec<String> {
    let name = case.name;
    let diagnosis = &data["diagnosis"];
    let findings = diagnosis["findings"].items();
    let episodes = diagnosis["episodes"].items();
    let mut errors = Vec::new();

    if let Some(rule) = case.rule {
        errors.extend(top_errors(case, rule, diagnosis));
    } else {
        let found: Vec<Value> = findings
            .iter()
            .filter(|row| row["tier"].f() >= 1.0)
            .map(|row| row["rule"].clone())
            .collect();

        if !found.is_empty() {
            let got = repr(&Value::List(found));
            errors.push(format!("{name}: expected no findings, got {got}"));
        }

        if name == "fence-wait" && !episodes.iter().any(|row| row["wait_ms"].f() >= 1000.0) {
            errors.push(format!("{name}: fence wait was not reported as wait time"));
        }
    }

    if let Some(episode) = case.extra.episode {
        let labels: Vec<Value> = episodes.iter().map(|row| row["label"].clone()).collect();

        if !labels.iter().any(|label| label.s() == episode) {
            let listed = repr(&Value::List(labels));
            errors.push(format!("{name}: episodes {listed} lack {episode}"));
        }
    }

    errors.extend(culprit_errors(case, findings.first()));

    if lines > MAX_REPORT_LINES {
        errors.push(format!(
            "{name}: report.md has {lines} lines (> {MAX_REPORT_LINES})"
        ));
    }

    errors
}

/// The top finding's culprit carries the expected `app_id` and `pid`.
fn culprit_errors(case: &Case, top: Option<&Value>) -> Vec<String> {
    let mut errors = Vec::new();
    let culprit = |key: &str| top.map_or(&Value::Null, |top| &top["culprit"][key]);
    let shown = || top.map_or_else(|| "None".to_owned(), |top| repr(&top["culprit"]));

    if let Some(app_id) = case.extra.app_id
        && culprit("app_id").as_str() != Some(app_id)
    {
        errors.push(format!(
            "{}: culprit {} lacks app_id {app_id}",
            case.name,
            shown()
        ));
    }

    if let Some(pid) = case.extra.pid
        && culprit("pid").as_i64() != Some(pid)
    {
        errors.push(format!(
            "{}: culprit {} lacks pid {pid}",
            case.name,
            shown()
        ));
    }

    errors
}

fn run_case(case: &Case) -> io::Result<Vec<String>> {
    let scratch = Scratch::new()?;
    (case.build)().write(&scratch.0)?;
    let data = report(&scratch.0, None)?;
    let lines = fs::read_to_string(scratch.0.join("report.md"))?
        .matches('\n')
        .count();

    Ok(judge(case, &data, lines))
}

#[test]
fn corpus_cases() {
    let outcomes: Vec<Vec<String>> = thread::scope(|scope| {
        #[expect(
            clippy::needless_collect,
            reason = "perf-ok: every thread starts before the first join"
        )]
        let workers: Vec<_> = CASES
            .iter()
            .map(|case| scope.spawn(move || run_case(case)))
            .collect();

        workers
            .into_iter()
            .zip(CASES)
            .map(|(worker, case)| match worker.join() {
                Ok(Ok(errors)) => errors,
                Ok(Err(error)) => vec![format!("{}: report failed: {error}", case.name)],
                Err(_) => vec![format!("{}: report failed: panic", case.name)],
            })
            .collect()
    });
    let errors: Vec<String> = outcomes.into_iter().flatten().collect();

    verdict(&format!("corpus ({} cases)", CASES.len()), &errors);
}
