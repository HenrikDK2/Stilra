//! What `verdict` has already proven: the working tree (tracked and untracked, ignored files
//! left out) as a git tree object, recorded after a green verdict. The next verdict tests only
//! what changed since that tree; without one it falls back to the whole branch against main.

use super::util::target_dir;
use crate::common::{process, repo};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

fn green_file() -> PathBuf {
    target_dir().join("verdict-green")
}

/// Private index so the real one is never touched; kept between runs for its stat cache.
fn index_file() -> Option<PathBuf> {
    let path = target_dir().join("tmp/verdict-index");

    if !path.exists() {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let real = process::stdout(
            "git",
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )
        .ok()?;
        let real = String::from_utf8_lossy(&real).trim().to_string();
        std::fs::copy(real, &path).ok()?;
    }

    Some(path)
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
    let index = index_file()?;
    git(&["add", "-A", "--", "."], Some(&index))?;

    git(&["write-tree"], Some(&index))
}

/// The tree of the last green verdict, when git still has it.
pub fn green_tree() -> Option<String> {
    let tree = std::fs::read_to_string(green_file())
        .ok()?
        .trim()
        .to_string();
    let object = format!("{tree}^{{tree}}");

    git(&["rev-parse", "--verify", "--quiet", &object], None).map(|_| tree)
}

pub fn record_green(tree: &str) {
    let _ = std::fs::write(green_file(), format!("{tree}\n"));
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
