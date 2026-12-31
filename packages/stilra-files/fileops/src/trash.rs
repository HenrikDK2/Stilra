use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use super::{Stamp, transfer::checkpoint, undo::Entry};

pub use files_transfer::trash::{
    Removal, TrashRoot, contains, effective_uid, empty_item, is_root, pending, restore, roots,
};
use files_transfer::trash::{
    TrashLocation, location, location_cached, trash_directory, write_record,
};

#[cfg(test)]
mod empty_tests;

pub(super) struct Stored {
    pub(super) entry: Entry,
    pub(super) source: PathBuf,
    pub(super) destination: PathBuf,
    record: PathBuf,
    contents: String,
    pub(super) direct: bool,
    archive: Option<Box<Stamp>>,
}

impl Stored {
    fn relocate(&self, from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<()> {
        self.entry.verify(from)?;
        let moved = move_entry(from, to, self.direct, cancel)?;
        self.entry.adopt(&moved);
        Ok(())
    }

    pub fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        checkpoint(cancel)?;
        if let Some(expected) = &self.archive {
            crate::verify_move(
                **expected,
                if forward {
                    &self.source
                } else {
                    &self.destination
                },
            )?;
        }

        if forward {
            write_record(&self.record, &self.contents)?;

            if let Err(error) = self.relocate(&self.source, &self.destination, cancel) {
                discard_unpublished(&self.record, &error)?;
                return Err(error);
            }
        } else {
            self.relocate(&self.destination, &self.source, cancel)?;

            if let Err(error) = fs::remove_file(&self.record)
                && error.kind() != io::ErrorKind::NotFound
            {
                self.relocate(&self.source, &self.destination, cancel)?;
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
) -> io::Result<Entry> {
    if direct {
        super::direct::move_path(source, destination, false, cancel, &|_| {}).map(Entry::from_moved)
    } else {
        let entry = Entry::capture(source)?;
        super::relocate(source, destination)?;
        Ok(entry)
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
    put_with(source, cancel, None, files_devices::is_virtual_fs)
}

pub(super) fn put_cached(
    source: &Path,
    cancel: &AtomicBool,
    cache: &mut super::batch_cache::BatchCache,
) -> io::Result<Stored> {
    checkpoint(cancel)?;

    if cache.is_virtual_fs(source) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, TrashUnsupported));
    }

    let uid = cache.effective_uid()?;
    let location = location_cached(source, uid, cache)?;

    let mode = PutMode {
        direct: false,
        expected: None,
    };
    put_at_cached(source, cancel, uid, location, mode, Some(cache))
}

pub(super) fn put_unchanged(
    source: &Path,
    cancel: &AtomicBool,
    stamp: Stamp,
) -> io::Result<Stored> {
    let mut stored = put_with(source, cancel, Some(stamp), files_devices::is_virtual_fs)?;
    // A replacement may have raced the final lstat. Use the same exclusive
    // restore as Undo, leaving the recovery record intact if the path is busy.
    if let Err(error) = crate::verify_move(stamp, &stored.destination) {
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

    if !files_devices::is_virtual_fs(source) {
        return put(source, cancel);
    }

    let data = stilra_os_api::xdg::data_home()
        .ok_or_else(|| io::Error::other("Local Trash location unavailable"))?;

    if !data.is_absolute() || !source.is_absolute() || files_devices::is_virtual_fs(&data) {
        return Err(io::Error::other(
            "A local Trash is required to undo this copy",
        ));
    }

    fs::create_dir_all(&data)?;
    let root = data.join("Trash");

    if files_devices::is_virtual_fs(&root) {
        return Err(io::Error::other(
            "A local Trash is required to undo this copy",
        ));
    }

    put_at(
        source,
        cancel,
        effective_uid()?,
        TrashLocation {
            root,
            original: source.to_owned(),
            home: true,
        },
        true,
        None,
    )
}

pub(super) fn put_at(
    source: &Path,
    cancel: &AtomicBool,
    uid: u32,
    target: TrashLocation,
    direct: bool,
    expected: Option<Stamp>,
) -> io::Result<Stored> {
    put_at_cached(
        source,
        cancel,
        uid,
        target,
        PutMode { direct, expected },
        None,
    )
}

/// How an item is moved and what it must still look like.
#[derive(Clone, Copy)]
struct PutMode {
    direct: bool,
    expected: Option<Stamp>,
}

fn put_at_cached(
    source: &Path,
    cancel: &AtomicBool,
    uid: u32,
    target: TrashLocation,
    mode: PutMode,
    mut cache: Option<&mut super::batch_cache::BatchCache>,
) -> io::Result<Stored> {
    let PutMode { direct, expected } = mode;
    let TrashLocation {
        root,
        original,
        home,
    } = target;
    let files = root.join("files");
    let info = root.join("info");

    if source.starts_with(&root) || root.starts_with(source) {
        return Err(io::Error::other("Cannot move this item to Trash"));
    }

    // Trashing a folder with a mount inside would carry that mount's content
    // to Trash, where Empty Trash would later reach it.
    match cache.as_deref_mut() {
        Some(cache) => cache.refuse_mounts(source)?,
        None => stilra_os_files::file_tree::refuse_mounts(source)?,
    }

    for directory in [&root, &files, &info] {
        trash_directory(directory, uid, home)?;
    }

    if source.symlink_metadata()?.is_dir() {
        let (files_canon, source_canon) = match cache {
            Some(cache) => (
                cache.canonicalize_dir(&files)?,
                cache.canonicalize_dir(source)?,
            ),
            None => (files.canonicalize()?, source.canonicalize()?),
        };
        if files_canon.starts_with(source_canon) {
            return Err(io::Error::other("Cannot move this folder to Trash"));
        }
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
        std::ffi::OsString::from(stilra_os_api::random::hex(12)?)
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
            Ok(entry) => {
                return Ok(Stored {
                    entry,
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

#[cfg(test)]
mod tests;
