//! `advisories [--db DIR] [--json OUT]`: cargo-deny advisories, licenses, bans and sources.
//!
//! Policy lives in the committed `tools/deny.toml`. Any unignored advisory, unmatched license, yanked or
//! banned crate fails the run (exit 1); `ignore` entries need owner approval, so report findings,
//! never add them. The RustSec database is fetched into cargo-deny's cache; when CI cannot fetch it,
//! pass `--db DIR` (or set STILRA_ADVISORY_DB) with an offline snapshot checkout of the advisory-db
//! repository and a derived config points at it. `--json OUT` keeps the findings for
//! `harden-ledger`. Exit 3 when cargo-deny is missing.
//!
//! Workspace crates declare no license and read path dependencies as wildcards, so exactly those
//! diagnostic codes are dropped for workspace members; everything else decides the exit code.

use super::{MISSING, need_tool, output, work_dir};
use crate::common::cargo;
use crate::common::json::Json;
use crate::common::repo;
use crate::common::rx::re;
use std::collections::HashSet;
use std::path::Path;
use std::process::ExitCode;

const WORKSPACE_CODES: [&str; 3] = ["unlicensed", "no-license-field", "wildcard"];

/// Copy of deny.toml whose advisory db is the snapshot directory.
fn offline_config(snapshot: &Path) -> Result<std::path::PathBuf, String> {
    let snapshot = snapshot
        .canonicalize()
        .map_err(|error| format!("advisory snapshot {}: {error}", snapshot.display()))?;
    let text = std::fs::read_to_string(repo::root().join("tools/deny.toml"))
        .map_err(|error| format!("deny.toml: {error}"))?;
    let parent = snapshot.parent().unwrap_or(&snapshot).display().to_string();
    let text = re(r"(?m)^db-path\s*=.*$")
        .replace_all(&text, format!("db-path = \"{parent}\"").as_str())
        .into_owned();
    let url = format!("db-urls = [\"file://{}\"]", snapshot.display());
    let text = re(r"(?m)^db-urls\s*=.*$")
        .replace_all(&text, url.as_str())
        .into_owned();
    let derived = work_dir().join("deny-offline.toml");
    std::fs::create_dir_all(work_dir())
        .and_then(|()| std::fs::write(&derived, text))
        .map_err(|error| error.to_string())?;
    Ok(derived)
}

/// Diagnostics that decide the exit code: errors minus workspace-member license and wildcard ones.
/// Each is (original line, fields).
fn blocking<'a>(
    diagnostics: &'a [(String, Json)],
    members: &HashSet<String>,
) -> Vec<&'a (String, Json)> {
    diagnostics
        .iter()
        .filter(|(_, item)| {
            let fields = item.get("fields");
            if fields.get("severity").as_str() != Some("error") {
                return false;
            }
            let krate = fields
                .get("graphs")
                .items()
                .first()
                .and_then(|g| g.get("Krate").get("name").as_str());
            let code = fields.get("code").as_str().unwrap_or("");
            !(krate.is_some_and(|k| members.contains(k)) && WORKSPACE_CODES.contains(&code))
        })
        .collect()
}

/// A complete cargo-deny run emits all four summaries, and its status is their error bitset.
fn completed(stderr: &str, status: Option<i32>, errors: usize) -> bool {
    let Some(summary) = stderr
        .lines()
        .last()
        .and_then(|line| Json::parse(line).ok())
    else {
        return false;
    };

    if summary.get("type").as_str() != Some("summary") {
        return false;
    }

    let mut counted = 0u64;
    let mut bits = 0;
    for (index, domain) in ["advisories", "bans", "licenses", "sources"]
        .into_iter()
        .enumerate()
    {
        let Some(count) = summary
            .get("fields")
            .get(domain)
            .get("errors")
            .as_f64()
            .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= f64::from(u32::MAX))
        else {
            return false;
        };

        counted += count as u64;
        if count > 0.0 {
            bits |= 1 << index;
        }
    }
    status == Some(bits) && counted == errors as u64
}

fn execute(args: &[String]) -> Result<u8, String> {
    let (mut db, mut json) = (
        std::env::var("STILRA_ADVISORY_DB")
            .ok()
            .filter(|v| !v.is_empty()),
        None,
    );
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let value = rest.next().cloned().ok_or(format!(
            "usage: just advisories [--db DIR] [--json OUT]; {arg} needs a value"
        ))?;
        match arg.as_str() {
            "--db" => db = Some(value),
            "--json" => json = Some(value),
            _ => return Err("usage: just advisories [--db DIR] [--json OUT]".into()),
        }
    }
    if !need_tool("cargo-deny", "cargo install cargo-deny --locked") {
        return Ok(MISSING);
    }
    let (config, extra) = match &db {
        Some(snapshot) => (
            offline_config(Path::new(snapshot))?,
            Some("--disable-fetch"),
        ),
        None => (repo::root().join("tools/deny.toml"), None),
    };
    let config = config.display().to_string();
    let mut command = vec![
        "cargo",
        "deny",
        "--all-features",
        "--format",
        "json",
        "--config",
        &config,
        "check",
    ];
    command.extend(extra);
    command.extend(["advisories", "licenses", "bans", "sources"]);
    let done = output(&command, &[])?;
    // cargo-deny prints JSON diagnostics, and its own failures, on stderr.
    let stderr = String::from_utf8_lossy(&done.stderr);
    let diagnostics: Vec<(String, Json)> = stderr
        .lines()
        .filter_map(|line| Json::parse(line).ok().map(|item| (line.to_owned(), item)))
        .filter(|(_, item)| item.get("type").as_str() == Some("diagnostic"))
        .collect();
    let errors = diagnostics
        .iter()
        .filter(|(_, row)| row.get("fields").get("severity").as_str() == Some("error"))
        .count();
    if !completed(&stderr, done.status.code(), errors) {
        let tail: String = stderr
            .chars()
            .rev()
            .take(2000)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        eprintln!("advisories: cargo-deny did not complete all checks:\n{tail}");
        return Ok(1);
    }
    let members: HashSet<String> = cargo::packages()
        .map(|p| p.into_iter().map(|p| p.name).collect())
        .unwrap_or_default();
    let errors = blocking(&diagnostics, &members);
    if let Some(path) = json {
        // Findings only: blocking errors and advisory warnings (unmaintained, yanked).
        let advisory_warnings = diagnostics.iter().filter(|(_, item)| {
            let fields = item.get("fields");
            !matches!(fields.get("advisory"), Json::Null)
                && fields.get("severity").as_str() != Some("error")
        });
        let mut lines = String::new();
        for (line, _) in errors.iter().copied().chain(advisory_warnings) {
            lines.push_str(line);
            lines.push('\n');
        }
        std::fs::write(&path, lines).map_err(|error| format!("{path}: {error}"))?;
    }
    for (_, item) in &errors {
        let fields = item.get("fields");
        let code = fields.get("code").as_str().unwrap_or("?");
        let advisory = fields.get("advisory").get("id").as_str().unwrap_or("");
        let message = fields.get("message").as_str().unwrap_or("");
        println!("error[{code}] {advisory} {message}");
    }
    if errors.is_empty() {
        println!("advisories: clean (advisories, licenses, bans, sources)");
        return Ok(0);
    }
    println!(
        "advisories: FAILED with {} unignored finding(s); report them, do not ignore them",
        errors.len()
    );
    Ok(1)
}

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_and_exemptions_require_a_complete_deny_run() {
        let warning = r#"{"type":"diagnostic","fields":{"severity":"warning"}}"#;
        let summary = r#"{"type":"summary","fields":{"advisories":{"errors":0},"bans":{"errors":1},"licenses":{"errors":0},"sources":{"errors":0}}}"#;
        assert!(!completed(warning, Some(1), 0));
        assert!(!completed(&format!("{warning}\n{summary}"), Some(2), 0));
        assert!(!completed(summary, Some(1), 1));
        assert!(!completed(summary, None, 1));
        assert!(completed(summary, Some(2), 1));
    }
}
