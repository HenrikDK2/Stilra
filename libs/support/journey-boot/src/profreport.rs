//! Check helpers for the profiler report cases: failures and the parsed report files.

use std::{fs, io};
use stilra_json::Value;

pub(crate) fn fail(what: impl std::fmt::Display) -> io::Error {
    io::Error::other(what.to_string())
}

pub(crate) fn need(condition: bool, what: impl FnOnce() -> String) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| fail(what()))
}

/// A report file of the finished capture, parsed.
pub(crate) fn report(directory: &std::path::Path, name: &str) -> io::Result<Value> {
    let text = fs::read_to_string(directory.join(name))?;

    stilra_json::parse(text.as_bytes())
        .map_err(|error| fail(format!("{name} is not valid JSON: {error}")))
}

/// The number at a dotted `path` of a report.
pub(crate) fn num(json: &Value, path: &str) -> Option<f64> {
    json.path(path).as_f64()
}
