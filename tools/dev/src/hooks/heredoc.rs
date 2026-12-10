//! Reject shell heredocs that write files: patches use the Edit tool, new files the Write tool.
//!
//! A heredoc that only feeds a command's stdin (`python3 - <<EOF` printing a result,
//! `cat <<EOF | jq`) is fine; only heredocs whose command or Python body writes a file are
//! refused, and the refusal names the Edit/Write call to use instead.

use super::io::{Out, tool_text};
use super::pyscan;
use crate::common::json::Json;
use crate::common::regex::Regex;

const REPLACEMENT: &str = "Use Edit/Write (Codex: apply_patch) for the file; a script: Write it to \
the scratchpad and run `python3 -I /path/script.py`";
const NOT_A_FILE: &str = r"(?!/dev/(?:null|stdout|stderr)\b|&)";

pub fn hook(event: &Json) -> Out {
    match violation(tool_text(event, "command")) {
        Some(target) => Out::Block(format!("Blocked: heredoc writes {target}. {REPLACEMENT}")),
        None => Out::Pass,
    }
}

/// Agent state and scratch files (`.target/...`, the scratchpad) are not code patches.
fn untracked_scratch(path: &str) -> bool {
    !path.split('/').any(|part| part == "..")
        && (path.starts_with(".target/")
            || path.starts_with("./.target/")
            || path.contains("/scratchpad/"))
}

/// (start, end) of the body of the heredoc that begins after `start`, up to its closing tag.
fn body_span(command: &str, start: usize, tag: &str) -> Option<(usize, usize, usize)> {
    let newline = command[start..].find('\n')? + start + 1;
    let rest = &command[newline..];
    let closing = Regex::new(&format!(r"^\s*{tag}\s*$"), "m").search(rest);

    Some(match closing {
        Some(found) => (newline, newline + found.start(), newline + found.end()),
        None => (newline, command.len(), command.len()),
    })
}

fn redirect_patterns() -> [Regex; 3] {
    [
        Regex::new(
            &format!(r"\bcat\b[^|\n]*?>>?\s*{NOT_A_FILE}([^\s<|&;>]+)"),
            "",
        ),
        Regex::new(
            &format!(r#"<<-?\s*['"]?\w+['"]?\s*>>?\s*{NOT_A_FILE}([^\s<|&;>]+)"#),
            "",
        ),
        Regex::new(
            &format!(r"\btee\s+(?:-a\s+)?{NOT_A_FILE}([^\s<|&;>-][^\s<|&;>]*)"),
            "",
        ),
    ]
}

/// The file a heredoc in `command` writes, described for the refusal, if any.
pub fn violation(command: &str) -> Option<String> {
    let heredoc = Regex::new(r#"<<-?\s*(['"]?)(\w+)\1"#, "");
    let patterns = redirect_patterns();
    let feed = Regex::new(r"\bpython3?\s+(?:-\w+\s+)*-(?:\s|$)", "");
    // End of the last heredoc body: a heredoc quoted inside it is text.
    let mut inside = None;

    for found in heredoc.find_all(command) {
        if inside.is_some_and(|end| found.start() < end) {
            continue;
        }

        let tag = found.group(command, 2)?;
        let span = body_span(command, found.end(), tag);
        inside = Some(span.map_or(found.end(), |s| s.2));
        let line_start = command[..found.start()].rfind('\n').map_or(0, |i| i + 1);
        let line_end = command[found.end()..]
            .find('\n')
            .map_or(command.len(), |i| i + found.end());
        let line = &command[line_start..line_end];

        for pattern in &patterns {
            let target = pattern
                .search(line)
                .and_then(|m| m.group(line, 1).map(str::to_string));

            if let Some(path) = target.filter(|path| !untracked_scratch(path)) {
                return Some(format!("`{path}`"));
            }
        }

        let body = span.map_or("", |(a, b, _)| &command[a..b]);

        if feed.is_match(line) && pyscan::writes_file(body) {
            return Some("a file (Python body calls write_text/write_bytes/open(..., 'w'))".into());
        }
    }

    None
}
