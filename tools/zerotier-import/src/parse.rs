//! Recursive-descent parser behind `Json::parse`; numbers and strings live in `scalar`.

use crate::json::Json;

const MAX_DEPTH: usize = 990;

pub struct Parser<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl Parser<'_> {
    pub fn space(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.space();
        let hit = self.bytes.get(self.at) == Some(&byte);
        self.at += usize::from(hit);

        hit
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            return Ok(value);
        }

        Err("bad literal".into())
    }

    pub fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err("too deep".into());
        }

        self.space();

        match self.bytes.get(self.at) {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'N') => self.word("NaN", Json::Float(f64::NAN)),
            Some(b'I') => self.word("Infinity", Json::Float(f64::INFINITY)),
            Some(b'-') if self.bytes[self.at..].starts_with(b"-Infinity") => {
                self.word("-Infinity", Json::Float(f64::NEG_INFINITY))
            }
            Some(_) => self.number(),
            None => Err("unexpected end".into()),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut items = Vec::new();

        if self.eat(b']') {
            return Ok(Json::Arr(items));
        }

        loop {
            items.push(self.value(depth + 1)?);

            if self.eat(b']') {
                return Ok(Json::Arr(items));
            }

            if !self.eat(b',') {
                return Err("expected , or ]".into());
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut fields = Vec::new();

        if self.eat(b'}') {
            return Ok(Json::Obj(fields));
        }

        loop {
            self.space();
            let key = self.string()?;

            if !self.eat(b':') {
                return Err("expected :".into());
            }

            fields.push((key, self.value(depth + 1)?));

            if self.eat(b'}') {
                return Ok(Json::Obj(fields));
            }

            if !self.eat(b',') {
                return Err("expected , or }".into());
            }
        }
    }
}
