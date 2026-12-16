//! Bounded reads of known evidence files; archive contents cannot choose a path.

use crate::json::{self, Value};
use std::io::Read;
use std::path::Path;

pub(super) const CLOCK: &str = "linux-clock-monotonic";
pub(super) const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MAX_PHASES: usize = 128;
pub(super) const MAX_GAUGES: usize = 4096;
pub(super) const TOP: usize = 8;

pub(super) fn read(directory: &Path, name: &str) -> Result<Value, &'static str> {
    let file = stilra_sys::fs::open_regular(&directory.join(name))
        .map_err(|_| "evidence file unavailable or not a regular file")?;
    if file
        .metadata()
        .map_err(|_| "evidence metadata unavailable")?
        .len()
        > MAX_BYTES
    {
        return Err("evidence file exceeds the 4 MiB read limit");
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "evidence read failed")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("evidence file exceeds the 4 MiB read limit");
    }
    json::parse(&bytes).map_err(|_| "invalid JSON evidence")
}

pub(super) fn label(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 256)
}
