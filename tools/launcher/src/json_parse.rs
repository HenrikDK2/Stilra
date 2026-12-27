//! Strict `json.loads`: UTF-8 text, Python's escapes, later duplicate keys replace earlier ones.

use crate::json::Json;

/// Parse one JSON document; `Err` carries a short reason.
pub fn parse(text: &[u8]) -> Result<Json, String> {
    if std::str::from_utf8(text).is_err() {
        return Err("invalid UTF-8".into());
    }
    let mut parser = Parser { text, at: 0 };
    parser.space();
    let value = parser.value(0)?;
    parser.space();
    if parser.at != text.len() {
        return Err(format!("extra data at {}", parser.at));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at {}", self.at))
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &[u8], value: Json) -> Result<Json, String> {
        if self.text[self.at..].starts_with(word) {
            self.at += word.len();
            return Ok(value);
        }
        self.fail("expected value")
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 512 {
            return self.fail("nesting too deep");
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'n') => self.word(b"null", Json::Null),
            Some(b't') => self.word(b"true", Json::Bool(true)),
            Some(b'f') => self.word(b"false", Json::Bool(false)),
            Some(b'N') => self.word(b"NaN", Json::Float("NaN".into())),
            Some(b'I') => self.word(b"Infinity", Json::Float("Infinity".into())),
            Some(b'-') if self.text[self.at..].starts_with(b"-Infinity") => {
                self.word(b"-Infinity", Json::Float("-Infinity".into()))
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.fail("expected value"),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        if self.peek() == Some(b'0') {
            self.at += 1;
        } else if self.digits() == 0 {
            return self.fail("expected digits");
        }
        let mut integer = true;
        if self.peek() == Some(b'.') && self.text.get(self.at + 1).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
            self.digits();
            integer = false;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                self.at = mark;
            } else {
                integer = false;
            }
        }
        let text = String::from_utf8_lossy(&self.text[start..self.at]).into_owned();
        if !integer {
            return Ok(Json::Float(text));
        }
        text.parse().map(Json::Int).or(Ok(Json::Float(text)))
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.at..self.at + 4).unwrap_or_default();
        let text = std::str::from_utf8(digits).unwrap_or_default();
        if text.len() != 4 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return self.fail("invalid \\uXXXX escape");
        }
        self.at += 4;
        u32::from_str_radix(text, 16).map_err(|error| error.to_string())
    }

    fn unicode(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        let mut unit = self.hex4()?;
        if (0xD800..0xDC00).contains(&unit) && self.text[self.at..].starts_with(b"\\u") {
            let mark = self.at;
            self.at += 2;
            let low = self.hex4()?;
            if (0xDC00..0xE000).contains(&low) {
                unit = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
            } else {
                self.at = mark;
            }
        }
        if let Some(character) = char::from_u32(unit) {
            let mut buffer = [0; 4];
            out.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
            return Ok(());
        }
        // Lone low surrogates from surrogateescape stand for one undecodable byte.
        match u8::try_from(unit.wrapping_sub(0xDC00)) {
            Ok(byte) if byte >= 0x80 && (0xDC80..0xDD00).contains(&unit) => {
                out.push(byte);
                Ok(())
            }
            _ => self.fail("unsupported lone surrogate"),
        }
    }

    fn string(&mut self) -> Result<Vec<u8>, String> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let Some(byte) = self.peek() else {
                return self.fail("unterminated string");
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(kind) = self.peek() else {
                        return self.fail("unterminated string");
                    };
                    self.at += 1;
                    match kind {
                        b'"' | b'\\' | b'/' => out.push(kind),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => self.unicode(&mut out)?,
                        _ => return self.fail("invalid escape"),
                    }
                }
                0..0x20 => return self.fail("invalid control character"),
                _ => out.push(byte),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.space();
            items.push(self.value(depth + 1)?);
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return self.fail("expected ',' or ']'"),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut fields: Vec<(Vec<u8>, Json)> = Vec::new();
        let mut positions = std::collections::HashMap::<Vec<u8>, usize>::new();
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Obj(fields));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return self.fail("expected property name");
            }
            let key = self.string()?;
            self.space();
            if self.peek() != Some(b':') {
                return self.fail("expected ':'");
            }
            self.at += 1;
            self.space();
            let item = self.value(depth + 1)?;
            if let Some(&slot) = positions.get(&key) {
                fields[slot].1 = item;
            } else {
                positions.insert(key.clone(), fields.len());
                fields.push((key, item));
            }

            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Obj(fields));
                }
                _ => return self.fail("expected ',' or '}'"),
            }
        }
    }
}
