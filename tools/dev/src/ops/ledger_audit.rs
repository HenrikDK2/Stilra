//! Ranked amplification sources of a ledger (`token-ledger audit`) with the lever for each and its
//! replayed saving.

use super::ledger_replay::replay;
use super::ledger_source::{Lens, attribute};
use super::ledger_walk::Call;
use crate::common::Result;

/// Source prefix -> (lever text, replay spec). Specs are the smallest change the lever stands for.
const LEVERS: [(&str, &str, &str); 26] = [
    (
        "compaction summary",
        "lead: handoff + fresh session at 150K (60K floor, 10-call ramp)",
        "rotate:150000=60000",
    ),
    (
        "fixed prefix",
        "deny unused tool schemas/skills/MCP blocks (-10K prefix)",
        "prefix:-10000",
    ),
    (
        "result:ReadNotifications",
        "notification digest: one line per event (600 B)",
        "shrink:result:ReadNotifications=600",
    ),
    (
        "notification",
        "batch notification turns within 5 min",
        "batch-notify:300",
    ),
    (
        "result:archive_session",
        "archive wrapper prints one line (200 B)",
        "shrink:result:archive_session=200",
    ),
    (
        "result:list_sessions",
        "never list_sessions; journal/get_session (2 KB)",
        "shrink:result:list_sessions=2000",
    ),
    (
        "result:list_events",
        "list_events kinds=result + digest (2 KB)",
        "shrink:result:list_events=2000",
    ),
    (
        "result:Bash:command output",
        "cap command output at 2 KB, rest to .target/logs",
        "shrink:result:Bash:command output=2000",
    ),
    (
        "result:Bash:file reads",
        "bounded reads (read ranges, 2 KB)",
        "shrink:result:Bash:file reads=2000",
    ),
    (
        "result:Bash:docs",
        "doc lookups by section (2 KB)",
        "shrink:result:Bash:docs=2000",
    ),
    (
        "turn:notification",
        "batch notification turns within 5 min",
        "batch-notify:300",
    ),
    (
        "turn:hook",
        "Stop/PreToolUse hooks: one precise reason, <= 2 calls per hook turn",
        "trim-turns:hook=2",
    ),
    (
        "call:ReadNotifications",
        "batch notification turns within 5 min",
        "batch-notify:300",
    ),
    (
        "call:ToolSearch",
        "preload used deferred tools (no ToolSearch)",
        "drop-calls:ToolSearch",
    ),
    (
        "result:Read",
        "Read with offset/limit (4 KB)",
        "shrink:result:Read=4000",
    ),
    (
        "result:ExitPlanMode",
        "no plan mode in lead (plan file echo)",
        "shrink:result:ExitPlanMode=300",
    ),
    (
        "result:ToolSearch",
        "preload used deferred tools (no ToolSearch)",
        "drop-calls:ToolSearch",
    ),
    (
        "result:get_session",
        "get_session digest (1 KB)",
        "shrink:result:get_session=1000",
    ),
    (
        "result:Agent",
        "subagent digest <= 2 KB",
        "shrink:result:Agent=2000",
    ),
    (
        "input:create_session",
        "briefs carry task facts only (1.5 KB)",
        "shrink:input:create_session=1500",
    ),
    (
        "input:Write",
        "Edit instead of full rewrites (2 KB)",
        "shrink:input:Write=2000",
    ),
    (
        "cache break:ttl expiry",
        "fresh session + delta brief instead of resuming after idle",
        "nobreak:ttl expiry",
    ),
    (
        "cache break:prefix change",
        "keep tools/MCP/system stable mid-session",
        "nobreak:prefix change",
    ),
    (
        "reminder:",
        "trim harness reminders (deny unused listings)",
        "shrink:reminder:=200",
    ),
    ("hook:", "hook context <= 200 B", "shrink:hook:=200"),
    (
        "refusal:",
        "refusals name the alternative (no retry call)",
        "shrink:refusal:=0",
    ),
];

fn lever_for(source: &str) -> (&'static str, &'static str) {
    LEVERS
        .iter()
        .find(|(prefix, _, _)| source.starts_with(prefix))
        .map_or(("-", ""), |(_, text, spec)| (text, spec))
}

fn percent(value: f64) -> String {
    format!("{:.1}%", value * 100.0)
}

fn lens_lines(title: &str, table: &Lens, whole: f64) -> Vec<String> {
    let mut rows: Vec<_> = table.iter().collect();
    rows.sort_by(|left, right| right.1.1.total_cmp(&left.1.1));
    let mut lines = vec![format!("\n{title}: calls, USD, share")];

    for (name, (count, spent, _)) in rows.into_iter().take(10) {
        lines.push(format!(
            "  {name:<28} {count:6} {spent:9.2} {:>6}",
            percent(spent / whole)
        ));
    }

    lines
}

/// Ranked table over three lenses: resident sources (shares add to 100 %), plus turn triggers and
/// call tools that have a lever (their cost overlaps the resident rows).
pub fn audit(sessions: &[(String, Vec<Call>)], top: usize) -> Result<Vec<String>> {
    let found = attribute(sessions);
    let total: f64 = found.sources.iter().map(|(_, (_, spent))| spent).sum();
    let whole = if total == 0.0 { 1.0 } else { total };
    let mut rows: Vec<(String, f64, f64)> = found
        .sources
        .iter()
        .map(|(source, (tokens, spent))| (source.clone(), *tokens, *spent))
        .collect();

    for (lens, table) in [("turn:", &found.triggers), ("call:", &found.tools)] {
        for (name, (_, spent, context)) in table.iter() {
            if !lever_for(&format!("{lens}{name}")).1.is_empty() {
                rows.push((format!("{lens}{name}"), *context, *spent));
            }
        }
    }

    let mut lines = vec![
        "| # | source | Mtok | USD | share | lever | simulated saving |".to_string(),
        format!("|{}", "---|".repeat(7)),
    ];
    rows.sort_by(|left, right| right.2.total_cmp(&left.2));

    for (rank, (source, tokens, spent)) in rows.iter().take(top).enumerate() {
        let (text, spec) = lever_for(source);
        let mut saving = "-".to_string();

        if !spec.is_empty() {
            let (before, after, _, _) = replay(sessions, &[spec.to_string()])?;

            let ratio = if before == 0.0 {
                0.0
            } else {
                (before - after) / before
            };
            saving = format!("${:.2} ({}) `{spec}`", before - after, percent(ratio));
        }

        lines.push(format!(
            "| {} | {source} | {:.2} | {spent:.2} | {} | {text} | {saving} |",
            rank + 1,
            tokens / 1e6,
            percent(spent / whole)
        ));
    }

    lines.extend(lens_lines("per turn trigger", &found.triggers, whole));
    lines.extend(lens_lines("per tool (call activity)", &found.tools, whole));

    Ok(lines)
}
