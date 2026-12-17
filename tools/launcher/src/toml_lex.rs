//! TOML 1.0 scalars: strings, integers and booleans. Floats, dates and times are rejected so a
//! configuration the launcher cannot read exactly never gets a fast path.

use crate::json::Json;

pub type Fail = String;

pub struct Lexer<'a> {
    pub text: &'a [u8],
    pub at: usize,
}

/// ASCII control characters other than tab; `newline` additionally permits '\n'.
fn illegal(byte: u8, newline: bool) -> bool {
    (byte < 0x20 && byte != b'\t' && !(newline && byte == b'\n')) || byte == 0x7F
}

impl Lexer<'_> {
    pub fn fail<T>(&self, what: &str) -> Result<T, Fail> {
        let line = self.text[..self.at.min(self.text.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        Err(format!("{what} (at line {})", line + 1))
    }

    pub fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    pub fn starts(&self, prefix: &[u8]) -> bool {
        self.text[self.at.min(self.text.len())..].starts_with(prefix)
    }

    pub fn spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    /// Optional comment, then a newline or the end of input.
    pub fn line_end(&mut self) -> Result<(), Fail> {
        self.spaces();
        if self.peek() == Some(b'#') {
            self.at += 1;
            while let Some(byte) = self.peek().filter(|byte| *byte != b'\n') {
                if illegal(byte, false) {
                    return self.fail("illegal character in comment");
                }
                self.at += 1;
            }
        }
        match self.peek() {
            None => Ok(()),
            Some(b'\n') => {
                self.at += 1;
                Ok(())
            }
            _ => self.fail("expected newline"),
        }
    }

    /// Whitespace, newlines and comments inside arrays.
    pub fn blank(&mut self) -> Result<(), Fail> {
        loop {
            self.spaces();
            match self.peek() {
                Some(b'#' | b'\n') => self.line_end()?,
                _ => return Ok(()),
            }
        }
    }

    pub fn key_part(&mut self) -> Result<Vec<u8>, Fail> {
        match self.peek() {
            Some(b'"') if !self.starts(b"\"\"\"") => self.basic(),
            Some(b'\'') if !self.starts(b"'''") => self.literal(),
            _ => {
                let start = self.at;
                while self
                    .peek()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                {
                    self.at += 1;
                }
                if start == self.at {
                    return self.fail("invalid key");
                }
                Ok(self.text[start..self.at].to_vec())
            }
        }
    }

    /// A dotted key: `a . "b" . c`.
    pub fn key(&mut self) -> Result<Vec<Vec<u8>>, Fail> {
        let mut parts = vec![self.key_part()?];
        loop {
            self.spaces();
            if self.peek() != Some(b'.') {
                return Ok(parts);
            }
            self.at += 1;
            self.spaces();
            parts.push(self.key_part()?);
        }
    }

    fn escape(&mut self, out: &mut Vec<u8>, multiline: bool) -> Result<(), Fail> {
        self.at += 1;
        let Some(kind) = self.peek() else {
            return self.fail("unterminated string");
        };
        self.at += 1;
        let simple = match kind {
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'f' => 12,
            b'r' => b'\r',
            b'"' => b'"',
            b'\\' => b'\\',
            b'u' | b'U' => return self.unicode(out, if kind == b'u' { 4 } else { 8 }),
            b' ' | b'\t' | b'\n' if multiline => {
                self.spaces();
                if kind != b'\n' && self.peek() != Some(b'\n') {
                    return self.fail("unescaped '\\' in a string");
                }
                while matches!(self.peek(), Some(b' ' | b'\t' | b'\n')) {
                    self.at += 1;
                }
                return Ok(());
            }
            _ => return self.fail("unescaped '\\' in a string"),
        };
        out.push(simple);
        Ok(())
    }

    fn unicode(&mut self, out: &mut Vec<u8>, count: usize) -> Result<(), Fail> {
        let digits = self.text.get(self.at..self.at + count).unwrap_or_default();
        if digits.len() != count || !digits.iter().all(u8::is_ascii_hexdigit) {
            return self.fail("invalid unicode escape");
        }
        self.at += count;
        let value = std::str::from_utf8(digits)
            .ok()
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        let Some(character) = value else {
            return self.fail("escaped character is not a Unicode scalar value");
        };
        out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        Ok(())
    }

    /// Basic or multi-line basic string; the cursor is on the opening quote.
    pub fn basic(&mut self) -> Result<Vec<u8>, Fail> {
        let multiline = self.starts(b"\"\"\"");
        self.open(multiline);
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => return self.fail("unterminated string"),
                Some(b'\\') => self.escape(&mut out, multiline)?,
                Some(b'"') if self.close(b'"', multiline, &mut out) => return Ok(out),
                Some(byte) if illegal(byte, multiline) => {
                    return self.fail("illegal character in string");
                }
                Some(byte) => {
                    out.push(byte);
                    self.at += 1;
                }
            }
        }
    }

    /// Literal or multi-line literal string; the cursor is on the opening quote.
    pub fn literal(&mut self) -> Result<Vec<u8>, Fail> {
        let multiline = self.starts(b"'''");
        self.open(multiline);
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => return self.fail("unterminated string"),
                Some(b'\'') if self.close(b'\'', multiline, &mut out) => return Ok(out),
                Some(byte) if illegal(byte, multiline) => {
                    return self.fail("illegal character in string");
                }
                Some(byte) => {
                    out.push(byte);
                    self.at += 1;
                }
            }
        }
    }

    fn open(&mut self, multiline: bool) {
        self.at += if multiline { 3 } else { 1 };
        if multiline && self.peek() == Some(b'\n') {
            self.at += 1;
        }
    }

    /// At a quote: true when it closes the string (up to two extra quotes belong to it).
    fn close(&mut self, quote: u8, multiline: bool, out: &mut Vec<u8>) -> bool {
        if !multiline {
            self.at += 1;
            return true;
        }
        if !self.starts(&[quote; 3]) {
            out.push(quote);
            self.at += 1;
            return false;
        }
        self.at += 3;
        for _ in 0..2 {
            if self.peek() == Some(quote) {
                out.push(quote);
                self.at += 1;
            }
        }
        true
    }

    /// Integer or boolean; floats, infinities, NaN, dates and times are unsupported.
    pub fn scalar(&mut self) -> Result<Json, Fail> {
        let start = self.at;
        while self.peek().is_some_and(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-' | b'.' | b':')
        }) {
            self.at += 1;
        }
        let word = &self.text[start..self.at];
        match word {
            b"true" => return Ok(Json::Bool(true)),
            b"false" => return Ok(Json::Bool(false)),
            _ => {}
        }
        match integer(word) {
            Some(value) => Ok(Json::Int(value)),
            None => self.fail("unsupported or invalid value"),
        }
    }
}

/// TOML integer grammar: decimal with optional sign, or unsigned 0x/0o/0b; single underscores
/// only between digits; no leading zeros. Values outside i64 are rejected.
pub fn integer(word: &[u8]) -> Option<i128> {
    let (radix, body, negative) = match word {
        [b'0', b'x', rest @ ..] => (16, rest, false),
        [b'0', b'o', rest @ ..] => (8, rest, false),
        [b'0', b'b', rest @ ..] => (2, rest, false),
        [b'-', rest @ ..] => (10, rest, true),
        [b'+', rest @ ..] => (10, rest, false),
        _ => (10, word, false),
    };
    let valid_digit = |byte: &u8| char::from(*byte).is_digit(radix);
    if body.is_empty() || !valid_digit(&body[0]) || !valid_digit(&body[body.len() - 1]) {
        return None;
    }
    if radix == 10 && body.len() > 1 && body[0] == b'0' {
        return None;
    }
    if body
        .windows(2)
        .any(|pair| pair[0] == b'_' && pair[1] == b'_')
    {
        return None;
    }
    if !body.iter().all(|byte| *byte == b'_' || valid_digit(byte)) {
        return None;
    }
    let digits: String = body
        .iter()
        .filter(|byte| **byte != b'_')
        .map(|byte| char::from(*byte))
        .collect();
    let magnitude = i128::from_str_radix(&digits, radix).ok()?;
    let value = if negative { -magnitude } else { magnitude };
    (i128::from(i64::MIN)..=i128::from(i64::MAX))
        .contains(&value)
        .then_some(value)
}
