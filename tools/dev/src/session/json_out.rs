//! Python-compatible JSON text (`json.dumps`, optionally `indent=2`) and object helpers.

use crate::common::json::Json;
use std::fmt::Write as _;

pub fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

pub fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

pub fn num(value: f64) -> Json {
    Json::Num(value)
}

/// Set a member, keeping its position when it already exists (Python dict assignment).
pub fn set(target: &mut Json, key: &str, value: Json) {
    let Json::Obj(fields) = target else {
        return;
    };
    match fields.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => fields.push((key.to_string(), value)),
    }
}

/// The member as a mutable object, created when absent (Python `setdefault(key, {})`).
pub fn object_mut<'a>(target: &'a mut Json, key: &str) -> &'a mut Json {
    if !matches!(target.get(key), Json::Obj(_)) {
        set(target, key, Json::Obj(Vec::new()));
    }
    let Json::Obj(fields) = target else {
        unreachable!("report is an object")
    };
    &mut fields
        .iter_mut()
        .find(|(k, _)| k == key)
        .expect("member was just set")
        .1
}

/// `json.dumps(value)`: `, ` and `: ` separators.
pub fn dumps(value: &Json) -> String {
    let mut out = String::new();
    emit(value, None, 0, &mut out);
    out
}

/// `json.dumps(value, indent=2)`.
pub fn pretty(value: &Json) -> String {
    let mut out = String::new();
    emit(value, Some(2), 0, &mut out);
    out
}

fn number(value: f64, out: &mut String) {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        let _ = write!(out, "{}", value as i64);
    } else {
        let _ = write!(out, "{value}");
    }
}

fn quote(value: &str, out: &mut String) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e && c != '\u{7f}' => {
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

fn emit(value: &Json, indent: Option<usize>, depth: usize, out: &mut String) {
    let (open, close, items): (char, char, Vec<(Option<&str>, &Json)>) = match value {
        Json::Null => return out.push_str("null"),
        Json::Bool(flag) => return out.push_str(if *flag { "true" } else { "false" }),
        Json::Num(n) => return number(*n, out),
        Json::Str(s) => return quote(s, out),
        Json::Arr(list) => ('[', ']', list.iter().map(|v| (None, v)).collect()),
        Json::Obj(fields) => (
            '{',
            '}',
            fields.iter().map(|(k, v)| (Some(k.as_str()), v)).collect(),
        ),
    };
    out.push(open);
    for (index, (key, item)) in items.iter().enumerate() {
        if index > 0 {
            out.push_str(if indent.is_some() { "," } else { ", " });
        }
        if let Some(step) = indent {
            let _ = write!(out, "\n{:width$}", "", width = step * (depth + 1));
        }
        if let Some(key) = key {
            quote(key, out);
            out.push_str(": ");
        }
        emit(item, indent, depth + 1, out);
    }
    if let (Some(step), false) = (indent, items.is_empty()) {
        let _ = write!(out, "\n{:width$}", "", width = step * depth);
    }
    out.push(close);
}
