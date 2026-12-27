//! An editable copy of the working inputs for compilation measurements.

use crate::common::{Result, persist::Scratch};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

fn run(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .output()
        .map_err(|error| format!("{command:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output.stdout)
}

pub(super) fn create(source: &Path) -> Result<Scratch> {
    let snapshot = Scratch::new(&std::env::temp_dir(), "stilra-speed-source")
        .map_err(|error| format!("speed snapshot: {error}"))?;
    let target = snapshot.path();
    run(Command::new("git")
        .args(["clone", "--shared", "--quiet", "--no-checkout", "--"])
        .arg(source)
        .arg(target))?;
    let head = run(Command::new("git")
        .current_dir(source)
        .args(["rev-parse", "HEAD"]))?;
    let head = std::str::from_utf8(&head)
        .map_err(|error| error.to_string())?
        .trim();
    run(Command::new("git")
        .current_dir(target)
        .args(["update-ref", "--no-deref", "HEAD", head]))?;
    run(Command::new("git")
        .current_dir(target)
        .args(["read-tree", head]))?;
    let paths = run(Command::new("git").current_dir(source).args([
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ]))?;
    for name in paths
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
    {
        let path = Path::new(OsStr::from_bytes(name));
        copy(source, target, path)?;
    }
    Ok(snapshot)
}

fn copy(source: &Path, target: &Path, path: &Path) -> Result<()> {
    let original = source.join(path);
    let sibling = target.join(path);
    let failure = |error| format!("{}: {error}", original.display());
    let info = match fs::symlink_metadata(&original) {
        Ok(info) => info,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failure(error)),
    };
    if info.is_dir() {
        // A gitlink is not a source file in this checkout.
        return Ok(());
    }

    if let Some(parent) = sibling.parent() {
        fs::create_dir_all(parent).map_err(failure)?;
    }

    if info.is_symlink() {
        symlink(fs::read_link(&original).map_err(failure)?, sibling).map_err(failure)
    } else {
        fs::copy(&original, sibling).map(drop).map_err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn copied_inputs_survive_checkout_edits_without_restoring_over_them() {
        let repo = TempDir::new("speed-worktree");
        let root = repo.path();
        run(Command::new("git").current_dir(root).args(["init", "-q"])).unwrap();
        let live = repo.write("src/lib.rs", "committed");
        run(Command::new("git").current_dir(root).args(["add", "."])).unwrap();
        run(Command::new("git").current_dir(root).args([
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "base",
        ]))
        .unwrap();

        fs::write(&live, "unstaged").unwrap();
        let copy = create(root).unwrap();
        let edited = copy.path().join("src/lib.rs");
        assert_eq!(fs::read_to_string(&edited).unwrap(), "unstaged");
        fs::write(&edited, "benchmark mutation").unwrap();
        assert_eq!(fs::read_to_string(&live).unwrap(), "unstaged");
        fs::write(&live, "concurrent edit").unwrap();
        drop(copy);
        assert_eq!(fs::read_to_string(&live).unwrap(), "concurrent edit");
    }
}
