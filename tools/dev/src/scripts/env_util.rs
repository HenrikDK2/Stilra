//! Environment helpers shared by the cloud and shell-export commands.

use crate::common::shlex;
use std::path::{Path, PathBuf};

/// The variable's value, treating empty as unset (shell `${NAME:-}`).
pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

pub fn is_set(name: &str) -> bool {
    var(name).is_some()
}

/// `export NAME=value` with the value quoted for the shell.
pub fn export(name: &str, value: &str) -> String {
    format!("export {name}={}", shlex::quote(value))
}

/// Shell text that prints the error and exits the sourcing shell, like `echo ... >&2; exit 1`.
pub fn fail(message: &str) -> String {
    format!("echo {} >&2; exit 1", shlex::quote(message))
}

fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

pub fn is_executable(path: &Path) -> bool {
    executable(path)
}

/// `command -v name` over `path`.
pub fn find_in(path: &str, name: &str) -> Option<PathBuf> {
    path.split(':')
        .map(|dir| Path::new(if dir.is_empty() { "." } else { dir }).join(name))
        .find(|candidate| executable(candidate))
}

/// The first entry of a `:` list is `dir`.
pub fn prepend(path: &str, dir: &str) -> String {
    if path.split(':').next() == Some(dir) {
        path.to_string()
    } else if path.is_empty() {
        dir.to_string()
    } else {
        format!("{dir}:{path}")
    }
}
