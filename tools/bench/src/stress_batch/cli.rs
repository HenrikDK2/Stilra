//! The `--analyze` entry point.

use super::{USAGE, report};
use crate::common::Result;

/// `--analyze DIR... [--metric M]`: one directory, or several pooled.
pub(super) fn analyze(args: &[String]) -> Result<()> {
    let mut dirs = Vec::new();
    let mut metric = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--metric" => metric = Some(rest.next().ok_or(USAGE)?.as_str()),
            _ if arg.starts_with("--") => {
                return Err(format!("unexpected argument {arg:?}\n{USAGE}"));
            }
            _ => dirs.push(std::path::PathBuf::from(arg)),
        }
    }
    if dirs.is_empty() {
        return Err(USAGE.into());
    }
    report::write(&dirs, metric)
}
