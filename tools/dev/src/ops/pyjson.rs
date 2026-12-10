//! JSON text identical to Python's `json.dumps` (ASCII escapes, `, `/`: ` separators), plus small
//! mutation helpers: the lead state files stay byte-compatible with the Python tools' output.

use crate::common::json::Json;

pub fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

pub fn strings(values: &[String]) -> Json {
    Json::Arr(values.iter().map(|value| text(value)).collect())
}

pub fn int(value: i64) -> Json {
    #[expect(
        clippy::cast_precision_loss,
        reason = "timestamps and counts are small"
    )]
    Json::Num(value as f64)
}

/// Member of an object, `None` when absent.
pub fn member<'a>(object: &'a Json, key: &str) -> Option<&'a Json> {
    object
        .fields()
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// Set a member, keeping its position when it exists (Python dict semantics).
pub fn set(object: &mut Json, key: &str, value: Json) {
    if let Json::Obj(fields) = object {
        match fields.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => fields.push((key.to_string(), value)),
        }
    }
}

pub fn text_of(value: &Json) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// `json.dumps(value, indent=indent, sort_keys=sort)`; `indent` `None` is the one-line form.
pub fn dumps(value: &Json, indent: Option<usize>, sort: bool) -> String {
    let mut out = String::new();
    emit(value, indent, sort, 0, &mut out);

    out
}

fn emit(value: &Json, indent: Option<usize>, sort: bool, depth: usize, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Json::Num(number) => out.push_str(&number_text(*number)),
        Json::Str(string) => quote(string, out),
        Json::Arr(items) if items.is_empty() => out.push_str("[]"),
        Json::Obj(fields) if fields.is_empty() => out.push_str("{}"),
        Json::Arr(items) => {
            out.push('[');
            let rows: Vec<_> = items.iter().map(|item| (None, item)).collect();
            rows_text(&rows, indent, sort, depth, out);
            out.push(']');
        }
        Json::Obj(fields) => {
            let mut rows: Vec<_> = fields.iter().map(|(k, v)| (Some(k.as_str()), v)).collect();

            if sort {
                rows.sort_by(|a, b| a.0.cmp(&b.0));
            }

            out.push('{');
            rows_text(&rows, indent, sort, depth, out);
            out.push('}');
        }
    }
}

fn rows_text(
    rows: &[(Option<&str>, &Json)],
    indent: Option<usize>,
    sort: bool,
    depth: usize,
    out: &mut String,
) {
    for (index, (key, item)) in rows.iter().enumerate() {
        match (indent, index) {
            (Some(width), 0) => newline(out, width * (depth + 1)),
            (Some(width), _) => {
                out.push(',');
                newline(out, width * (depth + 1));
            }
            (None, 0) => {}
            (None, _) => out.push_str(", "),
        }

        if let Some(name) = key {
            quote(name, out);
            out.push_str(": ");
        }

        emit(item, indent, sort, depth + 1, out);
    }

    if let Some(width) = indent {
        newline(out, width * depth);
    }
}

fn newline(out: &mut String, spaces: usize) {
    out.push('\n');
    out.push_str(&" ".repeat(spaces));
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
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
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (' '..='~').contains(&c) => out.push(c),
            c => {
                let mut units = [0u16; 2];

                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }

    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_python_dumps() {
        let json = Json::parse(r#"{"b":[1,{"x":"é😀\n"}],"a":{},"c":[]}"#).unwrap();

        assert_eq!(
            dumps(&json, Some(1), true),
            "{\n \"a\": {},\n \"b\": [\n  1,\n  {\n   \"x\": \"\\u00e9\\ud83d\\ude00\\n\"\n  }\n \
            ],\n \"c\": []\n}"
        );
        assert_eq!(
            dumps(&json, None, true),
            "{\"a\": {}, \"b\": [1, {\"x\": \"\\u00e9\\ud83d\\ude00\\n\"}], \"c\": []}"
        );
    }
}
