//! Hooks around the lead handoff: merge reminder, compaction focus,
//! and the SessionStart reload that restores the handoff after a compact.

use super::io::{Out, context, git, lead_branch, root};
use crate::common::agent_context::{self, Phase};
use crate::common::json::Json;
use crate::common::regex::Regex;
use crate::common::repo::HANDOFF;

const LEAD: &str = "Compaction summary for the lead, at most 6000 tokens. \
Keep: the last owner message \
verbatim; open owner asks and rulings not yet in the handoff; the worker table \
(name, session id, branch, state, what it waits on); pending merges and running gates \
with log paths; decisions made since the last handoff update; the next action. Drop: \
tool outputs, file contents, logs, diffs, resolved discussion, and anything recoverable \
from docs/workflow/handoff.md or git log (both are re-read after compaction).";
const WORKER: &str = "Compaction summary for a worker, at most 4000 tokens. \
Keep: the goal and acceptance \
items (state of each from .target/worker/brief), files changed and why, failing checks \
with their root cause or best hypothesis, commands that reproduce them, the next step. \
Drop: tool outputs, file contents, logs and diffs (reread them), and anything already \
in a pushed commit body.";

fn chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

/// Handoff lines that describe work not yet started.
fn waiting_lines(text: &str) -> Vec<String> {
    let waiting = Regex::new(
        concat!(
            r"\b(queued|deferred|not startable|after \S+ merges?|merges? after|",
            r"pending|blocked|follow-?up pass|needs? owner)\b"
        ),
        "i",
    );

    text.lines()
        .filter(|line| waiting.is_match(line))
        .map(|line| chars(line.trim(), 200))
        .take(20)
        .collect()
}

fn merged(command: &str) -> bool {
    let merge = Regex::new(r"^git\s+(?:-C\s+\S+\s+)?merge(?![\w-])", "");
    let separators = command
        .replace("&&", "\n")
        .replace("||", "\n")
        .replace(';', "\n");

    separators
        .split('\n')
        .any(|part| merge.match_at(part.trim(), 0).is_some())
}

/// The lead's checkout root and handoff text, unless this is a worker or has no handoff.
fn lead_handoff() -> Option<(std::path::PathBuf, String)> {
    let root = root();
    let handoff = root.join(HANDOFF);

    if !handoff.is_file() || root.join(".target/worker/brief").is_file() {
        return None;
    }

    let text = std::fs::read_to_string(handoff).ok()?;

    Some((root, text))
}

/// After the lead merges into its branch, surface work that has not started yet.
pub fn merge_check(event: &Json) -> Out {
    let command = event
        .get("tool_input")
        .get("command")
        .as_str()
        .unwrap_or("");

    if event.get("tool_name").as_str() != Some("Bash") || !merged(command) {
        return Out::Pass;
    }

    if event.get("tool_response").get("interrupted").as_bool() == Some(true) {
        return Out::Pass;
    }

    let Some((_, text)) = lead_handoff() else {
        return Out::Pass;
    };

    if Some(git(&["branch", "--show-current"])) != lead_branch(&text) {
        return Out::Pass;
    }

    let session = event.get("session_id").as_str().unwrap_or("");
    let branch = git(&["branch", "--show-current"]);

    if agent_context::selected(&root(), session, &branch) != "lead" {
        return context(
            "PostToolUse",
            "Continue the next gated handoff task yourself; do not delegate.",
        );
    }

    let lines: Vec<String> = waiting_lines(&text)
        .iter()
        .map(|l| format!("- {l}"))
        .collect();
    let listing = if lines.is_empty() {
        "- (none matched)".to_string()
    } else {
        lines.join("\n")
    };

    context(
        "PostToolUse",
        &format!(
            "Merged into the lead branch. Check for work not yet started (handoff, plans in \
             .target/, audit leftovers, worker follow-up reports) whose blockers this merge \
             removed or whose paths no longer overlap open branches; dispatch what makes sense \
             now and record it in the handoff. Candidate lines:\n{listing}"
        ),
    )
}

/// PreCompact: tell the compaction summary what to keep, so it stays short.
pub fn compact_focus(event: &Json) -> Out {
    let branch = git(&["branch", "--show-current"]);
    let session = event.get("session_id").as_str().unwrap_or("");

    match agent_context::selected(&root(), session, &branch) {
        "lead" => Out::Print(LEAD.into()),
        "worker" => Out::Print(WORKER.into()),
        _ => Out::Print(format!(
            "Keep owner scope, current task, branch/SHA, gates, blockers and next action. \
             Resume from {HANDOFF}; role rules reload automatically."
        )),
    }
}

fn deliver(event: &Json, phase: Phase) -> Out {
    let session = event.get("session_id").as_str().unwrap_or("");

    let key = if phase == Phase::Start {
        "source"
    } else {
        "prompt"
    };
    let request = event.get(key).as_str().unwrap_or("");
    let branch = git(&["branch", "--show-current"]);

    match agent_context::load(&root(), session, &branch, phase, request) {
        Ok(Some(text)) if phase == Phase::Guard => Out::Block(text),
        Ok(Some(text)) => context(phase.event(), &text),
        Ok(None) => Out::Pass,
        Err(error) => Out::Block(format!("Role instructions unavailable: {error}")),
    }
}

pub fn reload(event: &Json) -> Out {
    deliver(event, Phase::Start)
}

pub fn prompt(event: &Json) -> Out {
    deliver(event, Phase::Prompt)
}

pub fn guard(event: &Json) -> Out {
    deliver(event, Phase::Guard)
}
