//! What `verdict` has already proven: the working tree (tracked and untracked, ignored files
//! left out) as a git tree object, recorded after a green verdict. The next verdict tests only
//! what changed since that tree; without one it falls back to the whole branch against main.

use super::gate_cache::environment_key;
use super::util::allowed_cpus;
use crate::checks::scope::changes::branch_base;
use crate::common::{process, repo};
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::process::Command;

fn directory() -> PathBuf {
    repo::root().join(".target/verdict")
}

fn green_file() -> PathBuf {
    directory().join("green")
}

/// The reuse context includes the resolved review base and the effective tools.
pub fn context() -> Option<String> {
    let (reference, base) = branch_base()?;
    let environment = environment_key(&allowed_cpus())?;
    Some(format!("{reference} {base} {environment}"))
}

/// Private index so the real one is never touched. Serialize writers in this worktree.
fn index_file() -> Option<(File, PathBuf)> {
    let directory = directory();
    std::fs::create_dir_all(&directory).ok()?;
    let lock = OpenOptions::new()
        .append(true)
        .create(true)
        .open(directory.join("index.lockfile"))
        .ok()?;
    lock.lock().ok()?;
    let path = directory.join("index");
    if !path.exists() {
        let real = process::stdout(
            "git",
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )
        .ok()?;
        let real = std::str::from_utf8(&real).ok()?.trim_end_matches('\n');
        std::fs::copy(real, &path).ok()?;
    }

    Some((lock, path))
}

fn git(args: &[&str], index: Option<&PathBuf>) -> Option<String> {
    let mut command = Command::new("git");
    command.args(args).current_dir(repo::root());

    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }

    let out = command.output().ok()?;

    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The working tree as a tree object id.
pub fn working_tree() -> Option<String> {
    let (_lock, index) = index_file()?;
    git(&["add", "-A", "--", "."], Some(&index))?;

    git(&["write-tree"], Some(&index))
}

/// The tree of the last green verdict, when git still has it.
pub fn green_tree() -> Option<String> {
    let record = std::fs::read_to_string(green_file()).ok()?;
    let current = context()?;
    let tree = recorded_tree(&record, &current)?.to_owned();
    let object = format!("{tree}^{{tree}}");

    git(
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &object,
        ],
        None,
    )
    .map(|_| tree)
}

fn recorded_tree<'a>(record: &'a str, expected: &str) -> Option<&'a str> {
    let (tree, saved) = record.strip_suffix('\n')?.split_once('\n')?;
    (saved == expected
        && matches!(tree.len(), 40 | 64)
        && tree.bytes().all(|b| b.is_ascii_hexdigit()))
    .then_some(tree)
}

pub fn record_green(tree: &str, selected: &str) {
    if context().as_deref() != Some(selected) {
        return;
    }

    let file = green_file();
    if let Err(error) =
        crate::common::persist::write(&file, format!("{tree}\n{selected}\n").as_bytes())
    {
        eprintln!("{}: cannot save verdict: {error}", file.display());
    }
}

/// Paths that differ between two trees; None when git cannot say.
pub fn changes_between(old: &str, new: &str) -> Option<BTreeSet<String>> {
    let out = process::stdout(
        "git",
        &[
            "diff-tree",
            "-r",
            "--no-renames",
            "--name-only",
            "-z",
            old,
            new,
        ],
    )
    .ok()?;

    Some(
        out.split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect(),
    )
}

/// Paths changed since the last green verdict; None without one.
pub fn changes_since_green() -> Option<(String, BTreeSet<String>)> {
    let green = green_tree()?;
    let now = working_tree()?;
    let changes = changes_between(&green, &now)?;

    Some((now, changes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_tree_requires_the_same_toolchain_and_resolved_review_base() {
        let tree = "a".repeat(40);
        let context = "refs/heads/main original-base original-tools";
        let record = format!("{tree}\n{context}\n");
        assert_eq!(recorded_tree(&record, context), Some(tree.as_str()));
        assert!(recorded_tree(&record, "refs/heads/main moved-base original-tools").is_none());
        assert!(recorded_tree(&record, "refs/heads/main original-base changed-tools").is_none());
        assert!(recorded_tree(&tree, context).is_none());
    }
}
