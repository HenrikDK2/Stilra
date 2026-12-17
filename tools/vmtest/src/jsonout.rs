//! JSON output with Python `json.dumps` formatting (ASCII only, 64-bit integers, key order kept).

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Str(text.to_string())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::Str(text)
    }
}

impl From<bool> for Value {
    fn from(flag: bool) -> Self {
        Value::Bool(flag)
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Value::Int(number)
    }
}

impl From<usize> for Value {
    fn from(number: usize) -> Self {
        Value::Int(i64::try_from(number).unwrap_or(i64::MAX))
    }
}

impl Value {
    pub fn obj<const N: usize>(fields: [(&str, Value); N]) -> Value {
        Value::Obj(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    /// Member of an object.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Obj(fields) => fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Append a member (or replace the existing one in place, as a Python dict does).
    pub fn set(&mut self, key: &str, value: Value) {
        if let Value::Obj(fields) = self {
            match fields.iter_mut().find(|(name, _)| name == key) {
                Some(slot) => slot.1 = value,
                None => fields.push((key.to_string(), value)),
            }
        }
    }

    /// `json.dumps(value, indent=2)`.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.emit(&mut out, Some(0));

        out
    }

    /// `json.dumps(value)`: items joined by ", ", keys by ": ".
    pub fn compact(&self) -> String {
        let mut out = String::new();
        self.emit(&mut out, None);

        out
    }

    fn emit(&self, out: &mut String, depth: Option<usize>) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Int(number) => out.push_str(&number.to_string()),
            Value::Float(number) => {
                let _ = std::fmt::Write::write_fmt(out, format_args!("{number:?}"));
            }
            Value::Str(text) => quote(text, out),
            Value::Arr(items) => seq(out, depth, ('[', ']'), items.len(), |out, index, inner| {
                items[index].emit(out, inner);
            }),
            Value::Obj(fields) => seq(out, depth, ('{', '}'), fields.len(), |out, index, inner| {
                quote(&fields[index].0, out);
                out.push_str(": ");
                fields[index].1.emit(out, inner);
            }),
        }
    }
}

fn seq(
    out: &mut String,
    depth: Option<usize>,
    (open, close): (char, char),
    count: usize,
    mut item: impl FnMut(&mut String, usize, Option<usize>),
) {
    out.push(open);

    if count > 0 {
        let inner = depth.map(|level| level + 1);

        for index in 0..count {
            match inner {
                Some(level) => {
                    out.push_str(if index == 0 { "\n" } else { ",\n" });
                    out.push_str(&"  ".repeat(level));
                }
                None if index > 0 => out.push_str(", "),
                None => {}
            }

            item(out, index, inner);
        }

        if let Some(level) = depth {
            out.push('\n');
            out.push_str(&"  ".repeat(level));
        }
    }

    out.push(close);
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
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut units = [0u16; 2];

                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
            c => out.push(c),
        }
    }

    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::Value;

    #[test]
    fn matches_python_dumps() {
        let value = Value::obj([
            ("a", Value::Arr(vec![])),
            ("b", Value::obj([("c", Value::Int(1))])),
            ("d", "é\u{7f}\n😀".into()),
        ]);

        assert_eq!(
            value.pretty(),
            "{\n  \"a\": [],\n  \"b\": {\n    \"c\": 1\n  },\n  \"d\": \"\\u00e9\\u007f\\n\\ud83d\\ude00\"\n}"
        );
        assert_eq!(
            value.compact(),
            "{\"a\": [], \"b\": {\"c\": 1}, \"d\": \"\\u00e9\\u007f\\n\\ud83d\\ude00\"}"
        );
    }
}
