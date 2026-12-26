//! The installed OpenCode profiles must load the pinned base before Stilra additions.
use crate::common::json::Json;
use crate::common::rx::re;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use super::{BASE, ROLES};

const OPENCODE_CONFIG: &str = ".opencode/opencode.jsonc";
const AGENTS_README: &str = ".agent-harness/docs/agents/README.md";
const PROVIDER_DOCS: &[&str] = &[
    ".agent-harness/docs/agents/providers/anthropic.md",
    ".agent-harness/docs/agents/providers/openai.md",
    ".agent-harness/docs/agents/providers/google.md",
];
/// The bands a brief can name; every provider gives a model for each.
const BANDS: &[&str] = &["1", "2", "3", "4", "5", "6"];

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

fn config(
    root: &Path,
    path: &str,
    expected: &BTreeSet<String>,
    problems: &mut Vec<String>,
) -> Option<Json> {
    let file = root.join(path);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => strip_jsonc_comments(&text),
        Err(error) => {
            problems.push(format!("{path}: cannot read: {error}"));
            return None;
        }
    };
    let base = file.parent()?;
    let pattern = re(r"\{file:([^}]+)\}");

    for capture in pattern.captures_iter(&text) {
        let Some(target) = capture.get(1).map(|m| m.as_str()) else {
            continue;
        };
        if !base.join(target).is_file() {
            problems.push(format!("{path}: unresolved {{file:{target}}}"));
        }
    }
    let json = match Json::parse(&text) {
        Ok(value) => value,
        Err(error) => {
            problems.push(format!("{path}: {error}"));
            return None;
        }
    };
    let agents = json.get("agents").fields();
    let actual: BTreeSet<_> = agents.iter().map(|(name, _)| name.clone()).collect();
    if actual.len() != agents.len() {
        problems.push(format!("{path}: duplicate agents"));
    }
    if let Some(msg) = diff_names(path, "roles", expected, &actual) {
        problems.push(msg);
    }
    Some(json)
}

fn parse_name_cell(cell: &str) -> Option<String> {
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

/// Extract the names in the first column of the table whose first heading is `heading`.
fn extract_table_names(markdown: &str, heading: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut lines = markdown.lines();

    while let Some(line) = lines.next() {
        if first_cell(line).is_some_and(|cell| cell.eq_ignore_ascii_case(heading)) {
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
                if let Some(name) = parse_name_cell(cell) {
                    names.insert(name);
                }
            }
            break;
        }
    }

    names
}

fn diff_names(
    path: &str,
    what: &str,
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
        "{path}: {what} do not match the harness {what} ({})",
        parts.join("; ")
    ))
}

fn check_prompts(root: &Path, base: &Json, installed: &Json, problems: &mut Vec<String>) {
    for &role in ROLES {
        let upstream = base
            .get("agents")
            .get(role)
            .get("system")
            .as_str()
            .unwrap_or_default();
        let mut expected = upstream.replace("{file:../docs/", "{file:../.agent-harness/docs/");
        let overlay = format!("docs/agents/roles/{role}.md");
        if !expected.starts_with("{file:../.agent-harness/docs/agents/rules/shared.md}")
            || !expected.contains(&format!("{{file:../.agent-harness/{overlay}}}"))
        {
            problems.push(format!(
                "{BASE}/{OPENCODE_CONFIG}: {role} lacks shared or role prompt"
            ));
        }
        expected.push_str("\n{file:../docs/agents/rules/project.md}");
        if root.join(&overlay).is_file() {
            write!(expected, "\n{{file:../{overlay}}}").expect("string write");
        }
        if installed.get("agents").get(role).get("system").as_str() != Some(expected.as_str()) {
            problems.push(format!("{OPENCODE_CONFIG}: {role} must load the complete base prompt followed by project rules and its role overlay"));
        }
    }
}

fn guide_roles(markdown: &str) -> BTreeSet<String> {
    markdown
        .lines()
        .skip_while(|line| *line != "## Roles")
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter_map(|line| line.strip_prefix("- [")?.split_once("](roles/"))
        .filter(|(name, link)| {
            link.split_once(".md)")
                .is_some_and(|(file, _)| file == *name)
        })
        .map(|(name, _)| name.to_owned())
        .collect()
}

fn check_table(
    root: &Path,
    path: &str,
    (heading, what): (&str, &str),
    expected: &BTreeSet<String>,
    problems: &mut Vec<String>,
) {
    match std::fs::read_to_string(root.join(path)) {
        Ok(text) => {
            let names = extract_table_names(&text, heading);
            problems.extend(diff_names(path, what, expected, &names));
        }
        Err(error) => problems.push(format!("{path}: cannot read: {error}")),
    }
}

pub(super) fn check(root: &Path, problems: &mut Vec<String>) {
    let expected = ROLES.iter().map(|role| (*role).to_string()).collect();
    let bands = BANDS.iter().map(|band| (*band).to_string()).collect();
    match std::fs::read_to_string(root.join(AGENTS_README)) {
        Ok(text) => problems.extend(diff_names(
            AGENTS_README,
            "roles",
            &expected,
            &guide_roles(&text),
        )),
        Err(error) => problems.push(format!("{AGENTS_README}: cannot read: {error}")),
    }

    for path in PROVIDER_DOCS {
        check_table(root, path, ("band", "bands"), &bands, problems);
    }
    let base = config(
        root,
        &format!("{BASE}/{OPENCODE_CONFIG}"),
        &expected,
        problems,
    );
    let installed = config(root, OPENCODE_CONFIG, &expected, problems);
    if let (Some(base), Some(installed)) = (base, installed) {
        check_prompts(root, &base, &installed, problems);
    }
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
        let json = Json::parse(&strip_jsonc_comments(input)).unwrap();
        assert_eq!(
            json.get("$schema").as_str(),
            Some("https://opencode.ai/config.json")
        );
        assert_eq!(json.get("agents").fields()[0].0, "lead");
    }

    #[test]
    fn table_names_extract_links_and_plain_cells() {
        let readme = "# Guide\n| Role | Use for |\n| --- | --- |\n| [lead](roles/lead.md) | Plan |\n| `worker` | Code |\n";
        assert_eq!(
            extract_table_names(readme, "role"),
            BTreeSet::from(["lead".to_string(), "worker".to_string()])
        );
    }
}
