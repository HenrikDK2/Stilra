//! Fetch remote branch names without consulting or updating stale local branch tips.

use super::{command, paths::Paths};
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
enum Reference<'a> {
    Local(&'a str),
    Object(&'a str),
    Origin(&'a str),
}

fn reference(value: &str) -> Reference<'_> {
    if value == "HEAD" || value.starts_with("refs/") {
        Reference::Local(value)
    } else if (4..=64).contains(&value.len()) && value.bytes().all(|c| c.is_ascii_hexdigit()) {
        Reference::Object(value)
    } else {
        Reference::Origin(value.strip_prefix("origin/").unwrap_or(value))
    }
}

fn commit(root: &Path, spec: &str, log: &Path) -> io::Result<String> {
    let revision = command::git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{spec}^{{commit}}"),
        ],
        log,
    )?;
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::Error::other("git did not return a full commit ID"));
    }
    Ok(revision)
}

fn origin(paths: &Paths, branch: &str) -> io::Result<String> {
    let log = paths.directory.join("setup.log");
    let head = format!("refs/heads/{branch}");
    command::git(&paths.root, &["check-ref-format", &head], &log)?;
    let temporary = format!("refs/stilra/stress/{}", paths.stamp);
    let spec = format!("{head}:{temporary}");
    let fetched = (|| {
        command::git(
            &paths.root,
            &[
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--refmap=",
                "--recurse-submodules=no",
                "origin",
                &spec,
            ],
            &log,
        )?;
        commit(&paths.root, &temporary, &log)
    })();
    let removed = command::git(&paths.root, &["update-ref", "-d", &temporary], &log);
    let revision = fetched?;
    removed?;
    Ok(revision)
}

pub(super) fn resolve(paths: &Paths, spec: &str) -> io::Result<String> {
    let log = paths.directory.join("setup.log");
    match reference(spec) {
        Reference::Local(name) => {
            if name != "HEAD" {
                command::git(&paths.root, &["check-ref-format", name], &log)?;
            }
            commit(&paths.root, name, &log)
        }
        Reference::Object(prefix) => {
            let matches = command::git(
                &paths.root,
                &["rev-parse", &format!("--disambiguate={prefix}")],
                &log,
            )?;
            match matches.lines().collect::<Vec<_>>().as_slice() {
                [] => origin(paths, prefix),
                [object] => commit(&paths.root, object, &log),
                _ => Err(io::Error::other(format!(
                    "ambiguous local object prefix {prefix:?}"
                ))),
            }
        }
        Reference::Origin(branch) => origin(paths, branch),
    }
}

pub(super) fn add(paths: &Paths, revision: &str) -> io::Result<()> {
    command::git(
        &paths.root,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            &paths.worktree.to_string_lossy(),
            revision,
        ],
        &paths.directory.join("setup.log"),
    )?;
    Ok(())
}

/// A cached checkout is a standalone repository that borrows the caller's objects, so it is never
/// registered in the caller's `git worktree list` and leaves no state in the caller's repository.
pub(super) fn add_standalone(paths: &Paths, revision: &str) -> io::Result<()> {
    let log = paths.directory.join("setup.log");
    let objects = command::git(
        &paths.root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
        &log,
    )?;
    let parent = paths.worktree.parent().unwrap_or(&paths.root);
    command::git(
        parent,
        &["init", "-q", "--", &paths.worktree.to_string_lossy()],
        &log,
    )?;
    let info = paths.worktree.join(".git/objects/info");
    fs::create_dir_all(&info)?;
    fs::write(info.join("alternates"), format!("{objects}\n"))?;
    // A shallow caller repository lacks the commits below its boundary; the standalone checkout
    // must share that boundary or tools walking history (Nix flakes) fail on missing objects.
    let shallow = command::git(
        &paths.root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "shallow",
        ],
        &log,
    )?;
    if Path::new(&shallow).is_file() {
        fs::copy(&shallow, paths.worktree.join(".git/shallow"))?;
    }
    command::git(
        &paths.worktree,
        &["checkout", "--quiet", "--force", "--detach", revision],
        &log,
    )?;
    Ok(())
}

/// A batch may reuse Cargo output only while its pinned source checkout remains intact.
pub(super) fn check(paths: &Paths, revision: &str) -> io::Result<()> {
    let log = paths.directory.join("setup.log");
    if commit(&paths.worktree, "HEAD", &log)? != revision
        || !command::git(
            &paths.worktree,
            &["status", "--porcelain", "--untracked-files=normal"],
            &log,
        )?
        .is_empty()
    {
        return Err(io::Error::other(
            "stress workload changed the pinned source checkout",
        ));
    }
    Ok(())
}

/// No Drop cleanup: a failed copy or ZIP must leave the runner's only evidence intact.
pub(super) fn remove(paths: &Paths) -> io::Result<()> {
    let output = Command::new("git")
        .current_dir(&paths.root)
        .args(["worktree", "remove", "--force", "--"])
        .arg(&paths.worktree)
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_branch_names_always_select_origin() {
        assert_eq!(reference("main"), Reference::Origin("main"));
        assert_eq!(reference("topic/fast"), Reference::Origin("topic/fast"));
        assert_eq!(
            reference("origin/topic/fast"),
            Reference::Origin("topic/fast")
        );
        assert_eq!(reference("HEAD"), Reference::Local("HEAD"));
        assert_eq!(
            reference("refs/heads/main"),
            Reference::Local("refs/heads/main")
        );
        assert_eq!(reference("a12bc34"), Reference::Object("a12bc34"));
        assert_eq!(reference("origin/deadbeef"), Reference::Origin("deadbeef"));
    }
}
