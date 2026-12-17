//! Two-space indented JSON with ASCII-only strings, as `json.dumps(value, indent=2)` prints it.

use std::fmt::Write as _;

pub enum Value {
    Num(u64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(&'static str, Value)>),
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
            ' '..='\u{7f}' => out.push(character),
            other => {
                let mut units = [0u16; 2];

                for unit in other.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }

    out.push('"');
}

fn emit(value: &Value, depth: usize, out: &mut String) {
    let inner = "  ".repeat(depth + 1);

    match value {
        Value::Num(number) => out.push_str(&number.to_string()),
        Value::Str(text) => quote(text, out),
        Value::Arr(items) if items.is_empty() => out.push_str("[]"),
        Value::Obj(fields) if fields.is_empty() => out.push_str("{}"),
        Value::Arr(items) => {
            out.push_str("[\n");

            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }

                out.push_str(&inner);
                emit(item, depth + 1, out);
            }

            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push(']');
        }
        Value::Obj(fields) => {
            out.push_str("{\n");

            for (index, (key, item)) in fields.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }

                out.push_str(&inner);
                quote(key, out);
                out.push_str(": ");
                emit(item, depth + 1, out);
            }

            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push('}');
        }
    }
}

pub fn pretty(value: &Value) -> String {
    let mut out = String::new();
    emit(value, 0, &mut out);

    out
}

#[cfg(test)]
mod tests {
    use super::{Value, pretty};

    #[test]
    fn matches_python_indent_two_with_ascii_escapes() {
        let value = Value::Obj(vec![
            ("n", Value::Num(3)),
            ("empty", Value::Arr(vec![])),
            (
                "list",
                Value::Arr(vec![Value::Str("é😀\"".into()), Value::Str("b".into())]),
            ),
        ]);

        assert_eq!(
            pretty(&value),
            "{\n  \"n\": 3,\n  \"empty\": [],\n  \"list\": [\n    \"\\u00e9\\ud83d\\ude00\\\"\",\n    \"b\"\n  ]\n}"
        );
    }
}
