//! Test-only lexer for direct trace calls. Skip comments, quoted examples and test items.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::collections::BTreeSet;

fn tokens(mut remaining: &str) -> Vec<&str> {
    let mut result = Vec::new();
    while !remaining.is_empty() {
        remaining = remaining.trim_start();
        if remaining.is_empty() {
            break;
        }

        if remaining.starts_with("//") {
            remaining = remaining.split_once('\n').map_or("", |(_, tail)| tail);
            continue;
        }

        if remaining.starts_with("/*") {
            let mut depth = 1;
            remaining = &remaining[2..];
            while depth > 0 && !remaining.is_empty() {
                if remaining.starts_with("/*") {
                    depth += 1;
                    remaining = &remaining[2..]
                } else if remaining.starts_with("*/") {
                    depth -= 1;
                    remaining = &remaining[2..]
                } else {
                    remaining = &remaining[remaining.chars().next().unwrap().len_utf8()..]
                }
            }

            continue;
        }

        if let Some(raw) = remaining.strip_prefix('r') {
            let hashes = raw.len() - raw.trim_start_matches('#').len();
            if let Some(rest) = raw[hashes..].strip_prefix('"') {
                remaining = rest
                    .split_once(&format!("\"{}", &raw[..hashes]))
                    .map_or("", |(_, tail)| tail);
                result.push("raw");
                continue;
            }
        }

        let end = if let Some(rest) = remaining.strip_prefix('"') {
            let mut escaped = false;
            rest.char_indices()
                .find_map(|(i, c)| {
                    if !escaped && c == '"' {
                        return Some(i + 2);
                    }

                    escaped = !escaped && c == '\\';
                    None
                })
                .unwrap_or(remaining.len())
        } else if remaining.starts_with('\'') && remaining.as_bytes().get(2) == Some(&b'\'') {
            3
        } else if remaining.starts_with("'\\") && remaining.as_bytes().get(3) == Some(&b'\'') {
            4
        } else {
            remaining
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(remaining.len())
                .max(remaining.chars().next().unwrap().len_utf8())
        };

        result.push(&remaining[..end]);
        remaining = &remaining[end..];
    }
    result
}

pub(super) fn collect(source: &str, spans_only: bool, out: &mut BTreeSet<String>) {
    let words = tokens(source);
    let mut rest = words.as_slice();
    while !rest.is_empty() {
        if rest.starts_with(&["#", "[", "cfg", "(", "test", ")"])
            || rest.starts_with(&["#", "[", "cfg", "(", "feature", "=", "\"unit-tests\""])
            || rest.starts_with(&["#", "[", "test", "]"])
            || rest.starts_with(&["#", "[", "stilra_unit", ":", ":", "test"])
        {
            let mut depth = 0;
            while let Some((&word, tail)) = rest.split_first() {
                rest = tail;
                match word {
                    "{" => depth += 1,
                    "}" if depth <= 1 => break,
                    "}" => depth -= 1,
                    ";" if depth == 0 => break,
                    _ => {}
                }
            }

            continue;
        }

        let call = rest[0];
        rest = &rest[1..];
        if !spans_only && call == "observe" && rest.starts_with(&["(", "false", ",", "|", "|", "{"])
        {
            let mut depth = 1;
            for window in rest[6..].windows(4) {
                if window[0] == "{" {
                    depth += 1
                }

                if window[0] == "}" {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }

                if let ["Some", "(", "(", name] = window
                    && let Some(literal) = name.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                {
                    out.insert(literal.to_owned());
                }
            }
        }

        if call != "span"
            && (spans_only
                || !matches!(
                    call,
                    "instant" | "interval" | "backfill_interval" | "number" | "counter" | "Number"
                ))
        {
            continue;
        }

        if let ["(", name, ..] = rest.strip_prefix(&["!"]).unwrap_or(rest)
            && let Some(literal) = name.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        {
            out.insert(literal.to_owned());
        }
    }
}

#[test]
fn examples_and_test_code_cannot_supply_emitters() {
    let mut names = BTreeSet::new();
    collect(
        r##"
 // span!("lost")
 /* /* nested */ span!("lost") */
 let text="span!(\"lost\")"; let raw=r#"span!("lost")"#;
 #[cfg(test)] mod tests { fn f(){ span!("lost"); } }
 #[test] fn fixture() { span!("lost"); }
 let fake="lost"; profile::span!( "real", args );
 "##,
        true,
        &mut names,
    );
    assert_eq!(names, BTreeSet::from(["real".to_owned()]));
}
