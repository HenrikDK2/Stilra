//! Agent harness parity checks:
//! 1. Markdown files in `.claude/` and `.opencode/` must be <= 20 words.
//! 2. Every `.md` under `docs/agents/` must be <= 400 words.
//! 3. Every `{file:...}` path in `.opencode/opencode.jsonc` must resolve to an existing file.
//! 4. Every role in `docs/agents/README.md` must match `.opencode/opencode.jsonc` and
//!    `docs/agents/providers/{anthropic,openai,google}.md`.

use crate::common::json::Json;
use crate::common::rx::re;
use crate::common::{Result, finish, repo};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const PROVIDER_SHIM_LIMIT: usize = 20;
const AGENT_DOC_LIMIT: usize = 400;
const PROVIDER_DIRS: &[&str] = &[".claude", ".opencode"];
const AGENTS_DIR: &str = "docs/agents";
const AGENTS_README: &str = "docs/agents/README.md";
const OPENCODE_CONFIG: &str = ".opencode/opencode.jsonc";
const PROVIDER_DOCS: &[&str] = &[
    "docs/agents/providers/anthropic.md",
    "docs/agents/providers/openai.md",
    "docs/agents/providers/google.md",
];

fn collect_markdown(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort_unstable();

    for path in paths {
        if path.is_dir() {
            collect_markdown(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

fn check_word_cap(root: &Path, dir: &str, limit: usize, reason: &str, problems: &mut Vec<String>) {
    let base = root.join(dir);
    if !base.is_dir() {
        return;
    }

    let mut files = Vec::new();
    collect_markdown(&base, &mut files);

    for full in files {
        let rel = full.strip_prefix(root).unwrap_or(&full).display();
        match std::fs::read_to_string(&full) {
            Ok(text) => {
                let words = text.split_whitespace().count();
                if words > limit {
                    problems.push(format!("{rel}: {words} words (limit {limit}); {reason}"));
                }
            }
            Err(error) => problems.push(format!("{rel}: cannot read: {error}")),
        }
    }
}

/// Strip `//` and `/* ... */` comments outside JSON strings so JSONC parses as strict JSON.
fn strip_jsonc_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut idx = 0;
    let mut in_string = false;

    while idx < bytes.len() {
        if in_string {
            let ch = input[idx..].chars().next().unwrap_or('\0');
            out.push(ch);
            if ch == '\\' && idx + 1 < bytes.len() {
                let next = input[idx + 1..].chars().next().unwrap_or('\0');
                out.push(next);
                idx += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            idx += ch.len_utf8();
            continue;
        }

        if bytes[idx] == b'/' && idx + 1 < bytes.len() && bytes[idx + 1] == b'/' {
            idx += 2;
            while idx < bytes.len() && bytes[idx] != b'\n' {
                idx += 1;
            }
            continue;
        }

        if bytes[idx] == b'/' && idx + 1 < bytes.len() && bytes[idx + 1] == b'*' {
            idx += 2;
            while idx + 1 < bytes.len() && !(bytes[idx] == b'*' && bytes[idx + 1] == b'/') {
                idx += 1;
            }
            idx = (idx + 2).min(bytes.len());
            continue;
        }

        let ch = input[idx..].chars().next().unwrap_or('\0');
        if ch == '"' {
            in_string = true;
        }
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

fn check_opencode_file_refs(root: &Path, text: &str, problems: &mut Vec<String>) {
    let base = root.join(".opencode");
    let pattern = re(r"\{file:([^}]+)\}");

    for capture in pattern.captures_iter(text) {
        let Some(target) = capture.get(1).map(|m| m.as_str()) else {
            continue;
        };
        if !base.join(target).is_file() {
            problems.push(format!("{OPENCODE_CONFIG}: unresolved {{file:{target}}}"));
        }
    }
}

fn parse_role_cell(cell: &str) -> Option<String> {
    let trimmed = cell.trim();
    let name = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed
    };
    let clean = name.trim().trim_matches('`');
    (!clean.is_empty()).then(|| clean.to_string())
}

fn first_cell(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix('|')?;
    rest.split('|').next().map(str::trim)
}

fn is_separator_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|')
        && trimmed
            .chars()
            .all(|ch| matches!(ch, '|' | '-' | ':' | ' '))
}

/// Extract role names from the first column of the `| Role | ...` table in a Markdown file.
fn extract_table_roles(markdown: &str) -> BTreeSet<String> {
    let mut roles = BTreeSet::new();
    let mut lines = markdown.lines();

    while let Some(line) = lines.next() {
        if first_cell(line).is_some_and(|cell| cell.eq_ignore_ascii_case("role")) {
            let Some(next) = lines.next() else {
                break;
            };
            if !is_separator_row(next) {
                continue;
            }
            for row in lines.by_ref() {
                let Some(cell) = first_cell(row) else {
                    break;
                };
                if let Some(role) = parse_role_cell(cell) {
                    roles.insert(role);
                }
            }
            break;
        }
    }

    roles
}

fn extract_opencode_roles(text: &str) -> Result<BTreeSet<String>> {
    let cleaned = strip_jsonc_comments(text);
    let json = Json::parse(&cleaned).map_err(|err| format!("{OPENCODE_CONFIG}: {err}"))?;
    let roles: BTreeSet<String> = json
        .get("agents")
        .fields()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    Ok(roles)
}

fn diff_roles(
    path: &str,
    expected: &BTreeSet<String>,
    actual: &BTreeSet<String>,
) -> Option<String> {
    let missing: Vec<&str> = expected.difference(actual).map(String::as_str).collect();
    let extra: Vec<&str> = actual.difference(expected).map(String::as_str).collect();

    if missing.is_empty() && extra.is_empty() {
        return None;
    }

    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("missing: {}", missing.join(", ")));
    }
    if !extra.is_empty() {
        parts.push(format!("extra: {}", extra.join(", ")));
    }

    Some(format!(
        "{path}: roles do not match {AGENTS_README} ({})",
        parts.join("; ")
    ))
}

fn check_role_parity(root: &Path, opencode_text: Option<&str>, problems: &mut Vec<String>) {
    let readme_path = root.join(AGENTS_README);
    let Ok(readme_text) = std::fs::read_to_string(&readme_path) else {
        problems.push(format!("{AGENTS_README}: missing or unreadable"));
        return;
    };

    let expected = extract_table_roles(&readme_text);
    if expected.is_empty() {
        problems.push(format!("{AGENTS_README}: no roles found in Roles table"));
        return;
    }

    if let Some(text) = opencode_text {
        match extract_opencode_roles(text) {
            Ok(actual) => {
                if let Some(msg) = diff_roles(OPENCODE_CONFIG, &expected, &actual) {
                    problems.push(msg);
                }
            }
            Err(err) => problems.push(err),
        }
    }

    for provider in PROVIDER_DOCS {
        match std::fs::read_to_string(root.join(provider)) {
            Ok(text) => {
                let actual = extract_table_roles(&text);
                if let Some(msg) = diff_roles(provider, &expected, &actual) {
                    problems.push(msg);
                }
            }
            Err(error) => problems.push(format!("{provider}: cannot read: {error}")),
        }
    }
}

pub fn problems_in(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();

    for dir in PROVIDER_DIRS {
        check_word_cap(
            root,
            dir,
            PROVIDER_SHIM_LIMIT,
            "provider folders hold settings/shims only",
            &mut problems,
        );
    }

    check_word_cap(
        root,
        AGENTS_DIR,
        AGENT_DOC_LIMIT,
        "keep agent docs concise (<= 400 words)",
        &mut problems,
    );

    let opencode_text = match std::fs::read_to_string(root.join(OPENCODE_CONFIG)) {
        Ok(text) => {
            check_opencode_file_refs(root, &text, &mut problems);
            Some(text)
        }
        Err(error) => {
            problems.push(format!("{OPENCODE_CONFIG}: cannot read: {error}"));
            None
        }
    };

    check_role_parity(root, opencode_text.as_deref(), &mut problems);
    problems
}

pub fn problems() -> Vec<String> {
    problems_in(repo::root())
}

pub fn check() -> Result<()> {
    let found = problems();
    if found.is_empty() {
        Ok(())
    } else {
        Err(found.join("\n"))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("usage: check-harness");
        return ExitCode::from(2);
    }
    finish(check())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_comment_stripping_preserves_urls_inside_strings() {
        let input = r#"{
  // leading comment
  "$schema": "https://opencode.ai/config.json",
  /* block comment */
  "agents": { "lead": { "system": "{file:../docs/agents/rules/shared.md}" } }
}"#;
        let roles = extract_opencode_roles(input).unwrap();
        assert_eq!(roles, BTreeSet::from(["lead".to_string()]));
    }

    #[test]
    fn table_roles_extract_links_and_plain_cells() {
        let readme = "# Guide\n| Role | Use for |\n| --- | --- |\n| [lead](roles/lead.md) | Plan |\n| `worker` | Code |\n";
        assert_eq!(
            extract_table_roles(readme),
            BTreeSet::from(["lead".to_string(), "worker".to_string()])
        );
    }
}
