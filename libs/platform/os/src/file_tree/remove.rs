//! Removal that stays on one filesystem. A mount inside a deleted tree is
//! someone else's data: refuse instead of descending into it.

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::mountinfo::{Mount, parse};

fn mounted_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::Other,
        format!("{} contains a mounted filesystem", path.display()),
    )
}

/// First mount point strictly inside `root`. Bind mounts share the device of
/// their parent, so only the mount table can see them.
pub fn mount_inside<'a>(mounts: &'a [Mount], root: &Path) -> Option<&'a Path> {
    mounts
        .iter()
        .map(|mount| mount.point.as_path())
        .find(|point| *point != root && point.starts_with(root))
}

/// Tests whether a directory belongs to a different filesystem than the tree root.
pub fn crosses_device(root: u64, child: u64) -> bool {
    root != child
}

fn mounts() -> Vec<Mount> {
    fs::read("/proc/self/mountinfo")
        .map(|bytes| parse(&bytes).collect())
        .unwrap_or_default()
}

/// Fails when a mount point lies inside `path`. Resolves the directory itself,
/// not a final symlink.
pub fn refuse_mounts(path: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Ok(());
    }

    let root: PathBuf = fs::canonicalize(path)?;
    let table = mounts();

    match mount_inside(&table, &root) {
        Some(point) => Err(mounted_error(point)),
        None => Ok(()),
    }
}

fn walk(path: &Path, device: u64) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        let metadata = fs::symlink_metadata(&child)?;

        if !metadata.is_dir() {
            fs::remove_file(&child)?;
        } else if crosses_device(device, metadata.dev()) {
            return Err(mounted_error(&child));
        } else {
            walk(&child, device)?;
        }
    }

    fs::remove_dir(path)
}

/// Remove a file, symlink or tree without following symlinks or crossing into
/// another filesystem. Nothing is removed when a mount is listed inside.
pub fn remove(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;

    if !metadata.is_dir() {
        return fs::remove_file(path);
    }

    refuse_mounts(path)?;
    walk(path, metadata.dev())
}
