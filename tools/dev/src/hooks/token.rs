//! PreToolUse hook for avoidable Bash calls: no whole-file reads of long files, no sleep or poll
//! loops, no build logs in the context. A command containing `# allow-read` skips the read
//! checks. Every refusal names the exact allowed command.

use super::io::{Out, block, cwd, tool_text};
use super::token_common::{OUTPUT_BYTES, sink_after};
use super::token_git::{commit_refusal, refusal, without_messages};
use super::token_read::{LONG_FILE_LINES, Target, exceeds_line_limit, read_targets};
use crate::common::json::Json;
use crate::common::regex::Regex;
use std::path::Path;

/// Reading two or more whole source files in one command floods the context.
const SOURCE_SUFFIXES: [&str; 6] = ["rs", "py", "md", "toml", "xml", "nix"];
/// A short pause before a status check is fine; waiting longer or in a loop is polling.
const MAX_PAUSE_SECONDS: f64 = 5.0;
const RAW_NIX_CARGO: &str =
    r"(?:^|[;&|(\n])\s*(?:\w+=\S+\s+)*nix\s+develop(?:\s+\S+)?\s+-c\s+(?:\S+\s+)*?cargo\b";
/// Prefixes that only change how a command runs: CPU pinning, dev shell, env, timeout.
const WRAPPER: &str = concat!(
    r"((?:^|[;&|(\n])\s*)(?:(?:taskset\s+-c\s+\S+|nix\s+develop(?:\s+\S+)?\s+-c|",
    r"env(?:\s+\w+=\S+)*|timeout\s+\S+)\s+)+"
);
/// Multi-line quoted text (commit messages) is prose, not commands.
const QUOTED_PROSE: &str = r#"'[^']*\n[^']*'|"[^"]*\n[^"]*""#;

fn strip_wrappers(command: &str) -> String {
    let wrapper = Regex::new(WRAPPER, "");

    wrapper.sub(command, |m| m.group(command, 1).unwrap_or("").to_string())
}

/// Expose the command behind wrappers so the checks see what actually runs: wrappers are
/// stripped and `-c` bodies of `bash -c '...'` are appended as extra lines.
fn unwrapped(command: &str) -> String {
    let command = strip_wrappers(command);
    let shell = Regex::new(r#"\b(?:ba)?sh\s+-c\s+(['"])(.*?)\1"#, "s");
    let mut lines = vec![command.clone()];

    for found in shell.find_all(&command) {
        lines.push(strip_wrappers(found.group(&command, 2).unwrap_or("")));
    }

    lines.join("\n")
}

/// Drop heredoc bodies, commit messages and multi-line quotes: text, not commands.
fn without_prose(command: &str) -> String {
    let heredoc = Regex::new(r#"<<-?\s*(['"]?)(\w+)\1([^\n]*\n).*?^\s*\2\s*$"#, "sm");
    let command = heredoc.sub(command, |m| m.group(command, 3).unwrap_or("").to_string());

    Regex::new(QUOTED_PROSE, "").sub(&without_messages(&command), |_| "\"\"".to_string())
}

/// Refusal for cargo invocations that print a full build log into the context.
fn loud_cargo(command: &str) -> Option<String> {
    let command = Regex::new(QUOTED_PROSE, "").sub(command, |_| "\"\"".to_string());

    if Regex::new(RAW_NIX_CARGO, "").is_match(&command) {
        return Some(
            "raw `nix develop -c cargo` costs ~3 s per call and prints the whole log. Allowed \
             instead: `scripts/dev/dev cargo ... --quiet`, `just test-crates -p CRATE` or \
             `scripts/dev/run NAME -- CMD` (log in .target/logs, 40-line digest)"
                .into(),
        );
    }

    let loud = Regex::new(
        concat!(
            r"(?:^|[;&|(\n])\s*(?:scripts/dev/dev\s+)?cargo\s+(?:\+\S+\s+)?",
            r"(test|build|clippy|flow-test|flow-build)\b([^;&|\n]*)"
        ),
        "",
    );
    let quiet = Regex::new(r"(?:^|\s)(?:--quiet|-q)\b", "");

    for found in loud.find_all(&command) {
        let (sub, rest) = (found.group(&command, 1)?, found.group(&command, 2)?);

        if quiet.is_match(rest) || rest.contains('>') || sink_after(&command, found.end()) {
            continue;
        }

        return Some(format!(
            "`cargo {sub}` without --quiet floods the context with build output. Allowed \
             instead: `just test-crates -p CRATE` (tests), `cargo {sub} --quiet ...`, \
             `scripts/dev/run NAME -- CMD` (full log in .target/logs, 40-line digest) or \
             redirect to a file"
        ));
    }

    None
}

/// Free text with backticks in double quotes would be evaluated by the shell.
fn shell_text_refusal(command: &str) -> Option<String> {
    let tool = Regex::new(
        r#"\b(?:lead-event|lead_handoff\.py)\b[^\n]*?"(?:[^"\\]|\\.)*(?:`|\$\()"#,
        "",
    );

    tool.is_match(command).then(|| {
        "backticks or $( in a double-quoted argument are shell-evaluated before the tool sees \
         them. Allowed instead: single quotes (`lead-event 'text with `code`'`), or drop the \
         backticks"
            .into()
    })
}

/// True for a wait loop or a pause longer than a quick status check needs.
fn polling(command: &str) -> bool {
    let sleep = Regex::new(r"(?:^|[;&|(]\s*|\bdo\s+)sleep\s+(\d+(?:\.\d+)?)", "");
    let pauses: Vec<f64> = sleep
        .find_all(command)
        .iter()
        .filter_map(|m| m.group(command, 1)?.parse().ok())
        .collect();
    let pid_poll = Regex::new(
        r"(?:^|[;&|\n])\s*while\s+(?:!\s+)?(?:pgrep\b|kill\s+-0\b)",
        "",
    );
    let looping = Regex::new(r"\b(?:while|until|for)\b.*\bdo\b|\bwhile\s+(?:true|:)", "s");

    pid_poll.is_match(command)
        || (!pauses.is_empty() && looping.is_match(command))
        || pauses.iter().sum::<f64>() > MAX_PAUSE_SECONDS
        || Regex::new(r"\buntil\b.*\bdo\b", "").is_match(command)
}

/// The refusal for a wait loop or long sleep, naming the wait that fits what is awaited.
fn poll_advice(command: &str) -> &'static str {
    if Regex::new(r"\bkill\s+-0\b|\bpgrep\b|\bpid\b", "i").is_match(command) {
        return "polling loop on a process. Allowed instead: \
                `timeout 590 tail --pid=PID -f /dev/null` \
                (Bash timeout 600000) waits for it in the foreground; or run the job with \
                run_in_background: true and end the turn";
    }

    "sleep over 5 s or a polling loop. Allowed instead: run the command with \
     run_in_background: true and end the turn (its exit wakes you; workers: \
     `echo $$ > .target/worker/waiting` first), `timeout 590 tail --pid=PID -f /dev/null` \
     for a known PID, or `sleep ≤5; cat FILE` for one status check"
}

fn show(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

pub fn hook(event: &Json) -> Out {
    let raw = tool_text(event, "command");
    let command = unwrapped(raw);
    let cwd = cwd(event);

    if let Some(reason) = shell_text_refusal(raw) {
        return block(&reason);
    }

    let prose_free = without_prose(&command);

    if polling(&prose_free) {
        return block(poll_advice(&prose_free));
    }

    let raw_nix = Regex::new(RAW_NIX_CARGO, "").is_match(raw);
    let cargo = loud_cargo(if raw_nix { raw } else { &command });

    if let Some(reason) = cargo.or_else(|| commit_refusal(raw, &cwd)) {
        return block(&reason);
    }

    if command.contains("# allow-read") {
        return Out::Pass;
    }

    if let Some(reason) = refusal(&command, &cwd) {
        return block(&reason);
    }

    read_refusal(&read_targets(&command, &cwd), &cwd).map_or(Out::Pass, |reason| block(&reason))
}

fn read_refusal(targets: &[Target], cwd: &Path) -> Option<String> {
    let total: usize = targets.iter().map(|t| t.size).sum();
    let whole = |t: &&Target| t.mode == "cat";
    let long =
        |t: &&Target| (t.mode == "cat" || t.mode == "long head") && exceeds_line_limit(&t.path);

    if total > OUTPUT_BYTES {
        let largest = targets.iter().max_by_key(|t| t.size)?;
        let name = show(&largest.path, cwd);

        return Some(format!(
            "output over 8 KiB ({} KiB from {} file read(s)). Allowed instead: `\
             scripts/dev/read {name}:1-120 OTHER:10-80` (several ranges, one call), \
             `scripts/dev/explore PATTERN PATHS` (hits with context), `just outline {name}` \
             or `tail -c 8192 {name}`; add `# allow-read` for full output",
            total / 1024,
            targets.len()
        ));
    }

    if let Some(file) = targets.iter().find(long) {
        let name = show(&file.path, cwd);

        return Some(format!(
            "whole read of {name} (over {LONG_FILE_LINES} lines). Allowed instead: \
             `scripts/dev/read {name}:1-120` (several FILE:START-END per call), \
             `scripts/dev/explore PATTERN {name}`, `just outline {name}`, `just show {name} \
             NAME` or `just section {name} HEADING` for Markdown; add `# allow-read` when the \
             whole file is needed"
        ));
    }

    let sources: Vec<String> = targets
        .iter()
        .filter(whole)
        .filter(|t| {
            t.path
                .extension()
                .is_some_and(|e| SOURCE_SUFFIXES.iter().any(|s| e == *s))
        })
        .map(|t| show(&t.path, cwd))
        .collect();

    (sources.len() >= 2).then(|| {
        format!(
            "cat of several source files at once ({} {}). Allowed instead: one call with \
             `scripts/dev/read FILE:1-120 FILE2:1-120` (8 KiB total), \
             `scripts/dev/explore PATTERN PATHS` or `just show FILE NAME`; add `# allow-read` \
             for full output",
            sources[0], sources[1]
        )
    })
}
