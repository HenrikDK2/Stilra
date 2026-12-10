//! The few JSON shapes greetd speaks: flat objects of strings, `null` and string arrays.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    Null,
    Text(String),
    List(Vec<String>),
}

pub fn quote(text: &str) -> String {
    let mut out = String::from('"');

    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            letter if letter < ' ' => out.push_str(&format!("\\u{:04x}", letter as u32)),
            letter => out.push(letter),
        }
    }

    out.push('"');

    out
}

struct Cursor<'a> {
    rest: &'a str,
}

impl Cursor<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, letter: char) -> Option<()> {
        self.skip();
        self.rest = self.rest.strip_prefix(letter)?;

        Some(())
    }

    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.rest.chars().next()
    }

    fn text(&mut self) -> Option<String> {
        self.eat('"')?;
        let mut out = String::new();
        let mut letters = self.rest.char_indices();

        while let Some((at, letter)) = letters.next() {
            match letter {
                '"' => {
                    self.rest = &self.rest[at + 1..];
                    return Some(out);
                }
                '\\' => match letters.next()?.1 {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let hex: String =
                            letters.by_ref().take(4).map(|(_, digit)| digit).collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    other => out.push(other),
                },
                other => out.push(other),
            }
        }

        None
    }

    fn value(&mut self) -> Option<Json> {
        match self.peek()? {
            'n' => {
                self.rest = self.rest.strip_prefix("null")?;
                Some(Json::Null)
            }
            '[' => {
                self.eat('[')?;
                let mut items = Vec::new();

                while self.peek()? != ']' {
                    items.push(self.text()?);

                    if self.peek()? == ',' {
                        self.eat(',')?;
                    }
                }

                self.eat(']')?;
                Some(Json::List(items))
            }
            _ => self.text().map(Json::Text),
        }
    }
}

/// Parse one object into its fields; `None` when the text is not that shape.
pub fn object(text: &str) -> Option<BTreeMap<String, Json>> {
    let mut cursor = Cursor { rest: text };
    let mut fields = BTreeMap::new();
    cursor.eat('{')?;

    while cursor.peek()? != '}' {
        let key = cursor.text()?;
        cursor.eat(':')?;
        fields.insert(key, cursor.value()?);

        if cursor.peek()? == ',' {
            cursor.eat(',')?;
        }
    }

    Some(fields)
}
