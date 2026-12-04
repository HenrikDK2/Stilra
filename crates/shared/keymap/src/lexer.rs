//! Tokenizer for XKB text keymaps.

use crate::Error;

/// One lexical element of a keymap. Text variants borrow from the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind<'a> {
    /// Identifier or keyword: `xkb_symbols`, `Shift`, `Level2`, `a`.
    Ident(&'a str),

    /// Contents of a double-quoted string, without the quotes.
    Str(&'a str),

    /// Contents of a key name, without the angle brackets: `AE01`.
    KeyName(&'a str),

    /// Decimal or hexadecimal integer literal.
    Int(u32),

    /// Single punctuation character.
    Punct(u8),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token<'a> {
    pub kind: TokenKind<'a>,
    pub line: u32,
}

/// Splits `source` into tokens, dropping whitespace and comments.
pub(crate) fn tokenize(source: &str) -> Result<Vec<Token<'_>>, Error> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::with_capacity(source.len() / 4);
    let mut position = 0;
    let mut line = 1;

    while position < bytes.len() {
        let byte = bytes[position];

        if byte == b'\n' {
            line += 1;
            position += 1;
            continue;
        }

        if byte.is_ascii_whitespace() {
            position += 1;
            continue;
        }

        if starts_line_comment(bytes, position) {
            position = line_end(bytes, position);
            continue;
        }

        if bytes[position..].starts_with(b"/*") {
            let end = block_comment_end(bytes, position, line)?;
            line += count_newlines(&bytes[position..end]);
            position = end;
            continue;
        }

        let (kind, end) = scan_token(source, position, line)?;
        tokens.push(Token { kind, line });
        position = end;
    }

    Ok(tokens)
}

fn starts_line_comment(bytes: &[u8], position: usize) -> bool {
    bytes[position] == b'#' || bytes[position..].starts_with(b"//")
}

fn line_end(bytes: &[u8], position: usize) -> usize {
    bytes[position..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(bytes.len(), |offset| position + offset)
}

fn block_comment_end(bytes: &[u8], position: usize, line: u32) -> Result<usize, Error> {
    bytes[position + 2..]
        .windows(2)
        .position(|pair| pair == b"*/")
        .map(|offset| position + 2 + offset + 2)
        .ok_or(Error::new(line, "unterminated comment"))
}

fn count_newlines(bytes: &[u8]) -> u32 {
    bytes.iter().filter(|&&byte| byte == b'\n').count() as u32
}

/// Scans one token starting at `start`; returns it and the offset after it.
fn scan_token(source: &str, start: usize, line: u32) -> Result<(TokenKind<'_>, usize), Error> {
    let bytes = source.as_bytes();
    let byte = bytes[start];

    if byte == b'"' {
        let end =
            find_byte(bytes, start + 1, b'"').ok_or(Error::new(line, "unterminated string"))?;
        return Ok((TokenKind::Str(&source[start + 1..end]), end + 1));
    }

    if byte == b'<' {
        let end =
            find_byte(bytes, start + 1, b'>').ok_or(Error::new(line, "unterminated key name"))?;
        return Ok((TokenKind::KeyName(&source[start + 1..end]), end + 1));
    }

    if is_word_byte(byte) {
        let end = word_end(bytes, start);
        let word = &source[start..end];
        let kind = parse_integer(word).map_or(TokenKind::Ident(word), TokenKind::Int);
        return Ok((kind, end));
    }

    if byte.is_ascii_punctuation() {
        return Ok((TokenKind::Punct(byte), start + 1));
    }

    Err(Error::new(line, "unexpected character"))
}

fn find_byte(bytes: &[u8], from: usize, wanted: u8) -> Option<usize> {
    bytes[from..]
        .iter()
        .position(|&byte| byte == wanted || byte == b'\n')
        .map(|offset| from + offset)
        .filter(|&end| bytes[end] == wanted)
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn word_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|&byte| !is_word_byte(byte))
        .map_or(bytes.len(), |offset| start + offset)
}

/// Decimal (`42`) or hexadecimal (`0x1008ff13`) literal; anything else is a word.
fn parse_integer(word: &str) -> Option<u32> {
    if let Some(hex) = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }

    if word.bytes().all(|byte| byte.is_ascii_digit()) {
        return word.parse().ok();
    }

    None
}
