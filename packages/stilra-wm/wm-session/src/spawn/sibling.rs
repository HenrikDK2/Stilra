use std::path::{Path, PathBuf};

/// `name` beside `exe` when that file is executable.
pub(super) fn sibling_path(
    exe: &Path,
    name: &str,
    executable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    Some(exe.with_file_name(name)).filter(|path| executable(path))
}
