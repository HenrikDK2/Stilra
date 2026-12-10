//! Binaries of a scenario run: resolve each side, build commits in throwaway worktrees and
//! build the shared input clients (`resolve`, `build_revision`, `build_shared_helpers` of
//! scripts/bench/bench-ab).

use crate::common::repo;
use crate::stage::build::{profile, target_directory};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One side: its `wm` executable, report label and, for a commit, the revision to build.
pub struct Side {
    pub wm: Option<PathBuf>,
    pub label: String,
    pub revision: Option<String>,
}

/// Detached worktrees of a run; removed on drop, last created first.
#[derive(Default)]
pub struct Worktrees(Vec<PathBuf>);

impl Drop for Worktrees {
    fn drop(&mut self) {
        for source in self.0.drain(..).rev() {
            let _ = Command::new("git")
                .arg("-C")
                .arg(repo::root())
                .args(["worktree", "remove", "--force"])
                .arg(&source)
                .status();
        }
    }
}

fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("{command:?} failed: {status}")))
}

/// An executable path, a release directory (its `wm`) or an immutable commit ID.
pub fn resolve(spec: &str) -> io::Result<Side> {
    let path = std::path::absolute(spec)?;

    if path.is_dir() {
        let label = path.display().to_string();

        return Ok(Side {
            wm: Some(path.join("wm")),
            label,
            revision: None,
        });
    }

    if path.is_file() {
        let label = path.display().to_string();

        return Ok(Side {
            wm: Some(path),
            label,
            revision: None,
        });
    }

    let target = format!("{spec}^{{commit}}");
    let output = Command::new("git")
        .arg("-C")
        .arg(repo::root())
        .args(["rev-parse", "--verify", "--end-of-options", &target])
        .output()?;

    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }

    let revision = String::from_utf8_lossy(&output.stdout).trim().to_owned();

    Ok(Side {
        wm: None,
        label: revision.clone(),
        revision: Some(revision),
    })
}

/// Build `wm` and `wm-bench` of a revision in a worktree under `directory`; the `wm` path.
pub fn build_revision(
    revision: &str,
    directory: &Path,
    worktrees: &mut Worktrees,
) -> io::Result<PathBuf> {
    let (source, target) = (directory.join("source"), directory.join("target"));

    run(Command::new("git")
        .arg("-C")
        .arg(repo::root())
        .args(["worktree", "add", "--detach"])
        .arg(&source)
        .arg(revision))?;
    worktrees.0.push(source.clone());
    run(Command::new("cargo")
        .args(["build", "--locked", "--profile", &profile(), "--target-dir"])
        .arg(&target)
        .args(["-p", "wm", "-p", "wm-bench"])
        .current_dir(&source))?;

    Ok(target.join(profile()).join("wm"))
}

/// The path after checking that it is an executable file.
pub fn executable(path: &Path) -> io::Result<PathBuf> {
    let mode = path.metadata().map(|meta| meta.permissions().mode());

    if path.is_file() && mode.is_ok_and(|mode| mode & 0o111 != 0) {
        return Ok(path.to_path_buf());
    }

    Err(io::Error::other(format!(
        "missing executable: {}",
        path.display()
    )))
}

/// The wm-bench helper and PQ flow client both sides share, built when not given.
pub fn build_shared_helpers(
    helper: Option<&Path>,
    flow_client: Option<&Path>,
    pq: bool,
) -> io::Result<(PathBuf, Option<PathBuf>)> {
    let release = target_directory()
        .map_err(io::Error::other)?
        .join(profile());
    let cargo = |extra: &[&str]| {
        run(Command::new("cargo")
            .args(["build", "--locked", "--profile", &profile()])
            .args(extra)
            .current_dir(repo::root()))
    };

    let helper = match helper {
        Some(path) => path.to_path_buf(),
        None => {
            cargo(&["-p", "wm-bench", "-p", "wm-wallpaper"])?;
            release.join("wm-bench")
        }
    };

    let flow = match flow_client {
        Some(path) => Some(path.to_path_buf()),
        None if pq => {
            cargo(&["-p", "wm", "--example", "flow-client"])?;
            Some(release.join("examples/flow-client"))
        }
        None => None,
    };

    Ok((helper, flow))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_resolves_to_its_wm_and_file_to_itself() {
        let dir = std::env::temp_dir();
        let side = resolve(&dir.display().to_string()).ok();

        assert_eq!(
            side.as_ref().and_then(|side| side.wm.clone()),
            Some(dir.join("wm"))
        );
        assert!(side.is_some_and(|side| side.revision.is_none()));
    }

    #[test]
    fn missing_or_non_executable_files_are_rejected() {
        let error = executable(Path::new("/nonexistent/wm"))
            .err()
            .map(|e| e.to_string());

        assert_eq!(
            error.as_deref(),
            Some("missing executable: /nonexistent/wm")
        );
        assert!(executable(&std::env::temp_dir()).is_err());
    }
}
