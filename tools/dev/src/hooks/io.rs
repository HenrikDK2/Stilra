//! Hook plumbing: outcomes, git queries from the current directory, JSON replies.

use crate::common::json::Json;
use crate::common::regex::Regex;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What a hook tells its harness.
pub enum Out {
    /// Exit 0, no output.
    Pass,
    /// Exit 2 with this stderr text (the harness shows it to the model).
    Block(String),
    /// Exit 0 with this stdout text.
    Print(String),
}

/// `Blocked: <reason>.` on stderr, exit 2.
pub fn block(reason: &str) -> Out {
    Out::Block(format!("Blocked: {reason}."))
}

pub fn object(fields: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

pub fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

/// PreToolUse reply that denies the call.
pub fn deny(reason: &str) -> Out {
    let output = object(vec![
        ("hookEventName", text("PreToolUse")),
        ("permissionDecision", text("deny")),
        ("permissionDecisionReason", text(reason)),
    ]);

    Out::Print(object(vec![("hookSpecificOutput", output)]).write())
}

/// `{"hookSpecificOutput": {"hookEventName": event, "additionalContext": context}}`.
pub fn context(event: &str, context: &str) -> Out {
    let output = object(vec![
        ("hookEventName", text(event)),
        ("additionalContext", text(context)),
    ]);

    Out::Print(object(vec![("hookSpecificOutput", output)]).write())
}

/// Stop hook reply that keeps the agent working.
pub fn stop_block(reason: &str) -> Out {
    Out::Print(object(vec![("decision", text("block")), ("reason", text(reason))]).write())
}

/// Trimmed stdout of `git <args>` run in `dir` (the current directory when None); None on failure.
pub fn run_git(dir: Option<&Path>, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null());

    if let Some(dir) = dir {
        command.current_dir(dir);
    }

    let output = command.output().ok()?;

    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Like `run_git`, but "" on failure.
pub fn git(args: &[&str]) -> String {
    run_git(None, args).unwrap_or_default()
}

/// The repository top level, or "." outside a repository.
pub fn root() -> PathBuf {
    PathBuf::from(run_git(None, &["rev-parse", "--show-toplevel"]).unwrap_or_else(|| ".".into()))
}

/// True inside a briefed worker checkout (`.target/worker/brief` at the repo root).
pub fn briefed(cwd: &Path) -> bool {
    run_git(Some(cwd), &["rev-parse", "--show-toplevel"]).is_some_and(|top| {
        !top.is_empty() && Path::new(&top).join(".target/worker/brief").is_file()
    })
}

/// `event.tool_input.<key>` as text, "" when absent.
pub fn tool_text<'a>(event: &'a Json, key: &str) -> &'a str {
    event.get("tool_input").get(key).as_str().unwrap_or("")
}

/// The event's working directory, "." when absent.
pub fn cwd(event: &Json) -> PathBuf {
    PathBuf::from(
        event
            .get("cwd")
            .as_str()
            .filter(|c| !c.is_empty())
            .unwrap_or("."),
    )
}

/// First backticked word in the handoff's `## Base` section: the lead's branch.
pub fn lead_branch(handoff: &str) -> Option<String> {
    let after = handoff
        .split_once("## Base")
        .map_or(handoff, |(_, rest)| rest);
    let base = after.split("\n## ").next().unwrap_or("");
    let found = Regex::new("`([^`\\s]+)`", "").search(base)?;

    found.group(base, 1).map(str::to_string)
}
