use std::{
    fs,
    path::{Path, PathBuf},
};

use stilra_os::mountinfo::Mount;

/// Returns `true` when `path` resides on a FUSE filesystem or under `$XDG_RUNTIME_DIR/gvfs`.
pub fn is_virtual_fs(path: &Path) -> bool {
    let runtime = stilra_os::xdg::runtime_dir();
    let Ok(mounts) = fs::read("/proc/self/mountinfo") else {
        return is_gvfs_path(path, runtime.as_deref());
    };

    is_virtual_fs_in(path, &mounts, runtime.as_deref())
}

/// Whether either path is virtual, reading mountinfo and the runtime dir once for both.
pub fn is_either_virtual_fs(first: &Path, second: &Path) -> bool {
    let runtime = stilra_os::xdg::runtime_dir();
    let runtime = runtime.as_deref();
    let Ok(mounts) = fs::read("/proc/self/mountinfo") else {
        return is_gvfs_path(first, runtime) || is_gvfs_path(second, runtime);
    };

    is_virtual_fs_in(first, &mounts, runtime) || is_virtual_fs_in(second, &mounts, runtime)
}

pub(super) fn is_virtual_fs_in(path: &Path, mountinfo: &[u8], runtime_dir: Option<&Path>) -> bool {
    let resolved = resolve_for_mount(path);
    let check = resolved.as_deref().unwrap_or(path);

    if is_gvfs_path(check, runtime_dir) || is_gvfs_path(path, runtime_dir) {
        return true;
    }

    stilra_os::mountinfo::parse(mountinfo)
        .filter(|mount| check.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
        .is_some_and(|mount| {
            matches!(mount.filesystem.as_str(), "fuse" | "fuseblk")
                || mount.filesystem.starts_with("fuse.")
        })
}

fn resolve_for_mount(path: &Path) -> Option<PathBuf> {
    // The target may not exist yet. Resolve the closest existing ancestor so
    // a symlinked mount is still detected for a new nested destination.
    let mut ancestor = path;

    loop {
        let candidate = if ancestor.as_os_str().is_empty() {
            Path::new(".")
        } else {
            ancestor
        };

        if let Ok(canonical) = candidate.canonicalize() {
            return Some(canonical.join(path.strip_prefix(ancestor).ok()?));
        }

        ancestor = ancestor.parent()?;
    }
}

pub(super) fn is_gvfs_path(path: &Path, runtime_dir: Option<&Path>) -> bool {
    runtime_dir.is_some_and(|dir| path.starts_with(dir.join("gvfs")))
}

pub(super) fn is_gvfs_fuse(mount: &Mount, runtime_dir: Option<&Path>) -> bool {
    mount.filesystem == "fuse.gvfsd-fuse" && is_gvfs_path(&mount.point, runtime_dir)
}
