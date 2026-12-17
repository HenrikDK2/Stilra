//! Failure-line digest of a command log: the lines worth showing when a command fails.

const DIGEST_LINES: usize = 40;
const LINE_WIDTH: usize = 160;

pub fn word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Python `\bFAILED\b`: the word FAILED not embedded in a longer word.
fn has_failed_word(line: &str) -> bool {
    line.match_indices("FAILED").any(|(at, found)| {
        !line[..at].chars().next_back().is_some_and(word)
            && !line[at + found.len()..].chars().next().is_some_and(word)
    })
}

/// `[\w./-]+:\d+(?::\d+)?: [\w-]+(?:\[[\w-]+\])?:` anchored at the start.
fn located(line: &str) -> bool {
    let b = line.as_bytes();
    let digits = |from: usize| from + b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut at = line
        .char_indices()
        .find(|&(_, c)| !(word(c) || "./-".contains(c)))
        .map_or(line.len(), |(i, _)| i);
    if at == 0 || b.get(at) != Some(&b':') {
        return false;
    }
    let end = digits(at + 1);
    if end == at + 1 {
        return false;
    }
    at = end;
    if b.get(at) == Some(&b':') && digits(at + 1) > at + 1 {
        at = digits(at + 1);
    }
    let Some(rest) = line.get(at..).and_then(|r| r.strip_prefix(": ")) else {
        return false;
    };
    let name = rest
        .find(|c: char| !(word(c) || c == '-'))
        .unwrap_or(rest.len());
    let rest = &rest[name..];
    let rest = match rest.strip_prefix('[') {
        Some(inner) => inner
            .find(|c: char| !(word(c) || c == '-'))
            .filter(|&n| n > 0 && inner[n..].starts_with(']'))
            .map_or("", |n| &inner[n + 1..]),
        None => rest,
    };
    name > 0 && rest.starts_with(':')
}

fn fails_after(line: &str, prefix: &str) -> bool {
    line.strip_prefix(prefix)
        .is_some_and(|rest| rest.contains("fail") || rest.contains("FAIL"))
}

fn failure(line: &str) -> bool {
    let trimmed = line.trim_start();
    let error = line.strip_prefix("error").is_some_and(|rest| {
        rest.starts_with(':')
            || rest.strip_prefix("[E").is_some_and(|code| {
                let n = code.bytes().take_while(u8::is_ascii_digit).count();
                n > 0 && code[n..].starts_with("]:")
            })
    });
    let lead = trimmed.split_whitespace().next().unwrap_or("");
    let spaced = trimmed.len() > lead.len() && !lead.is_empty();
    let assertion = ["assertion", "assert"].iter().any(|p| {
        line.strip_prefix(p).is_some_and(|rest| {
            !rest.starts_with(word) && (rest.contains("fail") || rest.contains("FAIL"))
        })
    });
    error
        || line.starts_with("thread '") && line.contains("' panicked")
        || line.starts_with("panicked at")
        || line.starts_with("test ") && line[5..].contains(" ... FAILED")
        || line.starts_with("test result:")
        || line.starts_with("failures:")
        || spaced && ["FAIL", "SIGABRT", "SIGSEGV", "TIMEOUT", "LEAK"].contains(&lead)
        || trimmed.starts_with("Summary [")
        || has_failed_word(line)
        || line.starts_with("AssertionError")
        || line.starts_with("Traceback (most recent")
        || line.starts_with("journey ")
            && (line[8..].contains("fail") || line[8..].contains("step"))
        || fails_after(line, "step ")
        || assertion
        || located(line)
        || line.starts_with("lint") && !line[4..].starts_with(word) && fails_after(line, "lint")
        || line.starts_with('✗')
        || trimmed
            .strip_prefix("-->")
            .is_some_and(|r| r.starts_with(char::is_whitespace))
}

pub fn digest(log: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut lines: Vec<String> = log
        .lines()
        .map(str::trim_end)
        .filter(|line| failure(line) && seen.insert(*line))
        .map(|line| line.chars().take(LINE_WIDTH).collect())
        .collect();
    if lines.len() > DIGEST_LINES {
        let extra = lines.len() - DIGEST_LINES + 1;
        lines.truncate(DIGEST_LINES - 1);
        lines.push(format!("... {extra} more digest lines in the log"));
    }
    lines
}
