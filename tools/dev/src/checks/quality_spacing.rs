//! Blank-line rules inside Rust function bodies, so logical steps stand apart.
//!
//! Every rule yields the 1-based line number before which a blank line belongs.

use crate::common::rx::re;
use std::collections::HashMap;

/// Line starts that continue the previous expression instead of beginning a statement.
const CONTINUATION: &[&str] = &[
    "}", ")", "]", ".", "?", ";", ",", "=>", "else", "&&", "||", "as ",
];

fn continues(content: &str) -> bool {
    CONTINUATION
        .iter()
        .any(|prefix| content.starts_with(prefix))
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Comments and attributes belong to the statement below them.
fn is_attached(line: &str) -> bool {
    let content = line.trim();

    content.starts_with("//") || content.starts_with('#')
}

/// The insertion line above `index`, or None when a blank line already separates it.
fn gap_above(lines: &[&str], index: usize) -> Option<usize> {
    let mut above = index as isize - 1;

    while above >= 0 && is_attached(lines[above as usize]) {
        above -= 1;
    }

    if above < 0 || lines[above as usize].trim().is_empty() {
        return None;
    }

    Some(above as usize + 2)
}

fn starts_block(content: &str) -> bool {
    let plain = re(r"^(?:for|while|loop|if|match|unsafe)\b");
    let bound = re(r"^let\b.*=\s*(?:match|if|loop)\b");

    let keyword = plain
        .find(content)
        .is_some_and(|hit| !content[hit.end()..].starts_with('!'));
    let matched = keyword || bound.is_match(content);

    if content.starts_with("let") {
        matched && content.ends_with('{')
    } else {
        matched
    }
}

fn is_statement_opener(opener: &str) -> bool {
    re(r"^(?:(?:for|while|loop|if|match|unsafe|let|else)\b|\}\s*else\b|\{$)").is_match(opener)
        && !opener.contains("=>")
}

fn closes_statement(previous: &str, opener: Option<&String>) -> bool {
    match previous {
        "}" => opener.is_none_or(|opener| is_statement_opener(opener)),
        "};" => opener.is_some_and(|opener| opener.starts_with("let")),
        _ => false,
    }
}

/// Map each closing-brace line to the trimmed text of the line that opened that brace.
fn brace_openers(code: &[&str]) -> HashMap<usize, String> {
    let mut stack = Vec::new();
    let mut openers = HashMap::new();

    for (index, line) in code.iter().enumerate() {
        for byte in line.bytes() {
            if byte == b'{' {
                stack.push(index);
            } else if byte == b'}'
                && let Some(opened) = stack.pop()
            {
                openers.insert(index, code[opened].trim().to_string());
            }
        }
    }

    openers
}

fn is_statement_start(line: &str, body_indent: usize) -> bool {
    let content = line.trim();

    !content.is_empty() && indent_of(line) == body_indent && !continues(content)
}

/// Count statement starts in the body above the tail, stopping at the function opener.
fn count_statements_above(code: &[&str], tail: usize, body_indent: usize) -> usize {
    let mut count = 0;
    let mut index = tail;

    while index > 0 {
        index -= 1;

        if !(code[index].trim().is_empty() || indent_of(code[index]) >= body_indent) {
            break;
        }

        if is_statement_start(code[index], body_indent) {
            count += 1;
        }
    }

    count
}

/// A function's tail expression or final return stands apart from the statements above it.
fn tails(code: &[&str], text: &[&str], openers: &HashMap<usize, String>) -> Vec<usize> {
    let function = re(r"\bfn\b.*\{$");
    let mut gaps = Vec::new();

    for (closing, opener) in openers {
        if code[*closing].trim() != "}" || !function.is_match(opener) {
            continue;
        }

        let body_indent = indent_of(code[*closing]) + 4;
        let mut tail = *closing as isize - 1;

        while tail >= 0 && !is_statement_start(code[tail as usize], body_indent) {
            tail -= 1;
        }

        if tail < 0 {
            continue;
        }

        let tail = tail as usize;
        let last = code[*closing - 1].trim();
        let has_tail = code[tail].trim().starts_with("return") || !last.ends_with(';');

        if !has_tail || count_statements_above(code, tail, body_indent) < 2 {
            continue;
        }

        if let Some(gap) = gap_above(text, tail)
            && code[gap - 2].trim().ends_with(';')
        {
            gaps.push(gap);
        }
    }

    gaps
}

/// Insertion lines for Rust bodies: around blocks and before a function's tail.
pub fn rust_spacing(source: &str, masked: &str) -> Vec<usize> {
    let code: Vec<&str> = masked.lines().collect();
    let text: Vec<&str> = source.lines().collect();
    let openers = brace_openers(&code);
    let mut gaps = Vec::new();

    for (index, line) in code.iter().enumerate() {
        let content = line.trim();

        if content.is_empty() {
            continue;
        }

        let Some(gap) = gap_above(&text, index) else {
            continue;
        };

        let previous = code[gap - 2];
        let previous_content = previous.trim();

        if indent_of(previous) != indent_of(line) {
            continue;
        }

        if starts_block(content)
            && (previous_content.ends_with(';') || previous_content.ends_with('}'))
        {
            gaps.push(gap);
            continue;
        }

        if closes_statement(previous_content, openers.get(&(gap - 2))) && !continues(content) {
            gaps.push(gap);
        }
    }

    gaps.extend(tails(&code, &text, &openers));

    gaps
}
