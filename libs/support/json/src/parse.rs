//! JSON text to [`Value`], accepting what Python's `json.loads` accepts (`NaN`, `Infinity`) and
//! nothing looser. Limits: nesting depth [`MAX_DEPTH`]; number tokens 64 bytes. Duplicate object
//! keys: the last value wins and keeps the first position, at every object size. Strings must be
//! valid UTF-8 without raw control characters or unpaired surrogate escapes; see `scan`.

use super::value::{Dict, Value};
use crate::Key;
use std::{collections::HashMap, fmt};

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

/// Objects up to this size find duplicate keys by scanning; larger ones use a hash index.
const DEDUP_LIMIT: usize = 64;
/// Maximum container nesting depth before rejecting input to prevent stack overflow.
pub const MAX_DEPTH: usize = 128;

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
        let mut index: HashMap<Key, usize> = HashMap::new();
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

            let key = Key::interned(&key);

            if dict.len() < DEDUP_LIMIT {
                dict.insert(key, value);
            } else {
                if index.is_empty() {
                    index.extend(
                        dict.iter()
                            .enumerate()
                            .map(|(at, (key, _))| (key.clone(), at)),
                    );
                }

                match index.get(&key) {
                    Some(&at) => dict.set_at(at, value),
                    None => {
                        index.insert(key.clone(), dict.len());
                        dict.push_unique(key, value);
                    }
                }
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
}
