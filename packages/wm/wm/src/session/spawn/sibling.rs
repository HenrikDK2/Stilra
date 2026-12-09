use std::path::{Path, PathBuf};

/// `name` beside `exe` when that file is executable.
pub(super) fn sibling_path(
    exe: &Path,
    name: &str,
    executable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    Some(exe.with_file_name(name)).filter(|path| executable(path))
}

#[cfg(test)]
mod tests {
    use super::sibling_path;
    use std::path::Path;

    #[test]
    fn sibling_wins_over_path_lookup() {
        let exe = Path::new("/opt/stilra/bin/wm");

        assert_eq!(
            sibling_path(exe, "lock", |_| true).as_deref(),
            Some(Path::new("/opt/stilra/bin/lock"))
        );
        assert_eq!(sibling_path(exe, "lock", |_| false), None);
    }
}
