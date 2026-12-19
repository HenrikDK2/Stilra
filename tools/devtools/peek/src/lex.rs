//! A forgiving Rust lexer: comments, strings, chars, lifetimes, identifiers and punctuation.
//!
//! It never fails. Unterminated block comments and raw strings run to the end of the file.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Doc,
    Comment,
    Str,
    Char,
    Lifetime,
    Ident,
    Number,
    Punct,
}

#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub offset: usize,
    pub line: usize,
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn find_from(source: &str, from: usize, needle: &str) -> Option<usize> {
    source.get(from..)?.find(needle).map(|at| at + from)
}

/// End of a `//` comment, before the newline.
fn line_end(source: &str, at: usize) -> usize {
    find_from(source, at, "\n").unwrap_or(source.len())
}

/// End of a nesting `/* */` comment.
fn block_comment(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let (mut i, mut depth) = (at, 0_usize);
    while i + 1 < bytes.len() {
        match (bytes[i], bytes[i + 1]) {
            (b'/', b'*') => (depth, i) = (depth + 1, i + 2),
            (b'*', b'/') => (depth, i) = (depth - 1, i + 2),
            _ => i += 1,
        }
        if depth == 0 {
            return i;
        }
    }
    source.len()
}

/// End of `[bc]?r#*"..."#*`.
fn raw_string(source: &str, at: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = at + usize::from(matches!(bytes.get(at), Some(b'b' | b'c')));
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
    Some(find_from(source, i + 1, &close).map_or(source.len(), |found| found + close.len()))
}

/// End of `[bc]?"..."`. An unterminated one is not a string.
fn plain_string(source: &str, at: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = at + usize::from(matches!(bytes.get(at), Some(b'b' | b'c')));
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// End of `b?'x'`, `'\n'`, `'\x7f'` or `'\u{..}'`.
fn char_literal(source: &str, at: usize) -> Option<usize> {
    let quote = at + usize::from(source[at..].starts_with("b'"));
    let inner = source.get(quote..)?.strip_prefix('\'')?;
    let mut chars = inner.chars();
    let first = chars.next()?;
    let after = match first {
        '\'' | '\n' => return None,
        '\\' => {
            // Skip the escaped character, then look for the closing quote nearby.
            let skip = 1 + chars.next()?.len_utf8();
            let close = inner.get(skip..)?.find(['\'', '\n'])?;
            (close <= 10).then_some(skip + close)?
        }
        _ => first.len_utf8(),
    };
    inner
        .get(after..)?
        .starts_with('\'')
        .then_some(quote + 1 + after + 1)
}

fn identifier(source: &str, at: usize) -> Option<usize> {
    let start = at + if source[at..].starts_with("r#") { 2 } else { 0 };
    let mut chars = source[start..].char_indices();
    let (_, first) = chars.next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    Some(
        chars
            .find(|&(_, c)| !is_word(c))
            .map_or(source.len(), |(n, _)| start + n),
    )
}

/// The token starting at `at`: kind and end offset.
fn token_at(source: &str, at: usize) -> (Kind, usize) {
    let rest = &source[at..];
    if rest.starts_with("///") || rest.starts_with("//!") {
        return (Kind::Doc, line_end(source, at));
    }
    if rest.starts_with("//") {
        return (Kind::Comment, line_end(source, at));
    }
    if rest.starts_with("/*") {
        return (Kind::Comment, block_comment(source, at));
    }
    if let Some(end) = raw_string(source, at).or_else(|| plain_string(source, at)) {
        return (Kind::Str, end.min(source.len()));
    }
    if let Some(end) = char_literal(source, at) {
        return (Kind::Char, end);
    }
    let first = rest.chars().next().unwrap_or(' ');
    if let Some(tail) = rest.strip_prefix('\'')
        && tail.starts_with(|c: char| c.is_alphabetic() || c == '_')
    {
        let length = tail.find(|c: char| !is_word(c)).unwrap_or(tail.len());
        return (Kind::Lifetime, at + 1 + length);
    }
    if let Some(end) = identifier(source, at) {
        return (Kind::Ident, end);
    }
    if first.is_ascii_digit() {
        let length = rest
            .find(|c: char| !(is_word(c) || c == '.'))
            .unwrap_or(rest.len());
        return (Kind::Number, at + length);
    }
    let pair = ["::", "->", "=>"].iter().any(|p| rest.starts_with(p));
    (Kind::Punct, at + if pair { 2 } else { first.len_utf8() })
}

/// ASCII identifiers and punctuation, the bulk of any source, without the general checks.
fn ascii_token(bytes: &[u8], at: usize) -> Option<(Kind, usize)> {
    let first = bytes[at];
    if first.is_ascii_alphabetic() || first == b'_' {
        let prefix = matches!(first, b'b' | b'c' | b'r')
            && matches!(bytes.get(at + 1), Some(b'"' | b'#' | b'\'' | b'r'));
        if prefix {
            return None;
        }
        let end = bytes[at..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
            .map_or(bytes.len(), |n| at + n);
        return (bytes.get(end).is_none_or(u8::is_ascii)).then_some((Kind::Ident, end));
    }
    if !first.is_ascii() || first.is_ascii_digit() || matches!(first, b'/' | b'"' | b'\'') {
        return None;
    }
    let pair = bytes
        .get(at + 1)
        .is_some_and(|&next| matches!((first, next), (b':', b':') | (b'-' | b'=', b'>')));
    Some((Kind::Punct, at + 1 + usize::from(pair)))
}

/// The tokens of `source`, comments included.
pub fn lex(source: &str) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::with_capacity(bytes.len() / 5);
    let (mut at, mut line) = (0, 1);
    while let Some(&byte) = bytes.get(at) {
        if byte.is_ascii_whitespace() {
            line += usize::from(byte == b'\n');
            at += 1;
            continue;
        }
        let (kind, end) = ascii_token(bytes, at).unwrap_or_else(|| token_at(source, at));
        let text = &source[at..end];
        if !text.chars().all(char::is_whitespace) {
            tokens.push(Token {
                kind,
                text,
                offset: at,
                line,
            });
        }
        if matches!(kind, Kind::Str | Kind::Comment | Kind::Char) {
            line += text.bytes().filter(|&b| b == b'\n').count();
        }
        at = end;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<(Kind, &str)> {
        lex(source).iter().map(|t| (t.kind, t.text)).collect()
    }

    #[test]
    fn braces_inside_strings_chars_and_comments_are_not_tokens() {
        let source =
            "let s = r#\"{ \" \"#; let c = '{'; let u = '\\u{41}'; /* { /* { */ { */ x<'a>";
        assert!(!lex(source).iter().any(|t| t.text == "{"));
        assert!(kinds(source).contains(&(Kind::Lifetime, "'a")));
    }

    #[test]
    fn lines_count_across_multiline_tokens() {
        let tokens = lex("/* a\n b */\n\"c\n d\"\nlast");
        assert_eq!(tokens.last().map(|t| (t.text, t.line)), Some(("last", 5)));
    }

    #[test]
    fn broken_input_never_panics() {
        let broken = [
            "\"unterminated",
            "/* unterminated {",
            "r###\"open",
            "'\\",
            "'\\x",
            "'\\xé'",
            "'\\u{ééé",
            "\"ends in a backslash \\",
            "b'",
            "r#",
            "é'é \u{a0} \u{2028}x",
            "br\"",
        ];
        for source in broken {
            for cut in 0..=source.len() {
                if source.is_char_boundary(cut) {
                    lex(&source[..cut]);
                }
            }
        }
    }
}
