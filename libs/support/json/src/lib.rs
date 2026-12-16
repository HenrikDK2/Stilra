//! A JSON value with Python semantics: insertion-ordered objects, distinct integers and floats,
//! and output byte-identical to Python's `json.dumps` (see [`write`]).

mod convert;
mod key;
pub mod num;
mod parse;
mod scan;
mod split;
mod value;
mod write;

pub use key::Key;
pub use parse::{MAX_DEPTH, ParseError, parse, parse_lines};
pub use split::{parse_range, parse_split};
pub use value::{Dict, NULL, Value};
pub use write::{Style, dumps, quote, repr_f64, write_into, write_string};

/// Build a [`Value::Dict`] in insertion order: `obj! { "a" => 1, "b" => "x" }`.
#[macro_export]
macro_rules! obj {
    () => { $crate::Value::Dict($crate::Dict::new()) };
    ($($key:expr => $value:expr),+ $(,)?) => {{
        let mut dict = $crate::Dict::new();
        $(dict.insert($key, $crate::Value::from($value));)+
        $crate::Value::Dict(dict)
    }};
}

/// Build a [`Value::List`]: `list![1, "x", 2.5]`.
#[macro_export]
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        $crate::Value::List(vec![$($crate::Value::from($value)),*])
    };
}

#[cfg(test)]
mod tests;
