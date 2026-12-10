//! A JSON value with Python semantics: insertion-ordered objects, distinct integers and floats,
//! and output byte-identical to Python's `json.dumps` (see [`write`]).

mod convert;
mod key;
mod parse;
mod split;
mod value;
mod write;

pub use key::Key;
pub use parse::{ParseError, parse, parse_lines};
pub use split::{parse_range, parse_split};
pub use value::{Dict, NULL, Value};
pub use write::{Style, dumps, repr_f64, write_into};

/// Build a [`Value::Dict`] in insertion order: `obj! { "a" => 1, "b" => "x" }`.
#[macro_export]
macro_rules! obj {
    () => { $crate::json::Value::Dict($crate::json::Dict::new()) };
    ($($key:expr => $value:expr),+ $(,)?) => {{
        let mut dict = $crate::json::Dict::new();
        $(dict.insert($key, $crate::json::Value::from($value));)+
        $crate::json::Value::Dict(dict)
    }};
}

/// Build a [`Value::List`]: `list![1, "x", 2.5]`.
#[macro_export]
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        $crate::json::Value::List(vec![$($crate::json::Value::from($value)),*])
    };
}

#[cfg(test)]
mod tests;
