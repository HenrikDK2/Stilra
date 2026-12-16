//! Minimal JSON: parse, navigate, write. Objects keep their key order.

use super::Result;
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

static NULL: Json = Json::Null;

impl Json {
    pub fn parse(text: &str) -> Result<Json> {
        let mut parser = Parser {
            bytes: text.as_bytes(),
            at: 0,
        };

        let value = parser.value()?;
        parser.space();

        if parser.at != parser.bytes.len() {
            return Err(parser.error("trailing data"));
        }

        Ok(value)
    }

    /// Member of an object; `Null` when absent or not an object.
    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(fields) => fields
                .iter()
                .find(|(k, _)| k == key)
                .map_or(&NULL, |(_, v)| v),
            _ => &NULL,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(number) => Some(*number),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    /// Elements of an array; empty for anything else.
    pub fn items(&self) -> &[Json] {
        match self {
            Json::Arr(items) => items,
            _ => &[],
        }
    }

    /// Members of an object; empty for anything else.
    pub fn fields(&self) -> &[(String, Json)] {
        match self {
            Json::Obj(fields) => fields,
            _ => &[],
        }
    }

    /// Compact text.
    pub fn write(&self) -> String {
        let mut out = String::new();
        self.emit(&mut out);

        out
    }

    fn emit(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Json::Num(number) => out.push_str(&number.to_string()),
            Json::Str(text) => quote(text, out),
            Json::Arr(items) => {
                out.push('[');
                join(
                    items.iter().map(|item| |out: &mut String| item.emit(out)),
                    out,
                );
                out.push(']');
            }
            Json::Obj(fields) => {
                out.push('{');
                join(
                    fields.iter().map(|(key, value)| {
                        move |out: &mut String| {
                            quote(key, out);
                            out.push(':');
                            value.emit(out);
                        }
                    }),
                    out,
                );
                out.push('}');
            }
        }
    }
}

fn join<F: FnOnce(&mut String)>(parts: impl Iterator<Item = F>, out: &mut String) {
    for (index, part) in parts.enumerate() {
        if index > 0 {
            out.push(',');
        }

        part(out);
    }
}

fn quote(text: &str, out: &mut String) {
    out.push('"');

    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }

    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn error(&self, what: &str) -> String {
        format!("json: {what} at byte {}", self.at)
    }

    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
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

    fn value(&mut self) -> Result<Json> {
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

    fn number(&mut self) -> Result<Json> {
        let start = self.at;

        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b"+-.eE0123456789".contains(b))
        {
            self.at += 1;
        }

        let text = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or("");

        text.parse()
            .map(Json::Num)
            .map_err(|_| self.error("bad number"))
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
        self.at += 1;
        let mut fields = Vec::new();

        if self.eat(b'}') {
            return Ok(Json::Obj(fields));
        }

        loop {
            self.space();
            let key = self.string()?;

            if !self.eat(b':') {
                return Err(self.error("expected :"));
            }

            fields.push((key, self.value()?));

            if self.eat(b'}') {
                return Ok(Json::Obj(fields));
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
            other => other,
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
        self.at += 4;

        u32::from_str_radix(text, 16).map_err(|_| self.error("bad \\u"))
    }

    fn unicode(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let mut code = self.hex4()?;

        if (0xD800..0xDC00).contains(&code) && self.bytes[self.at..].starts_with(b"\\u") {
            self.at += 2;
            let low = self.hex4()?;
            code = 0x10000 + ((code - 0xD800) << 10) + low.wrapping_sub(0xDC00);
        }

        let character = char::from_u32(code).unwrap_or('\u{fffd}');
        out.extend_from_slice(character.to_string().as_bytes());

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn control_characters_use_lowercase_unicode_escapes() {
        assert_eq!(
            Json::Str("a\u{1}\u{1f}\"".into()).write(),
            r#""a\u0001\u001f\"""#
        );
    }

    #[test]
    fn round_trips_nested_values_and_escapes() {
        let text = r#"{"a":[1,true,null,"x\n\"yé😀"],"b":{"c":-2.5}}"#;
        let json = Json::parse(text).unwrap();

        assert_eq!(json.get("b").get("c").as_f64(), Some(-2.5));
        assert_eq!(json.get("a").items()[3].as_str(), Some("x\n\"yé😀"));
        assert_eq!(Json::parse(&json.write()).unwrap(), json);
    }

    #[test]
    fn rejects_trailing_data_and_truncation() {
        assert!(Json::parse("{} x").is_err());
        assert!(Json::parse("[1,").is_err());
    }
}
