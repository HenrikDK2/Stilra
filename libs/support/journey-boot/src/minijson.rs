//! A small JSON reader for the profiler reports the tier-2 cases check (the workspace has no
//! general JSON crate). Numbers are `f64`; `\u` escapes outside ASCII become `?`.

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

pub fn parse(text: &str) -> Option<Json> {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: 0,
    };

    let value = reader.value()?;
    reader.space();

    (reader.at == reader.bytes.len()).then_some(value)
}

impl Json {
    /// `a.b.0` walks object keys and array indexes; `None` when any step is missing.
    pub fn path(&self, path: &str) -> Option<&Json> {
        path.split('.').try_fold(self, |node, key| match node {
            Self::Obj(fields) => fields.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            Self::Arr(items) => items.get(key.parse::<usize>().ok()?),
            _ => None,
        })
    }

    pub fn num(&self, path: &str) -> Option<f64> {
        match self.path(path)? {
            Self::Num(number) => Some(*number),
            _ => None,
        }
    }

    pub fn text(&self, path: &str) -> Option<&str> {
        match self.path(path)? {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn items(&self, path: &str) -> &[Json] {
        match self.path(path) {
            Some(Self::Arr(items)) => items,
            _ => &[],
        }
    }

    pub fn is_empty(&self, path: &str) -> bool {
        match self.path(path) {
            None | Some(Self::Null) => true,
            Some(Self::Arr(items)) => items.is_empty(),
            Some(Self::Obj(fields)) => fields.is_empty(),
            Some(Self::Str(text)) => text.is_empty(),
            Some(Self::Num(number)) => *number == 0.0,
            Some(Self::Bool(flag)) => !flag,
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        self.space();
        (self.bytes.get(self.at) == Some(&byte)).then(|| self.at += 1)
    }

    fn word(&mut self, word: &str, value: Json) -> Option<Json> {
        self.bytes[self.at..].starts_with(word.as_bytes()).then(|| {
            self.at += word.len();
            value
        })
    }

    fn value(&mut self) -> Option<Json> {
        self.space();

        match *self.bytes.get(self.at)? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Str),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;

        while self
            .bytes
            .get(self.at)
            .is_some_and(|byte| matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
        {
            self.at += 1;
        }

        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()?
            .parse()
            .ok()
            .map(Json::Num)
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = Vec::new();

        loop {
            let byte = *self.bytes.get(self.at)?;
            self.at += 1;

            match byte {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let escape = *self.bytes.get(self.at)?;
                    self.at += 1;
                    out.push(match escape {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        b'b' => 8,
                        b'f' => 12,
                        b'u' => {
                            let hex =
                                std::str::from_utf8(self.bytes.get(self.at..self.at + 4)?).ok()?;
                            self.at += 4;
                            u8::from_str_radix(hex, 16)
                                .ok()
                                .filter(u8::is_ascii)
                                .unwrap_or(b'?')
                        }
                        other => other,
                    });
                }
                other => out.push(other),
            }
        }
    }

    fn array(&mut self) -> Option<Json> {
        self.eat(b'[')?;
        let mut items = Vec::new();

        if self.eat(b']').is_some() {
            return Some(Json::Arr(items));
        }

        loop {
            items.push(self.value()?);

            if self.eat(b',').is_none() {
                self.eat(b']')?;

                return Some(Json::Arr(items));
            }
        }
    }

    fn object(&mut self) -> Option<Json> {
        self.eat(b'{')?;
        let mut fields = Vec::new();

        if self.eat(b'}').is_some() {
            return Some(Json::Obj(fields));
        }

        loop {
            self.space();
            let key = self.string()?;
            self.eat(b':')?;
            fields.push((key, self.value()?));

            if self.eat(b',').is_none() {
                self.eat(b'}')?;

                return Some(Json::Obj(fields));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Risk: a misread report field turns a failing profile check into a pass.
    #[test]
    fn walks_nested_paths() {
        let json = parse(r#"{"a":{"b":[1,{"c":"x\ny"}]},"e":[],"n":-2.5e1,"t":true}"#).unwrap();

        assert_eq!(json.num("a.b.0"), Some(1.0));
        assert_eq!(json.text("a.b.1.c"), Some("x\ny"));
        assert_eq!(json.num("n"), Some(-25.0));
        assert!(json.is_empty("e") && json.is_empty("missing") && !json.is_empty("t"));
        assert_eq!(parse("{"), None);
    }
}
