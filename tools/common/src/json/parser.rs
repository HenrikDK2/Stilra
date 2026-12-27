//! Parsing and validation for the JSON value model.

use super::Json;
use crate::Result;

pub(super) struct Parser<'a> {
    bytes: &'a [u8],
    pub(super) at: usize,
}

impl<'a> Parser<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    pub(super) fn error(&self, what: &str) -> String {
        format!("json: {what} at byte {}", self.at)
    }

    pub(super) fn space(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.space();
        let hit = self.bytes.get(self.at) == Some(&byte);
        self.at += usize::from(hit);

        hit
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            return Ok(value);
        }

        Err(self.error("bad literal"))
    }

    pub(super) fn value(&mut self) -> Result<Json> {
        self.space();

        match self.bytes.get(self.at) {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(_) => self.number(),
            None => Err(self.error("unexpected end")),
        }
    }

    fn digits(&mut self) -> Result<()> {
        let start = self.at;
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }

        if self.at == start {
            return Err(self.error("expected a digit"));
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Json> {
        let start = self.at;
        self.at += usize::from(self.bytes.get(self.at) == Some(&b'-'));
        if self.bytes.get(self.at) == Some(&b'0') {
            self.at += 1;
        } else {
            self.digits()?;
        }

        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            self.digits()?;
        }

        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            self.at += usize::from(matches!(self.bytes.get(self.at), Some(b'+' | b'-')));
            self.digits()?;
        }

        let text = std::str::from_utf8(&self.bytes[start..self.at])
            .map_err(|_| self.error("bad number"))?;
        let number = text.parse::<f64>().map_err(|_| self.error("bad number"))?;
        if !number.is_finite() {
            return Err(self.error("number out of range"));
        }
        Ok(Json::Num(number))
    }

    fn array(&mut self) -> Result<Json> {
        self.at += 1;
        let mut items = Vec::new();

        if self.eat(b']') {
            return Ok(Json::Arr(items));
        }

        loop {
            items.push(self.value()?);

            if self.eat(b']') {
                return Ok(Json::Arr(items));
            }

            if !self.eat(b',') {
                return Err(self.error("expected , or ]"));
            }
        }
    }

    fn object(&mut self) -> Result<Json> {
        let mut fields = Vec::new();
        self.fields(|key, value, _| fields.push((key, value)))?;
        Ok(Json::Obj(fields))
    }

    pub(super) fn fields(
        &mut self,
        mut field: impl FnMut(String, Json, std::ops::Range<usize>),
    ) -> Result<()> {
        if !self.eat(b'{') {
            return Err(self.error("expected object"));
        }

        let mut keys = std::collections::HashSet::new();
        if self.eat(b'}') {
            return Ok(());
        }

        loop {
            self.space();
            let key = self.string()?;
            if !keys.insert(key.clone()) {
                return Err(self.error(&format!("duplicate key {key:?}")));
            }
            if !self.eat(b':') {
                return Err(self.error("expected :"));
            }

            self.space();
            let start = self.at;
            let value = self.value()?;
            field(key, value, start..self.at);

            if self.eat(b'}') {
                return Ok(());
            }
            if !self.eat(b',') {
                return Err(self.error("expected , or }"));
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return Err(self.error("expected string"));
        }

        self.at += 1;
        let mut out: Vec<u8> = Vec::new();

        loop {
            let Some(&byte) = self.bytes.get(self.at) else {
                return Err(self.error("unterminated string"));
            };

            self.at += 1;

            match byte {
                b'"' => return String::from_utf8(out).map_err(|_| self.error("bad utf-8")),
                b'\\' => self.escape(&mut out)?,
                0..=0x1f => return Err(self.error("unescaped control character")),
                other => out.push(other),
            }
        }
    }

    fn escape(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let Some(&byte) = self.bytes.get(self.at) else {
            return Err(self.error("bad escape"));
        };

        self.at += 1;

        let plain = match byte {
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'b' => 8,
            b'f' => 12,
            b'u' => return self.unicode(out),
            b'"' | b'\\' | b'/' => byte,
            _ => return Err(self.error("bad escape")),
        };

        out.push(plain);

        Ok(())
    }

    fn hex4(&mut self) -> Result<u32> {
        let digits = self
            .bytes
            .get(self.at..self.at + 4)
            .ok_or_else(|| self.error("bad \\u"))?;
        let text = std::str::from_utf8(digits).map_err(|_| self.error("bad \\u"))?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(self.error("bad \\u"));
        }

        self.at += 4;

        u32::from_str_radix(text, 16).map_err(|_| self.error("bad \\u"))
    }

    fn unicode(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let mut code = self.hex4()?;

        if (0xD800..0xDC00).contains(&code) {
            if !self.bytes[self.at..].starts_with(b"\\u") {
                return Err(self.error("missing low surrogate"));
            }

            self.at += 2;
            let low = self.hex4()?;
            if !(0xDC00..0xE000).contains(&low) {
                return Err(self.error("bad low surrogate"));
            }

            code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
        }

        let character = char::from_u32(code).ok_or_else(|| self.error("bad Unicode scalar"))?;
        out.extend_from_slice(character.to_string().as_bytes());

        Ok(())
    }
}
