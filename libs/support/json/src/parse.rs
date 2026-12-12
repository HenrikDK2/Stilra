//! JSON text to [`Value`], accepting what Python's `json.loads` accepts (`NaN`, `Infinity`).

use super::value::{Dict, Value};
use std::fmt;

#[derive(Debug)]
pub struct ParseError {
    pub offset: usize,
    pub what: &'static str,
}

impl fmt::Display for ParseError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "invalid JSON at byte {}: {}", self.offset, self.what)
    }
}

impl std::error::Error for ParseError {}

impl From<ParseError> for std::io::Error {
    fn from(error: ParseError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidData, error)
    }
}

/// Parse one JSON document.
pub fn parse(text: &[u8]) -> Result<Value, ParseError> {
    let mut parser = Parser {
        text,
        at: 0,
        depth: 0,
    };
    let value = parser.value()?;
    parser.space();

    if parser.at != text.len() {
        return Err(parser.error("trailing data"));
    }

    Ok(value)
}

/// Parse JSON Lines, skipping blank lines (Python `[json.loads(l) for l in f if l.strip()]`).
pub fn parse_lines(text: &[u8]) -> Result<Vec<Value>, ParseError> {
    text.split(|&byte| byte == b'\n')
        .filter(|line| line.iter().any(|byte| !byte.is_ascii_whitespace()))
        .map(parse)
        .collect()
}

pub(super) struct Parser<'a> {
    pub(super) text: &'a [u8],
    pub(super) at: usize,
    pub(super) depth: usize,
}

/// Objects at most this large deduplicate keys on insert (Python keeps the last value at the
/// first position); larger ones append, as no producer repeats keys there.
const DEDUP_LIMIT: usize = 64;
/// Maximum container nesting depth before rejecting input to prevent stack overflow.
const MAX_DEPTH: usize = 128;

impl Parser<'_> {
    pub(super) fn error(&self, what: &'static str) -> ParseError {
        ParseError {
            offset: self.at,
            what,
        }
    }

    pub(super) fn space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.text.get(self.at) {
            self.at += 1;
        }
    }

    fn literal(&mut self, word: &[u8], value: Value) -> Result<Value, ParseError> {
        if self.text[self.at..].starts_with(word) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("unknown literal"))
        }
    }

    pub(super) fn value(&mut self) -> Result<Value, ParseError> {
        self.space();

        match self.text.get(self.at) {
            Some(b'{') => self.object(),
            Some(b'[') => self.list(),
            Some(b'"') => self.string().map(Value::Str),
            Some(b't') => self.literal(b"true", Value::Bool(true)),
            Some(b'f') => self.literal(b"false", Value::Bool(false)),
            Some(b'n') => self.literal(b"null", Value::Null),
            Some(b'N') => self.literal(b"NaN", Value::Float(f64::NAN)),
            Some(b'I') => self.literal(b"Infinity", Value::Float(f64::INFINITY)),
            Some(b'-') if self.text[self.at..].starts_with(b"-Infinity") => {
                self.literal(b"-Infinity", Value::Float(f64::NEG_INFINITY))
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end")),
        }
    }

    fn enter(&mut self) -> Result<(), ParseError> {
        if self.depth >= MAX_DEPTH {
            return Err(self.error("nesting too deep"));
        }

        self.depth += 1;
        Ok(())
    }

    fn object(&mut self) -> Result<Value, ParseError> {
        self.enter()?;
        let result = self.object_body();
        self.depth -= 1;
        result
    }

    fn object_body(&mut self) -> Result<Value, ParseError> {
        self.at += 1;
        let mut dict = Dict::new();
        self.space();

        if self.text.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Ok(Value::Dict(dict));
        }

        loop {
            self.space();

            if self.text.get(self.at) != Some(&b'"') {
                return Err(self.error("expected a key"));
            }

            let key = self.string()?;
            self.space();

            if self.text.get(self.at) != Some(&b':') {
                return Err(self.error("expected ':'"));
            }

            self.at += 1;
            let value = self.value()?;

            let key = crate::Key::interned(&key);

            if dict.len() < DEDUP_LIMIT {
                dict.insert(key, value);
            } else {
                dict.push_unique(key, value);
            }

            self.space();

            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    dict.shrink_to_fit();
                    return Ok(Value::Dict(dict));
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn list(&mut self) -> Result<Value, ParseError> {
        self.enter()?;
        let result = self.list_body();
        self.depth -= 1;
        result
    }

    fn list_body(&mut self) -> Result<Value, ParseError> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();

        if self.text.get(self.at) == Some(&b']') {
            self.at += 1;
            return Ok(Value::List(items));
        }

        loop {
            items.push(self.value()?);
            self.space();

            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    items.shrink_to_fit();
                    return Ok(Value::List(items));
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
    }

    fn number(&mut self) -> Result<Value, ParseError> {
        let start = self.at;
        let mut float = false;

        while let Some(&byte) = self.text.get(self.at) {
            match byte {
                b'0'..=b'9' | b'-' | b'+' => {}
                b'.' | b'e' | b'E' => float = true,
                _ => break,
            }

            self.at += 1;
        }

        let digits =
            std::str::from_utf8(&self.text[start..self.at]).map_err(|_| self.error("number"))?;

        if !float {
            if let Ok(number) = digits.parse::<i64>() {
                return Ok(Value::Int(number));
            }

            if let Ok(number) = digits.parse::<i128>() {
                return Ok(Value::Big(number));
            }
        }

        digits
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| self.error("invalid number"))
    }

    fn hex4(&mut self) -> Result<u32, ParseError> {
        let digits = self
            .text
            .get(self.at..self.at + 4)
            .ok_or_else(|| self.error("short \\u escape"))?;
        let text = std::str::from_utf8(digits).map_err(|_| self.error("bad \\u escape"))?;
        let code = u32::from_str_radix(text, 16).map_err(|_| self.error("bad \\u escape"))?;
        self.at += 4;

        Ok(code)
    }

    fn escape(&mut self, out: &mut String) -> Result<(), ParseError> {
        let byte = *self
            .text
            .get(self.at)
            .ok_or_else(|| self.error("unterminated escape"))?;
        self.at += 1;

        let char = match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4()?;

                if (0xd800..0xdc00).contains(&high) && self.text[self.at..].starts_with(b"\\u") {
                    let save = self.at;
                    self.at += 2;
                    let low = self.hex4()?;

                    if (0xdc00..0xe000).contains(&low) {
                        let code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                        char::from_u32(code).unwrap_or('\u{fffd}')
                    } else {
                        self.at = save;
                        '\u{fffd}'
                    }
                } else {
                    char::from_u32(high).unwrap_or('\u{fffd}')
                }
            }
            _ => return Err(self.error("unknown escape")),
        };

        out.push(char);

        Ok(())
    }

    pub(super) fn string(&mut self) -> Result<String, ParseError> {
        self.at += 1;
        let mut out = String::new();

        loop {
            let start = self.at;

            while let Some(&byte) = self.text.get(self.at) {
                if byte == b'"' || byte == b'\\' {
                    break;
                }

                self.at += 1;
            }

            let run = &self.text[start..self.at];
            out.push_str(&String::from_utf8_lossy(run));

            match self.text.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    self.escape(&mut out)?;
                }
                _ => return Err(self.error("unterminated string")),
            }
        }
    }
}
