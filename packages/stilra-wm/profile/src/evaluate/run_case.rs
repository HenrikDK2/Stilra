//! Each scenario is independently scheduled by the test harness.
use super::case_table::{CASES, Case};
use super::corpus_rows::Scratch;
use super::verdict;
use crate::json::Value;
use crate::py::{repr, str_of};
use crate::report::report;
use std::fs;
use std::io;

const MAX_REPORT_LINES: usize = 200;

/// The field's repr-free text, `None` without a top finding.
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

macro_rules! corpus {
 ($($test:ident => $name:literal,)+) => {
 $(
 #[test]
 fn $test() -> io::Result<()> {
 let case = CASES.iter().find(|case|case.name==$name).unwrap();
 verdict(case.name, &run_case(case)?);
 Ok(())
 }
 )+
 #[test]
 fn corpus_cases(){
 assert_eq!(CASES.iter().map(|case|case.name).collect::<Vec<_>>(),[$($name,)+]);
 }
 };
}
corpus! {
shm_focus_switch => "shm-focus-switch",
full_upload => "full-upload",
commit_storm => "commit-storm",
idle_wakeups => "idle-wakeups",
frame_callback_rate => "frame-callback-rate",
duplicate_copy => "duplicate-copy",
memory_growth => "memory-growth",
memory_growth_profiler => "memory-growth-profiler",
process_cpu_split => "process-cpu-split",
overdraw => "overdraw",
compose_blur => "compose-blur",
profiler_overhead => "profiler-overhead",
no_change_frames => "no-change-frames",
fence_wait => "fence-wait",
clean_typing => "clean-typing",
}
