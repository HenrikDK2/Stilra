//! Ordinary program discovery. Privileged and identity-bound launches must verify
//! their own paths, owners and descriptors.

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// Tests whether the path resolves to a regular file with any executable bit.
/// Follows links. This does not establish trust or effective execute access.
///
/// ```
/// use std::path::Path;
/// let installed = stilra_sys::fs::is_executable(Path::new("/usr/bin/editor"));
/// ```
pub fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

/// Find the first matching executable in caller order, preserving the original
/// path, including links. Callers handle explicit paths and an unset PATH.
///
/// ```
/// let editor = std::env::var_os("PATH").and_then(|path| {
///     stilra_sys::fs::find_executable("editor", std::env::split_paths(&path))
/// });
/// ```
pub fn find_executable(
    name: impl AsRef<Path>,
    directories: impl IntoIterator<Item = impl AsRef<Path>>,
) -> Option<PathBuf> {
    directories
        .into_iter()
        .map(|dir| dir.as_ref().join(name.as_ref()))
        .find(|path| is_executable(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        ffi::OsStr,
        fs,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    #[test]
    fn search_preserves_native_names_links_and_first_executable() {
        let root = std::env::temp_dir().join(format!("stilra-path-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let first = root.join("first");
        let later = root.join(OsStr::from_bytes(b"later\xff"));
        fs::create_dir(&first).unwrap();
        fs::create_dir(&later).unwrap();
        let name = OsStr::from_bytes(b"tool\xfe");
        let a = first.join(name);
        let b = later.join(name);
        let path = std::env::join_paths([&first, &later]).unwrap();
        let lookup = || find_executable(name, std::env::split_paths(&path));
        assert_eq!(lookup(), None);
        fs::create_dir(&a).unwrap();
        fs::write(&b, b"").unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o001)).unwrap();
        assert_eq!(lookup().as_ref(), Some(&b));
        fs::remove_dir(&a).unwrap();
        fs::write(&a, b"").unwrap();
        assert_eq!(lookup().as_ref(), Some(&b));
        fs::remove_file(&a).unwrap();
        symlink(&b, &a).unwrap();
        assert_eq!(lookup().as_ref(), Some(&a));
        fs::remove_file(&b).unwrap();
        assert_eq!(lookup(), None);
        fs::remove_dir_all(root).unwrap();
    }
}
