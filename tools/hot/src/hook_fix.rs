//! Rewrites that replace a denial: a denied call costs the agent a whole model round trip, a
//! rewrite costs none. Each returns `allow` + `updatedInput` + a one-line `additionalContext`.
//! Denials stay only where a rewrite cannot keep the intent (sleep polling, unbounded git log).

use super::hook_bash::{LIMIT, line_count, whole_read};
use super::hook_cat::{NOTE, Split, bounded_cat, clamped_sed, parse_cat, split_cd};
use super::hook_io::{Outcome, specific, truthy};
use super::hook_token::{abspath, find_hint, is_instruction, line_count as file_lines, not_text};
use crate::common::json::Json;
use crate::common::rx::re;
use crate::common::{repo, shlex};
use std::path::Path;

const SHELL_META: &str = r"[|;&<>`$()\n]";
const STATEFUL: &str = r"(^|[;&|(]\s*|\n\s*)(cd|export|source|\.|unset|alias|pushd|popd)\s";
const GREP_CAP: f64 = 40.0;

/// `allow` with `tool_input` replaced by itself with `changes` applied, plus a one-line note.
pub fn updated(tool_input: &Json, changes: Vec<(&str, Json)>, note: &str) -> Outcome {
    let mut fields = tool_input.fields().to_vec();

    for (key, value) in changes {
        match fields.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => fields.push((key.to_string(), value)),
        }
    }

    Outcome::json(&specific(
        "PreToolUse",
        vec![
            ("permissionDecision", Json::Str("allow".into())),
            ("updatedInput", Json::Obj(fields)),
            ("additionalContext", Json::Str(format!("[hook] {note}"))),
        ],
    ))
}

/// `tools/scripts/dev/q bash -c COMMAND`.
pub fn q_wrap(command: &str) -> String {
    let q = repo::normalize(&repo::root().join("tools/scripts/dev/q"));

    format!(
        "{} bash -c {}",
        shlex::quote(&q.to_string_lossy()),
        shlex::quote(command)
    )
}

/// `cat FILE` / `sed -n p FILE` on a file over `LIMIT` lines becomes `head -n LIMIT FILE`.
fn bounded_head(command: &str, cwd: &Path) -> Option<(String, String)> {
    if re(SHELL_META).is_match(command) || !whole_read(command, cwd) {
        return None;
    }

    let toks = shlex::split_strict(command)?;
    let skip = usize::from(toks[0] == "sed");
    let files: Vec<&String> = toks[1..]
        .iter()
        .filter(|t| !t.starts_with('-'))
        .skip(skip)
        .collect();
    (files.len() == 1).then_some(())?;
    let big = files.iter().map(|f| line_count(f, cwd)).max()?;
    let quoted: Vec<String> = files.iter().map(|f| shlex::quote(f)).collect();

    Some((
        format!("head -n {LIMIT} {}", quoted.join(" ")),
        format!(
            "file has {big} lines: showing the first {LIMIT}. More: Read with offset/limit, \
`just ctx outline|show`, `just section FILE HEADING` or the Grep tool."
        ),
    ))
}

/// A raw read command (or whole read of big files) rewritten to a bounded form, else `None`.
pub fn fix_command(tool_input: &Json, cwd: &Path) -> Option<Outcome> {
    let command = tool_input.get("command").as_str()?;

    if command.contains("tools/scripts/dev/q") {
        return None;
    }

    let Split { prefix, cwd, rest } = split_cd(command, cwd);
    let bounded = |new: String, note: &str| {
        updated(
            tool_input,
            vec![("command", Json::Str(format!("{prefix}{new}")))],
            note,
        )
    };

    if let Some((new, note)) = bounded_head(&rest, &cwd) {
        return Some(bounded(new, &note));
    }

    if let Some(cat) = parse_cat(&rest) {
        return Some(bounded(bounded_cat(&cat), NOTE));
    }

    if let Some(new) = clamped_sed(&rest) {
        return Some(bounded(new, NOTE));
    }

    if re(STATEFUL).is_match(&rest) || re(r"\btail\s+(-\w*f|--follow)").is_match(&rest) {
        return None;
    }

    Some(bounded(
        q_wrap(&rest),
        "raw read wrapped in q: output is bounded (all if short, else first and last 40 lines); \
the full log path is printed.",
    ))
}

/// A whole Read of a file over `LIMIT` lines gets `limit` set to `LIMIT`.
pub fn fix_read(data: &Json) -> Option<Outcome> {
    let input = data.get("tool_input");
    let raw = input.get("file_path").as_str().unwrap_or("");

    if raw.is_empty() || not_text(raw) || truthy(input.get("limit")) || truthy(input.get("offset"))
    {
        return None;
    }

    let path = abspath(data, raw);

    if !path.is_file() || is_instruction(&path) {
        return None;
    }

    let lines = file_lines(&path);

    (lines > LIMIT).then(|| {
        updated(
            input,
            vec![("limit", Json::Num(LIMIT as f64))],
            &format!(
                "{} has {lines} lines: read the first {LIMIT}. More: Read with offset/limit; \
find the part first with {}",
                path.file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
                find_hint(raw).trim_end_matches([',', ' ']),
            ),
        )
    })
}

/// A bare-symbol content Grep without a bound gets `head_limit`.
pub fn fix_grep(data: &Json) -> Option<Outcome> {
    let input = data.get("tool_input");
    let pattern = input.get("pattern").as_str().unwrap_or("");
    let narrowed = ["glob", "type", "path", "head_limit"]
        .iter()
        .any(|k| truthy(input.get(k)));

    (re(r"^[A-Za-z_][A-Za-z0-9_:]{2,}$").is_match(pattern)
        && input.get("output_mode").as_str() == Some("content")
        && !narrowed)
        .then(|| {
            updated(
                input,
                vec![("head_limit", Json::Num(GREP_CAP))],
                &format!(
                    "symbol grep capped at {GREP_CAP} lines; for definitions and callers use \
`just ctx show {pattern}` / `just ctx impact {pattern}`."
                ),
            )
        })
}
