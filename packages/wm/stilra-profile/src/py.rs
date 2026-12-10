//! Python number semantics and format specs the report text depends on.
//!
//! Rust's `{:.N}` float formatting rounds the exact binary value half-to-even, exactly like
//! Python's `f"{x:.Nf}"`, so plain `format!("{x:.2}")` is used for `:.2f`.

use crate::json::{Value, repr_f64};

/// Python `round(x)`: nearest integer, ties to even.
pub fn round0(number: f64) -> i64 {
    number.round_ties_even() as i64
}

/// Python `round(x, digits)` on a float: the correctly rounded decimal, as a float.
pub fn round(number: f64, digits: usize) -> f64 {
    if !number.is_finite() {
        return number;
    }

    format!("{number:.digits$}").parse().unwrap_or(number)
}

/// Python `round(value, digits)` on any number: integers stay integers (Python's `round(int, n)`
/// returns the int), floats round as [`round`].
pub fn round_value(value: &Value, digits: usize) -> Value {
    match value {
        Value::Float(number) => Value::Float(round(*number, digits)),
        other => other.clone(),
    }
}

/// Group the integer digits of `digits` (an optional sign, digits, optional fraction) by 3.
fn group(text: &str) -> String {
    let (sign, rest) = text
        .strip_prefix('-')
        .map_or(("", text), |rest| ("-", rest));
    let (whole, fraction) = rest
        .split_once('.')
        .map_or((rest, None), |(w, f)| (w, Some(f)));
    let mut out = String::with_capacity(text.len() + whole.len() / 3);

    for (index, char) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            out.push(',');
        }

        out.push(char);
    }

    match fraction {
        Some(fraction) => format!("{sign}{out}.{fraction}"),
        None => format!("{sign}{out}"),
    }
}

/// Python `f"{n:,}"` on an integer.
pub fn comma(number: i64) -> String {
    group(&number.to_string())
}

/// Python `f"{x:,.Nf}"`.
pub fn comma_f(number: f64, digits: usize) -> String {
    group(&format!("{number:.digits$}"))
}

/// Python `f"{x:.N%}"`.
pub fn percent(number: f64, digits: usize) -> String {
    format!("{:.digits$}%", number * 100.0)
}

/// Python `f"{x:.Pg}"` (`P` = 6 for plain `:g`).
pub fn general(number: f64, precision: usize) -> String {
    if !number.is_finite() {
        return repr_f64(number);
    }

    let precision = precision.max(1);

    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }

    let scientific = format!("{:.*e}", precision - 1, number);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);

    if exponent < -4 || exponent >= precision as i32 {
        let mantissa = strip_zeros(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };

        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }

    let decimals = (precision as i32 - 1 - exponent).max(0) as usize;

    strip_zeros(&format!("{number:.decimals$}")).to_owned()
}

fn strip_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// Python `str(value)` as an f-string `{value}` renders it.
pub fn str_of(value: &Value) -> String {
    match value {
        Value::Str(text) => text.clone(),
        other => repr(other),
    }
}

/// Python `repr(value)` for the JSON-shaped values the analyzer holds.
pub fn repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Int(number) => number.to_string(),
        Value::Big(number) => number.to_string(),
        Value::Float(number) => repr_f64(*number),
        Value::Str(text) => repr_str(text),
        Value::List(items) => {
            let inner: Vec<String> = items.iter().map(repr).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Dict(dict) => {
            let inner: Vec<String> = dict
                .iter()
                .map(|(key, item)| format!("{}: {}", repr_str(key), repr(item)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

/// Python `repr(str)`: single quotes unless the text holds a single quote and no double quote.
pub fn repr_str(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);

    for char in text.chars() {
        match char {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if char == quote => {
                out.push('\\');
                out.push(char);
            }
            _ if (char as u32) < 0x20 || char as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", char as u32))
            }
            _ => out.push(char),
        }
    }

    out.push(quote);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_specs_match_python() {
        assert_eq!(comma(1234567), "1,234,567");
        assert_eq!(comma(-1234), "-1,234");
        assert_eq!(comma_f(1234.56, 1), "1,234.6");
        assert_eq!(percent(0.1234, 1), "12.3%");
        assert_eq!(general(0.0001234, 4), "0.0001234");
        assert_eq!(general(1234567.0, 4), "1.235e+06");
        assert_eq!(general(2.5, 6), "2.5");
        assert_eq!(general(100.0, 6), "100");
        assert_eq!(round(2.675, 2), 2.67);
        assert_eq!(round0(2.5), 2);
        assert_eq!(round0(3.5), 4);
        assert_eq!(repr_str("it's"), "\"it's\"");
    }
}
