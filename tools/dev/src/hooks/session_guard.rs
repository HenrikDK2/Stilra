//! Refuse cloud sessions whose source revision the remote cannot serve, and repository sessions
//! that skip the worker-dispatch fields (lead.md Dispatch).
//!
//! A session clones `source_revision` from the remote; a short, mistyped or unpushed SHA fails
//! there with ref_not_found after the session exists. This checks first: a 40-hex SHA must exist
//! locally and be contained in a remote-tracking branch after a fetch; a branch or tag name must
//! exist on the remote.

use super::io::{Out, context, deny, git, root, run_git};
use crate::common::json::Json;
use crate::common::regex::Regex;
use crate::common::repo::HANDOFF;

const ALIASES: [&str; 7] = ["", "sonnet", "opus", "haiku", "fable", "inherit", "default"];
const BRIEF_BYTES: usize = 4000;
/// Phrases of rules that live in worker.md, start.py or hooks; pasting them repeats ~750 B.
const BOILERPLATE: [&str; 5] = [
    "env dead",
    "attribution",
    "never just gate",
    "push wip",
    "co-authored",
];

fn hex(text: &str, low: usize, high: usize) -> bool {
    (low..=high).contains(&text.len()) && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// Why the remote cannot serve this revision, or None.
fn refusal(revision: &str) -> Option<String> {
    let _ = run_git(None, &["fetch", "-q", "origin"]);

    if hex(revision, 40, 40) {
        if run_git(None, &["cat-file", "-e", &format!("{revision}^{{commit}}")]).is_none() {
            return Some(format!(
                "{revision} is not a commit here; it was mistyped or expanded by hand"
            ));
        }

        return git(&["branch", "-r", "--contains", revision])
            .is_empty()
            .then(|| format!("{revision} is not pushed to any origin branch; push it first"));
    }

    if hex(revision, 4, 39) {
        let full = git(&[
            "rev-parse",
            "--verify",
            "-q",
            &format!("{revision}^{{commit}}"),
        ]);
        let full = if full.is_empty() { "(unknown)" } else { &full };

        return Some(format!(
            "short SHA {revision} is refused by the clone; pass the full SHA {full}"
        ));
    }

    git(&["ls-remote", "--exit-code", "origin", revision])
        .is_empty()
        .then(|| format!("{revision} does not exist on origin"))
}

/// Model IDs the lead resolved this session (handoff Base `- Models` line).
fn resolved_models() -> Vec<String> {
    let Ok(handoff) = std::fs::read_to_string(root().join(HANDOFF)) else {
        return Vec::new();
    };

    let lines: Vec<&str> = handoff
        .lines()
        .filter(|l| l.starts_with("- Models"))
        .collect();
    let joined = lines.join(" ");

    Regex::new("`([^`\\s]+)`", "")
        .find_all(&joined)
        .iter()
        .filter_map(|m| m.group(&joined, 1).map(str::to_string))
        .collect()
}

/// Worker-dispatch fields (lead.md Dispatch) a repository session lacks.
pub fn dispatch_problems(input: &Json, models: &[String]) -> Vec<String> {
    let model = input.get("model").as_str().unwrap_or("");
    let mut problems = Vec::new();

    if !matches!(input.get("outcome_branch").as_str(), Some(branch) if !branch.is_empty()) {
        problems.push("set outcome_branch (worker/<name>)".to_string());
    }

    // Aliases resolve at creation time and hide which version runs; exact IDs do not.
    if ALIASES.contains(&model.split('[').next().unwrap_or("")) {
        let shown = if model.is_empty() {
            "(inherited)"
        } else {
            model
        };
        problems.push(format!(
            "model {shown} is not an exact ID such as claude-sonnet-…"
        ));
    } else if !models.iter().any(|known| known == model) {
        problems.push(format!(
            "model {model} is not on the handoff Base `- Models` line; resolve each tier's \
             exact latest ID once per session and record it there (lead.md Startup)"
        ));
    }

    let named = |key: &str, want: &str| input.get(key).as_str() == Some(want);

    // Choose effort for the task; never leave it inherited.
    let effort = input.get("effort").as_str().unwrap_or("");
    if !matches!(effort, "low" | "medium" | "high" | "xhigh" | "max") {
        problems.push("set explicit supported effort (medium default; adapt to risk)".into());
    }

    if !named("permission_mode", "auto") {
        problems.push("set permission_mode \"auto\" (never inherit)".into());
    }

    if !input
        .get("tags")
        .items()
        .iter()
        .any(|t| t.as_str() == Some("stilra-perf"))
    {
        problems.push("add tag \"stilra-perf\"".into());
    }

    // The worker copies these items into .target/worker/brief, which arms its Stop hook.
    let prompt = input.get("prompt").as_str().unwrap_or("");

    if !Regex::new(r"^\s*acceptance:", "m").is_match(prompt) {
        problems.push("prompt needs an `acceptance:` key (lead.md Assignment format)".into());
    }

    problems
}

/// Advice for an oversized or boilerplate-carrying brief (allowed, not refused).
pub fn brief_notes(prompt: &str) -> Vec<String> {
    let mut notes = Vec::new();

    if prompt.len() > BRIEF_BYTES {
        notes.push(format!("brief is {} B (> {BRIEF_BYTES})", prompt.len()));
    }

    let lower = prompt.to_lowercase();
    let found: Vec<&str> = BOILERPLATE
        .iter()
        .copied()
        .filter(|p| lower.contains(p))
        .collect();

    if !found.is_empty() {
        notes.push(format!("repeats shared rules: {}", found.join(", ")));
    }

    notes
}

pub fn hook(event: &Json) -> Out {
    let input = event.get("tool_input");
    let revision = input.get("source_revision").as_str().unwrap_or("").trim();

    if revision.is_empty() {
        return Out::Pass;
    }

    let reason = refusal(revision);

    if let Some(reason) = reason {
        return deny(&format!(
            "{reason}. Use `git rev-parse origin/<branch>` output verbatim."
        ));
    }

    let problems = dispatch_problems(input, &resolved_models());

    if !problems.is_empty() {
        return deny(&format!("Worker dispatch: {}.", problems.join("; ")));
    }

    let notes = brief_notes(input.get("prompt").as_str().unwrap_or(""));

    if notes.is_empty() {
        return Out::Pass;
    }

    context(
        "PreToolUse",
        &format!(
            "Brief: {}. Brief = YAML + task facts (lead.md).",
            notes.join("; ")
        ),
    )
}
