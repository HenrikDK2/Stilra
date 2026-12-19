//! Removal that stays on one filesystem. A mount inside a deleted tree is
//! someone else's data: refuse instead of descending into it.

use std::{
    fs::{self, File},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};

use crate::mountinfo::{Mount, parse};

const ELOOP: i32 = 40;

fn mounted_error(path: &Path) -> io::Error {
    io::Error::other(format!("{} contains a mounted filesystem", path.display()))
}

fn is_non_directory_or_link(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotADirectory || error.raw_os_error() == Some(ELOOP)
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

fn mounts_from(raw: io::Result<Vec<u8>>) -> io::Result<Vec<Mount>> {
    let bytes = raw?;
    let table: Vec<Mount> = parse(&bytes).collect();
    if table.is_empty() {
        return Err(io::Error::other("Mount table is unavailable"));
    }

    Ok(table)
}

fn refuse_mounts_fd(dir: &File, raw: io::Result<Vec<u8>>) -> io::Result<()> {
    let root: PathBuf = fs::canonicalize(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
    let table = mounts_from(raw)?;

    match mount_inside(&table, &root) {
        Some(point) => Err(mounted_error(point)),
        None => Ok(()),
    }
}

fn refuse_mounts_in_table(dir: &File, mounts: &[Mount]) -> io::Result<()> {
    if mounts.is_empty() {
        return Err(io::Error::other("Mount table is unavailable"));
    }
    let root: PathBuf = fs::canonicalize(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;

    match mount_inside(mounts, &root) {
        Some(point) => Err(mounted_error(point)),
        None => Ok(()),
    }
}

#[cfg(test)]
pub(super) fn refuse_mounts_in(path: &Path, raw: io::Result<Vec<u8>>) -> io::Result<()> {
    match stilra_sys::fs::open_directory(path) {
        Ok(dir) => refuse_mounts_fd(&dir, raw),
        Err(error) if is_non_directory_or_link(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Fails when a mount point lies inside `path`. Resolves the directory itself,
/// not a final symlink. Fails closed when `/proc/self/mountinfo` is unreadable.
pub fn refuse_mounts(path: &Path) -> io::Result<()> {
    match stilra_sys::fs::open_directory(path) {
        Ok(dir) => refuse_mounts_fd(&dir, fs::read("/proc/self/mountinfo")),
        Err(error) if is_non_directory_or_link(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Same as [`refuse_mounts`], reusing a pre-parsed mount table for batch operations.
pub fn refuse_mounts_with(path: &Path, mounts: &[Mount]) -> io::Result<()> {
    match stilra_sys::fs::open_directory(path) {
        Ok(dir) => refuse_mounts_in_table(&dir, mounts),
        Err(error) if is_non_directory_or_link(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

fn walk_dir(dir: &File, device: u64) -> io::Result<()> {
    let dir_path = format!("/proc/self/fd/{}", dir.as_raw_fd());

    for entry in fs::read_dir(&dir_path)? {
        let entry = entry?;
        let child = entry.path();

        match stilra_sys::fs::open_directory(&child) {
            Ok(sub) => {
                if crosses_device(device, sub.metadata()?.dev()) {
                    return Err(mounted_error(&child));
                }

                walk_dir(&sub, device)?;
                drop(sub);
                fs::remove_dir(&child)?;
            }
            Err(error) if is_non_directory_or_link(&error) => {
                fs::remove_file(&child)?;
            }
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

/// Remove a file, symlink or tree without following symlinks or crossing into
/// another filesystem. Nothing is removed when a mount is listed inside.
pub fn remove(path: &Path) -> io::Result<()> {
    match stilra_sys::fs::open_directory(path) {
        Ok(dir) => {
            let device = dir.metadata()?.dev();
            refuse_mounts_fd(&dir, fs::read("/proc/self/mountinfo"))?;
            walk_dir(&dir, device)?;
            drop(dir);
            fs::remove_dir(path)
        }
        Err(error) if is_non_directory_or_link(&error) => fs::remove_file(path),
        Err(error) => Err(error),
    }
}
