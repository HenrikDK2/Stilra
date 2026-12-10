//! Does a Python script body write a file? Token scan standing in for Python's `ast` walk.
//!
//! True for a call of `write_text`/`write_bytes`, or of `open` whose second positional or `mode=`
//! argument is a plain string literal containing `w`, `a` or `x`. Strings that merely mention
//! `open(p, 'w')` are not calls. Text that does not tokenize (unterminated string) falls back to
//! the same pattern the Python hook used.

use crate::common::regex::Regex;

#[derive(Debug, PartialEq)]
enum Tok {
    Ident(String),
    /// String literal contents; true when it is a plain `str` (no `b`/`f` prefix).
    Str(String, bool),
    Punct(char),
}

pub fn writes_file(body: &str) -> bool {
    match tokens(body) {
        Some(tokens) => (0..tokens.len()).any(|at| writes_at(&tokens, at)),
        None => Regex::new(
            r#"\.write_(?:text|bytes)\(|\bopen\([^)\n]*,\s*(?:mode\s*=\s*)?['"][wax][bt+]*['"]"#,
            "",
        )
        .is_match(body),
    }
}

fn writes_at(tokens: &[Tok], at: usize) -> bool {
    let (Tok::Ident(name), Some(Tok::Punct('('))) = (&tokens[at], tokens.get(at + 1)) else {
        return false;
    };

    if at > 0 && tokens[at - 1] == Tok::Ident("def".into()) {
        return false;
    }

    match name.as_str() {
        "write_text" | "write_bytes" => true,
        "open" => open_writes(&arguments(&tokens[at + 2..])),
        _ => false,
    }
}

/// Top-level comma-separated argument token lists up to the closing parenthesis.
fn arguments(tokens: &[Tok]) -> Vec<&[Tok]> {
    let mut args = Vec::new();
    let (mut depth, mut start) = (0usize, 0);

    for (at, token) in tokens.iter().enumerate() {
        match token {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') if depth == 0 => {
                args.push(&tokens[start..at]);

                return args;
            }
            Tok::Punct(')' | ']' | '}') => depth -= 1,
            Tok::Punct(',') if depth == 0 => {
                args.push(&tokens[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }

    args
}

fn open_writes(args: &[&[Tok]]) -> bool {
    let positional = args.iter().filter(|a| !is_keyword(a)).nth(1);
    let keyword = args.iter().filter_map(|a| match a {
        [Tok::Ident(key), Tok::Punct('='), rest @ ..] if key == "mode" => Some(rest),
        _ => None,
    });

    positional
        .copied()
        .into_iter()
        .chain(keyword)
        .any(|arg| matches!(arg, [Tok::Str(value, true)] if value.contains(['w', 'a', 'x'])))
}

fn is_keyword(arg: &[Tok]) -> bool {
    matches!(arg, [Tok::Ident(_), Tok::Punct('='), ..])
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;

    while at < chars.len() {
        let c = chars[at];

        if c == '#' {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            at = word_or_string(&chars, at, &mut out)?;
        } else if c == '"' || c == '\'' {
            at = string(&chars, at, "", &mut out)?;
        } else {
            if !c.is_whitespace() {
                out.push(Tok::Punct(c));
            }

            at += 1;
        }
    }

    Some(out)
}

fn word_or_string(chars: &[char], start: usize, out: &mut Vec<Tok>) -> Option<usize> {
    let mut end = start;

    while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
        end += 1;
    }

    let word: String = chars[start..end].iter().collect();
    let prefix = word.len() <= 2 && word.chars().all(|c| "rRbBfFuU".contains(c));

    if prefix && matches!(chars.get(end), Some('"' | '\'')) {
        return string(chars, end, &word.to_lowercase(), out);
    }

    out.push(Tok::Ident(word));

    Some(end)
}

fn string(chars: &[char], start: usize, prefix: &str, out: &mut Vec<Tok>) -> Option<usize> {
    let quote = chars[start];
    let triple = chars.get(start + 1) == Some(&quote) && chars.get(start + 2) == Some(&quote);
    let width = if triple { 3 } else { 1 };
    let raw = prefix.contains('r');
    let mut at = start + width;
    let mut value = String::new();

    while at < chars.len() {
        let c = chars[at];

        if c == '\\' && !raw {
            value.push(*chars.get(at + 1)?);
            at += 2;
        } else if c == quote
            && chars[at..].iter().take(width).all(|x| *x == quote)
            && at + width <= chars.len()
        {
            out.push(Tok::Str(value, !prefix.contains(['b', 'f'])));

            return Some(at + width);
        } else if c == '\n' && !triple {
            return None;
        } else {
            value.push(c);
            at += 1;
        }
    }

    None
}
