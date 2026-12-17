//! Raw code-reading shell commands (grep, cat, sed -n A,Bp ...) that have a cheaper tool.

use crate::common::rx::re;
use crate::common::shlex;
use std::path::Path;

pub const RAW_MSG: &str = "Raw read command at the start of a segment: use the Grep tool (head_limit, glob), \
the Read tool (offset, limit) or the Glob tool. When a shell pipeline is truly \
needed, wrap it as `tools/scripts/dev/q CMD`.";
const LEAD: &[&str] = &[
    "do", "then", "else", "{", "(", "!", "time", "nice", "env", "exec", "command", "sudo",
];
const ALWAYS: &[&str] = &["grep", "egrep", "fgrep", "rg", "find", "head", "tail"];

pub fn is_assignment(token: &str) -> bool {
    re(r"^[A-Za-z_][A-Za-z0-9_]*=").is_match(token)
}

/// A heredoc header `<<[-]ID` (optionally quoted) at the start of `rest`: the byte length of the
/// header through its newline, and the delimiter.
fn heredoc_header(rest: &str) -> Option<(usize, String)> {
    let mut at = 2;
    let after = rest.strip_prefix("<<")?;
    let dash = usize::from(after.starts_with('-'));
    at += dash;
    let tail = &rest[at..];
    let spaced = tail.trim_start_matches(char::is_whitespace);
    at += tail.len() - spaced.len();
    let quote = spaced.chars().next().filter(|c| *c == '\'' || *c == '"');
    let word_start = at + usize::from(quote.is_some());
    let word: String = rest[word_start..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();

    if word.is_empty() {
        return None;
    }

    let mut end = word_start + word.len();

    if let Some(q) = quote {
        if !rest[end..].starts_with(q) {
            return None;
        }

        end += 1;
    }

    let newline = rest[end..].find('\n')?;

    Some((end + newline + 1, word))
}

/// Byte offset where the heredoc body ends (before the `\nID` line) and where the match ends.
fn heredoc_end(text: &str, body: usize, word: &str) -> (usize, usize) {
    let mut from = body;

    while let Some(found) = text[from..].find('\n') {
        let line = from + found;
        let rest = text[line + 1..].trim_start_matches([' ', '\t']);

        if let Some(after) = rest.strip_prefix(word) {
            let tail = after.trim_start_matches([' ', '\t']);

            if tail.is_empty() || tail.starts_with('\n') {
                return (line, text.len() - tail.len());
            }
        }

        from = line + 1;
    }

    (text.len(), text.len())
}

/// The command with every heredoc body dropped (its header line stays).
fn without_heredocs(command: &str) -> String {
    let mut out = String::new();
    let mut at = 0;

    while let Some(found) = command[at..].find("<<") {
        let start = at + found;

        let Some((header, word)) = heredoc_header(&command[start..]) else {
            out.push_str(&command[at..=start]);
            at = start + 1;
            continue;
        };

        out.push_str(&command[at..start + header]);
        at = heredoc_end(command, start + header, &word).1;
    }

    out.push_str(&command[at..]);

    out
}

/// Split on `;`, `&&`, `||` and newlines outside quotes; heredoc bodies are dropped.
pub fn segments(command: &str) -> Vec<String> {
    let text: Vec<char> = without_heredocs(command).chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut i = 0;

    while i < text.len() {
        let c = text[i];
        let pair = |n: usize| text[i..(i + n).min(text.len())].iter().collect::<String>();

        if let Some(q) = quote {
            if c == '\\' && q == '"' {
                cur.push_str(&pair(2));
                i += 2;
                continue;
            }

            if c == q {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
        } else if c == '\\' {
            cur.push_str(&pair(2));
            i += 2;
            continue;
        } else if c == ';' || c == '\n' || pair(2) == "&&" || pair(2) == "||" {
            out.push(std::mem::take(&mut cur));
            i += if c == '&' || c == '|' { 2 } else { 1 };
            continue;
        }

        cur.push(c);
        i += 1;
    }

    out.push(cur);

    out
}

fn command_words(segment: &str) -> Vec<String> {
    let mut toks = shlex::split_strict(segment)
        .unwrap_or_else(|| segment.split_whitespace().map(str::to_string).collect());

    while let Some(first) = toks.first().cloned() {
        let lead = first.chars().next().filter(|c| *c == '(' || *c == '{');

        if is_assignment(&first)
            || LEAD.contains(&first.as_str())
            || first.ends_with("tools/scripts/dev/dev")
        {
            toks.remove(0);
        } else if lead.is_some() && first.chars().count() > 1 {
            toks[0] = first[1..].to_string();
        } else {
            break;
        }
    }

    toks
}

/// `head`/`tail -n N` (or `-N`) on q log files only.
fn q_log_read(args: &[String]) -> bool {
    let mut files = Vec::new();
    let mut i = 0;

    while i < args.len() {
        let a = &args[i];

        if a == "-n"
            && args
                .get(i + 1)
                .is_some_and(|n| re(r"^[+-]?\d+$").is_match(n))
        {
            i += 2;
            continue;
        }

        if re(r"^(?:-n[+-]?\d+|-\d+)$").is_match(a) {
            i += 1;
            continue;
        }

        if a.starts_with('-') {
            return false;
        }

        files.push(a);
        i += 1;
    }

    !files.is_empty()
        && files
            .iter()
            .all(|f| re(r"^/tmp/q-[A-Za-z0-9]+\.log$").is_match(f))
}

fn raw_sed(args: &[String]) -> bool {
    let flags: Vec<&String> = args
        .iter()
        .filter(|a| a.starts_with('-') && !a.starts_with("--"))
        .collect();

    if flags.iter().any(|f| f.contains('i')) || args.iter().any(|a| a.starts_with("--in-place")) {
        return false;
    }

    let quiet = flags.iter().any(|f| f.contains('n'))
        || args.iter().any(|a| a == "--quiet" || a == "--silent");
    let script = args.iter().find(|a| !a.starts_with('-'));

    quiet
        && script
            .is_some_and(|s| re(r"^(?:\d+|\$)?(?:,(?:\d+|\$))?p$").is_match(&s.replace(' ', "")))
}

/// True when the segment itself starts a raw read command.
fn raw_read(segment: &str) -> bool {
    if segment.contains("tools/scripts/dev/q") {
        return false;
    }

    let toks = command_words(segment);

    let Some(first) = toks.first() else {
        return false;
    };

    let cmd = Path::new(first)
        .file_name()
        .map_or("", |n| n.to_str().unwrap_or(""));
    let args = &toks[1..];

    if (cmd == "head" || cmd == "tail") && q_log_read(args) {
        return false;
    }

    match cmd {
        _ if ALWAYS.contains(&cmd) => true,
        "cat" => !segment.contains("<<") && !segment.contains('>'),
        "ls" => args
            .iter()
            .any(|a| a == "--recursive" || re(r"^-[A-Za-z]*R[A-Za-z]*$").is_match(a)),
        "sed" => raw_sed(args),
        "awk" | "gawk" | "mawk" => args.iter().filter(|a| !a.starts_with('-')).count() >= 2,
        _ => false,
    }
}

pub fn raw_read_in(command: &str) -> bool {
    segments(command).iter().any(|s| raw_read(s))
}
