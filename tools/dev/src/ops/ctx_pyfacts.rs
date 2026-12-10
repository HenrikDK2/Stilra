//! Python items for the ctx index, from indentation (no AST): `def`/`class` at module level or
//! directly inside classes, with decorators, the one-line header, the first docstring line and
//! the end line from the indentation of what follows.

use super::ctx_parse::{W_BODY, W_DOC};
use super::ctx_terms::{Terms, add, split};
use super::ctx_walk::Item;
use std::collections::{BTreeSet, HashMap};

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// `(kind, name)` when `line` starts a `def`, `async def` or `class`.
fn definition(line: &str) -> Option<(&'static str, String)> {
    let trimmed = line.trim_start();

    let (kind, rest) = if let Some(rest) = trimmed.strip_prefix("class ") {
        ("class", rest)
    } else if let Some(rest) = trimmed.strip_prefix("def ") {
        ("def", rest)
    } else {
        ("def", trimmed.strip_prefix("async def ")?)
    };
    let name: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();

    (!name.is_empty()).then_some((kind, name))
}

/// Whether the line opens or closes a triple-quoted string (odd count of triple quotes).
fn toggles_string(line: &str) -> bool {
    (line.matches("\"\"\"").count() + line.matches("'''").count()) % 2 == 1
}

/// First line of the docstring starting at `lines[at]`, when that line begins with a quote.
fn docstring(lines: &[&str], at: usize) -> String {
    let Some(line) = lines.get(at).map(|l| l.trim()) else {
        return String::new();
    };

    let body = ["\"\"\"", "'''", "\"", "'"]
        .iter()
        .find_map(|quote| line.strip_prefix(quote));
    let Some(body) = body else {
        return String::new();
    };

    let first = if body.is_empty() {
        lines.get(at + 1).map_or("", |l| l.trim())
    } else {
        body.trim()
    };

    first.trim_end_matches(['"', '\'']).trim().to_string()
}

/// The one-line header of a definition starting at `lines[at]` and the index after it.
fn header(lines: &[&str], at: usize) -> (String, usize) {
    let mut parts = Vec::new();
    let mut end = at;

    while end < lines.len() {
        parts.push(lines[end].trim());

        if lines[end].trim_end().ends_with(':') || lines[end].contains("):") {
            break;
        }

        end += 1;
    }

    let joined = parts.join(" ");

    let text = if let Some((head, _)) = joined.split_once("):") {
        format!("{head})")
    } else {
        joined.trim_end_matches(':').to_string()
    };

    (text.chars().take(200).collect(), (end + 1).min(lines.len()))
}

/// Last line (1-based) of the block that starts at `lines[at]` with the given indent.
fn block_end(lines: &[&str], at: usize, indent: usize) -> usize {
    let mut last = at + 1;
    let mut in_string = toggles_string(lines[at]);

    for (offset, line) in lines.iter().enumerate().skip(at + 1) {
        let trimmed = line.trim();
        let string_line = in_string;

        if toggles_string(line) {
            in_string = !in_string;
        }

        if trimmed.is_empty() || (!string_line && trimmed.starts_with('#')) {
            continue;
        }

        if !string_line && indent_of(line) <= indent {
            break;
        }

        last = offset + 1;
    }

    last
}

fn items_of(lines: &[&str], terms: &mut Terms) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    let mut scopes: Vec<(usize, bool, String)> = Vec::new();
    let mut in_string = false;

    for (at, line) in lines.iter().enumerate() {
        let string_line = in_string;

        if toggles_string(line) {
            in_string = !in_string;
        }

        let trimmed = line.trim();

        if string_line || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let indent = indent_of(line);

        while scopes.last().is_some_and(|(open, _, _)| *open >= indent) {
            scopes.pop();
        }

        let Some((kind, name)) = definition(line) else {
            continue;
        };

        if scopes.iter().all(|(_, class, _)| *class) {
            let mut start = at;

            while start > 0
                && lines[start - 1].trim_start().starts_with('@')
                && indent_of(lines[start - 1]) == indent
            {
                start -= 1;
            }

            let (sig, body_at) = header(lines, at);
            let doc = docstring(lines, body_at);
            add(terms, &split(&doc), W_DOC);
            found.push(Item {
                kind: kind.to_string(),
                parent: scopes.last().map_or(String::new(), |(_, _, n)| n.clone()),
                test: name.starts_with("test"),
                name: name.clone(),
                line: at + 1,
                start: start + 1,
                end: block_end(lines, at, indent),
                sig,
                doc,
            });
        }

        scopes.push((indent, kind == "class", name));
    }

    found
}

const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

/// Names (with counts) and the text of strings and comments, the way the AST sees them.
fn scan(text: &str) -> (HashMap<&str, u16>, Vec<&str>) {
    let bytes = text.as_bytes();
    let (mut names, mut literals) = (HashMap::new(), Vec::new());
    let mut at = 0;

    while at < bytes.len() {
        let c = bytes[at];

        if c == b'#' {
            let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
            literals.push(&text[at..end]);
            at = end;
        } else if c == b'"' || c == b'\'' {
            let triple = bytes[at..].starts_with(&[c, c, c]);
            let open = if triple { 3 } else { 1 };
            let mut end = at + open;

            while end < bytes.len() {
                if bytes[end] == b'\\' {
                    end += 2;
                } else if (triple && bytes[end..].starts_with(&[c, c, c]))
                    || (!triple && (bytes[end] == c || bytes[end] == b'\n'))
                {
                    break;
                } else {
                    end += 1;
                }
            }

            let end = end.min(bytes.len());
            literals.push(&text[(at + open).min(end)..end]);
            at = (end + open).min(bytes.len());
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = at
                + bytes[at..]
                    .iter()
                    .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                    .count();
            let word = &text[at..end];
            let prefix = matches!(bytes.get(end), Some(b'"' | b'\'')) && word.len() <= 2;

            if !prefix && !KEYWORDS.contains(&word) {
                *names.entry(word).or_insert(0) += 1;
            }

            at = end;
        } else {
            at += 1;
        }
    }

    (names, literals)
}

pub fn python_facts(text: &str, terms: &mut Terms) -> (Vec<Item>, BTreeSet<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines
        .iter()
        .position(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
        .unwrap_or(lines.len());
    add(terms, &split(&docstring(&lines, first)), W_DOC);
    let (names, literals) = scan(text);

    for literal in literals {
        add(terms, &split(literal), W_BODY);
    }

    let mut ids = BTreeSet::new();

    for (name, count) in names {
        ids.insert(name.to_string());

        for part in split(name) {
            *terms.entry(part).or_insert(0.0) += W_BODY * f32::from(count);
        }
    }

    let found = items_of(&lines, terms);

    (found, ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_defs_decorators_and_spans() {
        let text = "\"\"\"Tool.\"\"\"\n\n@cache\ndef outer(a,\n          b):\
            \n    \"\"\"Do it.\n\n    More.\"\"\"\
            \n    def inner(): pass\n    return a\n\nclass K:\
            \n    def method(self):\n        return 1\n";
        let mut terms = Terms::new();
        let (found, _) = python_facts(text, &mut terms);
        let names: Vec<_> = found
            .iter()
            .map(|i| (i.parent.as_str(), i.name.as_str(), i.start, i.line, i.end))
            .collect();

        assert_eq!(
            names,
            [
                ("", "outer", 3, 4, 10),
                ("", "K", 12, 12, 14),
                ("K", "method", 13, 13, 14)
            ]
        );
        assert_eq!(found[0].sig, "def outer(a, b)");
        assert_eq!(found[0].doc, "Do it.");
    }
}
