use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use super::{Stamp, transfer::checkpoint};

mod empty;
mod restore;
pub(crate) use empty::{contains, is_root, roots};
pub(super) use empty::{delete, empty_item, forget, pending, remove_record};
pub(super) use restore::restore;

pub(super) struct Stored {
    source: PathBuf,
    pub(super) destination: PathBuf,
    record: PathBuf,
    contents: String,
    pub(super) direct: bool,
    archive: Option<Box<Stamp>>,
}

impl Stored {
    pub fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        checkpoint(cancel)?;
        if let Some(expected) = &self.archive {
            expected.verify_move(if forward {
                &self.source
            } else {
                &self.destination
            })?;
        }

        if forward {
            write_record(&self.record, &self.contents)?;

            if let Err(error) = move_entry(&self.source, &self.destination, self.direct, cancel) {
                discard_unpublished(&self.record, &error)?;
                return Err(error);
            }
        } else {
            move_entry(&self.destination, &self.source, self.direct, cancel)?;

            if let Err(error) = fs::remove_file(&self.record)
                && error.kind() != io::ErrorKind::NotFound
            {
                move_entry(&self.source, &self.destination, self.direct, cancel)?;
                return Err(error);
            }
        }

        Ok(())
    }
}

fn discard_unpublished(record: &Path, error: &io::Error) -> io::Result<()> {
    if !error
        .get_ref()
        .is_some_and(|cause| cause.is::<super::direct::Published>())
    {
        fs::remove_file(record)?;
    }

    Ok(())
}

fn move_entry(
    source: &Path,
    destination: &Path,
    direct: bool,
    cancel: &AtomicBool,
) -> io::Result<()> {
    if direct {
        super::direct::move_path(source, destination, false, cancel, &|_| {})
    } else {
        stilra_sys::rename::exclusive(source, destination)
    }
}

/// Structured error returned when trashing a path on a virtual/FUSE filesystem.
#[derive(Debug)]
pub struct TrashUnsupported;

impl std::fmt::Display for TrashUnsupported {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Trash is not supported on this device; delete permanently instead")
    }
}

impl std::error::Error for TrashUnsupported {}

pub(super) fn put(source: &Path, cancel: &AtomicBool) -> io::Result<Stored> {
    put_with(source, cancel, None, crate::devices::is_virtual_fs)
}

pub(super) fn put_unchanged(
    source: &Path,
    cancel: &AtomicBool,
    stamp: Stamp,
) -> io::Result<Stored> {
    let mut stored = put_with(source, cancel, Some(stamp), crate::devices::is_virtual_fs)?;
    // A replacement may have raced the final lstat. Use the same exclusive
    // restore as Undo, leaving the recovery record intact if the path is busy.
    if let Err(error) = stamp.verify_move(&stored.destination) {
        stored.archive = None;
        stored.apply(false, &AtomicBool::new(false))?;
        return Err(error);
    }
    Ok(stored)
}

fn put_with(
    source: &Path,
    cancel: &AtomicBool,
    expected: Option<Stamp>,
    is_virtual: impl FnOnce(&Path) -> bool,
) -> io::Result<Stored> {
    checkpoint(cancel)?;

    if is_virtual(source) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, TrashUnsupported));
    }

    let uid = effective_uid()?;
    let location = location(source, uid)?;

    put_at(source, cancel, uid, location, false, expected)
}

/// Undoing a copy onto a device preserves the copied data in the local home Trash,
/// even though the device cannot host its own Trash directory.
pub(super) fn put_for_undo(source: &Path, cancel: &AtomicBool) -> io::Result<Stored> {
    checkpoint(cancel)?;

    if !crate::devices::is_virtual_fs(source) {
        return put(source, cancel);
    }

    let data = stilra_os::xdg::data_home()
        .ok_or_else(|| io::Error::other("Local Trash location unavailable"))?;

    if !data.is_absolute() || !source.is_absolute() || crate::devices::is_virtual_fs(&data) {
        return Err(io::Error::other(
            "A local Trash is required to undo this copy",
        ));
    }

    fs::create_dir_all(&data)?;
    let root = data.join("Trash");

    if crate::devices::is_virtual_fs(&root) {
        return Err(io::Error::other(
            "A local Trash is required to undo this copy",
        ));
    }

    put_at(
        source,
        cancel,
        effective_uid()?,
        (root, source.to_owned(), true),
        true,
        None,
    )
}

pub(super) fn put_at(
    source: &Path,
    cancel: &AtomicBool,
    uid: u32,
    (root, original, home): (PathBuf, PathBuf, bool),
    direct: bool,
    expected: Option<Stamp>,
) -> io::Result<Stored> {
    let files = root.join("files");
    let info = root.join("info");

    if source.starts_with(&root) || root.starts_with(source) {
        return Err(io::Error::other("Cannot move this item to Trash"));
    }

    // Trashing a folder with a mount inside would carry that mount's content
    // to Trash, where Empty Trash would later reach it.
    stilra_os::file_tree::refuse_mounts(source)?;

    for directory in [&root, &files, &info] {
        trash_directory(directory, uid, home)?;
    }

    if source.symlink_metadata()?.is_dir()
        && files.canonicalize()?.starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other("Cannot move this folder to Trash"));
    }

    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("Missing file name"))?;
    let time = stilra_time::LocalTime::now();
    let date = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        time.date.year, time.date.month, time.date.day, time.hour, time.minute, time.second
    );
    let contents = files_core::trash_info(&original, &date);

    let name = if name.len() > 230 {
        std::ffi::OsString::from(stilra_os::random::hex(12)?)
    } else {
        name.to_owned()
    };

    for candidate in files_core::conflict_names(&files.join(name)) {
        let mut record = candidate.file_name().unwrap_or_default().to_owned();
        record.push(".trashinfo");
        let record = info.join(record);

        match write_record(&record, &contents) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }

        // Writing the Trash record can block. Recheck the selected file and
        // cancellation at the rename, including after any name collision.
        let result = (|| {
            if let Some(stamp) = expected
                && Stamp::from(&source.symlink_metadata()?) != stamp
            {
                return Err(io::Error::other("The archive changed during extraction"));
            }
            checkpoint(cancel)?;
            move_entry(source, &candidate, direct, cancel)
        })();

        match result {
            Ok(()) => {
                return Ok(Stored {
                    source: source.into(),
                    destination: candidate,
                    record,
                    contents,
                    direct,
                    archive: expected.map(Box::new),
                });
            }
            Err(error) => {
                discard_unpublished(&record, &error)?;

                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }

    Err(io::Error::other("No available Trash name"))
}

fn location(source: &Path, uid: u32) -> io::Result<(PathBuf, PathBuf, bool)> {
    let data = stilra_os::xdg::data_home()
        .ok_or_else(|| io::Error::other("Trash location unavailable"))?;
    fs::create_dir_all(&data)?;

    let metadata = source.symlink_metadata()?;

    if metadata.dev() == data.metadata()?.dev() {
        return Ok((data.join("Trash"), source.to_owned(), true));
    }

    let absolute = source
        .parent()
        .zip(source.file_name())
        .ok_or_else(|| io::Error::other("Missing file name"))?;
    let absolute = absolute.0.canonicalize()?.join(absolute.1);
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mount = stilra_os::mountinfo::parse(&mounts)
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

fn shared_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir() && metadata.mode() & 0o1000 != 0)
}

fn trash_directory(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => validate(path, uid, home),
        Err(error) => Err(error),
    }
}

fn validate(path: &Path, uid: u32, home: bool) -> io::Result<()> {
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

pub(super) fn effective_uid() -> io::Result<u32> {
    fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|fields| fields.split_whitespace().nth(1))
        .and_then(|uid| uid.parse().ok())
        .ok_or_else(|| io::Error::other("Cannot read effective user ID"))
}

fn write_record(path: &Path, contents: &str) -> io::Result<()> {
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

#[cfg(test)]
mod tests;
