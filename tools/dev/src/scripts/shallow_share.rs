//! `shallow-share [DIR]`: share a shallow clone's boundary with the current linked worktree.
//!
//! Nix reads a worktree through its private gitdir (`.git/worktrees/<name>`), which has no
//! `shallow` file, so flake evaluation walks past the boundary and fails with "missing git
//! object". Copy the common `shallow` file there. Full clones and plain checkouts are untouched.
//! The dev wrapper runs it before preparing the environment. Always exits 0.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The private gitdir of a linked worktree at `dir` and the common gitdir, read from the files
/// git itself writes (`.git` as a `gitdir:` pointer, `commondir`); `None` for a plain checkout.
fn linked(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let pointer = std::fs::read_to_string(dir.join(".git")).ok()?;
    let gitdir = dir.join(pointer.strip_prefix("gitdir:")?.trim());
    let common = std::fs::read_to_string(gitdir.join("commondir")).ok()?;

    Some((
        gitdir.clone(),
        gitdir.join(common.trim()).canonicalize().ok()?,
    ))
}

/// Copy the common `shallow` file into the worktree's private gitdir; `None` when nothing applies.
pub fn share(dir: &str) -> Option<()> {
    let (gitdir, common) = linked(Path::new(dir))?;
    let shallow = common.join("shallow");

    if !shallow.is_file() {
        return None;
    }

    let target: &Path = &gitdir.join("shallow");

    if std::fs::read(target).ok() != std::fs::read(&shallow).ok() {
        std::fs::copy(&shallow, target).ok()?;
    }

    Some(())
}

pub fn run(args: &[String]) -> ExitCode {
    let _ = share(args.first().map_or(".", String::as_str));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }

    #[test]
    fn a_linked_worktree_receives_the_common_shallow_file() {
        let temp = TempDir::new("shallow-share");
        let main = temp.join("main");
        std::fs::create_dir(&main).unwrap();
        git(&main, &["init", "-q"]);
        git(&main, &["commit", "-q", "--allow-empty", "-m", "one"]);
        let tree = temp.join("tree");
        git(
            &main,
            &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()],
        );
        let head = String::from_utf8(
            Command::new("git")
                .arg("-C")
                .arg(&main)
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        std::fs::write(main.join(".git/shallow"), &head).unwrap();

        share(tree.to_str().unwrap()).unwrap();
        let private = linked(&tree).unwrap().0;
        assert_eq!(
            std::fs::read_to_string(private.join("shallow")).unwrap(),
            head
        );
        assert!(share(main.to_str().unwrap()).is_none());
    }
}
