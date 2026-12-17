//! Typed access to parsed JSON, failing with a message where Python raised or asserted.

use std::path::Path;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

pub trait Field {
    /// Member of an object; an error when absent (Python `KeyError`).
    fn at(&self, key: &str) -> Result<&Json>;
    /// A non-negative integer (`type(value) is int and value >= 0`).
    fn uint(&self) -> Result<u64>;
    fn text(&self) -> Result<&str>;
    fn list(&self) -> Result<&[Json]>;
    fn flag(&self) -> Result<bool>;
    fn is_null(&self) -> bool;
}

impl Field for Json {
    fn at(&self, key: &str) -> Result<&Json> {
        match self {
            Json::Obj(fields) => fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .ok_or_else(|| format!("missing key {key:?} in {}", self.write())),
            _ => Err(format!(
                "not an object when reading {key:?}: {}",
                self.write()
            )),
        }
    }

    fn uint(&self) -> Result<u64> {
        match self {
            // Integers up to 2^53 are exact; the evidence holds nanosecond clocks well below it.
            Json::Num(number)
                if number.fract() == 0.0 && *number >= 0.0 && *number < 2f64.powi(63) =>
            {
                Ok(*number as u64)
            }
            other => Err(format!("not a non-negative integer: {}", other.write())),
        }
    }

    fn text(&self) -> Result<&str> {
        self.as_str()
            .ok_or_else(|| format!("not a string: {}", self.write()))
    }

    fn list(&self) -> Result<&[Json]> {
        match self {
            Json::Arr(items) => Ok(items),
            _ => Err(format!("not a list: {}", self.write())),
        }
    }

    fn flag(&self) -> Result<bool> {
        self.as_bool()
            .ok_or_else(|| format!("not a boolean: {}", self.write()))
    }

    fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
}

/// Python `==` on parsed JSON: object member order does not matter.
pub fn same(left: &Json, right: &Json) -> bool {
    match (left, right) {
        (Json::Arr(a), Json::Arr(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
        }
        (Json::Obj(a), Json::Obj(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.iter().any(|(k, v)| k == key && same(value, v)))
        }
        _ => left == right,
    }
}

/// `(start, end)` of a row, requiring `start <= end`.
pub fn interval(row: &Json, start_key: &str, end_key: &str) -> Result<(u64, u64)> {
    let (start, end) = (row.at(start_key)?.uint()?, row.at(end_key)?.uint()?);
    crate::ensure!(start <= end, "interval out of order: {}", row.write());

    Ok((start, end))
}

pub fn parse_file(path: &Path) -> Result<Json> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;

    Json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn parse_lines(path: &Path) -> Result<Vec<Json>> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;

    text.lines()
        .map(|line| Json::parse(line).map_err(|error| format!("{}: {error}", path.display())))
        .collect()
}

pub fn n(value: u64) -> Json {
    Json::Num(value as f64)
}

pub fn s(value: &str) -> Json {
    Json::Str(value.to_string())
}

/// Require `row[key] == want`.
pub fn check(row: &Json, key: &str, want: &Json) -> Result<()> {
    let found = row.at(key)?;
    crate::ensure!(
        found == want,
        "{key}: expected {}, found {} in {}",
        want.write(),
        found.write(),
        row.write()
    );

    Ok(())
}

/// Require every `(key, want)` pair of `row`.
pub fn checks(row: &Json, wants: &[(&str, Json)]) -> Result<()> {
    wants
        .iter()
        .try_for_each(|(key, want)| check(row, key, want))
}

/// A string list as JSON, for comparing against evidence arrays.
pub fn strings(values: &[&str]) -> Json {
    Json::Arr(values.iter().map(|value| s(value)).collect())
}

/// Display form of a number or JSON value for failure messages.
pub fn show(value: &Json) -> String {
    value.write()
}
