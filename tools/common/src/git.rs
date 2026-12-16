//! Git queries.

use super::{Result, process};

/// Prefer the local branch, never a similarly named tag.
pub const MAIN_REFS: [&str; 2] = ["refs/heads/main", "refs/remotes/origin/main"];

/// Trimmed stdout of `git <args>`.
pub fn output(args: &[&str]) -> Result<String> {
    let bytes = process::stdout("git", args)?;

    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// Tracked and untracked-unignored paths under `roots` (all when empty), sorted, deduplicated.
/// Includes paths deleted from the working tree but still in the index; filter with `is_file`.
pub fn working_files(roots: &[&str]) -> Result<Vec<String>> {
    let mut args = vec![
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
    ];
    args.extend_from_slice(roots);
    let bytes = process::stdout("git", &args)?;
    let mut names: Vec<String> = bytes
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    names.sort_unstable();
    names.dedup();

    Ok(names)
}
