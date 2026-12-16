//! [`Value`] to text, byte-identical to Python's `json.dumps` with `ensure_ascii=True`.

use super::value::Value;
use std::fmt::Write;

/// The `json.dumps` layouts the analyzer uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// `separators=(",", ":")`.
    Compact,
    /// The default `", "` and `": "`.
    Spaced,
    /// `indent=2`.
    Indent,
}

/// Python `json.dumps(value, ...)` in `style`.
pub fn dumps(value: &Value, style: Style) -> String {
    let mut out = String::new();
    write_value(&mut out, value, style, 0);

    out
}

/// Append `value` to `out`.
pub fn write_into(out: &mut String, value: &Value, style: Style) {
    write_value(out, value, style, 0);
}

/// Python `repr(float)`: shortest round-trip digits, exponent form outside 1e-4 ≤ |x| < 1e16.
pub fn repr_f64(number: f64) -> String {
    if number.is_nan() {
        return "nan".into();
    }

    if number.is_infinite() {
        return if number > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }

    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }

    let scientific = format!("{number:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if negative { "-" } else { "" };

    if !(-4..16).contains(&exponent) {
        let (first, rest) = digits.split_at(1);

        let fraction = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };

        return format!(
            "{sign}{first}{fraction}e{exponent_sign}{:02}",
            exponent.abs()
        );
    }

    let point = exponent + 1;

    if point <= 0 {
        let zeros = "0".repeat(point.unsigned_abs() as usize);
        return format!("{sign}0.{zeros}{digits}");
    }

    let point = point as usize;

    if digits.len() <= point {
        let zeros = "0".repeat(point - digits.len());
        return format!("{sign}{digits}{zeros}.0");
    }

    format!("{sign}{}.{}", &digits[..point], &digits[point..])
}

fn float_json(out: &mut String, number: f64) {
    if number.is_nan() {
        out.push_str("NaN");
    } else if number.is_infinite() {
        out.push_str(if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        });
    } else {
        out.push_str(&repr_f64(number));
    }
}

/// `text` as a JSON string literal (see [`write_string`]).
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    write_string(&mut out, text);

    out
}

/// Python's `ensure_ascii` string encoder.
pub fn write_string(out: &mut String, text: &str) {
    out.push('"');

    for char in text.chars() {
        match char {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(char),
            _ => {
                let mut units = [0u16; 2];

                for unit in char.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }

    out.push('"');
}

fn newline(out: &mut String, depth: usize) {
    out.push('\n');

    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn separator(out: &mut String, style: Style, depth: usize, first: bool) {
    match (style, first) {
        (Style::Indent, true) => newline(out, depth),
        (Style::Indent, false) => {
            out.push(',');
            newline(out, depth);
        }
        (Style::Compact, false) => out.push(','),
        (Style::Spaced, false) => out.push_str(", "),
        (_, true) => {}
    }
}

fn write_value(out: &mut String, value: &Value, style: Style, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Int(number) => {
            let _ = write!(out, "{number}");
        }
        Value::Big(number) => {
            let _ = write!(out, "{number}");
        }
        Value::Float(number) => float_json(out, *number),
        Value::Str(text) => write_string(out, text),
        Value::List(items) if items.is_empty() => out.push_str("[]"),
        Value::List(items) => {
            out.push('[');

            for (index, item) in items.iter().enumerate() {
                separator(out, style, depth + 1, index == 0);
                write_value(out, item, style, depth + 1);
            }

            if style == Style::Indent {
                newline(out, depth);
            }

            out.push(']');
        }
        Value::Dict(dict) if dict.is_empty() => out.push_str("{}"),
        Value::Dict(dict) => {
            out.push('{');

            for (index, (key, item)) in dict.iter().enumerate() {
                separator(out, style, depth + 1, index == 0);
                write_string(out, key);
                out.push_str(if style == Style::Compact { ":" } else { ": " });
                write_value(out, item, style, depth + 1);
            }

            if style == Style::Indent {
                newline(out, depth);
            }

            out.push('}');
        }
    }
}
