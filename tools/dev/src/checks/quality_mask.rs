//! Mask Rust comments and literals with spaces, keeping newlines and byte offsets.
//!
//! Mirrors the alternatives of the old pattern, tried in order at each position:
//! line comment, block comment (not nested), raw string `b?r#*"..."#*`, string, and a char
//! literal holding one character or one escaped character. Anything that fails to terminate
//! is left alone.

fn line_comment(text: &[u8], at: usize) -> Option<usize> {
    if !text[at..].starts_with(b"//") {
        return None;
    }

    Some(
        text[at..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(text.len(), |end| at + end),
    )
}

fn block_comment(text: &[u8], at: usize) -> Option<usize> {
    if !text[at..].starts_with(b"/*") {
        return None;
    }

    text[at + 2..]
        .windows(2)
        .position(|pair| pair == b"*/")
        .map(|end| at + 2 + end + 2)
}

fn raw_string(text: &[u8], at: usize) -> Option<usize> {
    let start = if text[at..].starts_with(b"br") {
        at + 2
    } else if text[at] == b'r' {
        at + 1
    } else {
        return None;
    };
    let hashes = text[start..].iter().take_while(|b| **b == b'#').count();
    let open = start + hashes;

    if text.get(open) != Some(&b'"') {
        return None;
    }

    let mut close = vec![b'"'];

    close.extend(std::iter::repeat_n(b'#', hashes));

    text[open + 1..]
        .windows(close.len())
        .position(|window| window == close.as_slice())
        .map(|end| open + 1 + end + close.len())
}

fn string(text: &[u8], at: usize) -> Option<usize> {
    if text[at] != b'"' {
        return None;
    }

    let mut index = at + 1;

    while index < text.len() {
        match text[index] {
            b'"' => return Some(index + 1),
            b'\\' if index + 1 < text.len() => index += 2,
            b'\\' => return None,
            _ => index += 1,
        }
    }

    None
}

fn char_literal(text: &[u8], at: usize) -> Option<usize> {
    if text[at] != b'\'' {
        return None;
    }

    let next = *text.get(at + 1)?;

    let body = match next {
        b'\\' => 2 + utf8_width(*text.get(at + 2)?),
        b'\'' | b'\n' => return None,
        first => 1 + utf8_width(first),
    };

    let end = at + body;

    (text.get(end) == Some(&b'\'')).then_some(end + 1)
}

fn utf8_width(first: u8) -> usize {
    match first {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    }
}

pub fn mask(source: &str) -> String {
    let text = source.as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;

    while at < text.len() {
        let end = line_comment(text, at)
            .or_else(|| block_comment(text, at))
            .or_else(|| raw_string(text, at))
            .or_else(|| string(text, at))
            .or_else(|| char_literal(text, at));

        match end {
            Some(end) => {
                out.extend(
                    text[at..end]
                        .iter()
                        .map(|b| if *b == b'\n' { b'\n' } else { b' ' }),
                );
                at = end;
            }
            None => {
                out.push(text[at]);
                at += 1;
            }
        }
    }

    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn literals_and_comments_become_blanks_with_newlines_kept() {
        assert_eq!(mask("a \"x;y\" b // c\nd"), "a       b     \nd");
        assert_eq!(mask("r#\"a\"b\"# z"), "         z");
        assert_eq!(mask("/* a\nb */x"), "    \n    x");
    }

    #[test]
    fn lifetimes_and_unterminated_strings_survive() {
        assert_eq!(mask("fn f<'a>(x: &'a str)"), "fn f<'a>(x: &'a str)");
        assert_eq!(mask("'x' '\\n' 'é'"), " ".repeat(13));
        assert_eq!(mask("let s = \"open"), "let s = \"open");
    }
}
