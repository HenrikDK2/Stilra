//! `shallow-share [DIR]`: share a shallow clone's boundary with the current linked worktree.
//!
//! Nix reads a worktree through its private gitdir (`.git/worktrees/<name>`), which has no
//! `shallow` file, so flake evaluation walks past the boundary and fails with "missing git
//! object". Mirror the common `shallow` file there. Full clones and plain checkouts are untouched.
//! The dev wrapper runs it before preparing the environment.

use std::io::ErrorKind;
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

/// Update the worktree mirror. Git keeps the authoritative boundary in the common gitdir.
pub fn share(dir: &str) -> crate::common::Result<bool> {
    let Some((gitdir, common)) = linked(Path::new(dir)) else {
        return Ok(false);
    };

    let shallow = common.join("shallow");
    let target = gitdir.join("shallow");
    let lock = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(gitdir.join(".stilra-shallow.lock"))
        .map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    let read = |path: &Path| match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    };
    let current = read(&target)?;
    let wanted = read(&shallow)?;
    if current == wanted {
        return Ok(false);
    }

    match wanted {
        Some(bytes) => crate::common::persist::write(&target, &bytes),
        None => std::fs::remove_file(&target),
    }
    .map_err(|error| format!("{}: {error}", target.display()))?;
    Ok(true)
}

pub fn run(args: &[String]) -> ExitCode {
    crate::common::finish(share(args.first().map_or(".", String::as_str)).map(drop))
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
        assert!(!share(main.to_str().unwrap()).unwrap());
        std::fs::remove_file(main.join(".git/shallow")).unwrap();
        assert!(share(tree.to_str().unwrap()).unwrap());
        assert!(!private.join("shallow").exists());
    }
}
