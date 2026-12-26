//! Minimal JSON: parse, navigate, write. Objects keep their key order.

mod parser;

use super::Result;
use parser::Parser;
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
        let mut parser = Parser::new(text);

        let value = parser.value()?;
        parser.space();

        if parser.at != text.len() {
            return Err(parser.error("trailing data"));
        }

        Ok(value)
    }

    /// Top-level object fields paired with their original value spelling.
    pub fn object_fields(text: &str) -> Result<Vec<(String, Json, &str)>> {
        let mut parser = Parser::new(text);
        parser.space();
        let mut fields = Vec::new();
        parser.fields(|key, value, range| fields.push((key, value, &text[range])))?;
        parser.space();
        if parser.at != text.len() {
            return Err(parser.error("trailing data"));
        }
        Ok(fields)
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
    fn rejects_ambiguous_and_non_json_values() {
        for text in [
            r#"{"a":1,"\u0061":2}"#,
            "+1",
            "01",
            ".5",
            "1e999",
            r#""\x""#,
            r#""\ud800""#,
            r#""\ud800\u0000""#,
            "\"a\tb\"",
        ] {
            assert!(Json::parse(text).is_err(), "{text:?}");
        }

        assert_eq!(
            Json::parse(r#""\ud83d\ude00""#).unwrap().as_str(),
            Some("😀")
        );
    }

    #[test]
    fn rejects_trailing_data_and_truncation() {
        assert!(Json::parse("{} x").is_err());
        assert!(Json::parse("[1,").is_err());
    }
}
