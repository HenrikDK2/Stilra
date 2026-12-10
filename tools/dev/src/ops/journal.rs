//! Untracked lead event journal `.target/lead/journal.md`: append-only, never committed.

use super::{clock, pyjson, store::Store, util};
use crate::common::Result;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const PATH: &str = ".target/lead/journal.md";
const LINE_BYTES: usize = 600;
const ROTATE_BYTES: u64 = 200_000;

/// Append `text` as one timestamped line (whitespace collapsed); returns the line written.
pub fn append(root: &Path, text: &str, now: Option<u64>) -> Result<String> {
    let path = root.join(PATH);
    fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|error| error.to_string())?;
    let stamp = clock::short_local(now.unwrap_or_else(util::now));
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut line = format!("- {stamp} {collapsed}");

    if line.len() > LINE_BYTES {
        let mut end = LINE_BYTES;

        while !line.is_char_boundary(end) {
            end -= 1;
        }

        line.truncate(end);
    }

    if fs::metadata(&path).is_ok_and(|meta| meta.len() > ROTATE_BYTES) {
        let _ = fs::rename(&path, path.with_extension("old.md"));
    }

    // One O_APPEND write: concurrent appenders cannot interleave inside a line.
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|error| error.to_string())?;
    file.write_all(format!("{line}\n").as_bytes())
        .map_err(|error| error.to_string())?;

    Ok(line)
}

/// A landed merge: journal line plus `status=merged` for a matching state task.
pub fn merged(root: &Path, tag: &str, line: &str) -> Result<()> {
    append(root, line, None)?;
    let mut store = Store::open(root, util::now())?;

    if pyjson::member(&store.tasks, tag).is_some() {
        store.set_task(
            tag,
            "merge",
            &[("status".to_string(), pyjson::text("merged"))],
        )?;
    }

    store.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_whitespace_and_caps_the_line() {
        let dir = std::env::temp_dir().join(format!("stilra-journal-{}", std::process::id()));
        let line = append(&dir, &format!("a  b\n{}", "é".repeat(400)), Some(0)).unwrap();

        assert!(line.starts_with("- ") && line.contains(" a b é"));
        assert!(line.len() <= LINE_BYTES && line.is_char_boundary(line.len()));
        let _ = fs::remove_dir_all(&dir);
    }
}
