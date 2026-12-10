//! Repository root: the nearest ancestor of the working directory holding `.git`.

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();

    ROOT.get_or_init(|| {
        let start = std::env::current_dir().unwrap_or_default();
        let found = start.ancestors().find(|dir| dir.join(".git").exists());

        found
            .unwrap_or(&start)
            .canonicalize()
            .unwrap_or_else(|_| start.clone())
    })
}

/// `path` relative to the root, if it lies inside.
pub fn relative(path: &Path) -> Option<&Path> {
    path.strip_prefix(root()).ok()
}

/// Remove `.` and `..` components without touching the filesystem.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }

    out
}

/// Like Python's `Path.resolve()`: follow symlinks when the path exists, else normalize.
pub fn resolve(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| normalize(path))
}
