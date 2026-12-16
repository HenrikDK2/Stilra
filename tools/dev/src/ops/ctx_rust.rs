//! Rust lexer for the ctx index: comments, (raw/byte) strings, chars, lifetimes, identifiers.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Doc,
    Cmt,
    Str,
    Chr,
    Life,
    Id,
    Num,
    Punct,
}

pub struct Token {
    pub kind: Kind,
    pub value: String,
    pub offset: usize,
    pub line: usize,
}

fn word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn find_from(text: &str, from: usize, needle: &str) -> Option<usize> {
    text[from..].find(needle).map(|at| at + from)
}

/// End of a `//` comment (before the newline).
fn line_end(text: &str, at: usize) -> usize {
    find_from(text, at, "\n").unwrap_or(text.len())
}

/// `[bc]?r#*"..."#*` ending offset.
fn raw_string(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = at;

    if matches!(bytes.get(i), Some(b'b' | b'c')) {
        i += 1;
    }

    if bytes.get(i) != Some(&b'r') {
        return None;
    }

    i += 1;
    let hashes = bytes[i..].iter().take_while(|&&b| b == b'#').count();
    i += hashes;

    if bytes.get(i) != Some(&b'"') {
        return None;
    }

    let close = format!("\"{}", "#".repeat(hashes));

    find_from(text, i + 1, &close).map(|found| found + close.len())
}

/// `[bc]?"(?:\\.|[^"\\])*"` ending offset.
fn plain_string(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = at;

    if matches!(bytes.get(i), Some(b'b' | b'c')) {
        i += 1;
    }

    if bytes.get(i) != Some(&b'"') {
        return None;
    }

    i += 1;

    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8),
            _ => i += 1,
        }
    }

    None
}

/// `b?'(?:\\(?:x..|u{..}|.)|[^\\'\n])'` ending offset.
fn char_literal(text: &str, at: usize) -> Option<usize> {
    let mut rest = &text[at..];
    let mut end = at;

    if rest.starts_with("b'") {
        rest = &rest[1..];
        end += 1;
    }

    let inner = rest.strip_prefix('\'')?;
    end += 1;
    let mut chars = inner.chars();
    let first = chars.next()?;

    if first == '\\' {
        let escaped: &str = &inner[1..];
        let length = if escaped.starts_with('x')
            && escaped.len() >= 3
            && escaped[1..3].chars().all(|c| c.is_ascii_hexdigit())
        {
            3
        } else if let Some(close) = escaped.strip_prefix('u').and_then(|r| {
            r.strip_prefix('{')
                .and_then(|r| r.find('}').map(|n| (n, &r[..n])))
        }) {
            if !close.1.is_empty() && close.1.chars().all(|c| c.is_ascii_hexdigit()) {
                close.0 + 3
            } else {
                escaped.chars().next()?.len_utf8()
            }
        } else {
            escaped.chars().next()?.len_utf8()
        };

        end += 1 + length;
    } else if first == '\'' || first == '\n' {
        return None;
    } else {
        end += first.len_utf8();
    }

    (text[end..].starts_with('\'')).then_some(end + 1)
}

fn identifier(text: &str, at: usize) -> Option<usize> {
    let start = if text[at..].starts_with("r#") {
        at + 2
    } else {
        at
    };
    let mut chars = text[start..].char_indices();
    let (_, first) = chars.next()?;

    if !(first.is_alphabetic() || first == '_') {
        return None;
    }

    let tail = chars
        .find(|&(_, c)| !word(c))
        .map_or(text.len(), |(n, _)| start + n);

    Some(tail)
}

/// The token starting at `at`: (kind, end offset).
fn token_at(text: &str, at: usize) -> (Kind, usize) {
    let rest = &text[at..];

    if rest.starts_with("///") || rest.starts_with("//!") {
        return (Kind::Doc, line_end(text, at));
    }

    if rest.starts_with("//") {
        return (Kind::Cmt, line_end(text, at));
    }

    if rest.starts_with("/*")
        && let Some(close) = find_from(text, at + 2, "*/")
    {
        return (Kind::Cmt, close + 2);
    }

    if let Some(end) = raw_string(text, at).or_else(|| plain_string(text, at)) {
        return (Kind::Str, end);
    }

    if let Some(end) = char_literal(text, at) {
        return (Kind::Chr, end);
    }

    let first = rest.chars().next().unwrap_or(' ');

    if first == '\'' {
        let tail = &rest[1..];
        let head = tail.chars().next();

        if head.is_some_and(|c| c.is_alphabetic() || c == '_') {
            let length = tail.find(|c: char| !word(c)).unwrap_or(tail.len());

            return (Kind::Life, at + 1 + length);
        }
    }

    if let Some(end) = identifier(text, at) {
        return (Kind::Id, end);
    }

    if first.is_ascii_digit() {
        let length = rest
            .find(|c: char| !(word(c) || c == '.'))
            .unwrap_or(rest.len());

        return (Kind::Num, at + length);
    }

    for pair in ["::", "->", "=>"] {
        if rest.starts_with(pair) {
            return (Kind::Punct, at + 2);
        }
    }

    (Kind::Punct, at + first.len_utf8())
}

/// Tokens of TEXT with comments kept (doc vs plain).
pub fn lex(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let (mut line, mut counted) = (1, 0);
    lex_each(text, |kind, at, end| {
        line += text[counted..at].matches('\n').count();
        counted = at;
        tokens.push(Token {
            kind,
            value: text[at..end].to_string(),
            offset: at,
            line,
        });
    });
    tokens
}

/// Calls `each(kind, start, end)` per token without allocating.
pub fn lex_each(text: &str, mut each: impl FnMut(Kind, usize, usize)) {
    let mut at = 0;
    while at < text.len() {
        let first = text[at..].chars().next().unwrap_or(' ');
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }
        let (kind, end) = token_at(text, at);
        each(kind, at, end);
        at = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_inside_strings_and_chars_are_not_tokens() {
        let text = "let s = r#\"{ not\"#; let c = '{'; let t = '\\u{41}'; x<'a>";
        let braces = lex(text).iter().filter(|t| t.value == "{").count();
        let life = lex(text).iter().filter(|t| t.kind == Kind::Life).count();

        assert_eq!((braces, life), (0, 1));
    }
}
