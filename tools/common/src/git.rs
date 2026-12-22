//! Git queries.

use super::{Result, process};
use std::collections::BTreeSet;

/// Prefer the local branch, never a similarly named tag.
pub const MAIN_REFS: [&str; 2] = ["refs/heads/main", "refs/remotes/origin/main"];

/// Trimmed stdout of `git <args>`.
pub fn output(args: &[&str]) -> Result<String> {
    let bytes = process::stdout("git", args)?;

    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// Tracked and untracked-unignored paths under `roots` (all when empty), sorted, deduplicated.
/// Includes paths deleted from the working tree but still in the index; filter with `is_file`.
///
/// One `git ls-files` per process: the full list is cached and narrowed by `roots` in memory.
pub fn working_files(roots: &[&str]) -> Result<Vec<String>> {
    static ALL: std::sync::OnceLock<std::result::Result<Vec<String>, String>> =
        std::sync::OnceLock::new();
    let all = ALL
        .get_or_init(list_working_files)
        .as_ref()
        .map_err(Clone::clone)?;

    Ok(all
        .iter()
        .filter(|name| {
            roots.is_empty()
                // perf-ok: at most three roots, prefix match
                || roots.iter().any(|root| {
                    let root = root.trim_end_matches('/');
                    root.is_empty()
                        || name.as_str() == root
                        || name
                            .strip_prefix(root)
                            .is_some_and(|rest| rest.starts_with('/'))
                })
        })
        .cloned()
        .collect())
}

/// Tracked and untracked-unignored files under `paths` (pathspecs) with a line matching the extended regular expression.
pub fn files_matching(pattern: &str, paths: &[&str]) -> Result<BTreeSet<String>> {
    let mut args = vec!["grep", "--untracked", "-lzE", pattern, "--"];
    args.extend(paths);
    let output = process::capture("git", &args)?;

    // Exit 1 means no match.
    if !matches!(output.status.code(), Some(0 | 1)) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git grep: {}", stderr.trim()));
    }

    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

fn list_working_files() -> std::result::Result<Vec<String>, String> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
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
