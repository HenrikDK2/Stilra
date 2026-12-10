//! Shared by the token guard's git and file-read checks: output budget and measuring.

use crate::common::regex::Regex;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

pub const OUTPUT_BYTES: usize = 8 * 1024;
pub const OUTPUT_LINES: usize = 200;

/// A command that ends in a redirect or a filtering consumer prints (almost) nothing.
pub fn sink_after(command: &str, pos: usize) -> bool {
    let filters = r"(?:head|tail|rg|grep|wc|jq|python3?|awk|sed|cut|uniq|tr|xargs|column|fold)\b";
    let sink = Regex::new(&format!(r"\s*(?:\|\s*{filters}|(?:[12]?>)?>(?!&))"), "");

    sink.match_at(command, pos).is_some()
}

/// (bytes, lines, truncated) of a read-only listing's stdout, reading at most the budget plus 1.
pub type Measure = (usize, usize, bool);

pub fn measured_output(argv: &[String], cwd: &Path) -> Option<Measure> {
    let (program, rest) = argv.split_first()?;
    let mut child = Command::new(program)
        .args(rest)
        .current_dir(cwd)
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()?
        .take(OUTPUT_BYTES as u64 + 1)
        .read_to_end(&mut data);
    let _ = child.kill();
    let _ = child.wait();
    read.ok()?;

    Some((
        data.len(),
        data.iter().filter(|b| **b == b'\n').count(),
        data.len() > OUTPUT_BYTES,
    ))
}

/// True when a measurement shows the whole output fits the budget.
pub fn small_enough(measure: Option<Measure>) -> bool {
    measure.is_some_and(|(size, lines, truncated)| {
        !truncated && size <= OUTPUT_BYTES && lines <= OUTPUT_LINES
    })
}
