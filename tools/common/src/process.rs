//! Running child processes from the repository root.

use super::{Result, repo};
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Resolve a command through PATH, skipping regular files with no execute bit.
pub fn which(name: &str) -> Option<PathBuf> {
    which_in(name, &std::env::var_os("PATH")?)
}

fn which_in(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|path| {
            path.metadata()
                .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
        })
}

/// Run to completion with captured output.
pub fn capture(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .current_dir(repo::root())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{program}: {error}"))
}

/// Run and return stdout when the exit status is zero; otherwise stderr is the error.
pub fn stdout(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = capture(program, args)?;

    if output.status.success() {
        return Ok(output.stdout);
    }

    let stderr = String::from_utf8_lossy(&output.stderr);

    Err(format!(
        "{program} {} failed: {}",
        args.join(" "),
        stderr.trim()
    ))
}

/// Run with inherited output; true on exit 0.
pub fn passes(program: &str, args: &[&str]) -> Result<bool> {
    Command::new(program)
        .args(args)
        .current_dir(repo::root())
        .status()
        .map(|status| status.success())
        .map_err(|error| format!("{program}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn search_skips_missing_and_nonexecutable_candidates() {
        let fixture = TempDir::new("program-search");
        let first = fixture.write("readable/tool", "regular file");
        std::fs::set_permissions(&first, std::fs::Permissions::from_mode(0o644)).unwrap();
        let executable = fixture.write("executable/tool", "executable");
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let dirs = [
            fixture.join("missing"),
            fixture.join("readable"),
            fixture.join("executable"),
        ];
        let path = std::env::join_paths(dirs).unwrap();
        assert_eq!(which_in("tool", &path), Some(executable));
        assert!(which_in("missing", &path).is_none());
    }
}
