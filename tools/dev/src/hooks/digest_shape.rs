//! One compact digest per claude-code-remote tool result shape (see `digest.rs`).

use crate::common::json::Json;
use crate::common::regex::Regex;

pub const RESULT_TEXT_MAX: usize = 600;
pub const FIELD_MAX: usize = 160;

/// Python truthiness of a JSON value.
pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Null | Json::Bool(false) => false,
        Json::Num(n) => *n != 0.0,
        Json::Str(s) => !s.is_empty(),
        Json::Arr(items) => !items.is_empty(),
        Json::Obj(fields) => !fields.is_empty(),
        Json::Bool(true) => true,
    }
}

/// First truthy of two values (`a or b`).
pub fn either<'a>(first: &'a Json, second: &'a Json) -> &'a Json {
    if truthy(first) { first } else { second }
}

/// The first value stored under `key` anywhere in `obj` (depth first through children).
pub fn find<'a>(obj: &'a Json, key: &str, depth: usize) -> &'a Json {
    static NULL: Json = Json::Null;

    if depth > 6 {
        return &NULL;
    }

    let children: Vec<&Json> = match obj {
        Json::Obj(fields) => {
            if let Some((_, value)) = fields.iter().find(|(k, _)| k == key) {
                return value;
            }

            fields.iter().map(|(_, v)| v).collect()
        }
        Json::Arr(items) => items.iter().collect(),
        _ => return &NULL,
    };

    for child in children {
        if matches!(child, Json::Obj(_) | Json::Arr(_)) {
            let found = find(child, key, depth + 1);

            if !matches!(found, Json::Null) {
                return found;
            }
        }
    }

    &NULL
}

/// Python `str(value)` for scalars; compact JSON for containers.
pub fn show(value: &Json) -> String {
    match value {
        Json::Null => "None".into(),
        Json::Bool(flag) => if *flag { "True" } else { "False" }.into(),
        Json::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
        Json::Num(n) => n.to_string(),
        Json::Str(text) => text.clone(),
        other => other.write(),
    }
}

/// Clip to `limit` characters (`…` marks the cut); whitespace is collapsed for short fields.
pub fn clip(value: &Json, limit: usize) -> String {
    let text = match value {
        Json::Str(s) => s.clone(),
        other => other.write(),
    };

    let text = if limit <= FIELD_MAX {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text
    };

    if text.chars().count() <= limit {
        return text;
    }

    let cut: String = text.chars().take(limit - 1).collect();

    format!("{cut}…")
}

pub fn clip_text(text: &str, limit: usize) -> String {
    clip(&Json::Str(text.to_string()), limit)
}

/// `json.dumps` of a string: quoted, non-ASCII as `\uXXXX`.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");

    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e && (c as u32) != 0x7f => {
                let mut units = [0u16; 2];

                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }

    out.push('"');

    out
}

/// Strip the `SESSION_STATUS_` / `SESSION_STATUS_BUCKET_` prefix.
pub fn short(status: &Json) -> Json {
    match status {
        Json::Str(text) => {
            let prefix = Regex::new("^SESSION_STATUS_(BUCKET_)?", "");

            Json::Str(prefix.sub(text, |_| String::new()))
        }
        other => other.clone(),
    }
}

/// Dollar amount rounded to cents, printed like Python's `repr(round(x, 2))`.
pub fn cents(value: &Json) -> Json {
    match value {
        Json::Num(n) => {
            let text = format!("{n:.2}");
            let trimmed = text.trim_end_matches('0');

            Json::Str(if trimmed.ends_with('.') {
                format!("{trimmed}0")
            } else {
                trimmed.to_string()
            })
        }
        other => other.clone(),
    }
}

/// `key=value` pairs joined by spaces, skipping empty values (`None`, `""`, `[]`, `{}`).
pub fn pairs(items: Vec<(&str, Json)>) -> String {
    let skip = |v: &Json| match v {
        Json::Null => true,
        Json::Str(s) => s.is_empty(),
        Json::Arr(a) => a.is_empty(),
        Json::Obj(o) => o.is_empty(),
        _ => false,
    };

    items
        .into_iter()
        .filter(|(_, v)| !skip(v))
        .map(|(k, v)| format!("{k}={}", show(&v)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn s(text: impl Into<String>) -> Json {
    Json::Str(text.into())
}

/// A clipped, non-empty text field or Null.
pub fn field(value: &Json, limit: usize) -> Json {
    let empty = Json::Str(String::new());
    let text = clip(if truthy(value) { value } else { &empty }, limit);

    if text.is_empty() {
        Json::Null
    } else {
        Json::Str(text)
    }
}

pub fn unwrap(payload: &Json) -> &Json {
    match payload.get("ccr") {
        Json::Null => payload,
        inner => inner,
    }
}

pub fn page_tail(page: &Json) -> String {
    let more = truthy(page.get("has_more"));

    pairs(vec![
        ("has_more", if more { s("true") } else { Json::Null }),
        (
            "last_id",
            if more {
                page.get("last_id").clone()
            } else {
                Json::Null
            },
        ),
    ])
}
