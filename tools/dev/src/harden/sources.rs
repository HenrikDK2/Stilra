//! Parsers of test, advisory and audit inputs: cargo-deny JSON, nextest JUnit, CI logs, audit files.

use super::parse::{Finding, SEVERITIES, crash_dir, finding, sanitizer_log};
use crate::common::json::Json;
use crate::common::rx::re;
use std::path::Path;

/// `cargo deny --format json` lines: error diagnostics and advisories.
pub fn deny_json(text: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    for line in text.lines() {
        let Ok(item) = Json::parse(line) else {
            continue;
        };
        let fields = item.get("fields");
        if item.get("type").as_str() != Some("diagnostic") || matches!(fields, Json::Null) {
            continue;
        }
        let severity = fields.get("severity").as_str().unwrap_or("");
        let advisory = fields.get("advisory");
        let has_advisory = !matches!(advisory, Json::Null);
        if severity != "error" && !has_advisory {
            continue;
        }
        let code = fields.get("code").as_str().unwrap_or("");
        let message = fields.get("message").as_str().unwrap_or("");
        let name = advisory.get("id").as_str().unwrap_or(code);
        let span = fields
            .get("labels")
            .items()
            .first()
            .and_then(|l| l.get("span").as_str());
        let crate_name = span
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(message);
        let class = match code {
            "vulnerability" | "unsound" | "banned" => "sec",
            "unmaintained" | "yanked" => "bug",
            _ if has_advisory => "sec",
            _ => "bug",
        };
        let level = match (severity == "error", class) {
            (true, "sec") => "high",
            (true, _) => "medium",
            _ => "low",
        };
        let title = advisory.get("title").as_str().unwrap_or(message);
        found.push(finding(
            "D",
            &[name, crate_name],
            (class, level),
            "cargo-deny",
            "Cargo.lock",
            format!("{name} {crate_name}: {title}"),
        ));
    }
    found
}

fn attribute(tag: &str, name: &str) -> String {
    let pattern = format!(r#"\b{name}="([^"]*)""#);
    regex_lite::Regex::new(&pattern)
        .ok()
        .and_then(|r| {
            r.captures(tag).map(|c| {
                c[1].replace("&quot;", "\"")
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
            })
        })
        .unwrap_or_default()
}

/// nextest JUnit: failures, errors, flaky reruns and skipped (ignored) tests.
pub fn junit(text: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    for case in re(r"(?s)<testcase\b([^>]*?)(?:/>|>(.*?)</testcase>)").captures_iter(text) {
        let body = case.get(2).map_or("", |m| m.as_str());
        let has = |tags: &[&str]| tags.iter().any(|tag| body.contains(&format!("<{tag}")));
        let (kind, severity) = if has(&["failure", "error"]) {
            ("fail", "high")
        } else if has(&["flakyFailure", "flakyError"]) {
            ("flaky", "medium")
        } else if has(&["skipped"]) {
            ("ignored", "low")
        } else {
            continue;
        };
        let (name, suite) = (
            attribute(&case[1], "name"),
            attribute(&case[1], "classname"),
        );
        found.push(finding(
            "T",
            &[kind, &suite, &name],
            ("bug", severity),
            &format!("test:{kind}"),
            &suite,
            format!("{kind} {name}"),
        ));
    }
    found
}

/// nextest and libtest lines of a CI log.
pub fn ci_log(text: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    for line in text.lines() {
        if let Some(c) =
            re(r"^\s*(FAIL|FLAKY|TIMEOUT|SIGABRT|SIGSEGV|LEAK-FAIL)\b[^\]]*\]\s+(\S+)\s+(\S+)")
                .captures(line)
        {
            let (kind, severity) = if &c[1] == "FLAKY" {
                ("flaky", "medium")
            } else {
                ("fail", "high")
            };
            found.push(finding(
                "T",
                &[kind, &c[2], &c[3]],
                ("bug", severity),
                &format!("test:{kind}"),
                &c[2],
                format!("{kind} {}", &c[3]),
            ));
        } else if let Some(c) = re(r"^test (\S+) \.\.\. (FAILED|ignored)").captures(line) {
            let (kind, severity) = if &c[2] == "FAILED" {
                ("fail", "high")
            } else {
                ("ignored", "low")
            };
            let suite = c[1].rsplit_once("::").map_or(&c[1], |(head, _)| head);
            found.push(finding(
                "T",
                &[kind, &c[1]],
                ("bug", severity),
                &format!("test:{kind}"),
                suite,
                format!("{kind} {}", &c[1]),
            ));
        }
    }
    found
}

/// Audit finding lines: `id | class | severity | file | cause [| cloud|owner]`.
pub fn audit_lines(text: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    for line in text.lines() {
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 5
            || cells[0].is_empty()
            || cells[0].eq_ignore_ascii_case("id")
            || !matches!(cells[1], "sec" | "bug")
        {
            continue;
        }
        let severity = cells[2].to_lowercase();
        found.push(Finding {
            id: cells[0].into(),
            class: cells[1].into(),
            severity: if SEVERITIES.contains(&severity.as_str()) {
                severity
            } else {
                "medium".into()
            },
            source: "audit".into(),
            file: cells[3].into(),
            evidence: cells
                .get(5)
                .filter(|e| matches!(**e, "cloud" | "owner"))
                .map_or("cloud", |e| e)
                .into(),
            cause: cells[4].into(),
        });
    }
    found
}

/// All findings of one input: a crash directory, or a log, JSON, JUnit or audit file.
pub fn parse_path(path: &Path) -> Result<Vec<Finding>, String> {
    if path.is_dir() {
        return crash_dir(path);
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim_start().starts_with('<') {
        return Ok(junit(&text));
    }
    let name = path.to_string_lossy();
    let mut found = deny_json(&text);
    found.extend(sanitizer_log(&name, &text, None));
    found.extend(ci_log(&text));
    found.extend(audit_lines(&text));
    Ok(found)
}
