//! Real source lines for the tests that compare a hand-written matcher with its regex.

use std::collections::BTreeSet;
use std::path::Path;

/// `extra` and every distinct line of the tool sources: what a matcher must read like its regex.
pub fn distinct_lines(extra: &[&str]) -> BTreeSet<String> {
    let mut lines: BTreeSet<String> = extra.iter().map(|line| line.to_string()).collect();
    let mut stack = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("..")];

    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() && !path.ends_with(".target") {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                lines.extend(text.lines().map(str::to_string));
            }
        }
    }

    lines
}
