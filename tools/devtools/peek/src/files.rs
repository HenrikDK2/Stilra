//! The working tree: which files exist (asked from git each call) and reading them in parallel.
//!
//! Nothing is cached, so an answer always matches the files as they are now.

use std::io::ErrorKind;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const TRACKED: &[&str] = &["--cached"];
const UNTRACKED: &[&str] = &["--others", "--exclude-standard"];
const BOTH: &[&str] = &["--cached", "--others", "--exclude-standard"];

/// Files of one `git ls-files` selection matching `specs`, relative to the current directory.
fn ls_files(which: &[&str], specs: &[&str]) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .args(which)
        .arg("--")
        .args(specs)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git ls-files failed: {}", why.trim()));
    }
    let mut paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    // An unmerged file is listed once per stage.
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

/// Tracked and untracked files matching `specs`.
pub fn list(specs: &[&str]) -> Result<Vec<String>, String> {
    ls_files(BOTH, specs)
}

/// Scan every file matching `specs` that `keep` accepts; results are in path order.
///
/// Finding untracked files means walking the tree, which takes longest, so tracked files are
/// scanned while git does it.
pub fn scan_tree<T: Send>(
    specs: &[&str],
    keep: impl Fn(&str) -> bool,
    each: impl Fn(&str, String) -> Option<T> + Sync,
) -> Result<Vec<T>, String> {
    let named = |mut paths: Vec<String>| {
        paths.retain(|p| keep(p));
        scan(&paths, |path, text| {
            each(path, text).map(|found| (path.to_string(), found))
        })
    };
    let mut found = std::thread::scope(|scope| {
        let untracked = scope.spawn(|| ls_files(UNTRACKED, specs));
        let mut found = named(ls_files(TRACKED, specs)?)?;
        match untracked.join() {
            Ok(paths) => found.extend(named(paths?)?),
            Err(payload) => std::panic::resume_unwind(payload),
        }
        Ok::<_, String>(found)
    })?;
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found.into_iter().map(|(_, result)| result).collect())
}

/// Whether `word` occurs in `text` with no identifier character on either side.
pub fn has_word(text: &str, word: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    !word.is_empty()
        && text.match_indices(word).any(|(at, _)| {
            !text[..at].ends_with(is_part) && !text[at + word.len()..].starts_with(is_part)
        })
}

/// File text with invalid UTF-8 replaced. `None` if the file is gone (deleted, still tracked).
pub fn read(path: &str) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8(bytes).unwrap_or_else(|error| {
            String::from_utf8_lossy(error.as_bytes()).into_owned()
        }))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {path}: {error}")),
    }
}

type Found<T> = Vec<(usize, Result<T, String>)>;

/// Apply `each` to every readable file on all cores; results keep the order of `paths`.
pub fn scan<T: Send>(
    paths: &[String],
    each: impl Fn(&str, String) -> Option<T> + Sync,
) -> Result<Vec<T>, String> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut found: Found<T> = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(path) = paths.get(at) else {
                return found;
            };
            let result = read(path).map(|text| text.and_then(|t| each(path, t)));
            if let Some(result) = result.transpose() {
                found.push((at, result));
            }
        }
    };
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let workers = cores.min(paths.len().div_ceil(8)).max(1);
    let mut all: Found<T> = std::thread::scope(|scope| {
        let others: Vec<_> = (1..workers).map(|_| scope.spawn(work)).collect();
        let mut all = work();
        for handle in others {
            match handle.join() {
                Ok(found) => all.extend(found),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        all
    });
    all.sort_unstable_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, result)| result).collect()
}

/// `text` cut to `width` characters.
pub fn short(text: &str, width: usize) -> String {
    match text.char_indices().nth(width) {
        None => text.to_string(),
        Some((at, _)) => format!("{}…", &text[..at]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_only() {
        assert!(has_word("a.new()", "new") && has_word("new", "new"));
        assert!(!has_word("newline renew new_x", "new") && !has_word("x", ""));
    }
}
