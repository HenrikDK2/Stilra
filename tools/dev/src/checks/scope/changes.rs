//! Preserve native Git paths until a selector explicitly requires UTF-8.
use super::Changes;
use crate::common::{Result, git, process};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

fn paths(args: &[&str]) -> Result<Vec<PathBuf>> {
    let bytes = process::stdout("git", args)?;

    Ok(bytes
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| PathBuf::from(OsStr::from_bytes(name)))
        .collect())
}

fn tracked_since(base: &str) -> Result<Changes> {
    let args = [
        "diff",
        "--no-ext-diff",
        "--no-renames",
        "--name-only",
        "-z",
        base,
        "--",
    ];

    Ok(paths(&args)?.into_iter().collect())
}

pub fn changed_since(base: &str) -> Result<Changes> {
    let mut found = tracked_since(base)?;
    found.extend(paths(&[
        "ls-files",
        "-z",
        "-o",
        "--exclude-standard",
        "--",
    ])?);

    Ok(found)
}

pub fn branch_base() -> Option<(&'static str, String)> {
    git::MAIN_REFS.into_iter().find_map(|reference| {
        git::output(&["merge-base", reference, "HEAD"])
            .ok()
            .map(|base| (reference, base))
    })
}

/// Lint both the branch delta and working edits, even when an edit undoes a commit.
pub fn changed_files() -> Option<Changes> {
    let mut found = changed_since("HEAD").ok()?;

    if let Some((_, base)) = branch_base() {
        found.extend(tracked_since(&base).ok()?);
    }

    Some(found)
}

/// Paths changed since the merge base with main or origin/main; None when unknown or empty.
pub fn branch_changes() -> Option<Changes> {
    changed_since(&branch_base()?.1)
        .ok()
        .filter(|found| !found.is_empty())
}
