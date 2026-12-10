//! Hooks around the lead handoff (`.agents/lead-handoff.md`): merge reminder, compaction focus,
//! and the SessionStart reload that restores the handoff after a compact.

use super::io::{Out, context, git, lead_branch, root};
use crate::common::json::Json;
use crate::common::regex::Regex;
use std::path::Path;

const HANDOFF: &str = ".agents/lead-handoff.md";
/// Claude Code's hook context cap is 10,000 characters; keep slack for the JSON wrapper.
const LIMIT: usize = 9800;
/// Untracked event journal (`scripts/dev/lead-event`): newest lines shown after the handoff.
const JOURNAL: &str = ".target/lead/journal.md";
const JOURNAL_BYTES: usize = 1500;
/// Sections dropped last when the handoff exceeds the cap, most important at the end.
const DROP_LAST: [&str; 5] = [
    "Workers",
    "Decisions",
    "Owner requests (open)",
    "Next actions",
    "Base",
];

const LEAD: &str = "Compaction summary for the lead, at most 6000 tokens. \
Keep: the last owner message \
verbatim; open owner asks and rulings not yet in the handoff; the worker table \
(name, session id, branch, state, what it waits on); pending merges and running gates \
with log paths; decisions made since the last handoff update; the next action. Drop: \
tool outputs, file contents, logs, diffs, resolved discussion, and anything recoverable \
from .agents/lead-handoff.md or git log (both are re-read after compaction).";
const WORKER: &str = "Compaction summary for a worker, at most 4000 tokens. \
Keep: the goal and acceptance \
items (state of each from .target/worker/brief), files changed and why, failing checks \
with their root cause or best hypothesis, commands that reproduce them, the next step. \
Drop: tool outputs, file contents, logs and diffs (reread them), and anything already \
in a pushed commit body.";

fn chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

fn base_section(text: &str) -> &str {
    let after = text.split_once("## Base").map_or(text, |(_, rest)| rest);

    after.split("\n## ").next().unwrap_or("")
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
             .agents/, audit leftovers, worker follow-up reports) whose blockers this merge \
             removed or whose paths no longer overlap open branches; dispatch what makes sense \
             now and record it in the handoff. Candidate lines:\n{listing}"
        ),
    )
}

/// PreCompact: tell the compaction summary what to keep, so it stays short.
pub fn compact_focus(_event: &Json) -> Out {
    let root = root();

    if root.join(".target/worker/brief").is_file() {
        return Out::Print(WORKER.into());
    }

    let Ok(text) = std::fs::read_to_string(root.join(HANDOFF)) else {
        return Out::Pass;
    };

    if base_section(&text).contains(&format!("`{}`", git(&["branch", "--show-current"]))) {
        return Out::Print(LEAD.into());
    }

    Out::Pass
}

/// Split before every line that starts with `## `, like `re.split(r"(?m)^(?=## )", text)`.
fn sections(text: &str) -> Vec<&str> {
    let mut cuts = vec![0];
    let mut at = 0;

    for line in text.split_inclusive('\n') {
        if line.starts_with("## ") {
            cuts.push(at);
        }

        at += line.len();
    }

    cuts.push(text.len());

    cuts.windows(2).map(|w| &text[w[0]..w[1]]).collect()
}

/// Whole handoff sections that fit `budget` characters, naming any left out.
fn fit(text: &str, budget: usize) -> String {
    if text.chars().count() <= budget {
        return text.to_string();
    }

    let parts = sections(text);
    let titles: Vec<&str> = parts
        .iter()
        .map(|p| {
            if p.trim().is_empty() {
                ""
            } else {
                p.lines()
                    .next()
                    .unwrap_or("")
                    .trim_start_matches(['#', ' '])
            }
        })
        .collect();
    // Least needed to resume first; anything unlisted goes before these.
    let mut order: Vec<&str> = titles
        .iter()
        .copied()
        .filter(|t| !DROP_LAST.contains(t))
        .collect();
    order.extend(DROP_LAST.iter().copied().filter(|t| titles.contains(t)));
    let mut omitted: Vec<&str> = Vec::new();
    let size = |omitted: &[&str]| -> usize {
        parts
            .iter()
            .zip(&titles)
            .filter(|(_, t)| !omitted.contains(t))
            .map(|(p, _)| p.chars().count())
            .sum()
    };

    while size(&omitted) > budget.saturating_sub(300) {
        let Some(dropped) = order.iter().find(|n| !n.is_empty() && !omitted.contains(n)) else {
            break;
        };

        omitted.push(dropped);
    }

    let kept: String = parts
        .iter()
        .zip(&titles)
        .filter(|(_, t)| !omitted.contains(t))
        .map(|(p, _)| *p)
        .collect();
    let note = format!(
        "{}\n\nOmitted, over the 10,000-character hook cap (read `.agents/lead-handoff.md`): {}\n",
        kept.trim_end(),
        omitted.join(", ")
    );

    chars(&note, budget)
}

/// Newest whole journal lines within JOURNAL_BYTES, as a titled block ("" when empty).
fn journal_tail(root: &Path) -> String {
    let Ok(bytes) = std::fs::read(root.join(JOURNAL)) else {
        return String::new();
    };

    let text = String::from_utf8_lossy(&bytes);
    let (mut kept, mut size) = (Vec::new(), 0);

    for line in text.lines().rev() {
        size += line.len() + 1;

        if size > JOURNAL_BYTES {
            break;
        }

        kept.push(line);
    }

    if kept.is_empty() {
        return String::new();
    }

    kept.reverse();

    format!(
        "\n## Journal (untracked, newest last)\n{}\n",
        kept.join("\n")
    )
}

/// SessionStart: restore the lead's handoff after a compact.
pub fn reload(event: &Json) -> Out {
    let Some((root, text)) = lead_handoff() else {
        return Out::Pass;
    };

    let branch = git(&["branch", "--show-current"]);

    if !text
        .split("## Owner")
        .next()
        .unwrap_or("")
        .contains(&format!("`{branch}`"))
    {
        return Out::Pass;
    }

    // CLAUDE.md already loads AGENTS.md; point at the lead doc instead of injecting it.
    let Ok(lead) = std::fs::read_to_string(root.join("docs/workflow/lead.md")) else {
        return Out::Pass;
    };

    let headings: Vec<&str> = lead
        .lines()
        .filter(|l| l.starts_with("## "))
        .map(|l| l.trim_start_matches(['#', ' ']))
        .collect();
    let header = format!(
        "Session {}: you are the lead. Resume from the handoff below; reread docs/workflow/lead.md \
         sections as needed (`just section docs/workflow/lead.md <heading>`): {}.\n\n",
        event.get("source").as_str().unwrap_or("start"),
        headings.join(", ")
    );
    let journal = journal_tail(&root);
    let space = LIMIT.saturating_sub(header.chars().count() + journal.chars().count());

    context(
        "SessionStart",
        &format!("{header}{}{journal}", fit(&text, space)),
    )
}
