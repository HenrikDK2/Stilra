use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use super::super::batch_cache::BatchCache;

pub(super) fn location(source: &Path, uid: u32) -> io::Result<(PathBuf, PathBuf, bool)> {
    let mut cache = BatchCache::default();
    location_cached(source, uid, &mut cache)
}

pub(super) fn location_cached(
    source: &Path,
    uid: u32,
    cache: &mut BatchCache,
) -> io::Result<(PathBuf, PathBuf, bool)> {
    let data = stilra_os::xdg::data_home()
        .ok_or_else(|| io::Error::other("Trash location unavailable"))?;
    fs::create_dir_all(&data)?;

    let metadata = source.symlink_metadata()?;

    if metadata.dev() == data.metadata()?.dev() {
        // Restore never follows links, so record where the item really was.
        return Ok((data.join("Trash"), cache.canonicalize_parent(source)?, true));
    }

    let absolute = cache.canonicalize_parent(source)?;
    let mounts = cache.mounts()?;
    let mount = mounts
        .iter()
        .filter(|mount| absolute.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
        .ok_or_else(|| io::Error::other("Cannot find the mount for this item"))?;
    let original = absolute
        .strip_prefix(&mount.point)
        .expect("mount contains path");
    if original.as_os_str().is_empty() {
        return Err(io::Error::other("Cannot move a mount point to Trash"));
    }

    let shared = mount.point.join(".Trash");
    let fallback = mount.point.join(format!(".Trash-{uid}"));

    let root = if shared_directory(&shared) {
        let private = shared.join(uid.to_string());

        if trash_directory(&private, uid, false).is_ok() {
            private
        } else {
            fallback
        }
    } else {
        fallback
    };

    Ok((root, original.to_owned(), false))
}

pub(super) fn shared_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir() && metadata.mode() & 0o1000 != 0)
}

pub(super) fn trash_directory(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => validate(path, uid, home),
        Err(error) => Err(error),
    }
}

pub(super) fn validate(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    // Existing home trashes may have been created with the desktop's umask.
    let forbidden = if home { 0o022 } else { 0o077 };

    if metadata.is_dir() && metadata.uid() == uid && metadata.mode() & forbidden == 0 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The Trash folder has an unsafe owner or mode: \
             it must belong to you and not be writable by others",
        ))
    }
}

pub(in crate::fileops) fn effective_uid() -> io::Result<u32> {
    fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|fields| fields.split_whitespace().nth(1))
        .and_then(|uid| uid.parse().ok())
        .ok_or_else(|| io::Error::other("Cannot read effective user ID"))
}

pub(super) fn write_record(path: &Path, contents: &str) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    let result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    if result.is_err() {
        let _ = fs::remove_file(path);
    }

    result
}
